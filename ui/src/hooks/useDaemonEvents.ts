import { useEffect, type Dispatch, type MutableRefObject, type SetStateAction } from 'react';
import { listen } from '@tauri-apps/api/event';
import { getCurrentWindow } from '@tauri-apps/api/window';
import {
  api,
  type AppConfig,
  type ClipboardHistoryEntry,
  type LogEntryDto,
  type LoginFinishedPayload,
  type PhoneAppUiDto,
  type RelayEventDto,
  type RelayStateDto,
  type SessionSummary,
  type TransferEventDto,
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

function handleTransferEvent(
  ev: TransferEventDto,
  setTransferState: Dispatch<SetStateAction<TransferUiState | null>>,
  setActiveTransferIds: Dispatch<SetStateAction<string[]>>,
  notify: (kind: 'info' | 'error', text: string) => void,
) {
  switch (ev.kind) {
    case 'preparing':
      setTransferState({
        status: translate('app.transfer.preparing'),
        filename: '',
        transferred: 0,
        total: 0,
        fileIndex: 0,
        fileCount: 0,
        active: true,
      });
      return;
    case 'waiting_for_phone':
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
      return;
    case 'progress':
      setTransferState({
        status: translate('app.transfer.transferring'),
        filename: ev.filename,
        transferred: ev.transferred,
        total: ev.total,
        fileIndex: ev.file_index,
        fileCount: ev.file_count,
        active: true,
      });
      return;
    case 'complete':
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
      return;
    case 'cancelled':
      setTransferState((prev) =>
        prev ? { ...prev, status: translate('app.transfer.cancelled'), active: false } : null,
      );
      setActiveTransferIds([]);
      return;
    case 'failed':
      setTransferState((prev) => (prev ? { ...prev, status: ev.error, active: false } : null));
      setActiveTransferIds([]);
      notify('error', ev.error);
      return;
    case 'waiting_for_incoming':
    case 'offer':
    case 'file_complete':
      return;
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
      listen<SessionSummary>('daemon://session-state', (e) => {
        const s = e.payload;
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
      }),
      listen<LogEntryDto[]>('log://entries', (e) => {
        if (Array.isArray(e.payload) && e.payload.length > 0) {
          setLogs((prev) => [...prev, ...e.payload].slice(-2000));
        }
      }),
      listen<string>('daemon://error', (e) => {
        notify('error', e.payload);
      }),
      listen<LoginFinishedPayload>('daemon://login-finished', (e) => {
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
      listen<ClipboardHistoryEntry>('daemon://clipboard-history', (e) => {
        setClipboardHistory((prev) => [e.payload, ...prev].slice(0, 30));
      }),
      listen<RelayEventDto>('daemon://relay', (e) => {
        const ev = e.payload;
        switch (ev.kind) {
          case 'app_changed':
            setRelayState((prev) => ({ ...prev, enabled: true, app: ev.app }));
            break;
          case 'content':
            setRelayState((prev) => ({ ...prev, enabled: true, content: ev.content }));
            break;
          case 'closed':
            setRelayState(DEFAULT_RELAY);
            break;
          case 'mirror_requested':
            if (configRef.current?.auto_open_phone_mirror) {
              void api.openDesktopViewer().catch((err) => notify('error', String(err)));
            }
            break;
          case 'attach_requested':
            if (configRef.current?.auto_open_phone_mirror) {
              void api.attachScreenViewer().catch((err) => notify('error', String(err)));
            }
            break;
          case 'error':
            notify('error', ev.error);
            break;
        }
      }),
      listen<TransferEventDto>('daemon://transfer', (e) => {
        handleTransferEvent(e.payload, setTransferState, setActiveTransferIds, notify);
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
