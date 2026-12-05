//! Localhost-only per-stream authenticated binary WebSocket server streaming
//! compact NV12 / YUV420P frames from `hyperclix-media::MediaPlayer` to WebGL2 viewers.
use anyhow::{Context, Result};
use futures_util::{SinkExt, StreamExt};
use hyperclix_ipc::{CameraStreamMeta, DaemonClient, ScreenStreamMeta};
use hyperclix_media::MediaPlayer;
use serde::Serialize;
use std::{
    collections::HashMap,
    net::SocketAddr,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::{
    net::{TcpListener, TcpStream},
    sync::{Mutex, watch},
};
use tokio_tungstenite::{
    accept_hdr_async,
    tungstenite::{
        Message,
        handshake::server::{Callback, ErrorResponse, Request, Response},
        http::StatusCode,
    },
};

struct StreamAuthCallback<'a> {
    parsed: &'a mut Option<(String, String)>,
}

impl Callback for StreamAuthCallback<'_> {
    fn on_request(
        self,
        req: &Request,
        resp: Response,
    ) -> std::result::Result<Response, ErrorResponse> {
        let uri = req.uri();
        let path = uri.path();
        let stream_id = path.strip_prefix("/stream/").unwrap_or_default();
        let token = uri
            .query()
            .and_then(|q| {
                q.split('&').find_map(|pair| {
                    let (k, v) = pair.split_once('=')?;
                    (k == "token").then_some(v)
                })
            })
            .unwrap_or_default();
        if stream_id.is_empty() || token.is_empty() {
            let mut err = ErrorResponse::new(Some("missing stream_id or token".into()));
            *err.status_mut() = StatusCode::UNAUTHORIZED;
            return Err(err);
        }
        *self.parsed = Some((stream_id.to_owned(), token.to_owned()));
        Ok(resp)
    }
}

#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum ViewerMeta {
    Screen(ScreenStreamMeta),
    Camera(CameraStreamMeta),
}

#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS))]
pub(crate) struct ViewerBootstrap {
    pub stream_id: String,
    pub ws_url: String,
    pub meta: ViewerMeta,
    pub is_app_window: bool,
    pub package: String,
}

#[derive(Clone, Debug, Serialize)]
struct ViewerStatsPacket {
    width: u32,
    height: u32,
    decode_fps: f64,
    display_fps: f64,
    bitrate_mbps: f64,
    hw_decoder: Option<String>,
    queued_frames: usize,
    dropped_frames: u64,
    audio_delay_ms: Option<f64>,
    gain_basis_points: u32,
    focus_muted: bool,
    waiting_keyframe: bool,
    error: Option<String>,
    audio_error: Option<String>,
    finished: bool,
}

pub(crate) struct ActiveStream {
    pub token: String,
    pub player: Arc<MediaPlayer>,
    pub stop_tx: watch::Sender<bool>,
    pub meta: ViewerMeta,
    pub is_screen: bool,
    pub package: String,
}

pub(crate) struct VideoServer {
    port: u16,
    streams: Arc<Mutex<HashMap<String, ActiveStream>>>,
    client: Arc<Mutex<Option<DaemonClient>>>,
}

impl VideoServer {
    pub(crate) async fn start(client: Arc<Mutex<Option<DaemonClient>>>) -> Result<Arc<Self>> {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .context("failed to bind local video WebSocket port")?;
        let port = listener.local_addr()?.port();
        let streams = Arc::new(Mutex::new(HashMap::new()));
        let server = Arc::new(Self {
            port,
            streams,
            client,
        });
        let accept_server = server.clone();
        tokio::spawn(async move {
            loop {
                match listener.accept().await {
                    Ok((socket, addr)) => {
                        let srv = accept_server.clone();
                        tokio::spawn(async move {
                            if let Err(err) = srv.handle_client(socket, addr).await {
                                tracing::debug!("[video-ws] client {addr} ended: {err:#}");
                            }
                        });
                    }
                    Err(err) => {
                        tracing::warn!("[video-ws] accept error: {err}");
                        tokio::time::sleep(Duration::from_millis(100)).await;
                    }
                }
            }
        });
        tracing::info!("[video-ws] listening on 127.0.0.1:{port}");
        Ok(server)
    }

