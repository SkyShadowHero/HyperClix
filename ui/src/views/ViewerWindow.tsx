import { useEffect, useRef, useState } from 'react';
import { listen } from '@tauri-apps/api/event';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { Upload } from 'lucide-react';
import { api, type ScreenConfigDto, type ViewerBootstrap } from '../lib/api';
import { WebGlYuvRenderer } from '../lib/webglYuv';
import {
  MOUSE_LEFT_DOWN,
  MOUSE_LEFT_UP,
  MOUSE_MOVE,
  MOUSE_RIGHT_DOWN,
  MOUSE_RIGHT_UP,
  MOUSE_WHEEL_BACKWARD,
  MOUSE_WHEEL_FORWARD,
  MOUSE_WHEEL_LEFT,
  MOUSE_WHEEL_RIGHT,
  RESIZE_HANDLES,
  buildModifierFlags,
  computeAppResizeDims,
  computeCanvasDisplaySize,
  detectResizeAnchor,
  didOrientationFlip,
  isAspectSynced,
  mapClientToPhone,
  type Dimensions,
  type Point,
} from '../lib/viewerGeometry';
import { ViewerToolbar } from '../components/ViewerToolbar';
import { useI18n } from '../lib/i18n';

interface ViewerStats {
  width: number;
  height: number;
  decode_fps: number;
  display_fps: number;
  bitrate_mbps: number;
  hw_decoder: string | null;
  queued_frames: number;
  dropped_frames: number;
  audio_delay_ms: number | null;
  gain_basis_points: number;
  focus_muted: boolean;
  waiting_keyframe: boolean;
  error: string | null;
  audio_error: string | null;
  finished: boolean;
}

interface ViewerWindowProps {
  streamId: string;
}

