import { create } from 'zustand';
import { api, type LogEntryDto, type TransferEventDto } from '../lib/api';
import { translate } from '../lib/i18n';
import type { TransferUiState } from '../views/FilesView';

export interface ToastItem {
  id: number;
  kind: 'info' | 'error';
  text: string;
}

let toastSeq = 1;

interface LiveStore {
  logs: LogEntryDto[];
  logLevel: string;
  toasts: ToastItem[];
  activeTransferIds: string[];
  transferState: TransferUiState | null;

  pushLog: (level: 'info' | 'error', message: string) => void;
  appendLogs: (entries: LogEntryDto[]) => void;
  prependRecentLogs: (recentLogs: LogEntryDto[]) => void;
  clearLogs: () => void;
  setLogLevel: (level: string) => void;
  changeLogLevel: (level: string) => void;
  notify: (kind: 'info' | 'error', text: string) => void;
  addActiveTransferId: (id: string) => void;
  clearActiveTransferIds: () => void;
  handleTransferEvent: (ev: TransferEventDto) => void;
}

export const useLiveStore = create<LiveStore>((set, get) => ({
  logs: [],
  logLevel: 'info',
  toasts: [],
  activeTransferIds: [],
  transferState: null,

  pushLog: (level, message) => {
    const entry: LogEntryDto = {
      ts_ms: Date.now(),
      level: level === 'error' ? 'ERROR' : 'INFO',
      source: 'ui',
      target: 'app',
      message,
    };
    set((s) => ({ logs: [...s.logs, entry].slice(-2000) }));
  },

  appendLogs: (entries) => {
    if (entries.length === 0) return;
    set((s) => ({ logs: [...s.logs, ...entries].slice(-2000) }));
  },

  prependRecentLogs: (recentLogs) => {
    if (recentLogs.length === 0) return;
    set((s) => {
      const seen = new Set(recentLogs.map((e) => `${e.ts_ms}:${e.source}:${e.message}`));
      const tail = s.logs.filter((e) => !seen.has(`${e.ts_ms}:${e.source}:${e.message}`));
      return { logs: [...recentLogs, ...tail].slice(-2000) };
    });
  },

  clearLogs: () => set({ logs: [] }),
  setLogLevel: (logLevel) => set({ logLevel }),

  changeLogLevel: (lvl) => {
    void runAction(
      () => api.setLogLevel(lvl),
      (applied) => set({ logLevel: applied }),
    );
  },

  notify: (kind, text) => {
    get().pushLog(kind, text);
    const id = toastSeq++;
    set((s) => ({ toasts: [...s.toasts.slice(-2), { id, kind, text }] }));
    window.setTimeout(() => {
      set((s) => ({ toasts: s.toasts.filter((item) => item.id !== id) }));
    }, 4200);
  },

  addActiveTransferId: (id) =>
    set((s) => ({ activeTransferIds: [...s.activeTransferIds, id] })),

  clearActiveTransferIds: () => set({ activeTransferIds: [] }),

  handleTransferEvent: (ev) => {
    switch (ev.kind) {
      case 'preparing':
        set({
          transferState: {
            status: translate('app.transfer.preparing'),
            filename: '',
            transferred: 0,
            total: 0,
            fileIndex: 0,
            fileCount: 0,
            active: true,
          },
        });
        return;
      case 'waiting_for_phone':
        set((s) => ({
          transferState: {
            ...(s.transferState ?? {
              filename: '',
              transferred: 0,
              total: 0,
              fileIndex: 0,
              fileCount: 0,
            }),
            status: translate('app.transfer.waitingAccept'),
            active: true,
          },
        }));
        return;
      case 'progress':
        set({
          transferState: {
            status: translate('app.transfer.transferring'),
            filename: ev.filename,
            transferred: ev.transferred,
            total: ev.total,
            fileIndex: ev.file_index,
            fileCount: ev.file_count,
            active: true,
          },
        });
        return;
      case 'complete':
        set((s) => ({
          transferState: s.transferState
            ? {
                ...s.transferState,
                status: translate('app.transfer.completed'),
                transferred: s.transferState.total,
                active: false,
              }
            : null,
          activeTransferIds: [],
        }));
        get().notify('info', translate('app.toast.transferComplete'));
        return;
      case 'cancelled':
        set((s) => ({
          transferState: s.transferState
            ? { ...s.transferState, status: translate('app.transfer.cancelled'), active: false }
            : null,
          activeTransferIds: [],
        }));
        return;
      case 'failed':
        set((s) => ({
          transferState: s.transferState
            ? { ...s.transferState, status: ev.error, active: false }
            : null,
          activeTransferIds: [],
        }));
        get().notify('error', ev.error);
        return;
      case 'waiting_for_incoming':
      case 'offer':
      case 'file_complete':
        return;
    }
  },
}));

/** Execute an async UI command, forwarding any thrown error to the toast/log notifier. */
export async function runAction<T>(
  fn: () => Promise<T>,
  onOk?: (res: T) => void | Promise<void>,
): Promise<T | undefined> {
  try {
    const res = await fn();
    await onOk?.(res);
    return res;
  } catch (err) {
    useLiveStore.getState().notify('error', String(err));
    return undefined;
  }
}