    pub(crate) async fn register_screen(
        &self,
        meta: ScreenStreamMeta,
        player: MediaPlayer,
    ) -> ViewerBootstrap {
        let stream_id = meta.stream_id.clone();
        let token = uuid::Uuid::new_v4().simple().to_string();
        let is_app_window = meta.screen_id != 0 || !meta.package.is_empty();
        let package = meta.package.clone();
        player.set_focus_muted(meta.focus_muted);

        let bootstrap = ViewerBootstrap {
            stream_id: stream_id.clone(),
            ws_url: format!(
                "ws://127.0.0.1:{}/stream/{stream_id}?token={token}",
                self.port
            ),
            meta: ViewerMeta::Screen(meta.clone()),
            is_app_window,
            package: package.clone(),
        };
        let (stop_tx, _) = watch::channel(false);
        self.streams.lock().await.insert(
            stream_id,
            ActiveStream {
                token,
                player: Arc::new(player),
                stop_tx,
                meta: ViewerMeta::Screen(meta),
                is_screen: true,
                package,
            },
        );
        bootstrap
    }

    pub(crate) async fn register_camera(
        &self,
        meta: CameraStreamMeta,
        player: MediaPlayer,
    ) -> ViewerBootstrap {
        let stream_id = meta.stream_id.clone();
        let token = uuid::Uuid::new_v4().simple().to_string();
        let bootstrap = ViewerBootstrap {
            stream_id: stream_id.clone(),
            ws_url: format!(
                "ws://127.0.0.1:{}/stream/{stream_id}?token={token}",
                self.port
            ),
            meta: ViewerMeta::Camera(meta.clone()),
            is_app_window: false,
            package: String::new(),
        };
        let (stop_tx, _) = watch::channel(false);
        self.streams.lock().await.insert(
            stream_id,
            ActiveStream {
                token,
                player: Arc::new(player),
                stop_tx,
                meta: ViewerMeta::Camera(meta),
                is_screen: false,
                package: String::new(),
            },
        );
        bootstrap
    }

    pub(crate) async fn get_bootstrap(&self, stream_id: &str) -> Option<ViewerBootstrap> {
        let st = self.streams.lock().await;
        let active = st.get(stream_id)?;
        let is_app_window = match &active.meta {
            ViewerMeta::Screen(s) => s.screen_id != 0 || !s.package.is_empty(),
            ViewerMeta::Camera(_) => false,
        };
        Some(ViewerBootstrap {
            stream_id: stream_id.to_owned(),
            ws_url: format!(
                "ws://127.0.0.1:{}/stream/{stream_id}?token={}",
                self.port, active.token
            ),
            meta: active.meta.clone(),
            is_app_window,
            package: active.package.clone(),
        })
    }

    pub(crate) async fn set_focus_muted(&self, stream_id: &str, focus_muted: bool) {
        if let Some(active) = self.streams.lock().await.get(stream_id) {
            active.player.set_focus_muted(focus_muted);
        }
    }

    pub(crate) async fn set_volume(&self, stream_id: &str, gain_basis_points: u32) -> u32 {
        let clamped = gain_basis_points.min(10000);
        if let Some(active) = self.streams.lock().await.get(stream_id) {
            active.player.set_gain_basis_points(clamped);
        }
        clamped
    }

    pub(crate) async fn close_stream(&self, stream_id: &str) {
        let removed = self.streams.lock().await.remove(stream_id);
        let Some(active) = removed else {
            return;
        };
        let _ = active.stop_tx.send(true);
        active.player.set_gain_basis_points(0);
        if let Some(client) = self.client.lock().await.clone() {
            if active.is_screen {
                let _ = client.close_screen(stream_id).await;
            } else {
                let _ = client.close_camera(stream_id).await;
            }
        }
        active.player.stop();
        let _ = tokio::time::timeout(Duration::from_secs(3), active.player.close()).await;
    }

    pub(crate) async fn close_all(&self) {
        let ids: Vec<String> = self.streams.lock().await.keys().cloned().collect();
        for id in ids {
            self.close_stream(&id).await;
        }
    }

