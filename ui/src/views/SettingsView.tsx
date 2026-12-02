import { WindowControls } from '../components/WindowControls';
import { useAppContext } from '../context/AppContext';
import { useI18n } from '../lib/i18n';
import { GeneralSettingsSection } from './settings/GeneralSettingsSection';
import { TransferSettingsSection } from './settings/TransferSettingsSection';
import { MediaSettingsSection } from './settings/MediaSettingsSection';
import { SystemSettingsSection } from './settings/SystemSettingsSection';

export function SettingsView() {
  const { t } = useI18n();
  const {
    config,
    backgroundBlurSupported,
    apps,
    receivedDir,
    interfaces,
    wifiInterfaces,
    selectedLanIp,
    selectedWifi,
    versionInfo,
    restartingDaemon,
    handleRestartDaemon,
    handleSelectLanIp,
    handleSelectWifi,
    handleSaveConfig,
    handleSetAppWindowSize,
    handleResetAppWindowSizes,
    setShowWizard,
    notify,
  } = useAppContext();

  if (!config) return null;

  return (
    <section className="ln-inset flex-1 flex flex-col min-w-0">
      <div
        data-tauri-drag-region
        className="h-[42px] px-5 flex items-center justify-between shrink-0"
        style={{ borderBottom: '1px solid var(--hc-border)' }}
      >
        <span className="text-[13px] font-medium tracking-[-0.015em]">{t('nav.settings')}</span>
        <WindowControls />
      </div>

      <div className="p-6 flex-1 overflow-y-auto space-y-3 text-xs">
        <GeneralSettingsSection
          config={config}
          backgroundBlurSupported={backgroundBlurSupported}
          onSaveConfig={(next) => void handleSaveConfig(next)}
        />

        <TransferSettingsSection
          config={config}
          receivedDir={receivedDir}
          interfaces={interfaces}
          wifiInterfaces={wifiInterfaces}
          selectedLanIp={selectedLanIp}
          selectedWifi={selectedWifi}
          onSelectLanIp={handleSelectLanIp}
          onSelectWifi={handleSelectWifi}
          onSaveConfig={(next) => void handleSaveConfig(next)}
        />

        <MediaSettingsSection
          config={config}
          onSaveConfig={(next) => void handleSaveConfig(next)}
        />

        <SystemSettingsSection
          config={config}
          apps={apps}
          versionInfo={versionInfo}
          restartingDaemon={restartingDaemon}
          onRestartDaemon={() => void handleRestartDaemon()}
          onSetAppWindowSize={(pkg, w, h) => void handleSetAppWindowSize(pkg, w, h)}
          onResetAppWindowSizes={() => void handleResetAppWindowSizes()}
          onRerunWizard={() => setShowWizard(true)}
          onError={(m) => notify('error', m)}
        />
      </div>
    </section>
  );
}
