import {
  useCallback,
  useMemo,
  useRef,
  useState,
  type Dispatch,
  type MutableRefObject,
  type SetStateAction,
} from 'react';
import {
  api,
  type AccountSummary,
  type AppConfig,
  type BleDeviceDto,
  type DeviceEndpointDto,
  type InterfaceDto,
  type SessionSummary,
} from '../lib/api';
import type { DiscoveredDevice } from '../lib/deviceDiscovery';
import { useI18n } from '../lib/i18n';

interface RememberDeviceMeta {
  name: string;
  ble_address: string | null;
  lan_ip: string | null;
  lan_port: number | null;
}

interface ConnectActionResult {
  session: SessionSummary;
  remember?: RememberDeviceMeta;
  refreshLive?: boolean;
}

interface UseConnectionActionsParams {
  configRef: MutableRefObject<AppConfig | null>;
  manualDisconnectRef: MutableRefObject<boolean>;
  activeAccount: AccountSummary | null;
  interfaces: InterfaceDto[];
  selectedLanIp: string;
  selectedWifi: string;
  setInterfaces: Dispatch<SetStateAction<InterfaceDto[]>>;
  setSelectedLanIp: Dispatch<SetStateAction<string>>;
  setSession: Dispatch<SetStateAction<SessionSummary>>;
  setReconnectPrompt: Dispatch<SetStateAction<string | null>>;
  refreshLiveState: () => Promise<void>;
  handleSaveConfig: (next: AppConfig) => Promise<void>;
  pushLog: (level: 'info' | 'error', message: string) => void;
  notify: (kind: 'info' | 'error', text: string) => void;
}

