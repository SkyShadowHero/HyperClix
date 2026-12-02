import { useI18n } from './lib/i18n';
import {
  AppProvider,
  useAppContext,
  useLogsToastContext,
  useTransferContext,
} from './context/AppContext';
import { Sidebar } from './components/Sidebar';
import { EulaGate } from './components/EulaGate';
import { QrLoginModal } from './components/QrLoginModal';
import { OnboardingWizard } from './views/OnboardingWizard';
import { DashboardView } from './views/DashboardView';
import { AppsView } from './views/AppsView';
import { FilesView } from './views/FilesView';
import { ClipboardView } from './views/ClipboardView';
import { CameraView } from './views/CameraView';
import { SettingsView } from './views/SettingsView';
import { LogsView } from './views/LogsView';
import { ViewerWindow } from './views/ViewerWindow';

export function App() {
  const params = new URLSearchParams(window.location.search);
  const viewMode = params.get('view');
  const streamId = params.get('streamId');

  if (viewMode === 'viewer' && streamId) {
    return <ViewerWindow streamId={streamId} />;
  }

  return (
    <AppProvider>
      <MainApp />
    </AppProvider>
  );
}

function FilesTab() {
  const {
    config,
    session,
    receivedDir,
    handleSaveConfig,
    handleSendFiles,
    handleCancelTransfers,
    handleOpenReceivedDir,
  } = useAppContext();
  const { activeTransferIds, transferState } = useTransferContext();

  if (!config) return null;

  return (
    <FilesView
      session={session}
      receivedDir={receivedDir}
      activeTransferIds={activeTransferIds}
      transferState={transferState}
      onSendFiles={(paths) => void handleSendFiles(paths)}
      onCancelTransfers={handleCancelTransfers}
      onOpenReceivedDir={handleOpenReceivedDir}
      onChangeReceivedDir={(path) => {
        void handleSaveConfig({ ...config, received_dir: path });
      }}
    />
  );
}

function LogsTab() {
  const { handleChangeLogLevel } = useAppContext();
  const { logs, setLogs, logLevel } = useLogsToastContext();

  return (
    <LogsView
      logs={logs}
      logLevel={logLevel}
      onChangeLogLevel={handleChangeLogLevel}
      onClear={() => setLogs([])}
    />
  );
}

function ToastStack() {
  const { t } = useI18n();
  const {
    session,
    connecting,
    reconnectPrompt,
    setReconnectPrompt,
    versionInfo,
    mismatchDismissed,
    setMismatchDismissed,
    restartingDaemon,
    handleReconnectLast,
    handleRestartDaemon,
  } = useAppContext();
  const { toasts } = useLogsToastContext();

  const showMismatch = Boolean(versionInfo?.version_mismatch && !mismatchDismissed);
  const showReconnect = Boolean(reconnectPrompt && !session.connected && !connecting);

  if (toasts.length === 0 && !showMismatch && !showReconnect) {
    return null;
  }

  return (
    <div className="fixed bottom-4 right-4 z-50 flex flex-col gap-2 max-w-sm">
      {showMismatch && versionInfo && (
        <div className="ln-popover px-3 py-2 text-xs flex items-center justify-between gap-2.5">
          <span style={{ color: 'var(--hc-warning)' }}>
            {t('app.versionMismatchBanner', {
              ui: versionInfo.ui_version,
              daemon: versionInfo.daemon_version
                ? `v${versionInfo.daemon_version}`
                : t('settings.daemonUnknown'),
            })}
          </span>
          <div className="flex items-center gap-1.5 shrink-0">
            <button
              type="button"
              disabled={restartingDaemon}
              onClick={() => void handleRestartDaemon()}
              className="ln-btn-primary px-2.5 py-1 text-[11px]"
            >
              {restartingDaemon ? t('app.restartingDaemon') : t('app.restartDaemon')}
            </button>
            <button
              type="button"
              onClick={() => setMismatchDismissed(true)}
              className="ln-btn-sec px-2 py-1 text-[11px]"
            >
              {t('common.ignore')}
            </button>
          </div>
        </div>
      )}
      {showReconnect && reconnectPrompt && (
        <div className="ln-popover px-3 py-2 text-xs flex items-center justify-between gap-2.5">
          <span className="truncate" style={{ color: 'var(--hc-text)' }}>
            {t('app.disconnectedPrompt', { name: reconnectPrompt })}
          </span>
          <div className="flex items-center gap-1.5 shrink-0">
            <button
              type="button"
              onClick={() => {
                setReconnectPrompt(null);
                void handleReconnectLast();
              }}
              className="ln-btn-primary px-2.5 py-1 text-[11px]"
            >
              {t('common.reconnect')}
            </button>
            <button
              type="button"
              onClick={() => setReconnectPrompt(null)}
              className="ln-btn-sec px-2 py-1 text-[11px]"
            >
              {t('common.ignore')}
            </button>
          </div>
        </div>
      )}
      {toasts.map((tItem) => (
        <div
          key={tItem.id}
          className="ln-popover px-3 py-2 text-xs"
          style={{
            color: tItem.kind === 'error' ? 'var(--hc-danger)' : 'var(--hc-text)',
          }}
        >
          {tItem.text}
        </div>
      ))}
    </div>
  );
}

