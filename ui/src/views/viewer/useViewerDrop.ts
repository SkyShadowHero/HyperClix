import { useEffect, useRef, useState, type MutableRefObject, type RefObject } from 'react';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { api } from '../../lib/api';
import { mapClientToPhone, type Dimensions } from '../../lib/viewerGeometry';

interface UseViewerDropOptions {
  streamId: string;
  isScreen: boolean;
  canvasRef: RefObject<HTMLCanvasElement | null>;
  phoneDimsRef: MutableRefObject<Dimensions>;
}

export function useViewerDrop({
  streamId,
  isScreen,
  canvasRef,
  phoneDimsRef,
}: UseViewerDropOptions) {
  const [dropping, setDropping] = useState(false);
  const [dropError, setDropError] = useState<string | null>(null);
  const dropErrorTimerRef = useRef<number | null>(null);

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
          const canvas = canvasRef.current;
          const pos = event.payload.position;
          const mapped = canvas
            ? mapClientToPhone(pos.x, pos.y, canvas.getBoundingClientRect(), phoneDimsRef.current, false)
            : null;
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

  return { dropping, dropError };
}
