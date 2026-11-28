import { open as openDialog } from '@tauri-apps/plugin-dialog';
import { FolderOpen, Upload, X } from 'lucide-react';
import { formatBytes, type SessionSummary } from '../lib/api';
import { WindowControls } from '../components/WindowControls';
import { useI18n } from '../lib/i18n';

export interface TransferUiState {
  status: string;
  filename: string;
  transferred: number;
  total: number;
  fileIndex: number;
  fileCount: number;
  active: boolean;
}

interface FilesViewProps {
  session: SessionSummary;
  receivedDir: string;
  activeTransferIds: string[];
  transferState: TransferUiState | null;
  onSendFiles: (paths: string[]) => void;
  onCancelTransfers: () => void;
  onOpenReceivedDir: () => void;
  onChangeReceivedDir: (path: string) => void;
}

export function FilesView({
  session,
  receivedDir,
  activeTransferIds,
  transferState,
  onSendFiles,
  onCancelTransfers,
  onOpenReceivedDir,
  onChangeReceivedDir,
}: FilesViewProps) {
  const { t } = useI18n();
  const pickFiles = async () => {
    const picked = await openDialog({ multiple: true, directory: false });
    if (Array.isArray(picked) && picked.length > 0) {
      onSendFiles(picked);
    } else if (typeof picked === 'string') {
      onSendFiles([picked]);
    }
  };

  const pickDir = async () => {
    const picked = await openDialog({ directory: true, multiple: false });
    if (typeof picked === 'string') {
      onChangeReceivedDir(picked);
    }
  };

  const pct =
    transferState && transferState.total > 0
      ? Math.min(100, Math.round((transferState.transferred / transferState.total) * 100))
      : 0;

  return (
    <section className="ln-inset flex-1 flex flex-col min-w-0">
      <div
        data-tauri-drag-region
        className="h-[42px] px-5 flex items-center justify-between shrink-0"
        style={{ borderBottom: '1px solid var(--hc-border)' }}
      >
        <span className="text-[13px] font-medium tracking-[-0.015em]">{t('nav.files')}</span>
        <div className="flex items-center gap-2">
          <button
            type="button"
            onClick={onOpenReceivedDir}
            className="ln-btn-sec px-2.5 py-1 text-xs flex items-center gap-1.5"
          >
            <FolderOpen size={12} />
            <span>{t('common.openReceivedDir')}</span>
          </button>
          <WindowControls />
        </div>
      </div>

      <div className="p-6 flex-1 overflow-y-auto space-y-4">
        {/* Dropzone */}
        <button
          type="button"
          disabled={!session.connected}
          onClick={() => void pickFiles()}
          className="w-full py-12 rounded-[8px] flex flex-col items-center justify-center gap-2.5 transition disabled:opacity-45"
          style={{
            background: 'var(--hc-sub)',
            border: '1px dashed var(--hc-border-strong)',
          }}
        >
          <Upload size={18} style={{ color: 'var(--hc-text-muted)' }} />
          <span className="text-xs font-medium">
            {session.connected ? t('files.dropzone') : t('common.connectPhoneFirst')}
          </span>
        </button>

        {/* Progress Card */}
        {transferState && (
          <div className="ln-card p-4 space-y-2.5 text-xs">
            <div className="flex items-center justify-between gap-2">
              <div className="min-w-0">
                <div className="font-medium truncate">
                  {transferState.filename || transferState.status}
                </div>
                <div
                  className="text-[11px] font-mono tabular mt-0.5"
                  style={{ color: 'var(--hc-text-subtle)' }}
                >
                  {transferState.status}
                  {transferState.fileCount > 0
                    ? ` · ${transferState.fileIndex}/${transferState.fileCount}`
                    : ''}
                  {transferState.total > 0
                    ? ` · ${formatBytes(transferState.transferred)} / ${formatBytes(transferState.total)}`
                    : ''}
                </div>
              </div>
              {activeTransferIds.length > 0 && transferState.active && (
                <button
                  type="button"
                  onClick={onCancelTransfers}
                  className="ln-btn-sec px-2.5 py-1 text-xs flex items-center gap-1 shrink-0"
                >
                  <X size={12} />
                  <span>{t('common.cancel')}</span>
                </button>
              )}
            </div>

            {transferState.total > 0 && (
              <div
                className="w-full h-1.5 rounded-full overflow-hidden"
                style={{ background: 'var(--hc-sub)' }}
              >
                <div
                  className="h-full rounded-full transition-all duration-150"
                  style={{ width: `${pct}%`, background: 'var(--hc-primary)' }}
                />
              </div>
            )}
          </div>
        )}

        {/* Received Directory Bar */}
        <div className="ln-card px-4 py-3 flex items-center justify-between gap-3 text-xs">
          <div className="min-w-0">
            <div className="text-[11px]" style={{ color: 'var(--hc-text-subtle)' }}>
              {t('files.receivedDir')}
            </div>
            <div className="font-mono truncate mt-0.5">{receivedDir || '--'}</div>
          </div>
          <button
            type="button"
            onClick={() => void pickDir()}
            className="ln-btn-sec px-3 py-1.5 text-xs shrink-0"
          >
            {t('common.dirChange')}
          </button>
        </div>
      </div>
    </section>
  );
}
