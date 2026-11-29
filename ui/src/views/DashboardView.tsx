import { useState } from 'react';
import { open as openDialog } from '@tauri-apps/plugin-dialog';
import {
  ArrowRight,
  Bluetooth,
  FolderOpen,
  Globe,
  History,
  RefreshCw,
  Smartphone,
  Upload,
  Wifi,
  X,
} from 'lucide-react';
import {
  formatLinkKind,
  type AccountSummary,
  type AppConfig,
  type BleDeviceDto,
  type ClipboardHistoryEntry,
  type DeviceEndpointDto,
  type InterfaceDto,
  type RelayStateDto,
  type SessionSummary,
} from '../lib/api';
import { mergeDiscoveredDevices, type DiscoveredDevice } from '../lib/deviceDiscovery';
import { WindowControls } from '../components/WindowControls';
import { useI18n } from '../lib/i18n';

interface DashboardViewProps {
  config: AppConfig;
  debugMode: boolean;
  activeAccount: AccountSummary | null;
  session: SessionSummary;
  interfaces: InterfaceDto[];
  wifiInterfaces: string[];
  selectedWifi: string;
  selectedLanIp: string;
  onSelectWifi: (iface: string) => void;
  onSelectLanIp: (ip: string) => void;
  bleDevices: BleDeviceDto[];
  lanDevices: DeviceEndpointDto[];
  scanning: boolean;
  connecting: boolean;
  receivedDir: string;
  relayState: RelayStateDto;
  latestClipboard: ClipboardHistoryEntry | null;
  onScan: () => void;
  onConnectDevice: (dev: DiscoveredDevice) => void;
  onConnectBleP2p: (address: string, name?: string) => void;
  onConnectBleLan: (address: string, name?: string) => void;
  onConnectLan: (peerIp: string, port: number, name?: string, localIp?: string) => void;
  onCancelConnect: () => void;
  onReconnectLast: () => void;
  onForgetLastDevice: () => void;
  onUpgradeP2p: () => void;
  onDisconnect: () => void;
  onOpenDesktop: () => void;
  onOpenRelay: () => void;
  onToggleClipboard: (enabled: boolean) => void;
  onSendFiles: (paths: string[]) => void;
  onOpenReceivedDir: () => void;
  onOpenQrLogin: () => void;
}

