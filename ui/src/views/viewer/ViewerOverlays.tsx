import { Upload } from 'lucide-react';
import { useI18n } from '../../lib/i18n';
import type { ViewerStats } from './useViewerStream';

interface ViewerOverlaysProps {
  hasFrame: boolean;
  fatalError: string | null;
  preedit: string;
  hudVisible: boolean;
  stats: ViewerStats | null;
  linkBadge: string | null;
  isScreen: boolean;
  volPercent: number;
  gainBp: number;
  dropping: boolean;
  dropError: string | null;
  onClose: () => void;
}

export function ViewerOverlays({
  hasFrame,
  fatalError,
  preedit,
  hudVisible,
  stats,
  linkBadge,
  isScreen,
  volPercent,
  gainBp,
  dropping,
  dropError,
  onClose,
}: ViewerOverlaysProps) {
  const { t } = useI18n();

  return (
    <>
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
            onClick={onClose}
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
    </>
  );
}
