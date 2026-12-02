import { useEffect, useState } from 'react';
import {
  api,
  type AccountSummary,
  type FullEnvCheck,
  type QrLoginUiInfo,
  type ServiceRegion,
} from '../../lib/api';

interface UseOnboardingQrOptions {
  step: number;
  activeAccount: AccountSummary | null;
  envCheck: FullEnvCheck | null;
  envSettled: boolean;
  envLoading: boolean;
  profile: 'pc' | 'other-pc';
  setProfile: (profile: 'pc' | 'other-pc') => void;
  region: ServiceRegion;
  locale: string;
  onRunEnvCheck: () => Promise<void>;
  onError: (msg: string) => void;
  onAutoAdvance: () => void;
}

export function useOnboardingQr({
  step,
  activeAccount,
  envCheck,
  envSettled,
  envLoading,
  profile,
  setProfile,
  region,
  locale,
  onRunEnvCheck,
  onError,
  onAutoAdvance,
}: UseOnboardingQrOptions) {
  const [qr, setQr] = useState<QrLoginUiInfo | null>(null);
  const [qrRemaining, setQrRemaining] = useState(0);
  const [qrLoading, setQrLoading] = useState(false);
  const [qrTick, setQrTick] = useState(0);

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
    const timer = window.setInterval(() => setQrRemaining((s) => (s > 0 ? s - 1 : 0)), 1000);
    return () => window.clearInterval(timer);
  }, [step, qrRemaining]);

  // Auto-advance once QR login succeeds in step 2
  useEffect(() => {
    if (step === 2 && activeAccount && qr) {
      setQr(null);
      onAutoAdvance();
    }
  }, [step, activeAccount, qr, onAutoAdvance]);

  const refreshQr = () => {
    if (!envCheck && !envLoading) {
      void onRunEnvCheck();
    }
    setQrTick((tTick) => tTick + 1);
  };

  return { qr, qrRemaining, qrLoading, refreshQr };
}
