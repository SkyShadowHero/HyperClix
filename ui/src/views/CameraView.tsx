import { useEffect, useState } from 'react';
import { Camera } from 'lucide-react';
import type { AppConfig, SessionSummary } from '../lib/api';
import { WindowControls } from '../components/WindowControls';
import { useI18n } from '../lib/i18n';

interface CameraViewProps {
  session: SessionSummary;
  config: AppConfig;
  onUpdateConfig: (next: AppConfig) => void;
  onOpenCamera: (cameraId: number, width: number, height: number) => void;
}

export function CameraView({
  session,
  config,
  onUpdateConfig,
  onOpenCamera,
}: CameraViewProps) {
  const { t } = useI18n();
  const [cameraId, setCameraId] = useState(0);
  const [resolution, setResolution] = useState<'720p' | '1080p'>('720p');
  const [v4l2Draft, setV4l2Draft] = useState(config.v4l2_device);

  useEffect(() => {
    setV4l2Draft(config.v4l2_device);
  }, [config.v4l2_device]);

  const commitV4l2 = () => {
    const trimmed = v4l2Draft.trim() || '/dev/video10';
    if (trimmed !== config.v4l2_device) {
      onUpdateConfig({ ...config, v4l2_device: trimmed });
    }
  };

  const [width, height] = resolution === '1080p' ? [1920, 1080] : [1280, 720];

  return (
    <section className="ln-inset flex-1 flex flex-col min-w-0">
      <div
        data-tauri-drag-region
        className="h-[42px] px-5 flex items-center justify-between shrink-0"
        style={{ borderBottom: '1px solid var(--hc-border)' }}
      >
        <span className="text-[13px] font-medium tracking-[-0.015em]">{t('nav.camera')}</span>
        <div className="flex items-center gap-2">
          <button
            type="button"
            disabled={!session.connected}
            onClick={() => onOpenCamera(cameraId, width, height)}
            className="ln-btn-primary px-3 py-1 text-xs flex items-center gap-1.5"
          >
            <Camera size={12.5} />
            <span>{t('camera.openPreview')}</span>
          </button>
          <WindowControls />
        </div>
      </div>

      <div className="p-6 flex-1 overflow-y-auto space-y-3 text-xs">
        <div className="ln-card p-4 flex items-center justify-between">
          <span className="font-medium">{t('camera.lens')}</span>
          <div
            className="inline-flex gap-1 p-0.5 rounded-[6px]"
            style={{ background: 'var(--hc-sub)', border: '1px solid var(--hc-border)' }}
          >
            {[
              [0, t('camera.rear')],
              [1, t('camera.front')],
            ].map(([id, label]) => (
              <button
                key={String(id)}
                type="button"
                onClick={() => setCameraId(id as number)}
                className="px-3 py-1 rounded-[5px] text-xs font-medium"
                style={{
                  background: cameraId === id ? 'var(--hc-nav-active)' : 'transparent',
                  color: cameraId === id ? 'var(--hc-text)' : 'var(--hc-text-muted)',
                }}
              >
                {label}
              </button>
            ))}
          </div>
        </div>

        <div className="ln-card p-4 flex items-center justify-between">
          <span className="font-medium">{t('camera.resolution')}</span>
          <div
            className="inline-flex gap-1 p-0.5 rounded-[6px]"
            style={{ background: 'var(--hc-sub)', border: '1px solid var(--hc-border)' }}
          >
            {(
              [
                ['720p', '1280 × 720'],
                ['1080p', '1920 × 1080'],
              ] as const
            ).map(([val, label]) => (
              <button
                key={val}
                type="button"
                onClick={() => setResolution(val)}
                className="px-3 py-1 rounded-[5px] text-xs font-mono font-medium"
                style={{
                  background: resolution === val ? 'var(--hc-nav-active)' : 'transparent',
                  color: resolution === val ? 'var(--hc-text)' : 'var(--hc-text-muted)',
                }}
              >
                {label}
              </button>
            ))}
          </div>
        </div>

        <div className="ln-card p-4 space-y-3">
          <div className="flex items-center justify-between">
            <span className="font-medium">{t('camera.v4l2Toggle')}</span>
            <button
              type="button"
              data-on={config.v4l2_enabled}
              onClick={() =>
                onUpdateConfig({ ...config, v4l2_enabled: !config.v4l2_enabled })
              }
              className="ln-switch"
            />
          </div>
          {config.v4l2_enabled && (
            <div className="flex items-center gap-2">
              <span className="text-[11px] shrink-0" style={{ color: 'var(--hc-text-subtle)' }}>
                {t('camera.deviceNode')}
              </span>
              <input
                value={v4l2Draft}
                onChange={(e) => setV4l2Draft(e.target.value)}
                onBlur={commitV4l2}
                onKeyDown={(e) => {
                  if (e.key === 'Enter') {
                    e.currentTarget.blur();
                  }
                }}
                placeholder="/dev/video10"
                className="ln-sub flex-1 px-2.5 py-1.5 text-xs font-mono outline-none"
                style={{ color: 'var(--hc-text)' }}
              />
            </div>
          )}
        </div>
      </div>
    </section>
  );
}