export function DashboardView({
  config,
  debugMode,
  activeAccount,
  session,
  interfaces,
  wifiInterfaces,
  selectedWifi,
  selectedLanIp,
  onSelectWifi,
  onSelectLanIp,
  bleDevices,
  lanDevices,
  scanning,
  connecting,
  receivedDir,
  relayState,
  latestClipboard,
  onScan,
  onConnectDevice,
  onConnectBleP2p,
  onConnectBleLan,
  onConnectLan,
  onCancelConnect,
  onReconnectLast,
  onForgetLastDevice,
  onUpgradeP2p,
  onDisconnect,
  onOpenDesktop,
  onOpenRelay,
  onToggleClipboard,
  onSendFiles,
  onOpenReceivedDir,
  onOpenQrLogin,
}: DashboardViewProps) {
  const { t, locale } = useI18n();
  const [networkOpen, setNetworkOpen] = useState(false);
  const [manualHost, setManualHost] = useState('');

  const handleManualConnect = () => {
    const trimmed = manualHost.trim();
    if (!trimmed) return;
    const [ip, portStr] = trimmed.split(':');
    const port = Number(portStr || '0');
    if (ip && port > 0 && port <= 65535) {
      onConnectLan(ip, port);
    }
  };

  const handlePickFiles = async () => {
    const picked = await openDialog({ multiple: true, directory: false });
    if (Array.isArray(picked) && picked.length > 0) {
      onSendFiles(picked);
    } else if (typeof picked === 'string') {
      onSendFiles([picked]);
    }
  };

  // Disconnected state: clean discovery & network options
  if (!session.connected) {
    const discovered = mergeDiscoveredDevices(lanDevices, bleDevices);

    const lastDevice =
      activeAccount &&
      config.last_device &&
      config.last_device.account_id === activeAccount.id
        ? config.last_device
        : null;
    const isPcProfile = activeAccount?.device_type === 4;

    return (
      <section className="ln-inset flex-1 flex flex-col min-w-0">
        <div
          data-tauri-drag-region
          className="h-[42px] px-5 flex items-center justify-between shrink-0"
          style={{ borderBottom: '1px solid var(--hc-border)' }}
        >
          <div className="flex items-center gap-2">
            <span className="text-[13px] font-medium tracking-[-0.015em]">{t('dashboard.title')}</span>
            {debugMode && (
              <span
                className="text-[10px] font-mono px-1.5 py-0.5 rounded"
                style={{
                  background: 'var(--hc-warning-bg)',
                  color: 'var(--hc-warning)',
                }}
              >
                DEBUG
              </span>
            )}
          </div>
          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={() => setNetworkOpen((v) => !v)}
              className="ln-btn-sec px-2.5 py-1 text-xs font-mono"
            >
              {networkOpen
                ? t('dashboard.hideNetwork')
                : selectedWifi || selectedLanIp || t('dashboard.networkOptions')}
            </button>
            <WindowControls />
          </div>
        </div>

        <div className="p-6 flex-1 overflow-y-auto space-y-4">
          {!activeAccount && (
            <div className="ln-card p-4 flex items-center justify-between">
              <span className="text-xs">{t('dashboard.noAccount')}</span>
              <button
                type="button"
                onClick={onOpenQrLogin}
                className="ln-btn-primary px-3 py-1.5 text-xs"
              >
                {t('dashboard.qrLogin')}
              </button>
            </div>
          )}

          {lastDevice && (
            <div className="ln-card p-3.5 flex items-center justify-between gap-4">
              <div className="flex items-center gap-3 min-w-0">
                <div
                  className="w-8 h-8 rounded-[6px] flex items-center justify-center shrink-0"
                  style={{ background: 'var(--hc-sub)', border: '1px solid var(--hc-border)' }}
                >
                  <History size={14} style={{ color: 'var(--hc-text-muted)' }} />
                </div>
                <div className="min-w-0">
                  <div className="text-[13px] font-medium truncate">
                    {lastDevice.name || lastDevice.ble_address || lastDevice.lan_ip}
                  </div>
                  <div
                    className="text-[11px] font-mono tabular mt-0.5 truncate"
                    style={{ color: 'var(--hc-text-subtle)' }}
                  >
                    {t('dashboard.lastConnected')} ·{' '}
                    {lastDevice.lan_ip && lastDevice.lan_port
                      ? `${t('dashboard.lanPreferred', { ip: lastDevice.lan_ip, port: lastDevice.lan_port })}${lastDevice.ble_address ? ` · ${t('common.ble')} ${lastDevice.ble_address}` : ''}`
                      : lastDevice.ble_address ||
                        (lastDevice.lan_ip
                          ? `${lastDevice.lan_ip}${lastDevice.lan_port ? `:${lastDevice.lan_port}` : ''}`
                          : '')}
                  </div>
                </div>
              </div>
              <div className="flex items-center gap-1.5 shrink-0">
                {debugMode && lastDevice.ble_address && (
                  <>
                    <button
                      type="button"
                      disabled={connecting}
                      onClick={() => onConnectBleLan(lastDevice.ble_address!, lastDevice.name)}
                      className="ln-btn-sec px-2.5 py-1.5 text-xs flex items-center gap-1"
                    >
                      <Wifi size={12} />
                      <span>BLE → LAN</span>
                    </button>
                    {isPcProfile && (
                      <button
                        type="button"
                        disabled={connecting || !selectedWifi}
                        onClick={() => onConnectBleP2p(lastDevice.ble_address!, lastDevice.name)}
                        className="ln-btn-sec px-2.5 py-1.5 text-xs"
                      >
                        BLE → P2P
                      </button>
                    )}
                  </>
                )}
                <button
                  type="button"
                  disabled={connecting}
                  onClick={onReconnectLast}
                  className="ln-btn-primary px-3.5 py-1.5 text-xs flex items-center gap-1.5"
                >
                  <span>{t('dashboard.oneClickReconnect')}</span>
                  <ArrowRight size={12} />
                </button>
                <button
                  type="button"
                  disabled={connecting}
                  onClick={onForgetLastDevice}
                  className="ln-icon-btn"
                  title={t('dashboard.forgetDevice')}
                >
                  <X size={13} />
                </button>
              </div>
            </div>
          )}

          {networkOpen && (
            <div
              className={`ln-card p-3.5 grid gap-3 text-xs ${debugMode ? 'grid-cols-3' : 'grid-cols-2'}`}
            >
              <div>
                <div className="text-[11px] mb-1" style={{ color: 'var(--hc-text-subtle)' }}>
                  {t('dashboard.wifiP2pIface')}
                </div>
                <select
                  value={selectedWifi}
                  onChange={(e) => onSelectWifi(e.target.value)}
                  className="ln-sub w-full px-2.5 py-1.5 text-xs font-mono outline-none"
                  style={{ color: 'var(--hc-text)' }}
                >
                  {wifiInterfaces.length === 0 && (
                    <option value="">{t('dashboard.noWifiIface')}</option>
                  )}
                  {wifiInterfaces.map((iface) => (
                    <option key={iface} value={iface}>
                      {iface}
                    </option>
                  ))}
                </select>
              </div>

              <div>
                <div className="text-[11px] mb-1" style={{ color: 'var(--hc-text-subtle)' }}>
                  {t('dashboard.lanIface')}
                </div>
                <select
                  value={selectedLanIp}
                  onChange={(e) => onSelectLanIp(e.target.value)}
                  className="ln-sub w-full px-2.5 py-1.5 text-xs font-mono outline-none"
                  style={{ color: 'var(--hc-text)' }}
                >
                  {interfaces.length === 0 && (
                    <option value="">{t('dashboard.noIpv4Iface')}</option>
                  )}
                  {interfaces.map((i) => (
                    <option key={`${i.name}-${i.address}`} value={i.address}>
                      {i.name} · {i.address}
                    </option>
                  ))}
                </select>
              </div>

              {debugMode && (
                <div>
                  <div className="text-[11px] mb-1" style={{ color: 'var(--hc-text-subtle)' }}>
                    {t('dashboard.manualHost')}
                  </div>
                  <div className="flex gap-1.5">
                    <input
                      value={manualHost}
                      onChange={(e) => setManualHost(e.target.value)}
                      onKeyDown={(e) => e.key === 'Enter' && handleManualConnect()}
                      placeholder="192.168.1.x:34886"
                      className="ln-sub flex-1 px-2 py-1.5 text-xs font-mono outline-none min-w-0"
                      style={{ color: 'var(--hc-text)' }}
                    />
                    <button
                      type="button"
                      disabled={connecting || !manualHost.trim()}
                      onClick={handleManualConnect}
                      className="ln-btn-sec px-2.5 py-1.5 text-xs shrink-0"
                    >
                      {t('dashboard.directConnect')}
                    </button>
                  </div>
                </div>
              )}
            </div>
          )}

          {/* Radar Bar */}
          <div className="ln-card p-4 flex items-center justify-between gap-4">
            <div className="flex items-center gap-3.5">
              <div className="relative w-10 h-10 flex items-center justify-center shrink-0">
                {(scanning || connecting) && (
                  <>
                    <span
                      className="radar-ring absolute inset-0 rounded-full"
                      style={{ border: '1.5px solid var(--hc-primary)' }}
                    />
                    <span
                      className="radar-ring-delay absolute inset-0 rounded-full"
                      style={{ border: '1.5px solid var(--hc-primary)' }}
                    />
                  </>
                )}
                <div
                  className="w-8 h-8 rounded-full flex items-center justify-center relative z-10"
                  style={{
                    background: 'var(--hc-sub)',
                    border: '1px solid var(--hc-border-strong)',
                    color: 'var(--hc-primary)',
                  }}
                >
                  <Bluetooth size={14} />
                </div>
              </div>
              <div className="text-[13px] font-medium">
                {connecting
                  ? t('dashboard.connecting')
                  : scanning
                    ? t('dashboard.scanning')
                    : t('dashboard.nearbyDevices', { count: discovered.length })}
              </div>
            </div>

            {connecting ? (
              <button
                type="button"
                onClick={onCancelConnect}
                className="ln-btn-sec px-3 py-1.5 text-xs flex items-center gap-1.5"
              >
                <X size={12} />
                <span>{t('common.cancel')}</span>
              </button>
            ) : (
              <button
                type="button"
                disabled={scanning || !activeAccount}
                onClick={onScan}
                className="ln-btn-sec px-3 py-1.5 text-xs flex items-center gap-1.5"
              >
                <RefreshCw size={12} className={scanning ? 'animate-spin' : ''} />
                <span>{scanning ? t('dashboard.scanningBtn') : t('dashboard.scanBtn')}</span>
              </button>
            )}
          </div>

          {/* Unified Discovered Devices (LAN direct preferred, BLE auto-upgrades when needed) */}
          {discovered.length > 0 && (
            <div className="space-y-2">
              {discovered.map((dev) => (
                <div
                  key={dev.key}
                  className="ln-card p-3.5 flex items-center justify-between gap-4"
                >
                  <div className="flex items-center gap-3 min-w-0">
                    <div
                      className="w-8 h-8 rounded-[6px] flex items-center justify-center shrink-0"
                      style={{ background: 'var(--hc-sub)', border: '1px solid var(--hc-border)' }}
                    >
                      {dev.lan ? <Wifi size={14} /> : <Smartphone size={14} />}
                    </div>
                    <div className="min-w-0">
                      <div className="flex items-center gap-2">
                        <span className="text-[13px] font-medium truncate">{dev.name}</span>
                        {dev.lan && (
                          <span
                            className="text-[11px] px-1.5 py-0.5 rounded-full shrink-0"
                            style={{
                              background: 'var(--hc-success-bg)',
                              color: 'var(--hc-success)',
                              border: '1px solid var(--hc-success-border)',
                            }}
                          >
                            {t('common.lan')}
                          </span>
                        )}
                        {dev.sameAccount && (
                          <span
                            className="text-[11px] px-1.5 py-0.5 rounded-full shrink-0"
                            style={{
                              background: 'var(--hc-success-bg)',
                              color: 'var(--hc-success)',
                              border: '1px solid var(--hc-success-border)',
                            }}
                          >
                            {t('common.sameAccount')}
                          </span>
                        )}
                      </div>
                      <div
                        className="text-[11px] font-mono tabular mt-0.5 truncate"
                        style={{ color: 'var(--hc-text-subtle)' }}
                      >
                        {dev.lan
                          ? `${dev.lan.ip}:${dev.lan.port}${dev.ble ? ` · ${dev.ble.address}` : ''}`
                          : dev.ble
                            ? `${dev.ble.address}${dev.ble.rssi !== null ? ` · ${dev.ble.rssi} dBm` : ''}`
                            : ''}
                      </div>
                    </div>
                  </div>

                  <div className="flex items-center gap-2 shrink-0">
                    {debugMode && dev.ble && (
                      <>
                        <button
                          type="button"
                          disabled={connecting}
                          onClick={() => onConnectBleLan(dev.ble!.address, dev.name)}
                          className="ln-btn-sec px-2.5 py-1.5 text-xs flex items-center gap-1"
                        >
                          <Wifi size={12} />
                          <span>BLE → LAN</span>
                        </button>
                        {isPcProfile && (
                          <button
                            type="button"
                            disabled={connecting || !selectedWifi}
                            onClick={() => onConnectBleP2p(dev.ble!.address, dev.name)}
                            className="ln-btn-sec px-2.5 py-1.5 text-xs"
                          >
                            BLE → P2P
                          </button>
                        )}
                      </>
                    )}
                    <button
                      type="button"
                      disabled={connecting}
                      onClick={() => onConnectDevice(dev)}
                      className="ln-btn-primary px-3.5 py-1.5 text-xs flex items-center gap-1.5"
                    >
                      <span>{t('common.connect')}</span>
                      <ArrowRight size={12} />
                    </button>
                  </div>
                </div>
              ))}
            </div>
          )}
        </div>
      </section>
    );
  }

  // Connected state: crisp, zero-fluff Linear overview
  const relayTarget =
    relayState.content && 'Browser' in relayState.content
      ? relayState.content.Browser.url
      : relayState.content && 'Office' in relayState.content
        ? relayState.content.Office.path || relayState.content.Office.url
        : relayState.content && 'Intent' in relayState.content
          ? relayState.content.Intent.uri
          : relayState.app?.name || null;

  const canUpgradeP2p =
    session.link_kind === 'Lan' &&
    activeAccount?.device_type === 4 &&
    Boolean(selectedWifi);

  return (
    <section className="ln-inset flex-1 flex flex-col min-w-0">
      <div
        data-tauri-drag-region
        className="h-[42px] px-5 flex items-center justify-between shrink-0"
        style={{ borderBottom: '1px solid var(--hc-border)' }}
      >
        <div className="flex items-center gap-2.5 text-xs min-w-0">
          <span
            className="w-2 h-2 rounded-full shrink-0"
            style={{ background: 'var(--hc-success)' }}
          />
          <span className="text-[13px] font-medium truncate">
            {session.peer_name || t('common.connectedPhone')}
          </span>
          <span
            className="px-2 py-0.5 rounded-full text-[11px] tabular shrink-0"
            style={{
              background: 'var(--hc-success-bg)',
              color: 'var(--hc-success)',
              border: '1px solid var(--hc-success-border)',
            }}
          >
            {formatLinkKind(session.link_kind, t)}
            {session.peer_ip ? ` · ${session.peer_ip}` : ''}
          </span>
        </div>

        <div className="flex items-center gap-2 shrink-0">
          {canUpgradeP2p &&
            (connecting ? (
              <button
                type="button"
                onClick={onCancelConnect}
                className="ln-btn-sec px-2.5 py-1 text-xs flex items-center gap-1"
              >
                <X size={11} />
                <span>{t('dashboard.cancelUpgrade')}</span>
              </button>
            ) : (
              <button
                type="button"
                disabled={connecting}
                onClick={onUpgradeP2p}
                className="ln-btn-sec px-2.5 py-1 text-xs"
              >
                {t('dashboard.upgradeP2p')}
              </button>
            ))}
          <button
            type="button"
            onClick={onDisconnect}
            className="ln-btn-sec px-2.5 py-1 text-xs"
          >
            {t('common.disconnect')}
          </button>
          <WindowControls />
        </div>
      </div>

      <div className="p-6 flex-1 overflow-y-auto flex flex-col gap-4">
        <div className="grid grid-cols-12 gap-4">
          <div className="ln-card col-span-7 p-4 flex flex-col justify-between gap-4">
            <div className="flex items-center justify-between text-xs">
              <span className="font-medium" style={{ color: 'var(--hc-text-muted)' }}>
                {t('dashboard.currentSession')}
              </span>
              <span className="text-[11px] font-mono tabular" style={{ color: 'var(--hc-text-subtle)' }}>
                {activeAccount?.device_type === 4 ? 'PC (4)' : `OTHER (${activeAccount?.device_type ?? 4})`}
              </span>
            </div>
            <div className="grid grid-cols-2 gap-3 text-xs">
              <div>
                <div className="text-[11px]" style={{ color: 'var(--hc-text-subtle)' }}>
                  {t('dashboard.localAddress')}
                </div>
                <div className="font-mono tabular mt-0.5">{session.local_ip ?? '--'}</div>
              </div>
              <div>
                <div className="text-[11px]" style={{ color: 'var(--hc-text-subtle)' }}>
                  {t('dashboard.phoneAddress')}
                </div>
                <div className="font-mono tabular mt-0.5">{session.peer_ip ?? '--'}</div>
              </div>
            </div>
          </div>

          <div className="ln-card col-span-5 p-4 flex flex-col justify-between gap-4">
            <div className="flex items-center justify-between">
              <span className="text-[13px] font-medium">{t('dashboard.phoneDesktop')}</span>
              <Smartphone size={14} className="opacity-60" />
            </div>
            <button
              type="button"
              onClick={onOpenDesktop}
              className="ln-btn-primary w-full py-2 px-3.5 text-xs flex items-center justify-center gap-1.5"
            >
              <span>{t('dashboard.openMirror')}</span>
              <ArrowRight size={13} />
            </button>
          </div>
        </div>

        {relayTarget && (
          <div className="ln-card px-4 py-3 flex items-center justify-between gap-4">
            <div className="flex items-center gap-3 min-w-0">
              <Globe size={14} style={{ color: 'var(--hc-text-muted)' }} className="shrink-0" />
              <div className="min-w-0">
                <div className="text-[12.5px] font-medium truncate">{relayTarget}</div>
                <div className="text-[11px]" style={{ color: 'var(--hc-text-subtle)' }}>
                  {relayState.app?.name || t('dashboard.appRelay')}
                </div>
              </div>
            </div>
            <button
              type="button"
              onClick={onOpenRelay}
              className="ln-btn-sec px-3 py-1.5 text-xs shrink-0 flex items-center gap-1.5"
            >
              <span>{t('common.open')}</span>
              <ArrowRight size={12} />
            </button>
          </div>
        )}

        <div className="grid grid-cols-2 gap-4 flex-1 min-h-[160px]">
          <div className="ln-card p-4 flex flex-col justify-between gap-3">
            <div className="flex items-center justify-between text-xs gap-2">
              <span className="font-medium shrink-0">{t('dashboard.fileTransfer')}</span>
              <button
                type="button"
                onClick={onOpenReceivedDir}
                className="flex items-center gap-1 text-[11px] font-mono truncate hover:underline"
                style={{ color: 'var(--hc-text-subtle)' }}
                title={receivedDir}
              >
                <FolderOpen size={11} className="shrink-0" />
                <span className="truncate">{receivedDir || t('dashboard.openDir')}</span>
              </button>
            </div>
            <button
              type="button"
              onClick={() => void handlePickFiles()}
              className="flex-1 flex flex-col items-center justify-center gap-2 py-5 rounded-[6px] transition hover:opacity-90"
              style={{
                background: 'var(--hc-sub)',
                border: '1px dashed var(--hc-border-strong)',
              }}
            >
              <Upload size={15} style={{ color: 'var(--hc-text-muted)' }} />
              <span className="text-xs" style={{ color: 'var(--hc-text-muted)' }}>
                {t('dashboard.dropFilesHint')}
              </span>
            </button>
          </div>

          <div className="ln-card p-4 flex flex-col justify-between gap-3">
            <div className="flex items-center justify-between">
              <span className="text-xs font-medium">{t('dashboard.clipboardSync')}</span>
              <button
                type="button"
                data-on={session.clipboard_enabled}
                onClick={() => onToggleClipboard(!session.clipboard_enabled)}
                className="ln-switch"
              />
            </div>

            <div className="ln-sub p-3 space-y-1.5 flex-1 flex flex-col justify-center">
              {latestClipboard ? (
                <>
                  <div
                    className="flex items-center justify-between text-[11px]"
                    style={{ color: 'var(--hc-text-subtle)' }}
                  >
                    <span>
                      {latestClipboard.direction === 'incoming'
                        ? t('common.dir.incoming')
                        : t('common.dir.outgoing')}
                    </span>
                    <span className="tabular">
                      {new Date(latestClipboard.timestamp_ms).toLocaleTimeString(locale, {
                        hour12: false,
                      })}
                    </span>
                  </div>
                  <div className="text-xs font-mono line-clamp-2 break-all">
                    {latestClipboard.content.text ||
                      (latestClipboard.content.files.length > 0
                        ? t('dashboard.filesCount', {
                            count: latestClipboard.content.files.length,
                          })
                        : t('dashboard.richText'))}
                  </div>
                </>
              ) : (
                <div className="text-xs text-center" style={{ color: 'var(--hc-text-subtle)' }}>
                  {session.clipboard_enabled
                    ? t('dashboard.waitingClipboard')
                    : t('dashboard.disabled')}
                </div>
              )}
            </div>
          </div>
        </div>
      </div>
    </section>
  );
}
