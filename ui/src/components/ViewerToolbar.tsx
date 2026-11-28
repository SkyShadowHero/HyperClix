import {
  Activity,
  ChevronLeft,
  Circle,
  Maximize2,
  Minus,
  Plus,
  Square,
  Volume2,
  VolumeX,
  X,
} from 'lucide-react';
import { useI18n } from '../lib/i18n';

interface ViewerToolbarProps {
  visible: boolean;
  isFullscreen: boolean;
  isScreen: boolean;
  title: string;
  viewportWidth: number;
  volPercent: number;
  hudVisible: boolean;
  onMouseEnter: () => void;
  onNav: (action: 'back' | 'home' | 'recents') => void;
  onVolume: (deltaBp: number) => void;
  onToggleMute: () => void;
  onToggleHud: () => void;
  onToggleFullscreen: () => void;
  onClose: () => void;
}

export function ViewerToolbar({
  visible,
  isFullscreen,
  isScreen,
  title,
  viewportWidth,
  volPercent,
  hudVisible,
  onMouseEnter,
  onNav,
  onVolume,
  onToggleMute,
  onToggleHud,
  onToggleFullscreen,
  onClose,
}: ViewerToolbarProps) {
  const { t } = useI18n();
  const compact = viewportWidth < 270;
  const ultraCompact = viewportWidth < 200;
  const muted = volPercent === 0;
  const keepImeFocus = (e: React.MouseEvent) => e.preventDefault();

  const barClass = isFullscreen
    ? 'absolute top-2.5 left-1/2 -translate-x-1/2 z-30 w-fit max-w-[calc(100%-24px)] flex items-center justify-between gap-2 px-2 py-1 text-white transition-all duration-200 overflow-hidden rounded-[10px]'
    : 'relative z-20 h-[34px] shrink-0 w-full flex items-center justify-between gap-1 px-2 text-white bg-[#111317] border-b border-white/10 overflow-hidden select-none';

  const barStyle = isFullscreen
    ? {
        background: 'rgba(15, 16, 19, 0.86)',
        backdropFilter: 'blur(14px)',
        border: '1px solid rgba(255, 255, 255, 0.12)',
        opacity: visible ? 0.98 : 0,
        transform: visible ? 'translateY(0)' : 'translateY(-10px)',
        pointerEvents: visible ? ('auto' as const) : ('none' as const),
      }
    : undefined;

  return (
    <div onMouseEnter={onMouseEnter} className={barClass} style={barStyle}>
      {/* Left: Android navigation + window drag handle */}
      <div className="flex items-center gap-0.5 min-w-0 flex-1">
        {isScreen && (
          <>
            <button
              type="button"
              onMouseDown={keepImeFocus}
              onClick={() => onNav('back')}
              className="p-1 rounded hover:bg-white/15 shrink-0"
              title={t('viewer.navBack')}
            >
              <ChevronLeft size={14} />
            </button>
            <button
              type="button"
              onMouseDown={keepImeFocus}
              onClick={() => onNav('home')}
              className="p-1 rounded hover:bg-white/15 shrink-0"
              title={t('viewer.navHome')}
            >
              <Circle size={12} />
            </button>
            {!ultraCompact && (
              <button
                type="button"
                onMouseDown={keepImeFocus}
                onClick={() => onNav('recents')}
                className="p-1 rounded hover:bg-white/15 shrink-0"
                title={t('viewer.navRecents')}
              >
                <Square size={12} />
              </button>
            )}
          </>
        )}
        <div
          data-tauri-drag-region={!isFullscreen ? true : undefined}
          className="px-1.5 py-1 text-[11px] text-white/75 truncate cursor-move flex-1 min-w-[12px]"
        >
          {compact ? '\u00a0' : title}
        </div>
      </div>

      {/* Right: Volume, Mute, HUD, Fullscreen, Close */}
      <div className="flex items-center gap-0.5 shrink-0">
        {isScreen && (
          <>
            {!ultraCompact && (
              <button
                type="button"
                onMouseDown={keepImeFocus}
                onClick={() => onVolume(-1000)}
                className="p-1 rounded hover:bg-white/15"
                title={t('viewer.volDown')}
              >
                <Minus size={12.5} />
              </button>
            )}
            {!compact && (
              <span className="text-[10.5px] font-mono tabular text-white/70 px-0.5">
                {volPercent}%
              </span>
            )}
            {!ultraCompact && (
              <button
                type="button"
                onMouseDown={keepImeFocus}
                onClick={() => onVolume(1000)}
                className="p-1 rounded hover:bg-white/15"
                title={t('viewer.volUp')}
              >
                <Plus size={12.5} />
              </button>
            )}
            <button
              type="button"
              onMouseDown={keepImeFocus}
              onClick={onToggleMute}
              className="p-1 rounded hover:bg-white/15"
              title={muted ? t('viewer.unmute') : t('viewer.mute')}
            >
              {muted ? <VolumeX size={13} className="text-red-400" /> : <Volume2 size={13} />}
            </button>
          </>
        )}
        {!compact && (
          <button
            type="button"
            onMouseDown={keepImeFocus}
            onClick={onToggleHud}
            className="p-1 rounded transition"
            style={{ background: hudVisible ? 'rgba(255,255,255,0.18)' : 'transparent' }}
            title={t('viewer.hud')}
          >
            <Activity size={13} />
          </button>
        )}
        {!ultraCompact && (
          <button
            type="button"
            onMouseDown={keepImeFocus}
            onClick={onToggleFullscreen}
            className="p-1 rounded hover:bg-white/15"
            title={t('viewer.fullscreen')}
          >
            <Maximize2 size={12.5} />
          </button>
        )}
        <button
          type="button"
          onMouseDown={keepImeFocus}
          onClick={onClose}
          className="p-1 rounded hover:bg-white/15"
          title={t('common.close')}
        >
          <X size={13} />
        </button>
      </div>
    </div>
  );
}
