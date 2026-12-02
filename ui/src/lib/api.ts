import { invoke } from '@tauri-apps/api/core';

export interface LastDeviceConfig {
  name: string;
  ble_address: string | null;
  lan_ip: string | null;
  lan_port: number | null;
  account_id: string;
}

export interface AutostartStatus {
  installed: boolean;
  enabled: boolean;
}

export interface AppVersionInfo {
  ui_version: string;
  daemon_version: string | null;
  version_mismatch: boolean;
}

export interface UpdateCheckResult {
  current_version: string;
  latest_version: string | null;
  has_update: boolean;
  release_url: string;
  notes: string;
}

export interface AppConfig {
  eula_accepted: boolean;
  onboarding_completed: boolean;
  theme: 'system' | 'dark' | 'light';
  background_blur: boolean;
  language: string;
  device_name: string;
  preferred_wifi_iface: string;
  preferred_lan_ip: string;
  received_dir: string;
  received_flat: boolean;
  notify_on_receive: boolean;
  auto_enable_clipboard: boolean;
  auto_enable_relay: boolean;
  auto_open_phone_mirror: boolean;
  audio_enabled: boolean;
  audio_device: string;
  hw_decode_enabled: boolean;
  v4l2_enabled: boolean;
  v4l2_device: string;
  viewer_right_click_back: boolean;
  viewer_volume_bp: number;
  last_device: LastDeviceConfig | null;
  app_window_sizes: Record<string, [number, number]>;
}

export type ServiceRegion = 'cn' | 'sg' | 'de' | 'ru' | 'i2' | 'us';

export const SERVICE_REGIONS: ReadonlyArray<ServiceRegion> = ['cn', 'sg', 'de', 'ru', 'i2', 'us'];

export interface AccountSummary {
  id: string;
  user_id: string;
  device_type: number;
  profile: string;
  region?: string;
  label: string;
  active: boolean;
  directory: string;
}

export interface SessionSummary {
  connected: boolean;
  state: string;
  link_kind: string | null;
  local_ip: string | null;
  peer_ip: string | null;
  peer_port: number | null;
  peer_name: string;
  clipboard_enabled: boolean;
  relay_enabled: boolean;
}

export interface InterfaceDto {
  name: string;
  address: string;
}

export interface DeviceEndpointDto {
  local_ip: string;
  ip: string;
  port: number;
  name: string;
  device_type?: number | null;
  instance?: string;
}

export interface BleDeviceDto {
  address: string;
  address_type: string;
  name: string;
  rssi: number | null;
  paired: boolean;
  same_account: boolean | null;
  device_type: number;
  advertising_id?: string | null;
}

export interface QrLoginUiInfo {
  image_data_url: string;
  expires_in_secs: number;
}

export interface PhoneAppUiDto {
  package: string;
  name: string;
  icon_data_url: string | null;
}

export interface ClipboardFileDto {
  path: string;
  mime_type: string;
}

export interface ClipboardContentDto {
  text?: string | null;
  html?: string | null;
  files: ClipboardFileDto[];
}

export interface ClipboardHistoryEntry {
  direction: 'incoming' | 'outgoing' | string;
  timestamp_ms: number;
  content: ClipboardContentDto;
}

export interface RelayApp {
  package: string;
  name: string;
  description: string;
  icon: number[];
  kind: 'Mirror' | 'Browser' | 'Office' | 'Intent';
  is_relay: boolean;
  hide_icon: boolean;
  support_sub_screen: boolean;
  support_handoff: boolean;
  support_pin: boolean;
  unregister: boolean;
  start_time: number;
  send_time: number;
}

export type RelayContent =
  | { Browser: { url: string; package: string; session_id: number } }
  | { Office: { url: string; path: string; size: number; package: string; session_id: number } }
  | { Intent: { uri: string; package: string; session_id: number } };

export interface RelayStateDto {
  enabled: boolean;
  app: RelayApp | null;
  content: RelayContent | null;
  channel_id: number | null;
  link_kind: string | null;
}

export type RelayEventDto =
  | { kind: 'app_changed'; app: RelayApp | null }
  | { kind: 'content'; content: RelayContent }
  | { kind: 'mirror_requested'; session_id: number }
  | { kind: 'attach_requested'; session_id: number }
  | { kind: 'closed'; reason: string }
  | { kind: 'error'; error: string };

export type RelayOpenResult =
  | { kind: 'external'; target: string }
  | { kind: 'file'; path: string }
  | { kind: 'app'; package: string; name: string };

export interface ScreenStreamMeta {
  stream_id: string;
  session_id: number;
  screen_id: number;
  width: number;
  height: number;
  real_width: number;
  real_height: number;
  landscape: boolean;
  package: string;
  app_name: string;
  hint: string;
  focus_muted: boolean;
  link_kind?: string | null;
}

