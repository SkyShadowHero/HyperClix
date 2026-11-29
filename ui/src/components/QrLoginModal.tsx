import { useEffect, useState } from 'react';
import { RefreshCw, X } from 'lucide-react';
import {
  api,
  SERVICE_REGIONS,
  type QrLoginUiInfo,
  type ServiceRegion,
} from '../lib/api';
import { useI18n } from '../lib/i18n';
import { Select } from './Select';

interface QrLoginModalProps {
  open: boolean;
  onClose: () => void;
  onError: (msg: string) => void;
}

export function QrLoginModal({ open, onClose, onError }: QrLoginModalProps) {
  const { t, locale } = useI18n();
  const [profile, setProfile] = useState<'pc' | 'other-pc'>('pc');
  const [region, setRegion] = useState<ServiceRegion>('cn');
  const [canUsePc, setCanUsePc] = useState<boolean | null>(null);
  const [wifiNote, setWifiNote] = useState('');
  const [qr, setQr] = useState<QrLoginUiInfo | null>(null);
  const [remaining, setRemaining] = useState(0);
  const [loading, setLoading] = useState(false);

  const [refreshTick, setRefreshTick] = useState(0);

  useEffect(() => {
    if (!open) return;
    let stale = false;
    setCanUsePc(null);
    setWifiNote('');
    void api
      .checkEnvironment()
      .then((res) => {
        if (stale) return;
        const ok = res.daemon.wifi_concurrent_p2p_ok;
        setCanUsePc(ok);
        if (!ok) {
          setProfile('other-pc');
          setWifiNote(res.daemon.wifi_concurrency_detail);
        }
      })
      .catch(() => {
        if (!stale) setCanUsePc(true);
      });
    return () => {
      stale = true;
    };
  }, [open]);

  useEffect(() => {
    if (!open || canUsePc === null) return;
    const effective = canUsePc ? profile : 'other-pc';
    if (effective !== profile) {
      setProfile(effective);
      return;
    }
    let stale = false;
    setLoading(true);
    setQr(null);
    void api
      .beginQrLogin(effective, region, locale)
      .then((info) => {
        if (stale) return;
        setQr(info);
        setRemaining(info.expires_in_secs);
      })
      .catch((err) => {
        if (!stale) onError(String(err));
      })
      .finally(() => {
        if (!stale) setLoading(false);
      });
    return () => {
      stale = true;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open, profile, region, locale, refreshTick, canUsePc]);

  useEffect(() => {
    if (!open) {
      void api.cancelQrLogin().catch(() => {});
    }
  }, [open]);

  useEffect(() => {
    if (!open || remaining <= 0) return;
    const id = window.setInterval(() => {
      setRemaining((s) => (s > 0 ? s - 1 : 0));
    }, 1000);
    return () => window.clearInterval(id);
  }, [open, remaining]);

  if (!open) return null;

  const mins = String(Math.floor(remaining / 60)).padStart(2, '0');
  const secs = String(remaining % 60).padStart(2, '0');

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/55 backdrop-blur-[2px]">
      <div className="ln-popover w-[360px] p-5 flex flex-col gap-4">
        <div className="flex items-center justify-between">
          <span className="text-[13px] font-semibold tracking-[-0.02em]">
            {t('qr.title')}
          </span>
          <button
            type="button"
            onClick={() => {
              void api.cancelQrLogin();
              onClose();
            }}
            className="ln-icon-btn"
          >
            <X size={14} />
          </button>
        </div>

        <div
          className="inline-flex p-0.5 rounded-[6px] self-center"
          style={{ background: 'var(--hc-sub)', border: '1px solid var(--hc-border)' }}
        >
          <button
            type="button"
            disabled={canUsePc === false}
            onClick={() => canUsePc !== false && setProfile('pc')}
            className="px-3 py-1 rounded-[5px] text-xs font-medium transition disabled:opacity-40 disabled:cursor-not-allowed"
            style={{
              background: profile === 'pc' ? 'var(--hc-nav-active)' : 'transparent',
              color: profile === 'pc' ? 'var(--hc-text)' : 'var(--hc-text-muted)',
            }}
            title={
              canUsePc === false ? t('qr.pcUnsupportedHint') : t('qr.pcSupportedHint')
            }
          >
            PC (4)
          </button>
          <button
            type="button"
            onClick={() => setProfile('other-pc')}
            className="px-3 py-1 rounded-[5px] text-xs font-medium transition"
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

        {wifiNote && (
          <div
            className="px-3 py-2 rounded-[6px] text-[11px] text-center"
            style={{
              background: 'var(--hc-warning-bg)',
              color: 'var(--hc-warning)',
            }}
          >
            {wifiNote}
          </div>
        )}

        <div className="flex flex-col items-center gap-3 py-2">
          <div className="w-[184px] h-[184px] rounded-[10px] bg-white p-2.5 flex items-center justify-center shadow-sm">
            {loading ? (
              <RefreshCw size={20} className="animate-spin text-neutral-500" />
            ) : qr ? (
              <img
                src={qr.image_data_url}
                alt={t('qr.alt')}
                className="w-full h-full object-contain"
              />
            ) : (
              <span className="text-xs text-neutral-500">{t('qr.loadFailed')}</span>
            )}
          </div>

          <div className="flex items-center gap-2 text-xs font-mono tabular" style={{ color: 'var(--hc-text-muted)' }}>
            <span>
              {remaining > 0 ? t('qr.remaining', { mins, secs }) : t('qr.expired')}
            </span>
            <button
              type="button"
              onClick={() => setRefreshTick((tTick) => tTick + 1)}
              className="ln-btn-sec px-2 py-0.5 text-[11px]"
            >
              {t('common.refresh')}
            </button>
          </div>
        </div>
      </div>
    </div>
  );
}
