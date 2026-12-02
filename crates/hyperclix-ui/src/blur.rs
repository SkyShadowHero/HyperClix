//! Wayland `ext-background-effect-v1` blur for the main window.
//!
//! The tray daemon owns the actual desktop; the UI only asks the compositor to
//! blur the desktop behind the translucent shell region of its own surface.
use gtk::gdk::prelude::DisplayExtManual;
use gtk::glib::translate::ToGlibPtr;
use gtk::prelude::*;
use std::cell::RefCell;
use tauri::{AppHandle, Manager};
use wayland_client::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle,
    backend::{Backend, ObjectId},
    globals::{GlobalListContents, registry_queue_init},
    protocol::{
        wl_compositor::WlCompositor, wl_region::WlRegion, wl_registry::WlRegistry,
        wl_surface::WlSurface,
    },
};
use wayland_protocols::ext::background_effect::v1::client::{
    ext_background_effect_manager_v1::ExtBackgroundEffectManagerV1,
    ext_background_effect_surface_v1::ExtBackgroundEffectSurfaceV1,
};
use wayland_sys::client::{wl_display, wl_proxy};

unsafe extern "C" {
    fn gdk_wayland_window_get_wl_surface(window: *mut gtk::gdk::ffi::GdkWindow) -> *mut wl_proxy;
    fn gdk_wayland_display_get_wl_display(display: *mut gtk::gdk::ffi::GdkDisplay) -> *mut wl_display;
}

struct BlurContext {
    connection: Connection,
    _queue: EventQueue<BlurState>,
    manager: ExtBackgroundEffectManagerV1,
    effect: ExtBackgroundEffectSurfaceV1,
    region: WlRegion,
}

struct BlurState;

impl Dispatch<WlRegistry, GlobalListContents> for BlurState {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: <WlRegistry as Proxy>::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlCompositor, ()> for BlurState {
    fn event(
        _: &mut Self,
        _: &WlCompositor,
        _: <WlCompositor as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlRegion, ()> for BlurState {
    fn event(
        _: &mut Self,
        _: &WlRegion,
        _: <WlRegion as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ExtBackgroundEffectManagerV1, ()> for BlurState {
    fn event(
        _: &mut Self,
        _: &ExtBackgroundEffectManagerV1,
        _: <ExtBackgroundEffectManagerV1 as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ExtBackgroundEffectSurfaceV1, ()> for BlurState {
    fn event(
        _: &mut Self,
        _: &ExtBackgroundEffectSurfaceV1,
        _: <ExtBackgroundEffectSurfaceV1 as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl BlurContext {
    fn new(app: &AppHandle) -> Result<Self, String> {
        let window = app
            .get_webview_window("main")
            .ok_or_else(|| "main window is not available".to_string())?;
        let gtk_window = window
            .gtk_window()
            .map_err(|err| format!("GTK window unavailable: {err:#}"))?;
        if !gtk_window.is_realized() {
            gtk_window.realize();
        }
        let gdk_window = gtk_window
            .window()
            .ok_or_else(|| "main window has no GDK surface".to_string())?;
        let display = gdk_window.display();
        if !display.backend().is_wayland() {
            return Err("background blur requires a Wayland session".into());
        }
        let surface_ptr =
            unsafe { gdk_wayland_window_get_wl_surface(gdk_window.to_glib_none().0) };
        let display_ptr =
            unsafe { gdk_wayland_display_get_wl_display(display.to_glib_none().0) };
        if surface_ptr.is_null() || display_ptr.is_null() {
            return Err("could not access the Wayland surface".into());
        }

        let backend = unsafe { Backend::from_foreign_display(display_ptr) };
        let connection = Connection::from_backend(backend);
        let (globals, queue) = registry_queue_init::<BlurState>(&connection)
            .map_err(|err| format!("Wayland registry init failed: {err}"))?;
        let queue_handle = queue.handle();

        let manager: ExtBackgroundEffectManagerV1 = globals
            .bind(&queue_handle, 1..=1, ())
            .map_err(|err| format!("ext-background-effect-v1 unavailable: {err}"))?;
        let compositor: WlCompositor = globals
            .bind(&queue_handle, 1..=1, ())
            .map_err(|err| format!("wl_compositor unavailable: {err}"))?;

        let surface_id = unsafe {
            ObjectId::from_ptr(<WlSurface as Proxy>::interface(), surface_ptr)
        }
        .map_err(|err| format!("invalid Wayland surface: {err}"))?;
        let surface = WlSurface::from_id(&connection, surface_id)
            .map_err(|err| format!("invalid Wayland surface proxy: {err}"))?;
        let effect = manager.get_background_effect(&surface, &queue_handle, ());
        let region = compositor.create_region(&queue_handle, ());
        region.add(0, 0, i32::MAX / 2, i32::MAX / 2);
        connection
            .flush()
            .map_err(|err| format!("Wayland flush failed: {err}"))?;

        Ok(Self {
            connection,
            _queue: queue,
            manager,
            effect,
            region,
        })
    }

    fn set_enabled(&self, enabled: bool) -> Result<(), String> {
        if enabled {
            self.effect.set_blur_region(Some(&self.region));
        } else {
            self.effect.set_blur_region(None);
        }
        self.connection
            .flush()
            .map_err(|err| format!("Wayland flush failed: {err}"))
    }
}

impl Drop for BlurContext {
    fn drop(&mut self) {
        self.effect.destroy();
        self.region.destroy();
        let _ = self.manager.send_request(
            wayland_protocols::ext::background_effect::v1::client::ext_background_effect_manager_v1::Request::Destroy,
        );
        let _ = self.connection.flush();
    }
}

thread_local! {
    static BLUR: RefCell<Option<BlurContext>> = const { RefCell::new(None) };
}

/// Probe Wayland support once and keep the prepared effect for later toggles.
/// Must run on the GTK main thread.
pub(crate) fn supported(app: &AppHandle) -> bool {
    BLUR.with(|slot| {
        if slot.borrow().is_some() {
            return true;
        }
        match BlurContext::new(app) {
            Ok(context) => {
                *slot.borrow_mut() = Some(context);
                true
            }
            Err(err) => {
                tracing::info!("[ui] background blur unavailable: {err}");
                false
            }
        }
    })
}

/// Apply or clear the background blur. Must run on the GTK main thread.
pub(crate) fn apply(app: &AppHandle, enabled: bool) -> Result<(), String> {
    BLUR.with(|slot| {
        let mut slot = slot.borrow_mut();
        if enabled {
            if slot.is_none() {
                *slot = Some(BlurContext::new(app)?);
            }
            if let Some(context) = slot.as_ref() {
                context.set_enabled(true)?;
            }
        } else if let Some(context) = slot.as_ref() {
            context.set_enabled(false)?;
        }
        queue_draw(app);
        Ok(())
    })
}

fn queue_draw(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main")
        && let Ok(gtk_window) = window.gtk_window()
    {
        gtk_window.queue_draw();
    }
}