    async fn handle_client(&self, socket: TcpStream, _addr: SocketAddr) -> Result<()> {
        let _ = socket.set_nodelay(true);
        let mut parsed: Option<(String, String)> = None;

        let ws = accept_hdr_async(
            socket,
            StreamAuthCallback {
                parsed: &mut parsed,
            },
        )
        .await
        .context("WebSocket handshake failed")?;

        let (stream_id, token) = parsed.context("missing auth parameters")?;
        let (player, is_screen, mut stop_rx) = {
            let st = self.streams.lock().await;
            let Some(active) = st.get(&stream_id) else {
                return Ok(());
            };
            if active.token != token {
                return Ok(());
            }
            (
                active.player.clone(),
                active.is_screen,
                active.stop_tx.subscribe(),
            )
        };

        let (mut sink, mut rx) = ws.split();
        let mut frame_tick = tokio::time::interval(Duration::from_millis(8));
        frame_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut stats_tick = tokio::time::interval(Duration::from_millis(500));
        stats_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

        let mut prev_at = Instant::now();
        let mut prev_decoded = 0u64;
        let mut prev_shown = 0u64;
        let mut prev_bytes = 0u64;
        let mut prev_waiting_kf = false;

        loop {
            if *stop_rx.borrow() {
                break;
            }
            tokio::select! {
                _ = stop_rx.changed() => {
                    if *stop_rx.borrow() {
                        break;
                    }
                }
                incoming = rx.next() => match incoming {
                    Some(Ok(Message::Close(_))) | None => break,
                    Some(Err(_)) => break,
                    _ => {}
                },
                _ = frame_tick.tick() => {
                    if let Some(frame) = player.take_frame() {
                        let mut packet = Vec::with_capacity(20 + frame.data.len());
                        packet.extend_from_slice(&frame.width.to_le_bytes());
                        packet.extend_from_slice(&frame.height.to_le_bytes());
                        packet.push(frame.format as u8);
                        packet.push(u8::from(frame.full_range));
                        packet.extend_from_slice(&[0u8; 2]);
                        packet.extend_from_slice(&frame.pts_seconds.to_le_bytes());
                        packet.extend_from_slice(&frame.data);
                        if sink.send(Message::Binary(packet.into())).await.is_err() {
                            break;
                        }
                    }
                }
                _ = stats_tick.tick() => {
                    let s = player.stats();
                    let now = Instant::now();
                    let dt = now.duration_since(prev_at).as_secs_f64().max(0.001);
                    let decode_fps = s.decoded_frames.saturating_sub(prev_decoded) as f64 / dt;
                    let display_fps = s.shown_frames.saturating_sub(prev_shown) as f64 / dt;
                    let bitrate_mbps = (s.received_bytes.saturating_sub(prev_bytes) as f64 * 8.0) / (dt * 1_000_000.0);
                    prev_at = now;
                    prev_decoded = s.decoded_frames;
                    prev_shown = s.shown_frames;
                    prev_bytes = s.received_bytes;

                    if is_screen && s.waiting_for_video_keyframe && !prev_waiting_kf
                        && let Some(client) = self.client.lock().await.clone()
                    {
                        let _ = client.request_screen_keyframe(&stream_id).await;
                    }
                    prev_waiting_kf = s.waiting_for_video_keyframe;

                    let pkt = ViewerStatsPacket {
                        width: s.width,
                        height: s.height,
                        decode_fps,
                        display_fps,
                        bitrate_mbps,
                        hw_decoder: s.hw_decoder,
                        queued_frames: s.queued_video_frames,
                        dropped_frames: s.dropped_video_frames,
                        audio_delay_ms: s.audio_output_delay_ms,
                        gain_basis_points: s.gain_basis_points,
                        focus_muted: s.focus_muted,
                        waiting_keyframe: s.waiting_for_video_keyframe,
                        error: s.error,
                        audio_error: s.audio_error,
                        finished: s.finished,
                    };
                    if let Ok(json) = serde_json::to_string(&pkt)
                        && sink.send(Message::Text(json.into())).await.is_err()
                    {
                        break;
                    }
                    if pkt.finished {
                        break;
                    }
                }
            }
        }
        Ok(())
    }
}
