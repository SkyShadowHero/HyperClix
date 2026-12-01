import { useEffect, useMemo, useState } from 'react';
import { open as openDialog } from '@tauri-apps/plugin-dialog';
import { openUrl } from '@tauri-apps/plugin-opener';
import {
  Check,
  ChevronDown,
  ChevronRight,
  ExternalLink,
  FolderOpen,
  RefreshCw,
  RotateCcw,
  Trash2,
} from 'lucide-react';
import {
  api,
  type AppConfig,
  type AppVersionInfo,
  type AutostartStatus,
  type InterfaceDto,
  type PhoneAppUiDto,
  type UpdateCheckResult,
} from '../lib/api';
import { Select } from '../components/Select';
import { WindowControls } from '../components/WindowControls';
import { useI18n } from '../lib/i18n';

interface SettingsViewProps {
  config: AppConfig;
  apps: PhoneAppUiDto[];
  receivedDir: string;
  interfaces: InterfaceDto[];
  wifiInterfaces: string[];
  selectedLanIp: string;
  selectedWifi: string;
  versionInfo: AppVersionInfo | null;
  restartingDaemon: boolean;
  onRestartDaemon: () => void;
  onSelectLanIp: (ip: string) => void;
  onSelectWifi: (iface: string) => void;
  onSaveConfig: (next: AppConfig) => void;
  onSetAppWindowSize: (pkg: string, width: number | null, height: number | null) => void;
  onResetAppWindowSizes: () => void;
  onRerunWizard: () => void;
  onError: (msg: string) => void;
}

