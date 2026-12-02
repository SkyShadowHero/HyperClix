import { useEffect, type Dispatch, type MutableRefObject, type SetStateAction } from 'react';
import { listen } from '@tauri-apps/api/event';
import { getCurrentWindow } from '@tauri-apps/api/window';
import {
  api,
  type AppConfig,
  type ClipboardHistoryEntry,
  type LogEntryDto,
  type PhoneAppUiDto,
  type RelayEventDto,
  type RelayStateDto,
  type SessionSummary,
} from '../lib/api';
import { translate } from '../lib/i18n';
import type { NavTab } from '../components/Sidebar';
import type { TransferUiState } from '../views/FilesView';

export const DEFAULT_SESSION: SessionSummary = {
  connected: false,
  state: 'disconnected',
  link_kind: null,
  local_ip: null,
  peer_ip: null,
  peer_port: null,
  peer_name: '',
  clipboard_enabled: false,
  relay_enabled: false,
};

export const DEFAULT_RELAY: RelayStateDto = {
  enabled: false,
  app: null,
  content: null,
  channel_id: null,
  link_kind: null,
};

interface UseDaemonEventsParams {
  sessionConnected: boolean;
  wasConnectedRef: MutableRefObject<boolean>;
  manualDisconnectRef: MutableRefObject<boolean>;
  configRef: MutableRefObject<AppConfig | null>;
  setSession: Dispatch<SetStateAction<SessionSummary>>;
  setApps: Dispatch<SetStateAction<PhoneAppUiDto[]>>;
  setRelayState: Dispatch<SetStateAction<RelayStateDto>>;
  setReconnectPrompt: Dispatch<SetStateAction<string | null>>;
  setLogs: Dispatch<SetStateAction<LogEntryDto[]>>;
  setQrModalOpen: Dispatch<SetStateAction<boolean>>;
  setClipboardHistory: Dispatch<SetStateAction<ClipboardHistoryEntry[]>>;
  setTransferState: Dispatch<SetStateAction<TransferUiState | null>>;
  setActiveTransferIds: Dispatch<SetStateAction<string[]>>;
  setConfig: Dispatch<SetStateAction<AppConfig | null>>;
  setActiveTab: Dispatch<SetStateAction<NavTab>>;
  notify: (kind: 'info' | 'error', text: string) => void;
  refreshAccounts: () => Promise<unknown>;
  handleOpenDesktop: () => Promise<void>;
}

function handleTransferPayload(
  rawPayload: string,
  setTransferState: Dispatch<SetStateAction<TransferUiState | null>>,
  setActiveTransferIds: Dispatch<SetStateAction<string[]>>,
  notify: (kind: 'info' | 'error', text: string) => void,
) {
  const ev = JSON.parse(rawPayload) as unknown;
  if (typeof ev === 'string') {
    if (ev === 'Preparing') {
      setTransferState({
        status: translate('app.transfer.preparing'),
        filename: '',
        transferred: 0,
        total: 0,
        fileIndex: 0,
        fileCount: 0,
        active: true,
      });
    } else if (ev === 'WaitingForPhone') {
      setTransferState((prev) => ({
        ...(prev ?? {
          filename: '',
          transferred: 0,
          total: 0,
          fileIndex: 0,
          fileCount: 0,
        }),
        status: translate('app.transfer.waitingAccept'),
        active: true,
      }));
    } else if (ev === 'Cancelled') {
      setTransferState((prev) =>
        prev ? { ...prev, status: translate('app.transfer.cancelled'), active: false } : null,
      );
      setActiveTransferIds([]);
    }
    return;
  }

  if (!ev || typeof ev !== 'object') return;
  const obj = ev as Record<string, unknown>;
  if ('Progress' in obj && typeof obj.Progress === 'object' && obj.Progress) {
    const p = obj.Progress as {
      filename: string;
      transferred: number;
      total: number;
      file_index: number;
      file_count: number;
    };
    setTransferState({
      status: translate('app.transfer.transferring'),
      filename: p.filename,
      transferred: p.transferred,
      total: p.total,
      fileIndex: p.file_index,
      fileCount: p.file_count,
      active: true,
    });
  } else if ('Complete' in obj) {
    setTransferState((prev) =>
      prev
        ? {
            ...prev,
            status: translate('app.transfer.completed'),
            transferred: prev.total,
            active: false,
          }
        : null,
    );
    setActiveTransferIds([]);
    notify('info', translate('app.toast.transferComplete'));
  } else if ('Failed' in obj) {
    const msg = String(obj.Failed);
    setTransferState((prev) => (prev ? { ...prev, status: msg, active: false } : null));
    setActiveTransferIds([]);
    notify('error', msg);
  }
}

