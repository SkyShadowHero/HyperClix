import {
  createContext,
  useCallback,
  useContext,
  useMemo,
  useRef,
  useState,
  type Dispatch,
  type ReactNode,
  type SetStateAction,
} from 'react';
import {
  api,
  type AccountSummary,
  type AppConfig,
  type AppVersionInfo,
  type ClipboardHistoryEntry,
  type InterfaceDto,
  type LogEntryDto,
  type PhoneAppUiDto,
  type RelayStateDto,
  type SessionSummary,
} from '../lib/api';
import { useI18n } from '../lib/i18n';
import type { NavTab } from '../components/Sidebar';
import type { TransferUiState } from '../views/FilesView';
import { useAppActions } from '../hooks/useAppActions';
import { useAppBootstrap } from '../hooks/useAppBootstrap';
import { useConnectionActions } from '../hooks/useConnectionActions';
import { DEFAULT_RELAY, DEFAULT_SESSION, useDaemonEvents } from '../hooks/useDaemonEvents';

export interface ToastItem {
  id: number;
  kind: 'info' | 'error';
  text: string;
}

type ConnectionActions = ReturnType<typeof useConnectionActions>;
type AppActions = ReturnType<typeof useAppActions>;

export interface AppContextValue extends ConnectionActions, AppActions {
  config: AppConfig | null;
  backgroundBlurSupported: boolean | null;
  debugMode: boolean;
  showWizard: boolean;
  setShowWizard: Dispatch<SetStateAction<boolean>>;
  activeTab: NavTab;
  setActiveTab: Dispatch<SetStateAction<NavTab>>;
  accounts: AccountSummary[];
  activeAccount: AccountSummary | null;
  session: SessionSummary;
  interfaces: InterfaceDto[];
  wifiInterfaces: string[];
  selectedWifi: string;
  setSelectedWifi: Dispatch<SetStateAction<string>>;
  selectedLanIp: string;
  setSelectedLanIp: Dispatch<SetStateAction<string>>;
  apps: PhoneAppUiDto[];
  appsLoading: boolean;
  relayState: RelayStateDto;
  clipboardHistory: ClipboardHistoryEntry[];
  receivedDir: string;
  qrModalOpen: boolean;
  setQrModalOpen: Dispatch<SetStateAction<boolean>>;
  reconnectPrompt: string | null;
  setReconnectPrompt: Dispatch<SetStateAction<string | null>>;
  versionInfo: AppVersionInfo | null;
  mismatchDismissed: boolean;
  setMismatchDismissed: Dispatch<SetStateAction<boolean>>;
  restartingDaemon: boolean;
  notify: (kind: 'info' | 'error', text: string) => void;
}

export interface TransferContextValue {
  activeTransferIds: string[];
  transferState: TransferUiState | null;
}

export interface LogsToastContextValue {
  logs: LogEntryDto[];
  setLogs: Dispatch<SetStateAction<LogEntryDto[]>>;
  logLevel: string;
  toasts: ToastItem[];
}

const AppContext = createContext<AppContextValue | null>(null);
const TransferContext = createContext<TransferContextValue | null>(null);
const LogsToastContext = createContext<LogsToastContextValue | null>(null);

