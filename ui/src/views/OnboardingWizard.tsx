import { useCallback, useEffect, useState } from 'react';
import { ArrowRight } from 'lucide-react';
import {
  api,
  type AccountSummary,
  type AppConfig,
  type FullEnvCheck,
  type InterfaceDto,
  type ServiceRegion,
} from '../lib/api';
import { WindowControls } from '../components/WindowControls';
import { useI18n } from '../lib/i18n';
import { StepIndicator } from './onboarding/StepIndicator';
import { PreferencesStep } from './onboarding/PreferencesStep';
import { AccountStep } from './onboarding/AccountStep';
import { EnvCheckStep } from './onboarding/EnvCheckStep';
import { AutomationStep } from './onboarding/AutomationStep';
import { useOnboardingQr } from './onboarding/useOnboardingQr';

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
  const { t, locale } = useI18n();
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
  const [envCheck, setEnvCheck] = useState<FullEnvCheck | null>(null);
  const [envSettled, setEnvSettled] = useState(false);
  const [envLoading, setEnvLoading] = useState(false);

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
  const advanceToEnvCheck = useCallback(() => setStep(3), []);

  const { qr, qrRemaining, qrLoading, refreshQr } = useOnboardingQr({
    step,
    activeAccount,
    envCheck,
    envSettled,
    envLoading,
    profile,
    setProfile,
    region,
    locale,
    onRunEnvCheck: runEnvCheck,
    onError,
    onAutoAdvance: advanceToEnvCheck,
  });

  useEffect(() => {
    if (step === 3 && !envCheck && !envLoading) {
      void runEnvCheck();
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [step]);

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

  return (
    <div className="h-full w-full p-2 flex" style={{ background: 'var(--hc-shell)' }}>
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

        <StepIndicator
          step={step}
          onSelectStep={(num) => {
            if (step === 1 && num !== 1) void persistStep1();
            setStep(num);
          }}
        />

        {/* Body */}
        <div className="flex-1 px-10 py-6 max-w-[660px] w-full mx-auto flex flex-col justify-center">
          {step === 1 && (
            <PreferencesStep
              deviceName={deviceName}
              onDeviceNameChange={setDeviceName}
              receivedDir={receivedDir}
              onReceivedDirChange={setReceivedDir}
              lanIp={lanIp}
              onLanIpChange={setLanIp}
              interfaces={interfaces}
              wifiIface={wifiIface}
              onWifiIfaceChange={setWifiIface}
              wifiInterfaces={wifiInterfaces}
              theme={theme}
              onThemeChange={(val) => {
                setTheme(val);
                void onConfigChange({ ...config, theme: val });
              }}
              language={config.language}
              onLanguageChange={(val) => void onConfigChange({ ...config, language: val })}
            />
          )}

          {step === 2 && (
            <AccountStep
              accounts={accounts}
              activeAccount={activeAccount}
              profile={profile}
              onProfileChange={setProfile}
              canUsePcProfile={canUsePcProfile}
              region={region}
              onRegionChange={setRegion}
              envCheck={envCheck}
              qr={qr}
              qrLoading={qrLoading}
              qrRemaining={qrRemaining}
              onRefreshQr={refreshQr}
            />
          )}

          {step === 3 && (
            <EnvCheckStep
              envCheck={envCheck}
              envLoading={envLoading}
              onRecheck={() => void runEnvCheck()}
            />
          )}

          {step === 4 && <AutomationStep config={config} onConfigChange={onConfigChange} />}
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
