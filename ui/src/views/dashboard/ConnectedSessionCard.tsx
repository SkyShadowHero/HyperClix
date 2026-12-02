import { ArrowRight, Globe, Smartphone } from 'lucide-react';
import type { AccountSummary, RelayStateDto, SessionSummary } from '../../lib/api';
import { useI18n } from '../../lib/i18n';

interface ConnectedSessionCardProps {
  session: SessionSummary;
  activeAccount: AccountSummary | null;
  relayState: RelayStateDto;
  onOpenDesktop: () => void;
  onOpenRelay: () => void;
}

export function ConnectedSessionCard({
  session,
  activeAccount,
  relayState,
  onOpenDesktop,
  onOpenRelay,
}: ConnectedSessionCardProps) {
  const { t } = useI18n();

  const relayTarget =
    relayState.content && 'Browser' in relayState.content
      ? relayState.content.Browser.url
      : relayState.content && 'Office' in relayState.content
        ? relayState.content.Office.path || relayState.content.Office.url
        : relayState.content && 'Intent' in relayState.content
          ? relayState.content.Intent.uri
          : relayState.app?.name || null;

  return (
    <>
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
    </>
  );
}
