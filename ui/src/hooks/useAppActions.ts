import {
  useCallback,
  useMemo,
  type Dispatch,
  type MutableRefObject,
  type SetStateAction,
} from 'react';
import {
  api,
  type AppConfig,
  type AppVersionInfo,
  type PhoneAppUiDto,
} from '../lib/api';
import { useI18n } from '../lib/i18n';

interface UseAppActionsParams {
  configRef: MutableRefObject<AppConfig | null>;
  sessionConnected: boolean;
  receivedDir: string;
  activeTransferIdsRef: MutableRefObject<string[]>;
  restartingDaemon: boolean;
  setConfig: Dispatch<SetStateAction<AppConfig | null>>;
  setReceivedDir: Dispatch<SetStateAction<string>>;
  setSelectedWifi: Dispatch<SetStateAction<string>>;
  setSelectedLanIp: Dispatch<SetStateAction<string>>;
  setApps: Dispatch<SetStateAction<PhoneAppUiDto[]>>;
  setAppsLoading: Dispatch<SetStateAction<boolean>>;
  setActiveTransferIds: Dispatch<SetStateAction<string[]>>;
  setVersionInfo: Dispatch<SetStateAction<AppVersionInfo | null>>;
  setMismatchDismissed: Dispatch<SetStateAction<boolean>>;
  setRestartingDaemon: Dispatch<SetStateAction<boolean>>;
  setLogLevel: Dispatch<SetStateAction<string>>;
  refreshAccounts: () => Promise<unknown>;
  refreshLiveState: () => Promise<void>;
  notify: (kind: 'info' | 'error', text: string) => void;
}

