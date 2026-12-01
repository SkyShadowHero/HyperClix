import { useCallback, useEffect, useRef, useState } from 'react';
import { listen } from '@tauri-apps/api/event';
import { getCurrentWindow } from '@tauri-apps/api/window';
import {
  api,
  type AccountSummary,
  type AppConfig,
  type AppVersionInfo,
  type BleDeviceDto,
  type ClipboardHistoryEntry,
  type DeviceEndpointDto,
  type InterfaceDto,
  type LogEntryDto,
  type PhoneAppUiDto,
  type RelayEventDto,
  type RelayStateDto,
  type SessionSummary,
} from './lib/api';
import { applyTheme } from './lib/theme';
import { translate, useI18n } from './lib/i18n';
import type { DiscoveredDevice } from './lib/deviceDiscovery';
import { Sidebar, type NavTab } from './components/Sidebar';
import { EulaGate } from './components/EulaGate';
import { QrLoginModal } from './components/QrLoginModal';
import { OnboardingWizard } from './views/OnboardingWizard';
import { DashboardView } from './views/DashboardView';
import { AppsView } from './views/AppsView';
import { FilesView, type TransferUiState } from './views/FilesView';
import { ClipboardView } from './views/ClipboardView';
import { CameraView } from './views/CameraView';
import { SettingsView } from './views/SettingsView';
import { LogsView } from './views/LogsView';
import { ViewerWindow } from './views/ViewerWindow';

const DEFAULT_SESSION: SessionSummary = {
  connected: false,
  state: 'disconnected',
  link_kind: null,
  local_ip: null,
  peer_ip: null,
  peer_port: null,
  peer_name: '',
  clipboard_enabled: false,
  relay_enabled: false,
};

const DEFAULT_RELAY: RelayStateDto = {
  enabled: false,
  app: null,
  content: null,
  channel_id: null,
  link_kind: null,
};

interface ToastItem {
  id: number;
  kind: 'info' | 'error';
  text: string;
}

export function App() {
  const params = new URLSearchParams(window.location.search);
  const viewMode = params.get('view');
  const streamId = params.get('streamId');

  if (viewMode === 'viewer' && streamId) {
    return <ViewerWindow streamId={streamId} />;
  }

  return <MainApp />;
}