function MainApp() {
  const { t } = useI18n();
  const {
    config,
    showWizard,
    setShowWizard,
    activeTab,
    setActiveTab,
    accounts,
    activeAccount,
    session,
    interfaces,
    wifiInterfaces,
    setSelectedWifi,
    setSelectedLanIp,
    apps,
    appsLoading,
    relayState,
    clipboardHistory,
    qrModalOpen,
    setQrModalOpen,
    notify,
    handleSaveConfig,
    handleScan,
    handleOpenDesktop,
    handleOpenApp,
    handleRefreshApps,
    handleOpenRelay,
    handleToggleClipboard,
    handleSendClipboardText,
    handleOpenCamera,
    handleSwitchAccount,
    handleRefreshCert,
    handleRemoveAccount,
  } = useAppContext();

  if (!config) {
    return (
      <div className="h-full w-full flex items-center justify-center text-xs" style={{ color: 'var(--hc-text-muted)', background: 'var(--hc-shell)' }}>
        {t('app.connectingService')}
      </div>
    );
  }

  if (!config.eula_accepted) {
    return (
      <EulaGate
        onAccept={(language) =>
          void handleSaveConfig({ ...config, eula_accepted: true, language })
        }
      />
    );
  }

  if (showWizard) {
    return (
      <OnboardingWizard
        config={config}
        accounts={accounts}
        activeAccount={activeAccount}
        interfaces={interfaces}
        wifiInterfaces={wifiInterfaces}
        onConfigChange={async (next) => {
          await handleSaveConfig(next);
          if (next.preferred_lan_ip) setSelectedLanIp(next.preferred_lan_ip);
          if (next.preferred_wifi_iface) setSelectedWifi(next.preferred_wifi_iface);
        }}
        onComplete={async () => {
          await handleSaveConfig({ ...config, onboarding_completed: true });
          setShowWizard(false);
        }}
        onError={(m) => notify('error', m)}
      />
    );
  }

  return (
    <div className="h-full w-full flex overflow-hidden relative" style={{ background: 'var(--hc-shell-bg)' }}>
      <Sidebar
        activeTab={activeTab}
        onSelectTab={setActiveTab}
        session={session}
        accounts={accounts}
        activeAccount={activeAccount}
        relayState={relayState}
        onSwitchAccount={handleSwitchAccount}
        onRefreshCert={handleRefreshCert}
        onRemoveAccount={handleRemoveAccount}
        onOpenQrLogin={() => setQrModalOpen(true)}
        onQuickScan={() => {
          setActiveTab('dashboard');
          if (!session.connected) void handleScan();
        }}
        onQuickMirror={() => void handleOpenDesktop()}
        onOpenRelay={() => void handleOpenRelay()}
      />

      {activeTab === 'dashboard' && <DashboardView />}

      {activeTab === 'apps' && (
        <AppsView
          session={session}
          apps={apps}
          loading={appsLoading}
          relayState={relayState}
          onRefreshApps={() => void handleRefreshApps()}
          onOpenDesktop={() => void handleOpenDesktop()}
          onOpenApp={(pkg) => void handleOpenApp(pkg)}
          onOpenRelay={() => void handleOpenRelay()}
        />
      )}

      {activeTab === 'files' && <FilesTab />}

      {activeTab === 'clipboard' && (
        <ClipboardView
          session={session}
          history={clipboardHistory}
          onToggle={handleToggleClipboard}
          onSendText={handleSendClipboardText}
        />
      )}

      {activeTab === 'camera' && (
        <CameraView
          session={session}
          config={config}
          onUpdateConfig={(next) => void handleSaveConfig(next)}
          onOpenCamera={handleOpenCamera}
        />
      )}

      {activeTab === 'settings' && <SettingsView />}

      {activeTab === 'logs' && <LogsTab />}

      <QrLoginModal
        open={qrModalOpen}
        onClose={() => setQrModalOpen(false)}
        onError={(m) => notify('error', m)}
      />

      <ToastStack />
    </div>
  );
}
