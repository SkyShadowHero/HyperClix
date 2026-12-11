import type { AppConfig } from '../../lib/api';
import { SettingToggleRow } from '../../components/SettingToggleRow';
import { useI18n } from '../../lib/i18n';

interface AutomationStepProps {
  config: AppConfig;
  onConfigChange: (next: AppConfig) => Promise<void>;
}

export function AutomationStep({ config, onConfigChange }: AutomationStepProps) {
  const { t } = useI18n();
  const toggle = (key: 'auto_enable_relay' | 'auto_enable_clipboard' | 'auto_open_phone_mirror') =>
    void onConfigChange({ ...config, [key]: !config[key] });

  return (
    <div className="space-y-3 text-xs">
      <SettingToggleRow
        className="ln-card p-3.5"
        title={t('settings.autoRelay')}
        checked={config.auto_enable_relay}
        onToggle={() => toggle('auto_enable_relay')}
      />
      <SettingToggleRow
        className="ln-card p-3.5"
        title={t('settings.autoClipboard')}
        checked={config.auto_enable_clipboard}
        onToggle={() => toggle('auto_enable_clipboard')}
      />
      <SettingToggleRow
        className="ln-card p-3.5"
        title={t('settings.autoMirror')}
        checked={config.auto_open_phone_mirror}
        onToggle={() => toggle('auto_open_phone_mirror')}
      />
    </div>
  );
}