export function useAppActions({
  configRef,
  sessionConnected,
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
}: UseAppActionsParams) {
  const { t } = useI18n();

  const handleSaveConfig = useCallback(
    async (next: AppConfig) => {
      try {
        const prevDir = configRef.current?.received_dir ?? '';
        const saved = await api.saveConfig(next);
        setConfig(saved);
        if (saved.received_dir !== prevDir) {
          try {
            const resolved = await api.getReceivedDir();
            setReceivedDir(resolved);
          } catch {
            if (saved.received_dir) setReceivedDir(saved.received_dir);
          }
        }
      } catch (err) {
        notify('error', String(err));
      }
    },
    [configRef, notify, setConfig, setReceivedDir],
  );

  const handleSelectWifi = useCallback(
    (iface: string) => {
      setSelectedWifi(iface);
      const cur = configRef.current;
      if (cur) void handleSaveConfig({ ...cur, preferred_wifi_iface: iface });
    },
    [configRef, handleSaveConfig, setSelectedWifi],
  );

  const handleSelectLanIp = useCallback(
    (ip: string) => {
      setSelectedLanIp(ip);
      const cur = configRef.current;
      if (cur) void handleSaveConfig({ ...cur, preferred_lan_ip: ip });
    },
    [configRef, handleSaveConfig, setSelectedLanIp],
  );

  const handleForgetLastDevice = useCallback(() => {
    const cur = configRef.current;
    if (cur) void handleSaveConfig({ ...cur, last_device: null });
  }, [configRef, handleSaveConfig]);

  const handleOpenDesktop = useCallback(async () => {
    try {
      await api.openDesktopViewer();
    } catch (err) {
      notify('error', String(err));
    }
  }, [notify]);

  const handleOpenApp = useCallback(
    async (pkg: string) => {
      try {
        await api.openAppViewer(pkg);
      } catch (err) {
        notify('error', String(err));
      }
    },
    [notify],
  );

  const handleRefreshApps = useCallback(async () => {
    if (!sessionConnected) return;
    setAppsLoading(true);
    try {
      const list = await api.listApps();
      setApps(list);
    } catch (err) {
      notify('error', String(err));
    } finally {
      setAppsLoading(false);
    }
  }, [notify, sessionConnected, setApps, setAppsLoading]);

  const handleOpenRelay = useCallback(async () => {
    try {
      const res = await api.openRelay();
      if (res.kind === 'app') {
        await handleOpenApp(res.package);
      } else if (res.kind === 'external') {
        notify('info', t('app.toast.openedTarget', { target: res.target }));
      } else if (res.kind === 'file') {
        notify('info', t('app.toast.openedFile', { path: res.path }));
      }
    } catch (err) {
      notify('error', String(err));
    }
  }, [handleOpenApp, notify, t]);

  const handleSendFiles = useCallback(
    async (paths: string[]) => {
      try {
        const tid = await api.sendFiles(paths);
        setActiveTransferIds((prev) => [...prev, tid]);
      } catch (err) {
        notify('error', String(err));
      }
    },
    [notify, setActiveTransferIds],
  );

  const handleCancelTransfers = useCallback(() => {
    for (const tid of activeTransferIdsRef.current) {
      void api.cancelTransfer(tid);
    }
  }, [activeTransferIdsRef]);

  const handleOpenReceivedDir = useCallback(() => {
    if (receivedDir) void api.openDir(receivedDir);
  }, [receivedDir]);

  const handleToggleClipboard = useCallback(
    (enabled: boolean) => {
      void api.setClipboardEnabled(enabled).catch((err) => notify('error', String(err)));
    },
    [notify],
  );

  const handleSendClipboardText = useCallback(
    (text: string) => {
      void api
        .sendClipboardText(text)
        .then(() => notify('info', t('app.toast.sentToPhone')))
        .catch((err) => notify('error', String(err)));
    },
    [notify, t],
  );

  const handleOpenCamera = useCallback(
    (cameraId: number, width: number, height: number) => {
      const cur = configRef.current;
      if (!cur) return;
      void api
        .openCameraViewer(cameraId, width, height, cur.v4l2_enabled, cur.v4l2_device)
        .catch((err) => notify('error', String(err)));
    },
    [configRef, notify],
  );

  const handleResetAppWindowSizes = useCallback(async () => {
    try {
      const saved = await api.resetAppWindowSizes();
      setConfig(saved);
      notify('info', t('app.toast.appSizesReset'));
    } catch (err) {
      notify('error', String(err));
    }
  }, [notify, setConfig, t]);

  const handleSetAppWindowSize = useCallback(
    async (pkg: string, width: number | null, height: number | null) => {
      try {
        const saved = await api.setAppWindowSize(pkg, width, height);
        setConfig(saved);
      } catch (err) {
        notify('error', String(err));
      }
    },
    [notify, setConfig],
  );

  const handleRestartDaemon = useCallback(async () => {
    if (restartingDaemon) return;
    setRestartingDaemon(true);
    try {
      const info = await api.restartUserDaemon();
      setVersionInfo(info);
      setMismatchDismissed(false);
      if (!info.version_mismatch) {
        notify('info', t('app.daemonRestarted'));
        await refreshLiveState().catch(() => {});
      }
    } catch (err) {
      notify('error', String(err));
    } finally {
      setRestartingDaemon(false);
    }
  }, [
    notify,
    refreshLiveState,
    restartingDaemon,
    setMismatchDismissed,
    setRestartingDaemon,
    setVersionInfo,
    t,
  ]);

  const handleSwitchAccount = useCallback(
    (id: string) => {
      void api
        .loadAccount(id)
        .then(() => refreshAccounts())
        .catch((err) => notify('error', String(err)));
    },
    [notify, refreshAccounts],
  );

  const handleRefreshCert = useCallback(
    (id: string) => {
      void api
        .registerAccount(id)
        .then(() => {
          notify('info', t('app.toast.certRefreshed'));
          return refreshAccounts();
        })
        .catch((err) => notify('error', String(err)));
    },
    [notify, refreshAccounts, t],
  );

  const handleRemoveAccount = useCallback(
    (id: string) => {
      void api
        .removeAccount(id)
        .then(() => {
          notify('info', t('app.toast.accountRemoved'));
          return refreshAccounts();
        })
        .catch((err) => notify('error', String(err)));
    },
    [notify, refreshAccounts, t],
  );

  const handleChangeLogLevel = useCallback(
    (lvl: string) => {
      void api
        .setLogLevel(lvl)
        .then((applied) => setLogLevel(applied))
        .catch((err) => notify('error', String(err)));
    },
    [notify, setLogLevel],
  );

  return useMemo(
    () => ({
      handleSaveConfig,
      handleSelectWifi,
      handleSelectLanIp,
      handleForgetLastDevice,
      handleOpenDesktop,
      handleOpenApp,
      handleRefreshApps,
      handleOpenRelay,
      handleSendFiles,
      handleCancelTransfers,
      handleOpenReceivedDir,
      handleToggleClipboard,
      handleSendClipboardText,
      handleOpenCamera,
      handleSetAppWindowSize,
      handleResetAppWindowSizes,
      handleRestartDaemon,
      handleSwitchAccount,
      handleRefreshCert,
      handleRemoveAccount,
      handleChangeLogLevel,
    }),
    [
      handleSaveConfig,
      handleSelectWifi,
      handleSelectLanIp,
      handleForgetLastDevice,
      handleOpenDesktop,
      handleOpenApp,
      handleRefreshApps,
      handleOpenRelay,
      handleSendFiles,
      handleCancelTransfers,
      handleOpenReceivedDir,
      handleToggleClipboard,
      handleSendClipboardText,
      handleOpenCamera,
      handleSetAppWindowSize,
      handleResetAppWindowSizes,
      handleRestartDaemon,
      handleSwitchAccount,
      handleRefreshCert,
      handleRemoveAccount,
      handleChangeLogLevel,
    ],
  );
}
