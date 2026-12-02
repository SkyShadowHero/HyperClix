import { Check, RefreshCw } from 'lucide-react';
import {
  SERVICE_REGIONS,
  type AccountSummary,
  type FullEnvCheck,
  type QrLoginUiInfo,
  type ServiceRegion,
} from '../../lib/api';
import { Select } from '../../components/Select';
import { useI18n } from '../../lib/i18n';

interface AccountStepProps {
  accounts: AccountSummary[];
  activeAccount: AccountSummary | null;
  profile: 'pc' | 'other-pc';
  onProfileChange: (profile: 'pc' | 'other-pc') => void;
  canUsePcProfile: boolean;
  region: ServiceRegion;
  onRegionChange: (region: ServiceRegion) => void;
  envCheck: FullEnvCheck | null;
  qr: QrLoginUiInfo | null;
  qrLoading: boolean;
  qrRemaining: number;
  onRefreshQr: () => void;
}

export function AccountStep({
  accounts,
  activeAccount,
  profile,
  onProfileChange,
  canUsePcProfile,
  region,
  onRegionChange,
  envCheck,
  qr,
  qrLoading,
  qrRemaining,
  onRefreshQr,
}: AccountStepProps) {
  const { t } = useI18n();
  const mins = String(Math.floor(qrRemaining / 60)).padStart(2, '0');
  const secs = String(qrRemaining % 60).padStart(2, '0');

  return (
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
              onClick={() => canUsePcProfile && onProfileChange('pc')}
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
              onClick={() => onProfileChange('other-pc')}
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
              onChange={(val) => onRegionChange(val as ServiceRegion)}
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
              onClick={onRefreshQr}
              className="ln-btn-sec px-2 py-0.5 text-[11px]"
            >
              {t('common.refresh')}
            </button>
          </div>
        </>
      )}
    </div>
  );
}
