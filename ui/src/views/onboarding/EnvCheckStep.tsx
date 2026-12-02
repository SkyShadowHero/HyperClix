import { Check, RefreshCw, X } from 'lucide-react';
import type { FullEnvCheck } from '../../lib/api';
import { useI18n } from '../../lib/i18n';

interface EnvCheckStepProps {
  envCheck: FullEnvCheck | null;
  envLoading: boolean;
  onRecheck: () => void;
}

export function EnvCheckStep({ envCheck, envLoading, onRecheck }: EnvCheckStepProps) {
  const { t } = useI18n();

  return (
    <div className="space-y-2.5 text-xs">
      <div className="flex items-center justify-between mb-1">
        <span className="font-medium">{t('wizard.envTitle')}</span>
        <button
          type="button"
          onClick={onRecheck}
          disabled={envLoading}
          className="ln-btn-sec px-2.5 py-1 text-[11px] flex items-center gap-1.5"
        >
          <RefreshCw size={11} className={envLoading ? 'animate-spin' : ''} />
          <span>{t('wizard.recheck')}</span>
        </button>
      </div>

      {envCheck ? (
        [
          {
            label: t('wizard.envDaemon'),
            detail: t('wizard.envDaemonOnline'),
            ok: envCheck.daemon.daemon_ok,
          },
          {
            label: t('wizard.envBluetooth'),
            detail: envCheck.daemon.bluetooth_ok
              ? t('wizard.envBluetoothOnline')
              : envCheck.daemon.bluetooth_detail,
            ok: envCheck.daemon.bluetooth_ok,
          },
          {
            label: t('wizard.envWifiP2p'),
            detail: envCheck.daemon.wifi_concurrency_detail,
            ok: envCheck.daemon.wifi_concurrent_p2p_ok,
          },
          {
            label: t('wizard.envClipboard'),
            detail: envCheck.daemon.wayland_clipboard_ok
              ? t('wizard.envClipboardAvailable', {
                  backend: envCheck.daemon.wayland_clipboard_detail,
                })
              : envCheck.daemon.wayland_clipboard_detail,
            ok: envCheck.daemon.wayland_clipboard_ok,
          },
          {
            label: t('wizard.envVaapi'),
            detail: envCheck.vaapi_detail || t('wizard.envVaapiFallback'),
            ok: envCheck.vaapi_ok,
          },
        ].map((row) => (
          <div
            key={row.label}
            className="ln-card px-3.5 py-2.5 flex items-center justify-between"
          >
            <div>
              <div className="font-medium">{row.label}</div>
              <div
                className="text-[11px] font-mono mt-0.5"
                style={{ color: 'var(--hc-text-subtle)' }}
              >
                {row.detail}
              </div>
            </div>
            <span
              className="w-5 h-5 rounded-full flex items-center justify-center shrink-0"
              style={{
                background: row.ok ? 'var(--hc-success-bg)' : 'var(--hc-warning-bg)',
                color: row.ok ? 'var(--hc-success)' : 'var(--hc-warning)',
              }}
            >
              {row.ok ? <Check size={12} strokeWidth={2.5} /> : <X size={12} />}
            </span>
          </div>
        ))
      ) : (
        <div
          className="ln-card p-6 flex items-center justify-center gap-2"
          style={{ color: 'var(--hc-text-muted)' }}
        >
          <RefreshCw size={14} className="animate-spin" />
          <span>{t('wizard.checking')}</span>
        </div>
      )}
    </div>
  );
}