export function ViewerWindow({ streamId }: ViewerWindowProps) {
  const { t } = useI18n();
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const stageRef = useRef<HTMLDivElement>(null);
  const imeInputRef = useRef<HTMLInputElement>(null);
  const rendererRef = useRef<WebGlYuvRenderer | null>(null);

  const [bootstrap, setBootstrap] = useState<ViewerBootstrap | null>(null);
  const [phoneDims, setPhoneDims] = useState<Dimensions>({ width: 0, height: 0 });
  const [viewportSize, setViewportSize] = useState<Dimensions>(() => ({
    width: window.innerWidth,
    height: Math.max(140, window.innerHeight - 34),
  }));
  const [hasFrame, setHasFrame] = useState(false);
  const [stats, setStats] = useState<ViewerStats | null>(null);
  const [gainBp, setGainBp] = useState(0);
  const [isFullscreen, setIsFullscreen] = useState(false);
  const [hudVisible, setHudVisible] = useState(false);
  const [toolbarVisible, setToolbarVisible] = useState(false);
  const [imePos, setImePos] = useState<Point>({ x: 16, y: 50 });
  const [preedit, setPreedit] = useState('');
  const [dropping, setDropping] = useState(false);
  const [dropError, setDropError] = useState<string | null>(null);
  const [fatalError, setFatalError] = useState<string | null>(null);
  const dropErrorTimerRef = useRef<number | null>(null);

  const lastGainBpRef = useRef(5000);
  const isFullscreenRef = useRef(false);
  isFullscreenRef.current = isFullscreen;
  const composingRef = useRef(false);
  const lastCommittedRef = useRef<{ text: string; at: number }>({ text: '', at: 0 });
  const buttonsRef = useRef(0);
  const activeDragRef = useRef<{ pointerId: number; button: number } | null>(null);
  const lastMoveRef = useRef(0);
  const rightClickBackRef = useRef(false);
  const hasErrorRef = useRef(false);
  const phoneDimsRef = useRef(phoneDims);
  phoneDimsRef.current = phoneDims;
  const lastSettledViewportRef = useRef<Dimensions>({
    width: window.innerWidth,
    height: Math.max(140, window.innerHeight - 34),
  });
  const lastAppResizeRef = useRef<Dimensions>({ width: 0, height: 0 });
  const nativePhoneDimsRef = useRef<Dimensions>({ width: 0, height: 0 });

  const isScreen = bootstrap?.meta.kind === 'screen';
  const isAppWindow = Boolean(bootstrap?.is_app_window);

  const focusImeInput = () => {
    const el = imeInputRef.current;
    if (el && document.activeElement !== el) {
      el.focus({ preventScroll: true });
    }
  };

  // Track exact video stage CSS size (excluding dedicated top toolbar in normal mode).
  useEffect(() => {
    const el = stageRef.current;
    if (!el) return;
    const update = () => {
      const rect = el.getBoundingClientRect();
      const w = Math.round(rect.width);
      const h = Math.round(rect.height);
      setViewportSize((prev) => (prev.width === w && prev.height === h ? prev : { width: w, height: h }));
    };
    update();
    const ro = new ResizeObserver(update);
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  // Load right-click-back preference and keep it synced with live settings edits.
  useEffect(() => {
    void api
      .getConfig()
      .then((cfg) => {
        rightClickBackRef.current = Boolean(cfg.viewer_right_click_back);
        if (cfg.viewer_volume_bp > 0) {
          lastGainBpRef.current = Math.max(1000, Math.min(10000, cfg.viewer_volume_bp));
        }
      })
      .catch(() => {});
    const unlistenPromise = listen<{ viewer_right_click_back?: boolean }>(
      'config://updated',
      (event) => {
        if (typeof event.payload?.viewer_right_click_back === 'boolean') {
          rightClickBackRef.current = event.payload.viewer_right_click_back;
        }
      },
    );
    return () => {
      void unlistenPromise.then((fn) => fn());
    };
  }, []);

  // Load stream bootstrap metadata & connect local WebSocket NV12/YUV420P frame stream.
  useEffect(() => {
    let ws: WebSocket | null = null;
    let disposed = false;

    void api
      .getViewerBootstrap(streamId)
      .then((boot) => {
        if (disposed) return;
        setBootstrap(boot);
        if (boot.meta.kind === 'screen') {
          const w = boot.meta.width || boot.meta.real_width;
          const h = boot.meta.height || boot.meta.real_height;
          if (w > 0 && h > 0) setPhoneDims({ width: w, height: h });
          const rw = boot.meta.real_width || w;
          const rh = boot.meta.real_height || h;
          if (rw > 0 && rh > 0) nativePhoneDimsRef.current = { width: rw, height: rh };
          void api.setScreenAudioActive(streamId, true).catch(() => {});
        } else {
          setPhoneDims({ width: boot.meta.width, height: boot.meta.height });
        }

        ws = new WebSocket(boot.ws_url);
        ws.binaryType = 'arraybuffer';
        ws.onmessage = (event) => {
          if (typeof event.data === 'string') {
            try {
              const s = JSON.parse(event.data) as ViewerStats;
              setStats(s);
              if (s.error) {
                hasErrorRef.current = true;
                setFatalError(s.error);
              }
              if (s.finished && !s.error && !hasErrorRef.current) {
                void getCurrentWindow().close();
              }
            } catch {
              // ignore malformed stats
            }
            return;
          }
          if (event.data instanceof ArrayBuffer && canvasRef.current) {
            try {
              if (!rendererRef.current) {
                rendererRef.current = new WebGlYuvRenderer(canvasRef.current);
              }
              const dims = rendererRef.current.renderPacket(event.data);
              if (dims) {
                setHasFrame(true);
                const prev = phoneDimsRef.current;
                if (prev.width !== dims.width || prev.height !== dims.height) {
                  const flipped = didOrientationFlip(prev, dims);
                  phoneDimsRef.current = dims;
                  setPhoneDims(dims);
                  if (!boot.is_app_window) {
                    void api.fitViewerAspect(
                      streamId,
                      dims.width,
                      dims.height,
                      flipped ? 'orientation' : 'contain',
                    );
                  }
                }
              }
            } catch (err) {
              hasErrorRef.current = true;
              setFatalError(String(err));
            }
          }
        };
        ws.onclose = () => {
          if (!disposed && !hasErrorRef.current) {
            void getCurrentWindow().close();
          }
        };
        ws.onerror = () => {
          if (!disposed) {
            hasErrorRef.current = true;
            setFatalError(t('viewer.streamDisconnected'));
          }
        };
      })
      .catch((err) => {
        if (!disposed) setFatalError(String(err));
      });

    return () => {
      disposed = true;
      ws?.close();
      rendererRef.current?.dispose();
      rendererRef.current = null;
    };
  }, [streamId]);

  // Rotation / resize updates pushed from phone (`ScreenConfigChanged`).
  useEffect(() => {
    const unlistenPromise = listen<{ stream_id: string; config_json: string }>(
      'daemon://screen-config',
      (event) => {
        if (event.payload.stream_id !== streamId) return;
        try {
          const cfg = JSON.parse(event.payload.config_json) as ScreenConfigDto;
          if (cfg.real_width > 0 && cfg.real_height > 0) {
            nativePhoneDimsRef.current = { width: cfg.real_width, height: cfg.real_height };
          }
          const w = cfg.width || cfg.real_width;
          const h = cfg.height || cfg.real_height;
          if (w > 0 && h > 0) {
            const next = { width: w, height: h };
            const flipped = didOrientationFlip(phoneDimsRef.current, next);
            setPhoneDims(next);
            if (!isAppWindow) {
              void api.fitViewerAspect(streamId, w, h, flipped ? 'orientation' : 'contain');
            }
          }
        } catch {
          // ignore
        }
      },
    );
    return () => {
      void unlistenPromise.then((fn) => fn());
    };
  }, [isAppWindow, streamId]);

  // Desktop/camera windows lock to the video aspect ratio; standalone App windows resize
  // the phone's virtual canvas freely while keeping phone-native DPI untouched.
  useEffect(() => {
    if (!bootstrap || !hasFrame) return;
    if (phoneDims.width <= 0 || phoneDims.height <= 0 || viewportSize.width <= 0 || viewportSize.height <= 0) {
      return;
    }

    const timer = window.setTimeout(() => {
      void (async () => {
        const win = getCurrentWindow();
        const [fs, max] = await Promise.all([
          win.isFullscreen().catch(() => false),
          win.isMaximized().catch(() => false),
        ]);
        setIsFullscreen(fs);
        if (isAppWindow) {
          if (fs) return;
          const vpRatio = viewportSize.width / viewportSize.height;
          const phoneRatio = phoneDims.width / phoneDims.height;
          // Proportional corner scaling (< 4% aspect drift): scale desktop window only without
          // touching Android's virtual display so DPI and layout remain completely untouched.
          if (Math.abs(vpRatio - phoneRatio) / phoneRatio < 0.04) {
            if (!max && !isAspectSynced(viewportSize, phoneDims)) {
              const anchor = detectResizeAnchor(lastSettledViewportRef.current, viewportSize);
              lastSettledViewportRef.current = viewportSize;
              await api
                .fitViewerAspect(streamId, phoneDims.width, phoneDims.height, anchor)
                .catch(() => {});
            } else {
              lastSettledViewportRef.current = viewportSize;
            }
            return;
          }
          const nativeDims =
            nativePhoneDimsRef.current.width > 0 ? nativePhoneDimsRef.current : phoneDims;
          const next = computeAppResizeDims(viewportSize, nativeDims);
          if (!next) return;
          const prev = lastAppResizeRef.current;
          if (
            (Math.abs(next.width - phoneDims.width) < 16 &&
              Math.abs(next.height - phoneDims.height) < 16) ||
            (prev.width > 0 &&
              Math.abs(next.width - prev.width) < 16 &&
              Math.abs(next.height - prev.height) < 16)
          ) {
            lastSettledViewportRef.current = viewportSize;
            return;
          }
          lastSettledViewportRef.current = viewportSize;
          lastAppResizeRef.current = next;
          await api.resizeAppScreen(streamId, bootstrap.package, next.width, next.height).catch(() => {});
          return;
        }
        if (fs || max || isAspectSynced(viewportSize, phoneDims)) {
          lastSettledViewportRef.current = viewportSize;
          return;
        }
        const anchor = detectResizeAnchor(lastSettledViewportRef.current, viewportSize);
        lastSettledViewportRef.current = viewportSize;
        await api.fitViewerAspect(streamId, phoneDims.width, phoneDims.height, anchor).catch(() => {});
      })();
    }, isAppWindow ? 300 : 180);

    return () => window.clearTimeout(timer);
  }, [bootstrap, hasFrame, isAppWindow, phoneDims, streamId, viewportSize]);

  const toPhonePoint = (clientX: number, clientY: number, clamp = false) => {
    const canvas = canvasRef.current;
    if (!canvas) return null;
    return mapClientToPhone(clientX, clientY, canvas.getBoundingClientRect(), phoneDimsRef.current, clamp);
  };

  // Native Tauri file drag-and-drop onto phone coordinates (ignores letterbox areas).
  useEffect(() => {
    if (!isScreen) return;
    let disposed = false;
    let unlisten: (() => void) | null = null;
    void getCurrentWindow()
      .onDragDropEvent((event) => {
        if (event.payload.type === 'enter' || event.payload.type === 'over') {
          setDropping(true);
        } else if (event.payload.type === 'leave') {
          setDropping(false);
        } else if (event.payload.type === 'drop') {
          setDropping(false);
          const pos = event.payload.position;
          const mapped = toPhonePoint(pos.x, pos.y, false);
          if (mapped && event.payload.paths.length > 0) {
            void api
              .dropFilesToScreen(streamId, event.payload.paths, mapped.x, mapped.y)
              .catch((err) => {
                if (disposed) return;
                setDropError(String(err));
                if (dropErrorTimerRef.current !== null) {
                  window.clearTimeout(dropErrorTimerRef.current);
                }
                dropErrorTimerRef.current = window.setTimeout(() => {
                  dropErrorTimerRef.current = null;
                  setDropError(null);
                }, 4000);
              });
          }
        }
      })
      .then((fn) => {
        if (disposed) {
          fn();
        } else {
          unlisten = fn;
        }
      });
    return () => {
      disposed = true;
      if (dropErrorTimerRef.current !== null) {
        window.clearTimeout(dropErrorTimerRef.current);
        dropErrorTimerRef.current = null;
      }
      unlisten?.();
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [isScreen, streamId]);

  // Keep hidden Wayland IME input focused once the screen stream starts receiving frames.
  useEffect(() => {
    if (isScreen && hasFrame) {
      focusImeInput();
    }
  }, [isScreen, hasFrame]);

  const isSystemOrImeKey = (e: { isComposing: boolean; key: string; code: string }) =>
    composingRef.current ||
    e.isComposing ||
    e.key === 'Process' ||
    e.code === 'F11' ||
    (e.code === 'Escape' && isFullscreenRef.current) ||
    e.code.startsWith('AudioVolume') ||
    e.code.startsWith('Media') ||
    e.code.startsWith('Brightness');

  const isPlainCharKey = (e: { key: string; ctrlKey: boolean; altKey: boolean; metaKey: boolean }) =>
    e.key.length === 1 && !e.ctrlKey && !e.altKey && !e.metaKey;

  // Notify phone audio focus, keep IME focused, and provide window-level keyboard fallback.
  useEffect(() => {
    const onFocus = () => {
      if (isScreen) {
        focusImeInput();
        void api.setScreenAudioActive(streamId, true).catch(() => {});
      }
    };
    const onKeyDown = async (e: KeyboardEvent) => {
      if (e.code === 'F11' || (e.code === 'Escape' && isFullscreenRef.current)) {
        e.preventDefault();
        const win = getCurrentWindow();
        const next = e.code === 'F11' ? !(await win.isFullscreen()) : false;
        await win.setFullscreen(next);
        setIsFullscreen(next);
        return;
      }
      if (!isScreen || e.target === imeInputRef.current || isSystemOrImeKey(e)) return;
      focusImeInput();
      e.preventDefault();
      if (isPlainCharKey(e)) {
        void api.sendScreenText(streamId, e.key);
      } else {
        void api.sendScreenKey(streamId, e.code, true, e.shiftKey, e.ctrlKey, e.altKey, e.metaKey);
      }
    };
    const onKeyUp = (e: KeyboardEvent) => {
      if (!isScreen || e.target === imeInputRef.current || isSystemOrImeKey(e) || isPlainCharKey(e)) {
        return;
      }
      void api.sendScreenKey(streamId, e.code, false, e.shiftKey, e.ctrlKey, e.altKey, e.metaKey);
    };
    window.addEventListener('focus', onFocus);
    window.addEventListener('keydown', onKeyDown);
    window.addEventListener('keyup', onKeyUp);
    return () => {
      window.removeEventListener('focus', onFocus);
      window.removeEventListener('keydown', onKeyDown);
      window.removeEventListener('keyup', onKeyUp);
    };
  }, [isScreen, streamId]);

  const handlePointerDown = (e: React.PointerEvent<HTMLCanvasElement>) => {
    if (!isScreen || (e.button !== 0 && e.button !== 2)) return;
    const pos = toPhonePoint(e.clientX, e.clientY, false);
    if (!pos) return;
    const maxX = Math.max(12, window.innerWidth - 16);
    const maxY = Math.max(44, window.innerHeight - 28);
    setImePos({
      x: Math.round(Math.max(8, Math.min(maxX, e.clientX))),
      y: Math.round(Math.max(42, Math.min(maxY, e.clientY))),
    });
    focusImeInput();
    if (e.button === 2 && rightClickBackRef.current) {
      void api.sendScreenNav(streamId, 'back');
      return;
    }
    e.currentTarget.setPointerCapture(e.pointerId);
    activeDragRef.current = { pointerId: e.pointerId, button: e.button };
    buttonsRef.current = e.buttons;
    const action = e.button === 2 ? MOUSE_RIGHT_DOWN : MOUSE_LEFT_DOWN;
    void api.sendScreenMouse(streamId, action, buildModifierFlags(e.buttons, e), pos.x, pos.y, 0);
  };

  const handlePointerMove = (e: React.PointerEvent<HTMLCanvasElement>) => {
    if (!isScreen) return;
    const now = performance.now();
    if (now - lastMoveRef.current < 8) return;
    lastMoveRef.current = now;
    buttonsRef.current = e.buttons;
    const dragging = activeDragRef.current?.pointerId === e.pointerId && e.buttons !== 0;
    const pos = toPhonePoint(e.clientX, e.clientY, dragging);
    if (!pos) return;
    void api.sendScreenMouse(streamId, MOUSE_MOVE, buildModifierFlags(e.buttons, e), pos.x, pos.y, 0);
  };

  const finishPointerDrag = (e: React.PointerEvent<HTMLCanvasElement>) => {
    const active = activeDragRef.current;
    if (!active || active.pointerId !== e.pointerId) return;
    activeDragRef.current = null;
    if (!isScreen) return;
    focusImeInput();
    buttonsRef.current = e.buttons;
    const pos = toPhonePoint(e.clientX, e.clientY, true);
    if (!pos) return;
    const action = active.button === 2 ? MOUSE_RIGHT_UP : MOUSE_LEFT_UP;
    void api.sendScreenMouse(streamId, action, buildModifierFlags(e.buttons, e), pos.x, pos.y, 0);
  };

  const handleWheel = (e: React.WheelEvent<HTMLCanvasElement>) => {
    if (!isScreen) return;
    const pos = toPhonePoint(e.clientX, e.clientY, false);
    if (!pos) return;
    e.preventDefault();
    const flags = buildModifierFlags(buttonsRef.current, e);
    const action =
      Math.abs(e.deltaY) >= Math.abs(e.deltaX)
        ? e.deltaY < 0
          ? MOUSE_WHEEL_FORWARD
          : MOUSE_WHEEL_BACKWARD
        : e.deltaX < 0
          ? MOUSE_WHEEL_LEFT
          : MOUSE_WHEEL_RIGHT;
    void api.sendScreenMouse(streamId, action, flags, pos.x, pos.y, 1);
  };

  const forwardKey = (e: React.KeyboardEvent<HTMLInputElement>, down: boolean) => {
    if (!isScreen || isSystemOrImeKey(e.nativeEvent) || isPlainCharKey(e)) return;
    if (down) e.preventDefault();
    void api.sendScreenKey(streamId, e.code, down, e.shiftKey, e.ctrlKey, e.altKey, e.metaKey);
  };

  const applyVolume = (nextBp: number) => {
    const clamped = Math.max(0, Math.min(10000, nextBp));
    if (clamped > 0) lastGainBpRef.current = clamped;
    setGainBp(clamped);
    void api.setViewerVolume(streamId, clamped).catch(() => {});
  };

  const handleClose = async () => {
    try {
      await api.closeViewer(streamId);
    } catch {
      // ensure window still closes on backend error
    } finally {
      await getCurrentWindow().close();
    }
  };

  const toggleFullscreen = async () => {
    const win = getCurrentWindow();
    const fs = await win.isFullscreen();
    await win.setFullscreen(!fs);
    setIsFullscreen(!fs);
  };

  const canvasDisplaySize = computeCanvasDisplaySize(viewportSize, phoneDims);
  const volPercent = Math.round(gainBp / 100);
  const linkKind = bootstrap?.meta.link_kind ?? null;
  const linkBadge =
    linkKind === 'direct' ? 'P2P' : linkKind === 'lan' ? 'LAN' : linkKind ? linkKind.toUpperCase() : null;
  const title =
    bootstrap?.meta.kind === 'screen'
      ? bootstrap.meta.app_name || (isAppWindow ? bootstrap.package : t('viewer.phoneDesktop'))
      : t('viewer.phoneCamera');

  return (
    <div
      onPointerMove={(e) => {
        if (isFullscreen) setToolbarVisible(e.clientY <= 52);
      }}
      onMouseLeave={() => {
        if (isFullscreen) setToolbarVisible(false);
      }}
      className="relative w-full h-full bg-[#08090a] overflow-hidden flex flex-col select-none"
    >
      {/* Frameless edge/corner resize handles for standard Wayland/X11 floating desktops */}
      {!isFullscreen &&
        RESIZE_HANDLES.map(({ dir, className }) => (
          <div
            key={dir}
            onPointerDown={(e) => {
              if (e.button !== 0) return;
              e.stopPropagation();
              void getCurrentWindow().startResizeDragging(dir).catch(() => {});
            }}
            className={`absolute z-30 ${className}`}
          />
        ))}

      <ViewerToolbar
        visible={!isFullscreen || toolbarVisible || !hasFrame}
        isFullscreen={isFullscreen}
        isScreen={isScreen}
        title={title}
        viewportWidth={viewportSize.width}
        volPercent={volPercent}
        hudVisible={hudVisible}
        onMouseEnter={() => {
          if (isFullscreen) setToolbarVisible(true);
        }}
        onNav={(action) => void api.sendScreenNav(streamId, action)}
        onVolume={(deltaBp) => applyVolume(gainBp + deltaBp)}
        onToggleMute={() => applyVolume(gainBp === 0 ? lastGainBpRef.current : 0)}
        onToggleHud={() => setHudVisible((v) => !v)}
        onToggleFullscreen={() => void toggleFullscreen()}
        onClose={() => void handleClose()}
      />

      <div
        ref={stageRef}
        className="relative flex-1 min-h-0 w-full flex items-center justify-center overflow-hidden"
      >
        {/* In-viewport hidden input for native Wayland CJK IME composition */}
        <input
          ref={imeInputRef}
          type="text"
          tabIndex={0}
          aria-label={t('viewer.imeLabel')}
          autoComplete="off"
          autoCorrect="off"
          autoCapitalize="off"
          spellCheck={false}
          className="fixed opacity-0 pointer-events-none border-0 p-0 m-0 bg-transparent text-transparent caret-transparent"
          style={{
            left: `${imePos.x}px`,
            top: `${imePos.y}px`,
            width: '2px',
            height: '20px',
            zIndex: 0,
          }}
          onCompositionStart={() => {
            composingRef.current = true;
          }}
          onCompositionUpdate={(e) => setPreedit(e.data)}
          onCompositionEnd={(e) => {
            composingRef.current = false;
            setPreedit('');
            const committed = e.data || e.currentTarget.value;
            e.currentTarget.value = '';
            if (committed && isScreen) {
              lastCommittedRef.current = { text: committed, at: performance.now() };
              void api.sendScreenText(streamId, committed);
            }
          }}
          onInput={(e) => {
            const native = e.nativeEvent as InputEvent;
            if (composingRef.current || native.isComposing) return;
            const val = e.currentTarget.value;
            e.currentTarget.value = '';
            if (!val || !isScreen) return;
            if (
              val === lastCommittedRef.current.text &&
              performance.now() - lastCommittedRef.current.at < 80
            ) {
              return;
            }
            void api.sendScreenText(streamId, val);
          }}
          onPaste={(e) => {
            if (!isScreen) return;
            const text = e.clipboardData?.getData('text');
            if (text) {
              e.preventDefault();
              void api.sendScreenText(streamId, text);
            }
          }}
          onKeyDown={(e) => forwardKey(e, true)}
          onKeyUp={(e) => forwardKey(e, false)}
        />

        {/* WebGL2 NV12/YUV420P Canvas tightly sized to exact video aspect ratio */}
        <canvas
          ref={canvasRef}
          onMouseDown={(e) => {
            if (!isScreen) return;
            e.preventDefault();
            focusImeInput();
          }}
          onPointerDown={handlePointerDown}
          onPointerMove={handlePointerMove}
          onPointerUp={finishPointerDrag}
          onPointerCancel={finishPointerDrag}
          onWheel={handleWheel}
          onContextMenu={(e) => e.preventDefault()}
          style={
            canvasDisplaySize
              ? { width: `${canvasDisplaySize.width}px`, height: `${canvasDisplaySize.height}px` }
              : { width: '100%', height: '100%' }
          }
          className="relative z-10 block shrink-0 cursor-default"
        />

        {!hasFrame && !fatalError && (
          <div className="absolute inset-0 z-20 flex items-center justify-center pointer-events-none">
            <span className="text-xs text-neutral-400">{t('viewer.receiving')}</span>
          </div>
        )}

        {fatalError && (
          <div className="absolute inset-0 z-20 flex flex-col items-center justify-center gap-3 bg-black/75 p-6 text-center">
            <span className="text-xs text-red-400">{fatalError}</span>
            <button
              type="button"
              onClick={() => void handleClose()}
              className="ln-btn-sec px-3 py-1.5 text-xs text-white"
            >
              {t('common.closeWindow')}
            </button>
          </div>
        )}

        {preedit && (
          <div
            className="absolute bottom-6 left-1/2 -translate-x-1/2 z-30 px-3 py-1.5 rounded-[7px] text-xs text-white font-medium"
            style={{
              background: 'rgba(15, 16, 19, 0.86)',
              border: '1px solid rgba(255, 255, 255, 0.14)',
            }}
          >
            {preedit}
          </div>
        )}

        {hudVisible && stats && (
          <div
            className="absolute bottom-2.5 left-2.5 z-20 w-fit max-w-[calc(100%-20px)] min-w-[196px] px-2.5 py-2 rounded-[8px] text-[10.5px] leading-snug font-mono tabular text-white/90 pointer-events-none flex flex-col gap-1"
            style={{
              background: 'rgba(10, 11, 13, 0.82)',
              backdropFilter: 'blur(12px)',
              border: '1px solid rgba(255, 255, 255, 0.12)',
            }}
          >
            <div className="flex items-center justify-between gap-2">
              <span className="font-semibold text-white">
                {stats.width}×{stats.height}
              </span>
              <span className="flex items-center gap-1">
                <span className="px-1 rounded bg-white/10 text-[10px] text-white/85">
                  {stats.hw_decoder ?? 'SW'}
                </span>
                {linkBadge && (
                  <span className="px-1 rounded bg-emerald-500/20 text-emerald-300 text-[10px]">
                    {linkBadge}
                  </span>
                )}
              </span>
            </div>
            <div className="flex items-center justify-between gap-3 text-white/80">
              <span>
                FPS {stats.display_fps.toFixed(1)}/{stats.decode_fps.toFixed(1)}
              </span>
              <span>{stats.bitrate_mbps.toFixed(2)} Mbps</span>
            </div>
            <div className="flex items-center justify-between gap-3 text-white/75">
              <span>Q:{stats.queued_frames}</span>
              <span className={stats.dropped_frames > 0 ? 'text-amber-300' : undefined}>
                Drop:{stats.dropped_frames}
              </span>
              {stats.waiting_keyframe && (
                <span className="text-amber-300 text-[10px]">{t('viewer.waitingKeyframe')}</span>
              )}
            </div>
            {isScreen && (
              <div className="flex items-center justify-between gap-2 text-white/75 border-t border-white/10 pt-1">
                <span>
                  {t('viewer.audioDelay', {
                    delay:
                      stats.audio_delay_ms !== null
                        ? `${stats.audio_delay_ms.toFixed(0)}ms`
                        : '—',
                  })}
                </span>
                <span>{t('viewer.gain', { percent: volPercent })}</span>
                <span className={stats.focus_muted || gainBp === 0 ? 'text-amber-300' : 'text-white/80'}>
                  {stats.focus_muted
                    ? t('viewer.audioFocusMuted')
                    : gainBp === 0
                      ? t('viewer.audioMuted')
                      : t('viewer.audioNormal')}
                </span>
              </div>
            )}
            {stats.audio_error && (
              <div className="text-[10px] text-amber-300 truncate max-w-[230px]">
                {stats.audio_error}
              </div>
            )}
          </div>
        )}

        {dropping && (
          <div className="absolute inset-3 z-40 rounded-[10px] bg-black/55 backdrop-blur-[2px] border border-dashed border-white/40 flex flex-col items-center justify-center gap-2 text-white pointer-events-none">
            <Upload size={20} />
            <span className="text-xs font-medium">{t('viewer.dropHint')}</span>
          </div>
        )}

        {dropError && (
          <div
            className="absolute bottom-3 left-1/2 -translate-x-1/2 z-40 max-w-[90%] rounded-[8px] px-3 py-1.5 text-[11px] truncate pointer-events-none"
            style={{
              background: 'rgba(18, 18, 22, 0.9)',
              border: '1px solid var(--hc-danger)',
              color: 'var(--hc-danger)',
            }}
          >
            {dropError}
          </div>
        )}
      </div>
    </div>
  );
}
