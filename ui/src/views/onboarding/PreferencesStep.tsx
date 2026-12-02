import { open as openDialog } from '@tauri-apps/plugin-dialog';
import { FolderOpen } from 'lucide-react';
import type { AppConfig, InterfaceDto } from '../../lib/api';
import { Select } from '../../components/Select';
import { useI18n } from '../../lib/i18n';

interface PreferencesStepProps {
  deviceName: string;
  onDeviceNameChange: (val: string) => void;
  receivedDir: string;
  onReceivedDirChange: (val: string) => void;
  lanIp: string;
  onLanIpChange: (val: string) => void;
  interfaces: InterfaceDto[];
  wifiIface: string;
  onWifiIfaceChange: (val: string) => void;
  wifiInterfaces: string[];
  theme: AppConfig['theme'];
  onThemeChange: (val: AppConfig['theme']) => void;
  language: string;
  onLanguageChange: (val: string) => void;
}

export function PreferencesStep({
  deviceName,
  onDeviceNameChange,
  receivedDir,
  onReceivedDirChange,
  lanIp,
  onLanIpChange,
  interfaces,
  wifiIface,
  onWifiIfaceChange,
  wifiInterfaces,
  theme,
  onThemeChange,
  language,
  onLanguageChange,
}: PreferencesStepProps) {
  const { t, availableLocales } = useI18n();

  const pickDirectory = async () => {
    const selected = await openDialog({ directory: true, multiple: false });
    if (typeof selected === 'string') {
      onReceivedDirChange(selected);
    }
  };

  return (
    <div className="space-y-3.5 text-xs">
      <div className="grid grid-cols-2 gap-3">
        <div className="ln-card p-3.5">
          <label
            className="block text-[11px] mb-1.5"
            style={{ color: 'var(--hc-text-subtle)' }}
          >
            {t('settings.deviceName')}
          </label>
          <input
            value={deviceName}
            onChange={(e) => onDeviceNameChange(e.target.value)}
            placeholder="Linux PC"
            className="ln-sub w-full px-2.5 py-1.5 text-xs outline-none"
            style={{ color: 'var(--hc-text)' }}
          />
        </div>

        <div className="ln-card p-3.5">
          <label
            className="block text-[11px] mb-1.5"
            style={{ color: 'var(--hc-text-subtle)' }}
          >
            {t('settings.receivedDir')}
          </label>
          <div className="flex items-center gap-1.5">
            <input
              value={receivedDir}
              onChange={(e) => onReceivedDirChange(e.target.value)}
              className="ln-sub flex-1 px-2.5 py-1.5 text-xs font-mono outline-none min-w-0"
              style={{ color: 'var(--hc-text)' }}
            />
            <button
              type="button"
              onClick={() => void pickDirectory()}
              className="ln-btn-sec px-2 py-1.5"
              title={t('common.chooseDir')}
            >
              <FolderOpen size={13} />
            </button>
          </div>
        </div>
      </div>

      <div className="grid grid-cols-2 gap-3">
        <div className="ln-card p-3.5">
          <label
            className="block text-[11px] mb-1.5"
            style={{ color: 'var(--hc-text-subtle)' }}
          >
            {t('settings.lanNic')}
          </label>
          <Select
            mono
            className="w-full"
            value={lanIp}
            onChange={onLanIpChange}
            placeholder={t('wizard.noLanDetected')}
            options={interfaces.map((iface) => ({
              value: iface.address,
              label: `${iface.name} · ${iface.address}`,
            }))}
          />
        </div>

        <div className="ln-card p-3.5">
          <label
            className="block text-[11px] mb-1.5"
            style={{ color: 'var(--hc-text-subtle)' }}
          >
            {t('settings.wifiNic')}
          </label>
          <Select
            mono
            className="w-full"
            value={wifiIface}
            onChange={onWifiIfaceChange}
            placeholder={t('wizard.noWifiDetected')}
            options={wifiInterfaces.map((iface) => ({ value: iface, label: iface }))}
          />
        </div>
      </div>

      <div className="grid grid-cols-2 gap-3">
        <div className="ln-card p-3.5 flex items-center justify-between gap-2">
          <span className="font-medium shrink-0">{t('settings.theme')}</span>
          <div
            className="inline-flex gap-1 p-0.5 rounded-[6px]"
            style={{ background: 'var(--hc-sub)', border: '1px solid var(--hc-border)' }}
          >
            {(
              [
                ['system', t('common.theme.system')],
                ['light', t('common.theme.light')],
                ['dark', t('common.theme.dark')],
              ] as const
            ).map(([val, label]) => (
              <button
                key={val}
                type="button"
                onClick={() => onThemeChange(val)}
                className="px-2 py-1 rounded-[5px] text-[11px] font-medium transition"
                style={{
                  background: theme === val ? 'var(--hc-nav-active)' : 'transparent',
                  color: theme === val ? 'var(--hc-text)' : 'var(--hc-text-muted)',
                }}
              >
                {label}
              </button>
            ))}
          </div>
        </div>

        <div className="ln-card p-3.5 flex items-center justify-between gap-2">
          <span className="font-medium shrink-0">{t('settings.language')}</span>
          <Select
            size="sm"
            menuAlign="right"
            value={language || 'auto'}
            onChange={onLanguageChange}
            options={[
              { value: 'auto', label: t('settings.languageAuto') },
              ...availableLocales.map((loc) => ({ value: loc.code, label: loc.name })),
            ]}
          />
        </div>
      </div>
    </div>
  );
}