export interface ScreenConfigDto {
  session_id: number;
  screen_id: number;
  width: number;
  height: number;
  real_width: number;
  real_height: number;
  landscape: boolean;
  app_name: string;
  configuration: number;
}

export interface CameraStreamMeta {
  stream_id: string;
  camera_id: string;
  width: number;
  height: number;
  fps: number;
  hint: string;
  link_kind?: string | null;
}

export type ViewerMeta =
  | ({ kind: 'screen' } & ScreenStreamMeta)
  | ({ kind: 'camera' } & CameraStreamMeta);

export interface ViewerBootstrap {
  stream_id: string;
  ws_url: string;
  meta: ViewerMeta;
  is_app_window: boolean;
  package: string;
}

export interface EnvCheckDto {
  daemon_ok: boolean;
  bluetooth_ok: boolean;
  bluetooth_detail: string;
  wifi_interfaces: string[];
  max_managed_concurrent: number;
  wifi_concurrent_p2p_ok: boolean;
  wifi_concurrency_detail: string;
  p2p_available: boolean;
  wayland_clipboard_ok: boolean;
  wayland_clipboard_detail: string;
}

export interface FullEnvCheck {
  daemon: EnvCheckDto;
  vaapi_ok: boolean;
  vaapi_detail: string;
}

export interface LogEntryDto {
  ts_ms: number;
  level: 'ERROR' | 'WARN' | 'INFO' | 'DEBUG' | 'TRACE' | string;
  source: 'daemon' | 'ui' | string;
  target: string;
  message: string;
}

