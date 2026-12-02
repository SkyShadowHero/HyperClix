import type { AppConfig } from '../../lib/api';
import { useI18n } from '../../lib/i18n';

interface MediaSettingsSectionProps {
  config: AppConfig;
  onSaveConfig: (next: AppConfig) => void;
}

export function MediaSettingsSection({
  config,
  onSaveConfig,
}: MediaSettingsSectionProps) {
  const { t } = useI18n();

  return (
    <>
      {/* Automation */}
      <div className="ln-card divide-y divide-[var(--hc-border)]">
        <div className="p-3.5 flex items-center justify-between">
          <span className="font-medium">{t('settings.autoRelay')}</span>
          <button
            type="button"
            data-on={config.auto_enable_relay}
            onClick={() =>
              onSaveConfig({ ...config, auto_enable_relay: !config.auto_enable_relay })
            }
            className="ln-switch"
          />
        </div>
        <div className="p-3.5 flex items-center justify-between">
          <span className="font-medium">{t('settings.autoClipboard')}</span>
          <button
            type="button"
            data-on={config.auto_enable_clipboard}
            onClick={() =>
              onSaveConfig({
                ...config,
                auto_enable_clipboard: !config.auto_enable_clipboard,
              })
            }
            className="ln-switch"
          />
        </div>
        <div className="p-3.5 flex items-center justify-between">
          <span className="font-medium">{t('settings.autoMirror')}</span>
          <button
            type="button"
            data-on={config.auto_open_phone_mirror}
            onClick={() =>
              onSaveConfig({
                ...config,
                auto_open_phone_mirror: !config.auto_open_phone_mirror,
              })
            }
            className="ln-switch"
          />
        </div>
        <div className="p-3.5 flex items-center justify-between">
          <span className="font-medium">{t('settings.rightClickBack')}</span>
          <button
            type="button"
            data-on={config.viewer_right_click_back}
            onClick={() =>
              onSaveConfig({
                ...config,
                viewer_right_click_back: !config.viewer_right_click_back,
              })
            }
            className="ln-switch"
          />
        </div>
      </div>

      {/* Video & Audio */}
      <div className="ln-card p-3.5 space-y-3">
        <div className="flex items-center justify-between gap-4">
          <div>
            <div className="font-medium">{t('settings.hwDecode')}</div>
            <div className="text-[11px]" style={{ color: 'var(--hc-text-subtle)' }}>
              {t('settings.hwDecodeHint')}
            </div>
          </div>
          <button
            type="button"
            data-on={config.hw_decode_enabled}
            onClick={() =>
              onSaveConfig({ ...config, hw_decode_enabled: !config.hw_decode_enabled })
            }
            className="ln-switch shrink-0"
          />
        </div>
        <div
          className="flex items-center justify-between pt-3"
          style={{ borderTop: '1px solid var(--hc-border)' }}
        >
          <span className="font-medium">{t('settings.audioPlayback')}</span>
          <button
            type="button"
            data-on={config.audio_enabled}
            onClick={() =>
              onSaveConfig({ ...config, audio_enabled: !config.audio_enabled })
            }
            className="ln-switch"
          />
        </div>
      </div>
    </>
  );
}