function MainApp() {
  const { t, setLanguagePref } = useI18n();
  const [config, setConfig] = useState<AppConfig | null>(null);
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
  const [bleDevices, setBleDevices] = useState<BleDeviceDto[]>([]);
  const [lanDevices, setLanDevices] = useState<DeviceEndpointDto[]>([]);
  const [scanning, setScanning] = useState(false);
  const [connecting, setConnecting] = useState(false);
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
  const connectCancelledRef = useRef(false);
  const wasConnectedRef = useRef(false);
  wasConnectedRef.current = session.connected;
  const manualDisconnectRef = useRef(false);
  const configRef = useRef<AppConfig | null>(null);
  configRef.current = config;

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
        setToasts((prev) => prev.filter((t) => t.id !== id));
      }, 4200);
    },
    [pushLog],
  );

  // Sync theme and language preference
  useEffect(() => {
    if (!config) return;
    applyTheme(config.theme);
    setLanguagePref(config.language || 'auto');
    if (config.theme !== 'system') return;
    const mq = window.matchMedia('(prefers-color-scheme: light)');
    const onChange = () => applyTheme('system');
    mq.addEventListener('change', onChange);
    return () => mq.removeEventListener('change', onChange);
  }, [config, setLanguagePref]);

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

  // Bootstrap config + daemon state on mount
  useEffect(() => {
    let cancelled = false;
    const init = async () => {
      const [cfg, dbg] = await Promise.all([
        api.getConfig(),
        api.isDebugMode().catch(() => false),
      ]);
      if (cancelled) return;
      setDebugMode(dbg);
      setConfig(cfg);
      applyTheme(cfg.theme);
      setLanguagePref(cfg.language || 'auto');

      try {
        const [{ list }, ifaces, wifis, verInfo, recentLogs, currentLevel] = await Promise.all([
          refreshAccounts(),
          api.listInterfaces(),
          api.listWifiInterfaces(),
          api.appVersionInfo().catch(() => null),
          api.getRecentLogs().catch(() => [] as LogEntryDto[]),
          api.getLogLevel().catch(() => 'info'),
        ]);
        if (cancelled) return;
        if (verInfo) {
          setVersionInfo(verInfo);
        }
        setLogLevel(currentLevel);
        if (recentLogs.length > 0) {
          setLogs((prev) => {
            const seen = new Set(recentLogs.map((e) => `${e.ts_ms}:${e.source}:${e.message}`));
            const tail = prev.filter((e) => !seen.has(`${e.ts_ms}:${e.source}:${e.message}`));
            return [...recentLogs, ...tail].slice(-2000);
          });
        }
        setInterfaces(ifaces);
        setWifiInterfaces(wifis);
        setSelectedWifi(
          cfg.preferred_wifi_iface && wifis.includes(cfg.preferred_wifi_iface)
            ? cfg.preferred_wifi_iface
            : wifis[0] ?? '',
        );
        setSelectedLanIp(
          cfg.preferred_lan_ip && ifaces.some((i) => i.address === cfg.preferred_lan_ip)
            ? cfg.preferred_lan_ip
            : ifaces[0]?.address ?? '',
        );
        await refreshLiveState();
        if (!cfg.onboarding_completed && list.length === 0) {
          setShowWizard(true);
        }
        const pendingAction = await api.takePendingUiAction().catch(() => null);
        if (!cancelled && pendingAction) {
          if (pendingAction === 'open_desktop') {
            void api.openDesktopViewer().catch((err) => notify('error', String(err)));
          } else if (pendingAction === 'send_files') {
            setActiveTab('files');
          }
        }
      } catch (err) {
        if (!cancelled) notify('error', String(err));
      }
    };
    void init();
    return () => {
      cancelled = true;
    };
  }, [notify, refreshAccounts, refreshLiveState, setLanguagePref]);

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

  // Subscribe to all hyperclixd D-Bus events forwarded by Tauri
  useEffect(() => {
    const subs = [
      listen<string>('daemon://session-state', (e) => {
        try {
          const s = JSON.parse(e.payload) as SessionSummary;
          const dropped = wasConnectedRef.current && !s.connected;
          wasConnectedRef.current = s.connected;
          setSession(s);
          if (s.connected) {
            setReconnectPrompt(null);
          } else {
            setApps([]);
            setRelayState(DEFAULT_RELAY);
            if (dropped && !manualDisconnectRef.current && configRef.current?.last_device) {
              setReconnectPrompt(configRef.current.last_device.name || translate('common.phone'));
            }
            manualDisconnectRef.current = false;
          }
        } catch {
          // ignore
        }
      }),
      listen<LogEntryDto[]>('log://entries', (e) => {
        if (Array.isArray(e.payload) && e.payload.length > 0) {
          setLogs((prev) => [...prev, ...e.payload].slice(-2000));
        }
      }),
      listen<string>('daemon://error', (e) => {
        notify('error', e.payload);
      }),
      listen<{ ok: boolean; message: string }>('daemon://login-finished', (e) => {
        notify(
          e.payload.ok ? 'info' : 'error',
          e.payload.ok
            ? translate('app.toast.loginSucceeded', { account: e.payload.message })
            : e.payload.message,
        );
        if (e.payload.ok) {
          setQrModalOpen(false);
          void refreshAccounts();
        }
      }),
      listen<string>('daemon://clipboard-history', (e) => {
        try {
          const entry = JSON.parse(e.payload) as ClipboardHistoryEntry;
          setClipboardHistory((prev) => [entry, ...prev].slice(0, 30));
        } catch {
          // ignore
        }
      }),
      listen<string>('daemon://relay', (e) => {
        try {
          const ev = JSON.parse(e.payload) as RelayEventDto;
          if (ev.kind === 'app_changed') {
            setRelayState((prev) => ({ ...prev, enabled: true, app: ev.app }));
          } else if (ev.kind === 'content') {
            setRelayState((prev) => ({ ...prev, enabled: true, content: ev.content }));
          } else if (ev.kind === 'closed') {
            setRelayState(DEFAULT_RELAY);
          } else if (ev.kind === 'mirror_requested') {
            if (configRef.current?.auto_open_phone_mirror) {
              void api.openDesktopViewer().catch((err) => notify('error', String(err)));
            }
          } else if (ev.kind === 'attach_requested') {
            if (configRef.current?.auto_open_phone_mirror) {
              void api.attachScreenViewer().catch((err) => notify('error', String(err)));
            }
          } else if (ev.kind === 'error') {
            notify('error', ev.error);
          }
        } catch {
          // ignore
        }
      }),
      listen<string>('daemon://transfer', (e) => {
        try {
          const ev = JSON.parse(e.payload) as unknown;
          if (typeof ev === 'string') {
            if (ev === 'Preparing') {
              setTransferState({
                status: translate('app.transfer.preparing'),
                filename: '',
                transferred: 0,
                total: 0,
                fileIndex: 0,
                fileCount: 0,
                active: true,
              });
            } else if (ev === 'WaitingForPhone') {
              setTransferState((prev) => ({
                ...(prev ?? {
                  filename: '',
                  transferred: 0,
                  total: 0,
                  fileIndex: 0,
                  fileCount: 0,
                }),
                status: translate('app.transfer.waitingAccept'),
                active: true,
              }));
            } else if (ev === 'Cancelled') {
              setTransferState((prev) =>
                prev ? { ...prev, status: translate('app.transfer.cancelled'), active: false } : null,
              );
              setActiveTransferIds([]);
            }
          } else if (ev && typeof ev === 'object') {
            const obj = ev as Record<string, unknown>;
            if ('Progress' in obj && typeof obj.Progress === 'object' && obj.Progress) {
              const p = obj.Progress as {
                filename: string;
                transferred: number;
                total: number;
                file_index: number;
                file_count: number;
              };
              setTransferState({
                status: translate('app.transfer.transferring'),
                filename: p.filename,
                transferred: p.transferred,
                total: p.total,
                fileIndex: p.file_index,
                fileCount: p.file_count,
                active: true,
              });
            } else if ('Complete' in obj) {
              setTransferState((prev) =>
                prev
                  ? {
                      ...prev,
                      status: translate('app.transfer.completed'),
                      transferred: prev.total,
                      active: false,
                    }
                  : null,
              );
              setActiveTransferIds([]);
              notify('info', translate('app.toast.transferComplete'));
            } else if ('Failed' in obj) {
              const msg = String(obj.Failed);
              setTransferState((prev) => (prev ? { ...prev, status: msg, active: false } : null));
              setActiveTransferIds([]);
              notify('error', msg);
            }
          }
        } catch {
          // ignore
        }
      }),
      listen<AppConfig>('config://updated', (e) => {
        setConfig(e.payload);
      }),
      listen<string>('daemon://ui-action', (e) => {
        if (e.payload === 'open_desktop') {
          void handleOpenDesktop();
        } else if (e.payload === 'send_files') {
          setActiveTab('files');
        }
      }),
    ];

    return () => {
      for (const p of subs) {
        void p.then((fn) => fn());
      }
    };
  }, [handleOpenDesktop, notify, pushLog, refreshAccounts]);

  // Native file drag-and-drop on main window (sends files when connected)
  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | null = null;
    void getCurrentWindow()
      .onDragDropEvent((event) => {
        if (event.payload.type === 'drop' && event.payload.paths.length > 0 && session.connected) {
          void api
            .sendFiles(event.payload.paths)
            .then((tid) => setActiveTransferIds((prev) => [...prev, tid]))
            .catch((err) => notify('error', String(err)));
        }
      })
      .then((fn) => {
        if (disposed) {
          fn();
        } else {
          unlisten = fn;
        }
      });
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [notify, session.connected]);

  const handleRefreshApps = useCallback(async () => {
    if (!session.connected) return;
    setAppsLoading(true);
    try {
      const list = await api.listApps();
      setApps(list);
    } catch (err) {
      notify('error', String(err));
    } finally {
      setAppsLoading(false);
    }
  }, [notify, session.connected]);

  // Auto-load phone apps when switching to Apps tab
  useEffect(() => {
    if (activeTab === 'apps' && session.connected && apps.length === 0 && !appsLoading) {
      void handleRefreshApps();
    }
  }, [activeTab, apps.length, appsLoading, handleRefreshApps, session.connected]);

  const handleScan = async () => {
    setScanning(true);
    try {
      const freshIfaces = await api.listInterfaces().catch(() => interfaces);
      setInterfaces(freshIfaces);
      const effectiveLanIp =
        selectedLanIp && freshIfaces.some((iface) => iface.address === selectedLanIp)
          ? selectedLanIp
          : freshIfaces[0]?.address ?? '';
      if (effectiveLanIp !== selectedLanIp) {
        setSelectedLanIp(effectiveLanIp);
      }
      // Scan the user-selected LAN interface (falling back to daemon auto-scan if unset)
      // in parallel with BLE discovery; results are merged into a unified device list.
      const lanPromise = api.discoverLan(effectiveLanIp, 4).catch(() => [] as DeviceEndpointDto[]);
      const blePromise = api.scanBle(6).catch(() => [] as BleDeviceDto[]);
      const [lan, ble] = await Promise.all([lanPromise, blePromise]);
      setLanDevices(lan);
      setBleDevices(ble);
    } catch (err) {
      notify('error', String(err));
    } finally {
      setScanning(false);
    }
  };

  const handleSaveConfig = async (next: AppConfig) => {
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
  };

  const rememberConnectedDevice = async (meta: {
    name: string;
    ble_address: string | null;
    lan_ip: string | null;
    lan_port: number | null;
  }) => {
    const cur = configRef.current;
    if (!cur || !activeAccount) return;
    await handleSaveConfig({
      ...cur,
      last_device: {
        name: meta.name,
        ble_address: meta.ble_address,
        lan_ip: meta.lan_ip,
        lan_port: meta.lan_port,
        account_id: activeAccount.id,
      },
    });
  };

  const handleCancelConnect = async () => {
    connectCancelledRef.current = true;
    try {
      await api.cancelConnect();
    } catch (err) {
      notify('error', String(err));
    }
  };

  const handleReconnectLast = async () => {
    const cur = configRef.current;
    const last = cur?.last_device;
    if (!cur || !last) return;
    connectCancelledRef.current = false;
    setConnecting(true);
    try {
      let s: SessionSummary | null = null;
      let lanErr: unknown = null;
      // Prefer direct LAN first when a LAN endpoint was remembered; pass empty localIp
      // so the daemon matches the same-subnet NIC or fails immediately if networks changed.
      if (last.lan_ip && last.lan_port) {
        try {
          s = await api.connectLan('', last.lan_ip, last.lan_port, cur.device_name, selectedWifi);
        } catch (err) {
          lanErr = err;
          if (connectCancelledRef.current || !last.ble_address) {
            throw err;
          }
          pushLog('info', t('app.log.lanFallbackReconnect'));
        }
      }
      if (!s) {
        if (last.ble_address) {
          s = await api.connectBleSmart(
            last.ble_address,
            selectedLanIp,
            selectedWifi,
            cur.device_name,
          );
        } else if (lanErr) {
          throw lanErr;
        } else {
          throw new Error(t('app.err.lastDeviceNoAddr'));
        }
      }
      setSession(s);
      await refreshLiveState();
      const isLan = s.link_kind === 'Lan';
      await rememberConnectedDevice({
        name: last.name || s.peer_name || t('common.connectedPhone'),
        ble_address: last.ble_address,
        lan_ip: isLan ? (s.peer_ip ?? last.lan_ip) : null,
        lan_port: isLan ? (s.peer_port ?? last.lan_port) : null,
      });
    } catch (err) {
      if (!connectCancelledRef.current) {
        const latest = configRef.current ?? cur;
        await handleSaveConfig({ ...latest, last_device: null });
        notify('error', t('app.toast.reconnectFailedCleared', { error: String(err) }));
      } else {
        notify('info', t('app.toast.connectCancelled'));
      }
    } finally {
      setConnecting(false);
    }
  };

  const handleResetAppWindowSizes = async () => {
    try {
      const saved = await api.resetAppWindowSizes();
      setConfig(saved);
      notify('info', t('app.toast.appSizesReset'));
    } catch (err) {
      notify('error', String(err));
    }
  };

  const handleSetAppWindowSize = async (
    pkg: string,
    width: number | null,
    height: number | null,
  ) => {
    try {
      const saved = await api.setAppWindowSize(pkg, width, height);
      setConfig(saved);
    } catch (err) {
      notify('error', String(err));
    }
  };

  const handleOpenRelay = async () => {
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
  };

  const handleSendFiles = async (paths: string[]) => {
    try {
      const tid = await api.sendFiles(paths);
      setActiveTransferIds((prev) => [...prev, tid]);
    } catch (err) {
      notify('error', String(err));
    }
  };

  const handleConnectDevice = async (dev: DiscoveredDevice) => {
    const cur = configRef.current;
    if (!cur) return;
    connectCancelledRef.current = false;
    setConnecting(true);
    try {
      let s: SessionSummary | null = null;
      if (dev.lan) {
        try {
          s = await api.connectLan(
            dev.lan.local_ip || selectedLanIp,
            dev.lan.ip,
            dev.lan.port,
            cur.device_name,
            selectedWifi,
          );
        } catch (err) {
          if (connectCancelledRef.current || !dev.ble) throw err;
          pushLog('info', t('app.log.lanFallbackConnect'));
        }
      }
      if (!s && dev.ble) {
        s = await api.connectBleSmart(
          dev.ble.address,
          selectedLanIp,
          selectedWifi,
          cur.device_name,
        );
      }
      if (!s) throw new Error(t('app.err.deviceNoAddr'));
      setSession(s);
      await refreshLiveState();
      const isLan = s.link_kind === 'Lan';
      await rememberConnectedDevice({
        name:
          dev.name || s.peer_name || dev.ble?.address || dev.lan?.ip || t('common.connectedPhone'),
        ble_address: dev.ble?.address ?? null,
        lan_ip: isLan ? (s.peer_ip ?? dev.lan?.ip ?? null) : null,
        lan_port: isLan ? (s.peer_port ?? dev.lan?.port ?? null) : null,
      });
    } catch (err) {
      if (!connectCancelledRef.current) notify('error', String(err));
    } finally {
      setConnecting(false);
    }
  };

  const handleRestartDaemon = async () => {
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
  };

  if (!config) {
    return (
      <div className="h-full w-full flex items-center justify-center text-xs" style={{ color: 'var(--hc-text-muted)' }}>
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
    <div className="h-full w-full flex overflow-hidden relative" style={{ background: 'var(--hc-shell)' }}>
      <Sidebar
        activeTab={activeTab}
        onSelectTab={setActiveTab}
        session={session}
        accounts={accounts}
        activeAccount={activeAccount}
        relayState={relayState}
        onSwitchAccount={(id) => {
          void api
            .loadAccount(id)
            .then(() => refreshAccounts())
            .catch((err) => notify('error', String(err)));
        }}
        onRefreshCert={(id) => {
          void api
            .registerAccount(id)
            .then(() => {
              notify('info', t('app.toast.certRefreshed'));
              return refreshAccounts();
            })
            .catch((err) => notify('error', String(err)));
        }}
        onRemoveAccount={(id) => {
          void api
            .removeAccount(id)
            .then(() => {
              notify('info', t('app.toast.accountRemoved'));
              return refreshAccounts();
            })
            .catch((err) => notify('error', String(err)));
        }}
        onOpenQrLogin={() => setQrModalOpen(true)}
        onQuickScan={() => {
          setActiveTab('dashboard');
          if (!session.connected) void handleScan();
        }}
        onQuickMirror={() => void handleOpenDesktop()}
        onOpenRelay={() => void handleOpenRelay()}
      />

      {activeTab === 'dashboard' && (
        <DashboardView
          config={config}
          debugMode={debugMode}
          activeAccount={activeAccount}
          session={session}
          interfaces={interfaces}
          wifiInterfaces={wifiInterfaces}
          selectedWifi={selectedWifi}
          selectedLanIp={selectedLanIp}
          onSelectWifi={(iface) => {
            setSelectedWifi(iface);
            void handleSaveConfig({ ...config, preferred_wifi_iface: iface });
          }}
          onSelectLanIp={(ip) => {
            setSelectedLanIp(ip);
            void handleSaveConfig({ ...config, preferred_lan_ip: ip });
          }}
          bleDevices={bleDevices}
          lanDevices={lanDevices}
          scanning={scanning}
          connecting={connecting}
          receivedDir={receivedDir}
          relayState={relayState}
          latestClipboard={clipboardHistory[0] ?? null}
          onScan={() => void handleScan()}
          onConnectDevice={(dev) => void handleConnectDevice(dev)}
          onConnectBleP2p={(address, name) => {
            connectCancelledRef.current = false;
            setConnecting(true);
            void api
              .connectBleToP2p(address, selectedWifi, config.device_name)
              .then(async (s) => {
                setSession(s);
                await refreshLiveState();
                await rememberConnectedDevice({
                  name: name || s.peer_name || address,
                  ble_address: address,
                  lan_ip: null,
                  lan_port: null,
                });
              })
              .catch((err) => {
                if (!connectCancelledRef.current) notify('error', String(err));
              })
              .finally(() => setConnecting(false));
          }}
          onConnectBleLan={(address, name) => {
            connectCancelledRef.current = false;
            setConnecting(true);
            void api
              .connectBleToLan(address, selectedLanIp, config.device_name, selectedWifi)
              .then(async (s) => {
                setSession(s);
                await refreshLiveState();
                await rememberConnectedDevice({
                  name: name || s.peer_name || address,
                  ble_address: address,
                  lan_ip: s.peer_ip,
                  lan_port: s.peer_port,
                });
              })
              .catch((err) => {
                if (!connectCancelledRef.current) notify('error', String(err));
              })
              .finally(() => setConnecting(false));
          }}
          onConnectLan={(ip, port, name, localIp) => {
            connectCancelledRef.current = false;
            setConnecting(true);
            void api
              .connectLan(localIp || selectedLanIp, ip, port, config.device_name, selectedWifi)
              .then(async (s) => {
                setSession(s);
                await refreshLiveState();
                const prevBle =
                  configRef.current?.last_device?.lan_ip === ip
                    ? configRef.current.last_device.ble_address
                    : null;
                await rememberConnectedDevice({
                  name: name || s.peer_name || ip,
                  ble_address: prevBle,
                  lan_ip: ip,
                  lan_port: s.peer_port ?? port,
                });
              })
              .catch((err) => {
                if (!connectCancelledRef.current) notify('error', String(err));
              })
              .finally(() => setConnecting(false));
          }}
          onCancelConnect={() => void handleCancelConnect()}
          onReconnectLast={() => void handleReconnectLast()}
          onForgetLastDevice={() => void handleSaveConfig({ ...config, last_device: null })}
          onUpgradeP2p={() => {
            connectCancelledRef.current = false;
            setConnecting(true);
            void api
              .upgradeToP2p(selectedWifi)
              .then((s) => setSession(s))
              .catch((err) => {
                if (!connectCancelledRef.current) notify('error', String(err));
              })
              .finally(() => setConnecting(false));
          }}
          onDisconnect={() => {
            manualDisconnectRef.current = true;
            setReconnectPrompt(null);
            void api.disconnect().catch((err) => {
              manualDisconnectRef.current = false;
              notify('error', String(err));
            });
          }}
          onOpenDesktop={() => void handleOpenDesktop()}
          onOpenRelay={() => void handleOpenRelay()}
          onToggleClipboard={(enabled) => {
            void api
              .setClipboardEnabled(enabled)
              .catch((err) => notify('error', String(err)));
          }}
          onSendFiles={(paths) => void handleSendFiles(paths)}
          onOpenReceivedDir={() => {
            if (receivedDir) void api.openPathInShell(receivedDir);
          }}
          onOpenQrLogin={() => setQrModalOpen(true)}
        />
      )}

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

      {activeTab === 'files' && (
        <FilesView
          session={session}
          receivedDir={receivedDir}
          activeTransferIds={activeTransferIds}
          transferState={transferState}
          onSendFiles={(paths) => void handleSendFiles(paths)}
          onCancelTransfers={() => {
            for (const tid of activeTransferIds) {
              void api.cancelTransfer(tid);
            }
          }}
          onOpenReceivedDir={() => {
            if (receivedDir) void api.openPathInShell(receivedDir);
          }}
          onChangeReceivedDir={(path) => {
            void handleSaveConfig({ ...config, received_dir: path });
          }}
        />
      )}

      {activeTab === 'clipboard' && (
        <ClipboardView
          session={session}
          history={clipboardHistory}
          onToggle={(enabled) => {
            void api
              .setClipboardEnabled(enabled)
              .catch((err) => notify('error', String(err)));
          }}
          onSendText={(text) => {
            void api
              .sendClipboardText(text)
              .then(() => notify('info', t('app.toast.sentToPhone')))
              .catch((err) => notify('error', String(err)));
          }}
        />
      )}

      {activeTab === 'camera' && (
        <CameraView
          session={session}
          config={config}
          onUpdateConfig={(next) => void handleSaveConfig(next)}
          onOpenCamera={(cameraId, width, height) => {
            void api
              .openCameraViewer(
                cameraId,
                width,
                height,
                config.v4l2_enabled,
                config.v4l2_device,
              )
              .catch((err) => notify('error', String(err)));
          }}
        />
      )}

      {activeTab === 'settings' && (
        <SettingsView
          config={config}
          apps={apps}
          receivedDir={receivedDir}
          interfaces={interfaces}
          wifiInterfaces={wifiInterfaces}
          selectedLanIp={selectedLanIp}
          selectedWifi={selectedWifi}
          versionInfo={versionInfo}
          restartingDaemon={restartingDaemon}
          onRestartDaemon={() => void handleRestartDaemon()}
          onSelectLanIp={(ip) => {
            setSelectedLanIp(ip);
            void handleSaveConfig({ ...config, preferred_lan_ip: ip });
          }}
          onSelectWifi={(iface) => {
            setSelectedWifi(iface);
            void handleSaveConfig({ ...config, preferred_wifi_iface: iface });
          }}
          onSaveConfig={(next) => void handleSaveConfig(next)}
          onSetAppWindowSize={(pkg, w, h) => void handleSetAppWindowSize(pkg, w, h)}
          onResetAppWindowSizes={() => void handleResetAppWindowSizes()}
          onRerunWizard={() => setShowWizard(true)}
          onError={(m) => notify('error', m)}
        />
      )}

      {activeTab === 'logs' && (
        <LogsView
          logs={logs}
          logLevel={logLevel}
          onChangeLogLevel={(lvl) => {
            void api
              .setLogLevel(lvl)
              .then((applied) => setLogLevel(applied))
              .catch((err) => notify('error', String(err)));
          }}
          onClear={() => setLogs([])}
        />
      )}

      <QrLoginModal
        open={qrModalOpen}
        onClose={() => setQrModalOpen(false)}
        onError={(m) => notify('error', m)}
      />

      {/* Minimal Linear Toast, Version Mismatch & Reconnect Prompt Stack */}
      {(toasts.length > 0 ||
        (versionInfo?.version_mismatch && !mismatchDismissed) ||
        (reconnectPrompt && !session.connected && !connecting)) && (
        <div className="fixed bottom-4 right-4 z-50 flex flex-col gap-2 max-w-sm">
          {versionInfo?.version_mismatch && !mismatchDismissed && (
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
          {reconnectPrompt && !session.connected && !connecting && (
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
      )}
    </div>
  );
}