export function SettingsView({
  config,
  apps,
  receivedDir,
  interfaces,
  wifiInterfaces,
  selectedLanIp,
  selectedWifi,
  versionInfo,
  restartingDaemon,
  onRestartDaemon,
  onSelectLanIp,
  onSelectWifi,
  onSaveConfig,
  onSetAppWindowSize,
  onResetAppWindowSizes,
  onRerunWizard,
  onError,
}: SettingsViewProps) {
  const { t, availableLocales } = useI18n();
  const [deviceNameDraft, setDeviceNameDraft] = useState(config.device_name);
  const [receivedDirDraft, setReceivedDirDraft] = useState(config.received_dir || receivedDir);
  const [autostart, setAutostart] = useState<AutostartStatus | null>(null);
  const [autostartBusy, setAutostartBusy] = useState(false);
  const [updateChecking, setUpdateChecking] = useState(false);
  const [updateResult, setUpdateResult] = useState<UpdateCheckResult | null>(null);
  const [appSizesOpen, setAppSizesOpen] = useState(false);
  const [sizeDrafts, setSizeDrafts] = useState<Record<string, [string, string]>>({});

  useEffect(() => {
    setDeviceNameDraft(config.device_name);
  }, [config.device_name]);

  useEffect(() => {
    setReceivedDirDraft(config.received_dir || receivedDir);
  }, [config.received_dir, receivedDir]);

  useEffect(() => {
    void api
      .getAutostartStatus()
      .then(setAutostart)
      .catch(() => setAutostart({ installed: false, enabled: false }));
  }, []);

  const commitDeviceName = () => {
    const trimmed = deviceNameDraft.trim() || 'Linux PC';
    if (trimmed !== config.device_name) {
      onSaveConfig({ ...config, device_name: trimmed });
    }
  };

  const commitReceivedDir = () => {
    const trimmed = receivedDirDraft.trim();
    if (trimmed !== config.received_dir) {
      onSaveConfig({ ...config, received_dir: trimmed });
    }
  };

  const pickDir = async () => {
    const picked = await openDialog({ directory: true, multiple: false });
    if (typeof picked === 'string') {
      setReceivedDirDraft(picked);
      onSaveConfig({ ...config, received_dir: picked });
    }
  };

  const toggleAutostart = async () => {
    if (!autostart?.installed || autostartBusy) return;
    setAutostartBusy(true);
    try {
      const next = await api.setAutostartEnabled(!autostart.enabled);
      setAutostart(next);
    } catch (err) {
      onError(String(err));
    } finally {
      setAutostartBusy(false);
    }
  };

  const handleCheckUpdate = async () => {
    if (updateChecking) return;
    setUpdateChecking(true);
    try {
      const res = await api.checkAppUpdate();
      setUpdateResult(res);
    } catch (err) {
      onError(t('settings.updateCheckFailed', { error: String(err) }));
    } finally {
      setUpdateChecking(false);
    }
  };

  const rememberedEntries = useMemo(
    () =>
      Object.entries(config.app_window_sizes || {}).sort(([a], [b]) => a.localeCompare(b)),
    [config.app_window_sizes],
  );
  const rememberedCount = rememberedEntries.length;

  const appNameByPkg = useMemo(() => {
    const map = new Map<string, string>();
    for (const app of apps) {
      if (app.name) map.set(app.package, app.name);
    }
    return map;
  }, [apps]);

  const commitAppSize = (pkg: string, savedW: number, savedH: number) => {
    const draft = sizeDrafts[pkg];
    if (!draft) return;
    const nextW = Math.round(Number(draft[0]));
    const nextH = Math.round(Number(draft[1]));
    setSizeDrafts((prev) => {
      const next = { ...prev };
      delete next[pkg];
      return next;
    });
    if (!Number.isFinite(nextW) || !Number.isFinite(nextH) || nextW <= 0 || nextH <= 0) {
      return;
    }
    if (nextW !== savedW || nextH !== savedH) {
      onSetAppWindowSize(pkg, nextW, nextH);
    }
  };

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
        {/* Theme & Language */}
        <div className="ln-card divide-y divide-[var(--hc-border)]">
          <div className="p-3.5 flex items-center justify-between">
            <span className="font-medium">{t('settings.theme')}</span>
            <div
              className="inline-flex gap-1 p-0.5 rounded-[6px]"
              style={{ background: 'var(--hc-sub)', border: '1px solid var(--hc-border)' }}
            >
              {(
                [
                  ['system', t('common.theme.system')],
                  ['light', t('common.theme.light')],
                  ['dark', t('common.theme.dark')],
                ] as const
              ).map(([val, label]) => (
                <button
                  key={val}
                  type="button"
                  onClick={() => onSaveConfig({ ...config, theme: val })}
                  className="px-2.5 py-1 rounded-[5px] text-[11px] font-medium"
                  style={{
                    background: config.theme === val ? 'var(--hc-nav-active)' : 'transparent',
                    color: config.theme === val ? 'var(--hc-text)' : 'var(--hc-text-muted)',
                  }}
                >
                  {label}
                </button>
              ))}
            </div>
          </div>
          <div className="p-3.5 flex items-center justify-between gap-4">
            <span className="font-medium">{t('settings.language')}</span>
            <Select
              menuAlign="right"
              className="w-44"
              value={config.language || 'auto'}
              onChange={(val) => onSaveConfig({ ...config, language: val })}
              options={[
                { value: 'auto', label: t('settings.languageAuto') },
                ...availableLocales.map((loc) => ({ value: loc.code, label: loc.name })),
              ]}
            />
          </div>
        </div>

        {/* Device Name */}
        <div className="ln-card p-3.5 flex items-center justify-between gap-4">
          <span className="font-medium shrink-0">{t('settings.deviceName')}</span>
          <input
            value={deviceNameDraft}
            onChange={(e) => setDeviceNameDraft(e.target.value)}
            onBlur={commitDeviceName}
            onKeyDown={(e) => {
              if (e.key === 'Enter') e.currentTarget.blur();
            }}
            className="ln-sub w-56 px-2.5 py-1.5 text-xs outline-none"
            style={{ color: 'var(--hc-text)' }}
          />
        </div>

        {/* Received Dir & Flat Save */}
        <div className="ln-card divide-y divide-[var(--hc-border)]">
          <div className="p-3.5 space-y-2">
            <div className="flex items-center justify-between gap-4">
              <div className="min-w-0">
                <div className="font-medium">{t('settings.receivedDir')}</div>
                <div className="text-[11px] mt-0.5" style={{ color: 'var(--hc-text-subtle)' }}>
                  {t('settings.receivedDirHint')}
                </div>
              </div>
              <div className="flex items-center gap-1.5 flex-1 max-w-sm">
                <input
                  value={receivedDirDraft}
                  onChange={(e) => setReceivedDirDraft(e.target.value)}
                  onBlur={commitReceivedDir}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter') e.currentTarget.blur();
                  }}
                  placeholder="~/Downloads/HyperClix"
                  className="ln-sub flex-1 px-2.5 py-1.5 text-xs font-mono outline-none min-w-0"
                  style={{ color: 'var(--hc-text)' }}
                />
                <button
                  type="button"
                  onClick={() => void pickDir()}
                  className="ln-btn-sec px-2 py-1.5"
                  title={t('common.chooseDir')}
                >
                  <FolderOpen size={13} />
                </button>
              </div>
            </div>
            {receivedDir &&
              config.received_dir &&
              config.received_dir !== receivedDir && (
                <div
                  className="text-[11px] font-mono truncate"
                  style={{ color: 'var(--hc-text-subtle)' }}
                  title={receivedDir}
                >
                  {t('settings.receivedDirResolved', { path: receivedDir })}
                </div>
              )}
          </div>

          <div className="p-3.5 flex items-center justify-between gap-4">
            <div className="min-w-0">
              <div className="font-medium">{t('settings.receivedFlat')}</div>
              <div className="text-[11px] mt-0.5" style={{ color: 'var(--hc-text-subtle)' }}>
                {t('settings.receivedFlatHint')}
              </div>
            </div>
            <button
              type="button"
              data-on={config.received_flat}
              onClick={() =>
                onSaveConfig({ ...config, received_flat: !config.received_flat })
              }
              className="ln-switch shrink-0"
            />
          </div>

          <div className="p-3.5 flex items-center justify-between gap-4">
            <div className="min-w-0">
              <div className="font-medium">{t('settings.notifyOnReceive')}</div>
              <div className="text-[11px] mt-0.5" style={{ color: 'var(--hc-text-subtle)' }}>
                {t('settings.notifyOnReceiveHint')}
              </div>
            </div>
            <button
              type="button"
              data-on={config.notify_on_receive}
              onClick={() =>
                onSaveConfig({ ...config, notify_on_receive: !config.notify_on_receive })
              }
              className="ln-switch shrink-0"
            />
          </div>
        </div>

        {/* Network Interfaces */}
        <div className="ln-card p-3.5 grid grid-cols-2 gap-3">
          <div>
            <div className="text-[11px] mb-1.5" style={{ color: 'var(--hc-text-subtle)' }}>
              {t('settings.lanNic')}
            </div>
            <Select
              mono
              className="w-full"
              value={selectedLanIp}
              onChange={onSelectLanIp}
              placeholder={t('settings.noLanNic')}
              options={interfaces.map((iface) => ({
                value: iface.address,
                label: `${iface.name} · ${iface.address}`,
              }))}
            />
          </div>
          <div>
            <div className="text-[11px] mb-1.5" style={{ color: 'var(--hc-text-subtle)' }}>
              {t('settings.wifiNic')}
            </div>
            <Select
              mono
              className="w-full"
              value={selectedWifi}
              onChange={onSelectWifi}
              placeholder={t('dashboard.noWifiIface')}
              options={wifiInterfaces.map((iface) => ({ value: iface, label: iface }))}
            />
          </div>
        </div>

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

        {/* Window Memory & System Service */}
        <div className="ln-card divide-y divide-[var(--hc-border)]">
          <div className="p-3.5 space-y-2.5">
            <div className="flex items-center justify-between gap-2">
              <button
                type="button"
                onClick={() => setAppSizesOpen((prev) => !prev)}
                className="flex items-center gap-1.5 text-left min-w-0"
              >
                {appSizesOpen ? (
                  <ChevronDown size={13} style={{ color: 'var(--hc-text-subtle)' }} />
                ) : (
                  <ChevronRight size={13} style={{ color: 'var(--hc-text-subtle)' }} />
                )}
                <span className="font-medium">{t('settings.appWindowMemory')}</span>
                <span className="text-[11px] tabular" style={{ color: 'var(--hc-text-subtle)' }}>
                  {t('settings.appCount', { count: rememberedCount })}
                </span>
              </button>
              <button
                type="button"
                disabled={rememberedCount === 0}
                onClick={onResetAppWindowSizes}
                className="ln-btn-sec px-3 py-1.5 text-xs flex items-center gap-1.5 shrink-0"
              >
                <Trash2 size={12} />
                <span>{t('common.reset')}</span>
              </button>
            </div>
            {appSizesOpen && (
              <div className="space-y-2 pt-1">
                {rememberedCount === 0 ? (
                  <div
                    className="ln-sub px-3 py-2 text-[11px]"
                    style={{ color: 'var(--hc-text-subtle)' }}
                  >
                    {t('settings.appWindowMemoryEmpty')}
                  </div>
                ) : (
                  <>
                    <div className="text-[11px]" style={{ color: 'var(--hc-text-subtle)' }}>
                      {t('settings.appWindowMemoryHint')}
                    </div>
                    <div
                      className="rounded-[6px] divide-y divide-[var(--hc-border)] overflow-hidden"
                      style={{ background: 'var(--hc-sub)', border: '1px solid var(--hc-border)' }}
                    >
                      {rememberedEntries.map(([pkg, [w, h]]) => {
                        const draft = sizeDrafts[pkg];
                        const wVal = draft ? draft[0] : String(w);
                        const hVal = draft ? draft[1] : String(h);
                        const dirty = draft !== undefined && (wVal !== String(w) || hVal !== String(h));
                        const friendlyName = appNameByPkg.get(pkg);
                        return (
                          <div
                            key={pkg}
                            className="px-3 py-2 flex items-center justify-between gap-3"
                          >
                            <div className="min-w-0 flex-1">
                              <div className="truncate font-medium text-[11.5px]">
                                {friendlyName || pkg}
                              </div>
                              {friendlyName && (
                                <div
                                  className="truncate font-mono text-[10.5px]"
                                  style={{ color: 'var(--hc-text-subtle)' }}
                                >
                                  {pkg}
                                </div>
                              )}
                            </div>
                            <div className="flex items-center gap-1.5 shrink-0">
                              <input
                                type="number"
                                min={320}
                                max={4096}
                                step={2}
                                aria-label={t('settings.width')}
                                value={wVal}
                                onChange={(e) =>
                                  setSizeDrafts((prev) => ({
                                    ...prev,
                                    [pkg]: [e.target.value, prev[pkg]?.[1] ?? String(h)],
                                  }))
                                }
                                onKeyDown={(e) => {
                                  if (e.key === 'Enter') commitAppSize(pkg, w, h);
                                  if (e.key === 'Escape') {
                                    setSizeDrafts((prev) => {
                                      const next = { ...prev };
                                      delete next[pkg];
                                      return next;
                                    });
                                  }
                                }}
                                className="ln-card w-16 px-1.5 py-1 text-[11px] font-mono tabular text-right outline-none"
                                style={{ color: 'var(--hc-text)' }}
                              />
                              <span
                                className="text-[11px]"
                                style={{ color: 'var(--hc-text-subtle)' }}
                              >
                                ×
                              </span>
                              <input
                                type="number"
                                min={320}
                                max={4096}
                                step={2}
                                aria-label={t('settings.height')}
                                value={hVal}
                                onChange={(e) =>
                                  setSizeDrafts((prev) => ({
                                    ...prev,
                                    [pkg]: [prev[pkg]?.[0] ?? String(w), e.target.value],
                                  }))
                                }
                                onKeyDown={(e) => {
                                  if (e.key === 'Enter') commitAppSize(pkg, w, h);
                                  if (e.key === 'Escape') {
                                    setSizeDrafts((prev) => {
                                      const next = { ...prev };
                                      delete next[pkg];
                                      return next;
                                    });
                                  }
                                }}
                                className="ln-card w-16 px-1.5 py-1 text-[11px] font-mono tabular text-right outline-none"
                                style={{ color: 'var(--hc-text)' }}
                              />
                              {dirty && (
                                <button
                                  type="button"
                                  onClick={() => commitAppSize(pkg, w, h)}
                                  className="ln-btn-primary px-1.5 py-1"
                                  title={t('settings.saveSize')}
                                >
                                  <Check size={12} />
                                </button>
                              )}
                              <button
                                type="button"
                                onClick={() => onSetAppWindowSize(pkg, null, null)}
                                className="ln-btn-sec px-1.5 py-1"
                                title={t('settings.removeAppSize')}
                              >
                                <Trash2 size={12} />
                              </button>
                            </div>
                          </div>
                        );
                      })}
                    </div>
                  </>
                )}
              </div>
            )}
          </div>
          <div className="p-3.5 flex items-center justify-between">
            <span className="font-medium">{t('settings.autostart')}</span>
            {autostart?.installed ? (
              <button
                type="button"
                disabled={autostartBusy}
                data-on={autostart.enabled}
                onClick={() => void toggleAutostart()}
                className="ln-switch"
              />
            ) : (
              <span className="text-[11px]" style={{ color: 'var(--hc-text-subtle)' }}>
                {t('settings.serviceNotInstalled')}
              </span>
            )}
          </div>
          <div className="p-3.5 flex items-center justify-between">
            <span className="font-medium">{t('settings.wizard')}</span>
            <button
              type="button"
              onClick={onRerunWizard}
              className="ln-btn-sec px-3 py-1.5 text-xs flex items-center gap-1.5"
            >
              <RotateCcw size={12} />
              <span>{t('settings.rerunWizard')}</span>
            </button>
          </div>
          <div className="p-3.5 space-y-2">
            <div className="flex items-center justify-between gap-3">
              <div>
                <div className="font-medium">{t('settings.versionCard')}</div>
                {versionInfo && (
                  <div
                    className="text-[11px] font-mono tabular mt-0.5"
                    style={{
                      color: versionInfo.version_mismatch
                        ? 'var(--hc-warning)'
                        : 'var(--hc-text-subtle)',
                    }}
                  >
                    {t('settings.versionSummary', {
                      ui: versionInfo.ui_version,
                      daemon: versionInfo.daemon_version
                        ? `v${versionInfo.daemon_version}`
                        : t('settings.daemonUnknown'),
                    })}
                  </div>
                )}
              </div>
              <div className="flex items-center gap-1.5 shrink-0">
                {versionInfo?.version_mismatch && (
                  <button
                    type="button"
                    disabled={restartingDaemon}
                    onClick={onRestartDaemon}
                    className="ln-btn-sec px-2.5 py-1.5 text-xs"
                  >
                    {restartingDaemon ? t('app.restartingDaemon') : t('app.restartDaemon')}
                  </button>
                )}
                <button
                  type="button"
                  disabled={updateChecking}
                  onClick={() => void handleCheckUpdate()}
                  className="ln-btn-sec px-3 py-1.5 text-xs flex items-center gap-1.5"
                >
                  <RefreshCw size={12} className={updateChecking ? 'animate-spin' : ''} />
                  <span>
                    {updateChecking ? t('settings.checkingUpdate') : t('settings.checkUpdate')}
                  </span>
                </button>
              </div>
            </div>
            {updateResult && (
              <div
                className="ln-sub px-3 py-2 flex items-center justify-between gap-3 text-[11px]"
                style={{
                  color: updateResult.has_update
                    ? 'var(--hc-text)'
                    : 'var(--hc-text-muted)',
                }}
              >
                <span>
                  {updateResult.has_update && updateResult.latest_version
                    ? t('settings.updateAvailable', { version: updateResult.latest_version })
                    : updateResult.latest_version
                      ? t('settings.upToDate', { version: updateResult.current_version })
                      : t('settings.noReleaseYet', { version: updateResult.current_version })}
                </span>
                {updateResult.has_update && (
                  <button
                    type="button"
                    onClick={() => void openUrl(updateResult.release_url)}
                    className="ln-btn-primary px-2.5 py-1 text-[11px] flex items-center gap-1 shrink-0"
                  >
                    <span>{t('settings.openRelease')}</span>
                    <ExternalLink size={11} />
                  </button>
                )}
              </div>
            )}
          </div>
        </div>
      </div>
    </section>
  );
}