export function useConnectionActions({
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
  handleSaveConfig,
  pushLog,
  notify,
}: UseConnectionActionsParams) {
  const { t } = useI18n();
  const [bleDevices, setBleDevices] = useState<BleDeviceDto[]>([]);
  const [lanDevices, setLanDevices] = useState<DeviceEndpointDto[]>([]);
  const [scanning, setScanning] = useState(false);
  const [connecting, setConnecting] = useState(false);
  const connectCancelledRef = useRef(false);

  const rememberConnectedDevice = useCallback(
    async (meta: RememberDeviceMeta) => {
      const cur = configRef.current;
      if (!cur || !activeAccount) return;
      await handleSaveConfig({
        ...cur,
        last_device: { ...meta, account_id: activeAccount.id },
      });
    },
    [activeAccount, configRef, handleSaveConfig],
  );

  const runConnectAction = useCallback(
    async (
      action: () => Promise<ConnectActionResult>,
      options?: { onError?: (err: unknown, cancelled: boolean) => Promise<void> | void },
    ) => {
      connectCancelledRef.current = false;
      setConnecting(true);
      try {
        const { session: nextSession, remember, refreshLive = true } = await action();
        setSession(nextSession);
        if (refreshLive) await refreshLiveState();
        if (remember) await rememberConnectedDevice(remember);
      } catch (err) {
        if (options?.onError) {
          await options.onError(err, connectCancelledRef.current);
        } else if (!connectCancelledRef.current) {
          notify('error', String(err));
        }
      } finally {
        setConnecting(false);
      }
    },
    [notify, refreshLiveState, rememberConnectedDevice, setSession],
  );

  const connectLanWithBleFallback = useCallback(
    async (opts: {
      lanLocalIp: string;
      lanIp: string | null;
      lanPort: number | null;
      bleAddress: string | null;
      deviceName: string;
      fallbackLog: string;
      noAddrError: string;
    }): Promise<SessionSummary> => {
      let s: SessionSummary | null = null;
      let lanErr: unknown = null;
      if (opts.lanIp && opts.lanPort) {
        try {
          s = await api.connectLan(opts.lanLocalIp, opts.lanIp, opts.lanPort, opts.deviceName, selectedWifi);
        } catch (err) {
          lanErr = err;
          if (connectCancelledRef.current || !opts.bleAddress) throw err;
          pushLog('info', opts.fallbackLog);
        }
      }
      if (!s) {
        if (opts.bleAddress) {
          s = await api.connectBleSmart(opts.bleAddress, selectedLanIp, selectedWifi, opts.deviceName);
        } else if (lanErr) {
          throw lanErr;
        } else {
          throw new Error(opts.noAddrError);
        }
      }
      return s;
    },
    [pushLog, selectedLanIp, selectedWifi],
  );

  const handleScan = useCallback(async () => {
    setScanning(true);
    try {
      const freshIfaces = await api.listInterfaces().catch(() => interfaces);
      setInterfaces(freshIfaces);
      const effectiveLanIp =
        selectedLanIp && freshIfaces.some((iface) => iface.address === selectedLanIp)
          ? selectedLanIp
          : freshIfaces[0]?.address ?? '';
      if (effectiveLanIp !== selectedLanIp) setSelectedLanIp(effectiveLanIp);
      // Scan the user-selected LAN interface (falling back to daemon auto-scan if unset)
      // in parallel with BLE discovery; results are merged into a unified device list.
      const [lan, ble] = await Promise.all([
        api.discoverLan(effectiveLanIp, 4).catch(() => [] as DeviceEndpointDto[]),
        api.scanBle(6).catch(() => [] as BleDeviceDto[]),
      ]);
      setLanDevices(lan);
      setBleDevices(ble);
    } catch (err) {
      notify('error', String(err));
    } finally {
      setScanning(false);
    }
  }, [interfaces, notify, selectedLanIp, setInterfaces, setSelectedLanIp]);

  const handleCancelConnect = useCallback(async () => {
    connectCancelledRef.current = true;
    try {
      await api.cancelConnect();
    } catch (err) {
      notify('error', String(err));
    }
  }, [notify]);

  const handleConnectDevice = useCallback(
    async (dev: DiscoveredDevice) => {
      const cur = configRef.current;
      if (!cur) return;
      await runConnectAction(async () => {
        const s = await connectLanWithBleFallback({
          lanLocalIp: dev.lan?.local_ip || selectedLanIp,
          lanIp: dev.lan?.ip ?? null,
          lanPort: dev.lan?.port ?? null,
          bleAddress: dev.ble?.address ?? null,
          deviceName: cur.device_name,
          fallbackLog: t('app.log.lanFallbackConnect'),
          noAddrError: t('app.err.deviceNoAddr'),
        });
        const isLan = s.link_kind === 'Lan';
        return {
          session: s,
          remember: {
            name: dev.name || s.peer_name || dev.ble?.address || dev.lan?.ip || t('common.connectedPhone'),
            ble_address: dev.ble?.address ?? null,
            lan_ip: isLan ? (s.peer_ip ?? dev.lan?.ip ?? null) : null,
            lan_port: isLan ? (s.peer_port ?? dev.lan?.port ?? null) : null,
          },
        };
      });
    },
    [configRef, connectLanWithBleFallback, runConnectAction, selectedLanIp, t],
  );

  const handleConnectBleP2p = useCallback(
    async (address: string, name?: string) => {
      const cur = configRef.current;
      if (!cur) return;
      await runConnectAction(async () => {
        const s = await api.connectBleToP2p(address, selectedWifi, cur.device_name);
        return {
          session: s,
          remember: { name: name || s.peer_name || address, ble_address: address, lan_ip: null, lan_port: null },
        };
      });
    },
    [configRef, runConnectAction, selectedWifi],
  );

  const handleConnectBleLan = useCallback(
    async (address: string, name?: string) => {
      const cur = configRef.current;
      if (!cur) return;
      await runConnectAction(async () => {
        const s = await api.connectBleToLan(address, selectedLanIp, cur.device_name, selectedWifi);
        return {
          session: s,
          remember: { name: name || s.peer_name || address, ble_address: address, lan_ip: s.peer_ip, lan_port: s.peer_port },
        };
      });
    },
    [configRef, runConnectAction, selectedLanIp, selectedWifi],
  );

  const handleConnectLan = useCallback(
    async (ip: string, port: number, name?: string, localIp?: string) => {
      const cur = configRef.current;
      if (!cur) return;
      await runConnectAction(async () => {
        const s = await api.connectLan(localIp || selectedLanIp, ip, port, cur.device_name, selectedWifi);
        const prevBle =
          configRef.current?.last_device?.lan_ip === ip
            ? configRef.current.last_device.ble_address
            : null;
        return {
          session: s,
          remember: { name: name || s.peer_name || ip, ble_address: prevBle, lan_ip: ip, lan_port: s.peer_port ?? port },
        };
      });
    },
    [configRef, runConnectAction, selectedLanIp, selectedWifi],
  );

  const handleReconnectLast = useCallback(async () => {
    const cur = configRef.current;
    const last = cur?.last_device;
    if (!cur || !last) return;
    await runConnectAction(
      async () => {
        // Prefer direct LAN first when a LAN endpoint was remembered; pass empty localIp
        // so the daemon matches the same-subnet NIC or fails immediately if networks changed.
        const s = await connectLanWithBleFallback({
          lanLocalIp: '',
          lanIp: last.lan_ip,
          lanPort: last.lan_port,
          bleAddress: last.ble_address,
          deviceName: cur.device_name,
          fallbackLog: t('app.log.lanFallbackReconnect'),
          noAddrError: t('app.err.lastDeviceNoAddr'),
        });
        const isLan = s.link_kind === 'Lan';
        return {
          session: s,
          remember: {
            name: last.name || s.peer_name || t('common.connectedPhone'),
            ble_address: last.ble_address,
            lan_ip: isLan ? (s.peer_ip ?? last.lan_ip) : null,
            lan_port: isLan ? (s.peer_port ?? last.lan_port) : null,
          },
        };
      },
      {
        onError: async (err, cancelled) => {
          if (!cancelled) {
            const latest = configRef.current ?? cur;
            await handleSaveConfig({ ...latest, last_device: null });
            notify('error', t('app.toast.reconnectFailedCleared', { error: String(err) }));
          } else {
            notify('info', t('app.toast.connectCancelled'));
          }
        },
      },
    );
  }, [configRef, connectLanWithBleFallback, handleSaveConfig, notify, runConnectAction, t]);

  const handleUpgradeP2p = useCallback(async () => {
    await runConnectAction(async () => ({
      session: await api.upgradeToP2p(selectedWifi),
      refreshLive: false,
    }));
  }, [runConnectAction, selectedWifi]);

  const handleDisconnect = useCallback(() => {
    manualDisconnectRef.current = true;
    setReconnectPrompt(null);
    void api.disconnect().catch((err) => {
      manualDisconnectRef.current = false;
      notify('error', String(err));
    });
  }, [manualDisconnectRef, notify, setReconnectPrompt]);

  return useMemo(
    () => ({
      bleDevices,
      lanDevices,
      scanning,
      connecting,
      handleScan,
      handleConnectDevice,
      handleConnectBleP2p,
      handleConnectBleLan,
      handleConnectLan,
      handleCancelConnect,
      handleReconnectLast,
      handleUpgradeP2p,
      handleDisconnect,
    }),
    [
      bleDevices,
      lanDevices,
      scanning,
      connecting,
      handleScan,
      handleConnectDevice,
      handleConnectBleP2p,
      handleConnectBleLan,
      handleConnectLan,
      handleCancelConnect,
      handleReconnectLast,
      handleUpgradeP2p,
      handleDisconnect,
    ],
  );
}