export function useDaemonEvents({
  sessionConnected,
  wasConnectedRef,
  manualDisconnectRef,
  configRef,
  setSession,
  setApps,
  setRelayState,
  setReconnectPrompt,
  setLogs,
  setQrModalOpen,
  setClipboardHistory,
  setTransferState,
  setActiveTransferIds,
  setConfig,
  setActiveTab,
  notify,
  refreshAccounts,
  handleOpenDesktop,
}: UseDaemonEventsParams) {
  // Subscribe to all hyperclixd D-Bus events forwarded by Tauri
  useEffect(() => {
    const subs = [
      listen<string>('daemon://session-state', (e) => {
        try {
          const s = JSON.parse(e.payload) as SessionSummary;
          const dropped = wasConnectedRef.current && !s.connected;
          wasConnectedRef.current = s.connected;
          setSession(s);
          if (s.connected) {
            setReconnectPrompt(null);
          } else {
            setApps([]);
            setRelayState(DEFAULT_RELAY);
            if (dropped && !manualDisconnectRef.current && configRef.current?.last_device) {
              setReconnectPrompt(configRef.current.last_device.name || translate('common.phone'));
            }
            manualDisconnectRef.current = false;
          }
        } catch {
          // ignore
        }
      }),
      listen<LogEntryDto[]>('log://entries', (e) => {
        if (Array.isArray(e.payload) && e.payload.length > 0) {
          setLogs((prev) => [...prev, ...e.payload].slice(-2000));
        }
      }),
      listen<string>('daemon://error', (e) => {
        notify('error', e.payload);
      }),
      listen<{ ok: boolean; message: string }>('daemon://login-finished', (e) => {
        notify(
          e.payload.ok ? 'info' : 'error',
          e.payload.ok
            ? translate('app.toast.loginSucceeded', { account: e.payload.message })
            : e.payload.message,
        );
        if (e.payload.ok) {
          setQrModalOpen(false);
          void refreshAccounts();
        }
      }),
      listen<string>('daemon://clipboard-history', (e) => {
        try {
          const entry = JSON.parse(e.payload) as ClipboardHistoryEntry;
          setClipboardHistory((prev) => [entry, ...prev].slice(0, 30));
        } catch {
          // ignore
        }
      }),
      listen<string>('daemon://relay', (e) => {
        try {
          const ev = JSON.parse(e.payload) as RelayEventDto;
          if (ev.kind === 'app_changed') {
            setRelayState((prev) => ({ ...prev, enabled: true, app: ev.app }));
          } else if (ev.kind === 'content') {
            setRelayState((prev) => ({ ...prev, enabled: true, content: ev.content }));
          } else if (ev.kind === 'closed') {
            setRelayState(DEFAULT_RELAY);
          } else if (ev.kind === 'mirror_requested') {
            if (configRef.current?.auto_open_phone_mirror) {
              void api.openDesktopViewer().catch((err) => notify('error', String(err)));
            }
          } else if (ev.kind === 'attach_requested') {
            if (configRef.current?.auto_open_phone_mirror) {
              void api.attachScreenViewer().catch((err) => notify('error', String(err)));
            }
          } else if (ev.kind === 'error') {
            notify('error', ev.error);
          }
        } catch {
          // ignore
        }
      }),
      listen<string>('daemon://transfer', (e) => {
        try {
          handleTransferPayload(e.payload, setTransferState, setActiveTransferIds, notify);
        } catch {
          // ignore
        }
      }),
      listen<AppConfig>('config://updated', (e) => {
        setConfig(e.payload);
      }),
      listen<string>('daemon://ui-action', (e) => {
        if (e.payload === 'open_desktop') {
          void handleOpenDesktop();
        } else if (e.payload === 'send_files') {
          setActiveTab('files');
        }
      }),
    ];

    return () => {
      for (const p of subs) {
        void p.then((fn) => fn());
      }
    };
  }, [
    configRef,
    handleOpenDesktop,
    manualDisconnectRef,
    notify,
    refreshAccounts,
    setActiveTab,
    setActiveTransferIds,
    setApps,
    setClipboardHistory,
    setConfig,
    setLogs,
    setQrModalOpen,
    setReconnectPrompt,
    setRelayState,
    setSession,
    setTransferState,
    wasConnectedRef,
  ]);

  // Native file drag-and-drop on main window (sends files when connected)
  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | null = null;
    void getCurrentWindow()
      .onDragDropEvent((event) => {
        if (event.payload.type === 'drop' && event.payload.paths.length > 0 && sessionConnected) {
          void api
            .sendFiles(event.payload.paths)
            .then((tid) => setActiveTransferIds((prev) => [...prev, tid]))
            .catch((err) => notify('error', String(err)));
        }
      })
      .then((fn) => {
        if (disposed) {
          fn();
        } else {
          unlisten = fn;
        }
      });
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [notify, sessionConnected, setActiveTransferIds]);
}