export const api = {
  isDebugMode: () => invoke<boolean>('is_debug_mode'),
  takePendingUiAction: () => invoke<string | null>('take_pending_ui_action'),
  getConfig: () => invoke<AppConfig>('get_config'),
  saveConfig: (cfg: AppConfig) => invoke<AppConfig>('save_config', { cfg }),
  setBackgroundBlur: (enabled: boolean) =>
    invoke<void>('set_background_blur', { enabled }),
  backgroundBlurSupported: () => invoke<boolean>('background_blur_supported'),
  resetAppWindowSizes: () => invoke<AppConfig>('reset_app_window_sizes'),
  setAppWindowSize: (pkg: string, width: number | null, height: number | null) =>
    invoke<AppConfig>('set_app_window_size', { package: pkg, width, height }),
  getAutostartStatus: () => invoke<AutostartStatus>('get_autostart_status'),
  setAutostartEnabled: (enabled: boolean) =>
    invoke<AutostartStatus>('set_autostart_enabled', { enabled }),
  appVersionInfo: () => invoke<AppVersionInfo>('app_version_info'),
  restartUserDaemon: () => invoke<AppVersionInfo>('restart_user_daemon'),
  checkAppUpdate: () => invoke<UpdateCheckResult>('check_app_update'),
  checkEnvironment: () => invoke<FullEnvCheck>('check_environment'),
  getLogsDir: () => invoke<string>('get_logs_dir'),
  getRecentLogs: () => invoke<LogEntryDto[]>('get_recent_logs'),
  getLogLevel: () => invoke<string>('get_log_level'),
  setLogLevel: (level: string) => invoke<string>('set_log_level', { level }),
  openDir: (path: string) => invoke<void>('open_dir', { path }),

  listAccounts: () => invoke<AccountSummary[]>('list_accounts'),
  accountInfo: () => invoke<AccountSummary | null>('account_info'),
  loadAccount: (id: string) => invoke<AccountSummary>('load_account', { id }),
  registerAccount: (id: string) => invoke<AccountSummary>('register_account', { id }),
  removeAccount: (id: string) => invoke<void>('remove_account', { id }),
  beginQrLogin: (profile: string, region: ServiceRegion = 'cn', locale = 'en_US') =>
    invoke<QrLoginUiInfo>('begin_qr_login', { profile, region, locale }),
  cancelQrLogin: () => invoke<void>('cancel_qr_login'),

  listInterfaces: () => invoke<InterfaceDto[]>('list_interfaces'),
  listWifiInterfaces: () => invoke<string[]>('list_wifi_interfaces'),
  scanBle: (timeoutSecs = 6) => invoke<BleDeviceDto[]>('scan_ble', { timeoutSecs }),
  discoverLan: (localIp: string, timeoutSecs = 4) =>
    invoke<DeviceEndpointDto[]>('discover_lan', { localIp, timeoutSecs }),
  sessionInfo: () => invoke<SessionSummary>('session_info'),
  connectLan: (
    localIp: string,
    peerIp: string,
    port: number,
    deviceName: string,
    wifiIface: string,
  ) =>
    invoke<SessionSummary>('connect_lan', {
      localIp,
      peerIp,
      port,
      deviceName,
      wifiIface,
    }),
  connectBleToLan: (
    bleAddress: string,
    localIp: string,
    deviceName: string,
    wifiIface: string,
  ) =>
    invoke<SessionSummary>('connect_ble_to_lan', {
      bleAddress,
      localIp,
      deviceName,
      wifiIface,
    }),
  connectBleToP2p: (bleAddress: string, wifiIface: string, deviceName: string) =>
    invoke<SessionSummary>('connect_ble_to_p2p', { bleAddress, wifiIface, deviceName }),
  connectBleSmart: (
    bleAddress: string,
    localIp: string,
    wifiIface: string,
    deviceName: string,
  ) =>
    invoke<SessionSummary>('connect_ble_smart', {
      bleAddress,
      localIp,
      wifiIface,
      deviceName,
    }),
  cancelConnect: () => invoke<void>('cancel_connect'),
  upgradeToP2p: (wifiIface: string) => invoke<SessionSummary>('upgrade_to_p2p', { wifiIface }),
  disconnect: () => invoke<void>('disconnect'),

  setClipboardEnabled: (enabled: boolean) => invoke<void>('set_clipboard_enabled', { enabled }),
  sendClipboardText: (text: string) => invoke<void>('send_clipboard_text', { text }),
  getClipboardHistory: () => invoke<ClipboardHistoryEntry[]>('get_clipboard_history'),

  getReceivedDir: () => invoke<string>('get_received_dir'),
  sendFiles: (paths: string[]) => invoke<string>('send_files', { paths }),
  cancelTransfer: (transferId: string) => invoke<void>('cancel_transfer', { transferId }),

  getRelayState: () => invoke<RelayStateDto>('get_relay_state'),
  openRelay: () => invoke<RelayOpenResult>('open_relay'),
  listApps: () => invoke<PhoneAppUiDto[]>('list_apps'),

  openDesktopViewer: () => invoke<ViewerBootstrap>('open_desktop_viewer'),
  attachScreenViewer: () => invoke<ViewerBootstrap>('attach_screen_viewer'),
  openAppViewer: (pkg: string) => invoke<ViewerBootstrap>('open_app_viewer', { package: pkg }),
  openCameraViewer: (
    cameraId: number,
    width: number,
    height: number,
    useV4l2: boolean,
    v4l2Path: string,
  ) =>
    invoke<ViewerBootstrap>('open_camera_viewer', {
      cameraId,
      width,
      height,
      useV4l2,
      v4l2Path,
    }),
  getViewerBootstrap: (streamId: string) =>
    invoke<ViewerBootstrap>('get_viewer_bootstrap', { streamId }),
  sendScreenMouse: (
    streamId: string,
    action: number,
    buttonState: number,
    x: number,
    y: number,
    scroll: number,
  ) =>
    invoke<void>('send_screen_mouse', {
      streamId,
      action,
      buttonState,
      x,
      y,
      scroll,
    }),
  sendScreenKey: (
    streamId: string,
    code: string,
    down: boolean,
    shift: boolean,
    ctrl: boolean,
    alt: boolean,
    meta: boolean,
  ) =>
    invoke<void>('send_screen_key', {
      input: {
        stream_id: streamId,
        code,
        down,
        shift,
        ctrl,
        alt,
        meta,
      },
    }),
  sendScreenText: (streamId: string, text: string) =>
    invoke<void>('send_screen_text', { streamId, text }),
  sendScreenNav: (streamId: string, action: string) =>
    invoke<void>('send_screen_nav', { streamId, action }),
  setScreenAudioActive: (streamId: string, active: boolean) =>
    invoke<void>('set_screen_audio_active', { streamId, active }),
  setViewerVolume: (streamId: string, basisPoints: number) =>
    invoke<number>('set_viewer_volume', { streamId, basisPoints }),
  resizeAppScreen: (streamId: string, pkg: string, width: number, height: number) =>
    invoke<void>('resize_app_screen', { streamId, package: pkg, width, height }),
  fitViewerAspect: (
    streamId: string,
    width: number,
    height: number,
    anchor: 'width' | 'height' | 'contain' | 'orientation' = 'contain',
  ) => invoke<void>('fit_viewer_aspect', { streamId, width, height, anchor }),
  dropFilesToScreen: (streamId: string, paths: string[], x: number, y: number) =>
    invoke<void>('drop_files_to_screen', { streamId, paths, x, y }),
  closeViewer: (streamId: string) => invoke<void>('close_viewer', { streamId }),
};

export function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  if (bytes < 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
}

export function formatLinkKind(
  kind: string | null | undefined,
  t?: (key: string) => string,
): string {
  switch (kind) {
    case 'Direct':
      return 'Wi-Fi Direct';
    case 'Lan':
      return t ? t('common.lan') : 'LAN';
    case 'Ble':
      return t ? t('common.ble') : 'BLE';
    default:
      return t ? t('common.connectedPhone') : 'Connected';
  }
}
