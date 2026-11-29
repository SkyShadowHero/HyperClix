import { useEffect, useState } from 'react';
import { open as openDialog } from '@tauri-apps/plugin-dialog';
import { ArrowRight, Check, FolderOpen, RefreshCw, X } from 'lucide-react';
import {
  api,
  SERVICE_REGIONS,
  type AccountSummary,
  type AppConfig,
  type FullEnvCheck,
  type InterfaceDto,
  type QrLoginUiInfo,
  type ServiceRegion,
} from '../lib/api';
import { Select } from '../components/Select';
import { WindowControls } from '../components/WindowControls';
import { useI18n } from '../lib/i18n';

interface OnboardingWizardProps {
  config: AppConfig;
  accounts: AccountSummary[];
  activeAccount: AccountSummary | null;
  interfaces: InterfaceDto[];
  wifiInterfaces: string[];
  onConfigChange: (next: AppConfig) => Promise<void>;
  onComplete: () => Promise<void>;
  onError: (msg: string) => void;
}

const STEP_KEYS = ['wizard.step1', 'wizard.step2', 'wizard.step3', 'wizard.step4'] as const;

export function OnboardingWizard({
  config,
  accounts,
  activeAccount,
  interfaces,
  wifiInterfaces,
  onConfigChange,
  onComplete,
  onError,
}: OnboardingWizardProps) {
  const { t, locale, availableLocales } = useI18n();
  const [step, setStep] = useState(1);
  const [deviceName, setDeviceName] = useState(config.device_name);
  const [receivedDir, setReceivedDir] = useState(config.received_dir);
  const [theme, setTheme] = useState<AppConfig['theme']>(config.theme);
  const [lanIp, setLanIp] = useState(
    config.preferred_lan_ip && interfaces.some((i) => i.address === config.preferred_lan_ip)
      ? config.preferred_lan_ip
      : interfaces[0]?.address ?? '',
  );
  const [wifiIface, setWifiIface] = useState(
    config.preferred_wifi_iface && wifiInterfaces.includes(config.preferred_wifi_iface)
      ? config.preferred_wifi_iface
      : wifiInterfaces[0] ?? '',
  );
  const [profile, setProfile] = useState<'pc' | 'other-pc'>('pc');
  const [region, setRegion] = useState<ServiceRegion>('cn');
  const [qr, setQr] = useState<QrLoginUiInfo | null>(null);
  const [qrRemaining, setQrRemaining] = useState(0);
  const [qrLoading, setQrLoading] = useState(false);
  const [envCheck, setEnvCheck] = useState<FullEnvCheck | null>(null);
  const [envSettled, setEnvSettled] = useState(false);
  const [envLoading, setEnvLoading] = useState(false);

  const [qrTick, setQrTick] = useState(0);

  const runEnvCheck = async () => {
    setEnvLoading(true);
    try {
      const res = await api.checkEnvironment();
      setEnvCheck(res);
      if (!res.daemon.wifi_concurrent_p2p_ok) {
        setProfile('other-pc');
      }
    } catch (err) {
      onError(String(err));
    } finally {
      setEnvLoading(false);
      setEnvSettled(true);
    }
  };

  useEffect(() => {
    if (!config.received_dir) {
      void api.getReceivedDir().then(setReceivedDir).catch(() => {});
    }
    // Probe hardware Wi-Fi concurrency immediately on wizard open so Step 2 picks the safe profile.
    void runEnvCheck();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const canUsePcProfile = envCheck ? envCheck.daemon.wifi_concurrent_p2p_ok : true;

  useEffect(() => {
    if (step !== 2 || activeAccount || !envSettled) return;
    const effectiveProfile =
      envCheck && !envCheck.daemon.wifi_concurrent_p2p_ok ? 'other-pc' : profile;
    if (effectiveProfile !== profile) {
      setProfile(effectiveProfile);
      return;
    }
    let stale = false;
    setQrLoading(true);
    setQr(null);
    void api
      .beginQrLogin(effectiveProfile, region, locale)
      .then((info) => {
        if (stale) return;
        setQr(info);
        setQrRemaining(info.expires_in_secs);
      })
      .catch((err) => {
        if (!stale) onError(String(err));
      })
      .finally(() => {
        if (!stale) setQrLoading(false);
      });
    return () => {
      stale = true;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [step, profile, region, locale, qrTick, Boolean(activeAccount), envSettled, Boolean(envCheck)]);

  useEffect(() => {
    if (step !== 2) {
      void api.cancelQrLogin().catch(() => {});
    }
  }, [step]);

  useEffect(() => {
    if (step !== 2 || qrRemaining <= 0) return;
    const t = window.setInterval(() => setQrRemaining((s) => (s > 0 ? s - 1 : 0)), 1000);
    return () => window.clearInterval(t);
  }, [step, qrRemaining]);

  useEffect(() => {
    if (step === 3 && !envCheck && !envLoading) {
      void runEnvCheck();
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [step]);

  // Auto-advance once QR login succeeds in step 2
  useEffect(() => {
    if (step === 2 && activeAccount && qr) {
      setQr(null);
      setStep(3);
    }
  }, [step, activeAccount, qr]);

  const pickDirectory = async () => {
    const selected = await openDialog({ directory: true, multiple: false });
    if (typeof selected === 'string') {
      setReceivedDir(selected);
    }
  };

  useEffect(() => {
    if (!lanIp && interfaces.length > 0) {
      setLanIp(interfaces[0].address);
    }
  }, [interfaces, lanIp]);

  useEffect(() => {
    if (!wifiIface && wifiInterfaces.length > 0) {
      setWifiIface(wifiInterfaces[0]);
    }
  }, [wifiIface, wifiInterfaces]);

  const persistStep1 = async () => {
    await onConfigChange({
      ...config,
      device_name: deviceName.trim() || 'Linux PC',
      received_dir: receivedDir.trim(),
      preferred_lan_ip: lanIp,
      preferred_wifi_iface: wifiIface,
      theme,
    });
  };

  const handleNext = async () => {
    if (step === 1) {
      await persistStep1();
    }
    if (step < 4) {
      setStep(step + 1);
    } else {
      await onComplete();
    }
  };

  const mins = String(Math.floor(qrRemaining / 60)).padStart(2, '0');
  const secs = String(qrRemaining % 60).padStart(2, '0');

  return (
    <div
      className="h-full w-full p-2 flex"
      style={{ background: 'var(--hc-shell)' }}
    >
      <div className="ln-inset !m-0 flex-1 flex flex-col">
        {/* Titlebar */}
        <div
          data-tauri-drag-region
          className="h-[42px] px-5 flex items-center justify-between shrink-0"
          style={{ borderBottom: '1px solid var(--hc-border)' }}
        >
          <span className="text-[13px] font-semibold tracking-[-0.02em]">HyperClix</span>
          <WindowControls />
        </div>

        {/* Step Indicator */}
        <div className="px-10 pt-6 pb-2 flex items-center justify-between gap-2 max-w-[660px] w-full mx-auto">
          {STEP_KEYS.map((key, idx) => {
            const label = t(key);
            const num = idx + 1;
            const done = num < step;
            const active = num === step;
            return (
              <div key={key} className="flex items-center gap-2 flex-1 last:flex-none">
                <button
                  type="button"
                  onClick={() => {
                    if (step === 1 && num !== 1) void persistStep1();
                    setStep(num);
                  }}
                  className="flex items-center gap-1.5 text-xs shrink-0"
                >
                  <span
                    className="w-5 h-5 rounded-full flex items-center justify-center text-[11px] font-medium tabular"
                    style={{
                      background: active
                        ? 'var(--hc-primary)'
                        : done
                          ? 'var(--hc-success-bg)'
                          : 'var(--hc-sub)',
                      color: active
                        ? '#ffffff'
                        : done
                          ? 'var(--hc-success)'
                          : 'var(--hc-text-muted)',
                    }}
                  >
                    {done ? <Check size={11} strokeWidth={2.5} /> : num}
                  </span>
                  <span
                    style={{
                      color: active ? 'var(--hc-text)' : 'var(--hc-text-muted)',
                      fontWeight: active ? 510 : 400,
                    }}
                  >
                    {label}
                  </span>
                </button>
                {idx < STEP_KEYS.length - 1 && (
                  <div className="flex-1 h-px" style={{ background: 'var(--hc-border)' }} />
                )}
              </div>
            );
          })}
        </div>

        {/* Body */}
        <div className="flex-1 px-10 py-6 max-w-[660px] w-full mx-auto flex flex-col justify-center">
          {step === 1 && (
            <div className="space-y-3.5 text-xs">
              <div className="grid grid-cols-2 gap-3">
                <div className="ln-card p-3.5">
                  <label
                    className="block text-[11px] mb-1.5"
                    style={{ color: 'var(--hc-text-subtle)' }}
                  >
                    {t('settings.deviceName')}
                  </label>
                  <input
                    value={deviceName}
                    onChange={(e) => setDeviceName(e.target.value)}
                    placeholder="Linux PC"
                    className="ln-sub w-full px-2.5 py-1.5 text-xs outline-none"
                    style={{ color: 'var(--hc-text)' }}
                  />
                </div>

                <div className="ln-card p-3.5">
                  <label
                    className="block text-[11px] mb-1.5"
                    style={{ color: 'var(--hc-text-subtle)' }}
                  >
                    {t('settings.receivedDir')}
                  </label>
                  <div className="flex items-center gap-1.5">
                    <input
                      value={receivedDir}
                      onChange={(e) => setReceivedDir(e.target.value)}
                      className="ln-sub flex-1 px-2.5 py-1.5 text-xs font-mono outline-none min-w-0"
                      style={{ color: 'var(--hc-text)' }}
                    />
                    <button
                      type="button"
                      onClick={() => void pickDirectory()}
                      className="ln-btn-sec px-2 py-1.5"
                      title={t('common.chooseDir')}
                    >
                      <FolderOpen size={13} />
                    </button>
                  </div>
                </div>
              </div>

              <div className="grid grid-cols-2 gap-3">
                <div className="ln-card p-3.5">
                  <label
                    className="block text-[11px] mb-1.5"
                    style={{ color: 'var(--hc-text-subtle)' }}
                  >
                    {t('settings.lanNic')}
                  </label>
                  <Select
                    mono
                    className="w-full"
                    value={lanIp}
                    onChange={setLanIp}
                    placeholder={t('wizard.noLanDetected')}
                    options={interfaces.map((iface) => ({
                      value: iface.address,
                      label: `${iface.name} · ${iface.address}`,
                    }))}
                  />
                </div>

                <div className="ln-card p-3.5">
                  <label
                    className="block text-[11px] mb-1.5"
                    style={{ color: 'var(--hc-text-subtle)' }}
                  >
                    {t('settings.wifiNic')}
                  </label>
                  <Select
                    mono
                    className="w-full"
                    value={wifiIface}
                    onChange={setWifiIface}
                    placeholder={t('wizard.noWifiDetected')}
                    options={wifiInterfaces.map((iface) => ({ value: iface, label: iface }))}
                  />
                </div>
              </div>

              <div className="grid grid-cols-2 gap-3">
                <div className="ln-card p-3.5 flex items-center justify-between gap-2">
                  <span className="font-medium shrink-0">{t('settings.theme')}</span>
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
                        onClick={() => {
                          setTheme(val);
                          void onConfigChange({ ...config, theme: val });
                        }}
                        className="px-2 py-1 rounded-[5px] text-[11px] font-medium transition"
                        style={{
                          background: theme === val ? 'var(--hc-nav-active)' : 'transparent',
                          color: theme === val ? 'var(--hc-text)' : 'var(--hc-text-muted)',
                        }}
                      >
                        {label}
                      </button>
                    ))}
                  </div>
                </div>

                <div className="ln-card p-3.5 flex items-center justify-between gap-2">
                  <span className="font-medium shrink-0">{t('settings.language')}</span>
                  <Select
                    size="sm"
                    menuAlign="right"
                    value={config.language || 'auto'}
                    onChange={(val) => void onConfigChange({ ...config, language: val })}
                    options={[
                      { value: 'auto', label: t('settings.languageAuto') },
                      ...availableLocales.map((loc) => ({ value: loc.code, label: loc.name })),
                    ]}
                  />
                </div>
              </div>
            </div>
          )}

          {step === 2 && (
            <div className="flex flex-col items-center gap-4 text-xs">
              {activeAccount ? (
                <div className="ln-card p-5 w-full max-w-sm flex flex-col items-center gap-3 text-center">
                  <span
                    className="w-8 h-8 rounded-full flex items-center justify-center"
                    style={{
                      background: 'var(--hc-success-bg)',
                      color: 'var(--hc-success)',
                    }}
                  >
                    <Check size={15} />
                  </span>
                  <div className="text-[13px] font-medium">
                    {t('wizard.accountLoaded', {
                      name: activeAccount.label || activeAccount.user_id,
                    })}
                  </div>
                  <div
                    className="text-[11px] font-mono"
                    style={{ color: 'var(--hc-text-muted)' }}
                  >
                    {activeAccount.device_type === 4
                      ? 'PC (4)'
                      : `OTHER_PC (${activeAccount.device_type})`}
                    {accounts.length > 1
                      ? ` · ${t('wizard.profileCount', { count: accounts.length })}`
                      : ''}
                  </div>
                </div>
              ) : (
                <>
                  <div
                    className="inline-flex gap-1 p-0.5 rounded-[6px]"
                    style={{ background: 'var(--hc-sub)', border: '1px solid var(--hc-border)' }}
                  >
                    <button
                      type="button"
                      disabled={!canUsePcProfile}
                      onClick={() => canUsePcProfile && setProfile('pc')}
                      className="px-3 py-1 rounded-[5px] text-xs font-medium disabled:opacity-40 disabled:cursor-not-allowed"
                      style={{
                        background: profile === 'pc' ? 'var(--hc-nav-active)' : 'transparent',
                        color: profile === 'pc' ? 'var(--hc-text)' : 'var(--hc-text-muted)',
                      }}
                      title={
                        canUsePcProfile
                          ? t('qr.pcSupportedHint')
                          : t('wizard.pcSingleManagedHint')
                      }
                    >
                      PC (4)
                    </button>
                    <button
                      type="button"
                      onClick={() => setProfile('other-pc')}
                      className="px-3 py-1 rounded-[5px] text-xs font-medium"
                      style={{
                        background: profile === 'other-pc' ? 'var(--hc-nav-active)' : 'transparent',
                        color: profile === 'other-pc' ? 'var(--hc-text)' : 'var(--hc-text-muted)',
                      }}
                    >
                      OTHER_PC (21)
                    </button>
                  </div>

                  <div className="flex items-center justify-center gap-2">
                    <span className="text-[11px]" style={{ color: 'var(--hc-text-muted)' }}>
                      {t('qr.region')}
                    </span>
                    <Select
                      size="sm"
                      value={region}
                      options={SERVICE_REGIONS.map((code) => ({
                        value: code,
                        label: t(`region.${code}`),
                      }))}
                      onChange={(val) => setRegion(val as ServiceRegion)}
                      className="w-[180px]"
                    />
                  </div>

                  {envCheck && !envCheck.daemon.wifi_concurrent_p2p_ok && (
                    <div
                      className="max-w-md px-3 py-2 rounded-[6px] text-[11px] text-center"
                      style={{
                        background: 'var(--hc-warning-bg)',
                        color: 'var(--hc-warning)',
                      }}
                    >
                      {envCheck.daemon.wifi_concurrency_detail}
                    </div>
                  )}

                  <div className="w-[172px] h-[172px] rounded-[10px] bg-white p-2.5 flex items-center justify-center shadow-sm">
                    {qrLoading ? (
                      <RefreshCw size={20} className="animate-spin text-neutral-500" />
                    ) : qr ? (
                      <img
                        src={qr.image_data_url}
                        alt={t('qr.alt')}
                        className="w-full h-full object-contain"
                      />
                    ) : (
                      <span className="text-neutral-500">{t('qr.loadFailed')}</span>
                    )}
                  </div>

                  <div
                    className="flex items-center gap-2 font-mono tabular text-[11px]"
                    style={{ color: 'var(--hc-text-muted)' }}
                  >
                    <span>
                      {qrRemaining > 0 ? t('qr.remaining', { mins, secs }) : t('qr.expired')}
                    </span>
                    <button
                      type="button"
                      onClick={() => {
                        if (!envCheck && !envLoading) {
                          void runEnvCheck();
                        }
                        setQrTick((tTick) => tTick + 1);
                      }}
                      className="ln-btn-sec px-2 py-0.5 text-[11px]"
                    >
                      {t('common.refresh')}
                    </button>
                  </div>
                </>
              )}
            </div>
          )}

          {step === 3 && (
            <div className="space-y-2.5 text-xs">
              <div className="flex items-center justify-between mb-1">
                <span className="font-medium">{t('wizard.envTitle')}</span>
                <button
                  type="button"
                  onClick={() => void runEnvCheck()}
                  disabled={envLoading}
                  className="ln-btn-sec px-2.5 py-1 text-[11px] flex items-center gap-1.5"
                >
                  <RefreshCw size={11} className={envLoading ? 'animate-spin' : ''} />
                  <span>{t('wizard.recheck')}</span>
                </button>
              </div>

              {envCheck ? (
                [
                  {
                    label: t('wizard.envDaemon'),
                    detail: t('wizard.envDaemonOnline'),
                    ok: envCheck.daemon.daemon_ok,
                  },
                  {
                    label: t('wizard.envBluetooth'),
                    detail: envCheck.daemon.bluetooth_ok
                      ? t('wizard.envBluetoothOnline')
                      : envCheck.daemon.bluetooth_detail,
                    ok: envCheck.daemon.bluetooth_ok,
                  },
                  {
                    label: t('wizard.envWifiP2p'),
                    detail: envCheck.daemon.wifi_concurrency_detail,
                    ok: envCheck.daemon.wifi_concurrent_p2p_ok,
                  },
                  {
                    label: t('wizard.envClipboard'),
                    detail: envCheck.daemon.wayland_clipboard_ok
                      ? t('wizard.envClipboardAvailable', {
                          backend: envCheck.daemon.wayland_clipboard_detail,
                        })
                      : envCheck.daemon.wayland_clipboard_detail,
                    ok: envCheck.daemon.wayland_clipboard_ok,
                  },
                  {
                    label: t('wizard.envVaapi'),
                    detail: envCheck.vaapi_detail || t('wizard.envVaapiFallback'),
                    ok: envCheck.vaapi_ok,
                  },
                ].map((row) => (
                  <div
                    key={row.label}
                    className="ln-card px-3.5 py-2.5 flex items-center justify-between"
                  >
                    <div>
                      <div className="font-medium">{row.label}</div>
                      <div
                        className="text-[11px] font-mono mt-0.5"
                        style={{ color: 'var(--hc-text-subtle)' }}
                      >
                        {row.detail}
                      </div>
                    </div>
                    <span
                      className="w-5 h-5 rounded-full flex items-center justify-center shrink-0"
                      style={{
                        background: row.ok ? 'var(--hc-success-bg)' : 'var(--hc-warning-bg)',
                        color: row.ok ? 'var(--hc-success)' : 'var(--hc-warning)',
                      }}
                    >
                      {row.ok ? <Check size={12} strokeWidth={2.5} /> : <X size={12} />}
                    </span>
                  </div>
                ))
              ) : (
                <div className="ln-card p-6 flex items-center justify-center gap-2" style={{ color: 'var(--hc-text-muted)' }}>
                  <RefreshCw size={14} className="animate-spin" />
                  <span>{t('wizard.checking')}</span>
                </div>
              )}
            </div>
          )}

          {step === 4 && (
            <div className="space-y-3 text-xs">
              <div className="ln-card p-3.5 flex items-center justify-between">
                <span className="font-medium">{t('settings.autoRelay')}</span>
                <button
                  type="button"
                  data-on={config.auto_enable_relay}
                  onClick={() =>
                    void onConfigChange({
                      ...config,
                      auto_enable_relay: !config.auto_enable_relay,
                    })
                  }
                  className="ln-switch"
                />
              </div>
              <div className="ln-card p-3.5 flex items-center justify-between">
                <span className="font-medium">{t('settings.autoClipboard')}</span>
                <button
                  type="button"
                  data-on={config.auto_enable_clipboard}
                  onClick={() =>
                    void onConfigChange({
                      ...config,
                      auto_enable_clipboard: !config.auto_enable_clipboard,
                    })
                  }
                  className="ln-switch"
                />
              </div>
              <div className="ln-card p-3.5 flex items-center justify-between">
                <span className="font-medium">{t('settings.autoMirror')}</span>
                <button
                  type="button"
                  data-on={config.auto_open_phone_mirror}
                  onClick={() =>
                    void onConfigChange({
                      ...config,
                      auto_open_phone_mirror: !config.auto_open_phone_mirror,
                    })
                  }
                  className="ln-switch"
                />
              </div>
            </div>
          )}
        </div>

        {/* Footer */}
        <div
          className="px-6 py-3 flex items-center justify-between shrink-0"
          style={{ borderTop: '1px solid var(--hc-border)' }}
        >
          <button
            type="button"
            onClick={() => (step > 1 ? setStep(step - 1) : void onComplete())}
            className="ln-btn-sec px-3.5 py-1.5 text-xs"
          >
            {step > 1 ? t('wizard.prev') : t('wizard.skip')}
          </button>

          <button
            type="button"
            onClick={() => void handleNext()}
            className="ln-btn-primary px-4 py-1.5 text-xs flex items-center gap-1.5"
          >
            <span>{step < 4 ? t('wizard.next') : t('wizard.finish')}</span>
            <ArrowRight size={13} />
          </button>
        </div>
      </div>
    </div>
  );
}
