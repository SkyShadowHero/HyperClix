import type { AppConfig } from '../../lib/api';
import { useI18n } from '../../lib/i18n';

interface AutomationStepProps {
  config: AppConfig;
  onConfigChange: (next: AppConfig) => Promise<void>;
}

export function AutomationStep({ config, onConfigChange }: AutomationStepProps) {
  const { t } = useI18n();

  return (
    <div className="space-y-3 text-xs">
      <div className="ln-card p-3.5 flex items-center justify-between">
        <span className="font-medium">{t('settings.autoRelay')}</span>
        <button
          type="button"
          data-on={config.auto_enable_relay}
          onClick={() =>
            void onConfigChange({
              ...config,
              auto_enable_relay: !config.auto_enable_relay,
            })
          }
          className="ln-switch"
        />
      </div>
      <div className="ln-card p-3.5 flex items-center justify-between">
        <span className="font-medium">{t('settings.autoClipboard')}</span>
        <button
          type="button"
          data-on={config.auto_enable_clipboard}
          onClick={() =>
            void onConfigChange({
              ...config,
              auto_enable_clipboard: !config.auto_enable_clipboard,
            })
          }
          className="ln-switch"
        />
      </div>
      <div className="ln-card p-3.5 flex items-center justify-between">
        <span className="font-medium">{t('settings.autoMirror')}</span>
        <button
          type="button"
          data-on={config.auto_open_phone_mirror}
          onClick={() =>
            void onConfigChange({
              ...config,
              auto_open_phone_mirror: !config.auto_open_phone_mirror,
            })
          }
          className="ln-switch"
        />
      </div>
    </div>
  );
}