export function AppProvider({ children }: { children: ReactNode }) {
  const { setLanguagePref } = useI18n();
  const [config, setConfig] = useState<AppConfig | null>(null);
  const [backgroundBlurSupported, setBackgroundBlurSupported] = useState<boolean | null>(null);
  const [debugMode, setDebugMode] = useState(false);
  const [showWizard, setShowWizard] = useState(false);
  const [activeTab, setActiveTab] = useState<NavTab>('dashboard');
  const [accounts, setAccounts] = useState<AccountSummary[]>([]);
  const [activeAccount, setActiveAccount] = useState<AccountSummary | null>(null);
  const [session, setSession] = useState<SessionSummary>(DEFAULT_SESSION);
  const [interfaces, setInterfaces] = useState<InterfaceDto[]>([]);
  const [wifiInterfaces, setWifiInterfaces] = useState<string[]>([]);
  const [selectedWifi, setSelectedWifi] = useState('');
  const [selectedLanIp, setSelectedLanIp] = useState('');
  const [apps, setApps] = useState<PhoneAppUiDto[]>([]);
  const [appsLoading, setAppsLoading] = useState(false);
  const [relayState, setRelayState] = useState<RelayStateDto>(DEFAULT_RELAY);
  const [clipboardHistory, setClipboardHistory] = useState<ClipboardHistoryEntry[]>([]);
  const [receivedDir, setReceivedDir] = useState('');
  const [activeTransferIds, setActiveTransferIds] = useState<string[]>([]);
  const [transferState, setTransferState] = useState<TransferUiState | null>(null);
  const [qrModalOpen, setQrModalOpen] = useState(false);
  const [logs, setLogs] = useState<LogEntryDto[]>([]);
  const [logLevel, setLogLevel] = useState('info');
  const [toasts, setToasts] = useState<ToastItem[]>([]);
  const [reconnectPrompt, setReconnectPrompt] = useState<string | null>(null);
  const [versionInfo, setVersionInfo] = useState<AppVersionInfo | null>(null);
  const [mismatchDismissed, setMismatchDismissed] = useState(false);
  const [restartingDaemon, setRestartingDaemon] = useState(false);

  const toastSeq = useRef(1);
  const wasConnectedRef = useRef(false);
  wasConnectedRef.current = session.connected;
  const manualDisconnectRef = useRef(false);
  const configRef = useRef<AppConfig | null>(null);
  configRef.current = config;
  const activeTransferIdsRef = useRef<string[]>([]);
  activeTransferIdsRef.current = activeTransferIds;

  const pushLog = useCallback((level: 'info' | 'error', message: string) => {
    const entry: LogEntryDto = {
      ts_ms: Date.now(),
      level: level === 'error' ? 'ERROR' : 'INFO',
      source: 'ui',
      target: 'app',
      message,
    };
    setLogs((prev) => [...prev, entry].slice(-2000));
  }, []);

  const notify = useCallback(
    (kind: 'info' | 'error', text: string) => {
      pushLog(kind, text);
      const id = toastSeq.current++;
      setToasts((prev) => [...prev.slice(-2), { id, kind, text }]);
      window.setTimeout(() => {
        setToasts((prev) => prev.filter((item) => item.id !== id));
      }, 4200);
    },
    [pushLog],
  );

  const refreshAccounts = useCallback(async () => {
    const [list, current] = await Promise.all([api.listAccounts(), api.accountInfo()]);
    setAccounts(list);
    setActiveAccount(current);
    return { list, current };
  }, []);

  const refreshLiveState = useCallback(async () => {
    const [sess, dir, relay, clipHist] = await Promise.all([
      api.sessionInfo(),
      api.getReceivedDir(),
      api.getRelayState(),
      api.getClipboardHistory(),
    ]);
    setSession(sess);
    setReceivedDir(dir);
    setRelayState(relay);
    setClipboardHistory(clipHist);
  }, []);

  const appActions = useAppActions({
    configRef,
    sessionConnected: session.connected,
    receivedDir,
    activeTransferIdsRef,
    restartingDaemon,
    setConfig,
    setReceivedDir,
    setSelectedWifi,
    setSelectedLanIp,
    setApps,
    setAppsLoading,
    setActiveTransferIds,
    setVersionInfo,
    setMismatchDismissed,
    setRestartingDaemon,
    setLogLevel,
    refreshAccounts,
    refreshLiveState,
    notify,
  });

  const connectionActions = useConnectionActions({
    configRef,
    manualDisconnectRef,
    activeAccount,
    interfaces,
    selectedLanIp,
    selectedWifi,
    setInterfaces,
    setSelectedLanIp,
    setSession,
    setReconnectPrompt,
    refreshLiveState,
    handleSaveConfig: appActions.handleSaveConfig,
    pushLog,
    notify,
  });

  useAppBootstrap({
    config,
    activeTab,
    sessionConnected: session.connected,
    appsCount: apps.length,
    appsLoading,
    setLanguagePref,
    setDebugMode,
    setConfig,
    backgroundBlurSupported,
    setBackgroundBlurSupported,
    setVersionInfo,
    setLogLevel,
    setLogs,
    setInterfaces,
    setWifiInterfaces,
    setSelectedWifi,
    setSelectedLanIp,
    setShowWizard,
    setActiveTab,
    refreshAccounts,
    refreshLiveState,
    handleRefreshApps: appActions.handleRefreshApps,
    notify,
  });

  useDaemonEvents({
    sessionConnected: session.connected,
    wasConnectedRef,
    manualDisconnectRef,
    configRef,
    setSession,
    setApps,
    setRelayState,
    setReconnectPrompt,
    setLogs,
    setQrModalOpen,
    setClipboardHistory,
    setTransferState,
    setActiveTransferIds,
    setConfig,
    setActiveTab,
    notify,
    refreshAccounts,
    handleOpenDesktop: appActions.handleOpenDesktop,
  });

  const appValue = useMemo<AppContextValue>(
    () => ({
      config,
      backgroundBlurSupported,
      debugMode,
      showWizard,
      setShowWizard,
      activeTab,
      setActiveTab,
      accounts,
      activeAccount,
      session,
      interfaces,
      wifiInterfaces,
      selectedWifi,
      setSelectedWifi,
      selectedLanIp,
      setSelectedLanIp,
      apps,
      appsLoading,
      relayState,
      clipboardHistory,
      receivedDir,
      qrModalOpen,
      setQrModalOpen,
      reconnectPrompt,
      setReconnectPrompt,
      versionInfo,
      mismatchDismissed,
      setMismatchDismissed,
      restartingDaemon,
      notify,
      ...connectionActions,
      ...appActions,
    }),
    [
      config,
      backgroundBlurSupported,
      debugMode,
      showWizard,
      activeTab,
      accounts,
      activeAccount,
      session,
      interfaces,
      wifiInterfaces,
      selectedWifi,
      selectedLanIp,
      apps,
      appsLoading,
      relayState,
      clipboardHistory,
      receivedDir,
      qrModalOpen,
      reconnectPrompt,
      versionInfo,
      mismatchDismissed,
      restartingDaemon,
      notify,
      connectionActions,
      appActions,
    ],
  );

  const transferValue = useMemo<TransferContextValue>(
    () => ({ activeTransferIds, transferState }),
    [activeTransferIds, transferState],
  );

  const logsToastValue = useMemo<LogsToastContextValue>(
    () => ({ logs, setLogs, logLevel, toasts }),
    [logs, logLevel, toasts],
  );

  return (
    <AppContext.Provider value={appValue}>
      <TransferContext.Provider value={transferValue}>
        <LogsToastContext.Provider value={logsToastValue}>
          {children}
        </LogsToastContext.Provider>
      </TransferContext.Provider>
    </AppContext.Provider>
  );
}

export function useAppContext(): AppContextValue {
  const ctx = useContext(AppContext);
  if (!ctx) {
    throw new Error('useAppContext must be used within AppProvider');
  }
  return ctx;
}

export function useTransferContext(): TransferContextValue {
  const ctx = useContext(TransferContext);
  if (!ctx) {
    throw new Error('useTransferContext must be used within AppProvider');
  }
  return ctx;
}

export function useLogsToastContext(): LogsToastContextValue {
  const ctx = useContext(LogsToastContext);
  if (!ctx) {
    throw new Error('useLogsToastContext must be used within AppProvider');
  }
  return ctx;
}
