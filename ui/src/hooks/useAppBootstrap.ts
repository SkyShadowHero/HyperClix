import { useEffect, type Dispatch, type SetStateAction } from 'react';
import {
  api,
  type AccountSummary,
  type AppConfig,
  type AppVersionInfo,
  type InterfaceDto,
  type LogEntryDto,
} from '../lib/api';
import { applyTheme } from '../lib/theme';
import type { NavTab } from '../components/Sidebar';

interface UseAppBootstrapParams {
  config: AppConfig | null;
  activeTab: NavTab;
  sessionConnected: boolean;
  appsCount: number;
  appsLoading: boolean;
  setLanguagePref: (lang: string) => void;
  setDebugMode: Dispatch<SetStateAction<boolean>>;
  setConfig: Dispatch<SetStateAction<AppConfig | null>>;
  backgroundBlurSupported: boolean | null;
  setBackgroundBlurSupported: Dispatch<SetStateAction<boolean | null>>;
  setVersionInfo: Dispatch<SetStateAction<AppVersionInfo | null>>;
  setLogLevel: Dispatch<SetStateAction<string>>;
  setLogs: Dispatch<SetStateAction<LogEntryDto[]>>;
  setInterfaces: Dispatch<SetStateAction<InterfaceDto[]>>;
  setWifiInterfaces: Dispatch<SetStateAction<string[]>>;
  setSelectedWifi: Dispatch<SetStateAction<string>>;
  setSelectedLanIp: Dispatch<SetStateAction<string>>;
  setShowWizard: Dispatch<SetStateAction<boolean>>;
  setActiveTab: Dispatch<SetStateAction<NavTab>>;
  refreshAccounts: () => Promise<{ list: AccountSummary[]; current: AccountSummary | null }>;
  refreshLiveState: () => Promise<void>;
  handleRefreshApps: () => Promise<void>;
  notify: (kind: 'info' | 'error', text: string) => void;
}

export function useAppBootstrap({
  config,
  activeTab,
  sessionConnected,
  appsCount,
  appsLoading,
  setLanguagePref,
  setDebugMode,
  setConfig,
  backgroundBlurSupported,
  setBackgroundBlurSupported,
  setVersionInfo,
  setLogLevel,
  setLogs,
  setInterfaces,
  setWifiInterfaces,
  setSelectedWifi,
  setSelectedLanIp,
  setShowWizard,
  setActiveTab,
  refreshAccounts,
  refreshLiveState,
  handleRefreshApps,
  notify,
}: UseAppBootstrapParams) {
  // Sync theme and language preference
  useEffect(() => {
    if (!config) return;
    applyTheme(config.theme);
    setLanguagePref(config.language || 'auto');
    if (config.theme !== 'system') return;
    const mq = window.matchMedia('(prefers-color-scheme: light)');
    const onChange = () => applyTheme('system');
    mq.addEventListener('change', onChange);
    return () => mq.removeEventListener('change', onChange);
  }, [config, setLanguagePref]);

  // Probe Wayland support once so the Settings switch can disable itself instead
  // of pretending blur is available on X11 / XWayland.
  useEffect(() => {
    let cancelled = false;
    void api
      .backgroundBlurSupported()
      .then((supported) => {
        if (!cancelled) setBackgroundBlurSupported(supported);
      })
      .catch((err) => {
        if (!cancelled) setBackgroundBlurSupported(false);
        console.error('[ui] background blur support probe failed:', err);
      });
    return () => {
      cancelled = true;
    };
  }, [setBackgroundBlurSupported]);

  // Apply the Wayland background blur switch and the matching translucent shell.
  const backgroundBlur = config?.background_blur;
  useEffect(() => {
    if (backgroundBlur === undefined || backgroundBlurSupported === null) return;
    const enabled = backgroundBlur && backgroundBlurSupported;
    document.documentElement.dataset.backgroundBlur = String(enabled);
    void api.setBackgroundBlur(enabled).catch((err) => {
      document.documentElement.dataset.backgroundBlur = 'false';
      console.error('[ui] background blur unavailable:', err);
    });
  }, [backgroundBlur, backgroundBlurSupported]);

  // Bootstrap config + daemon state on mount
  useEffect(() => {
    let cancelled = false;
    const init = async () => {
      const [cfg, dbg] = await Promise.all([
        api.getConfig(),
        api.isDebugMode().catch(() => false),
      ]);
      if (cancelled) return;
      setDebugMode(dbg);
      setConfig(cfg);
      applyTheme(cfg.theme);
      setLanguagePref(cfg.language || 'auto');

      try {
        const [{ list }, ifaces, wifis, verInfo, recentLogs, currentLevel] = await Promise.all([
          refreshAccounts(),
          api.listInterfaces(),
          api.listWifiInterfaces(),
          api.appVersionInfo().catch(() => null),
          api.getRecentLogs().catch(() => [] as LogEntryDto[]),
          api.getLogLevel().catch(() => 'info'),
        ]);
        if (cancelled) return;
        if (verInfo) {
          setVersionInfo(verInfo);
        }
        setLogLevel(currentLevel);
        if (recentLogs.length > 0) {
          setLogs((prev) => {
            const seen = new Set(recentLogs.map((e) => `${e.ts_ms}:${e.source}:${e.message}`));
            const tail = prev.filter((e) => !seen.has(`${e.ts_ms}:${e.source}:${e.message}`));
            return [...recentLogs, ...tail].slice(-2000);
          });
        }
        setInterfaces(ifaces);
        setWifiInterfaces(wifis);
        setSelectedWifi(
          cfg.preferred_wifi_iface && wifis.includes(cfg.preferred_wifi_iface)
            ? cfg.preferred_wifi_iface
            : wifis[0] ?? '',
        );
        setSelectedLanIp(
          cfg.preferred_lan_ip && ifaces.some((i) => i.address === cfg.preferred_lan_ip)
            ? cfg.preferred_lan_ip
            : ifaces[0]?.address ?? '',
        );
        await refreshLiveState();
        if (!cfg.onboarding_completed && list.length === 0) {
          setShowWizard(true);
        }
        const pendingAction = await api.takePendingUiAction().catch(() => null);
        if (!cancelled && pendingAction) {
          if (pendingAction === 'open_desktop') {
            void api.openDesktopViewer().catch((err) => notify('error', String(err)));
          } else if (pendingAction === 'send_files') {
            setActiveTab('files');
          }
        }
      } catch (err) {
        if (!cancelled) notify('error', String(err));
      }
    };
    void init();
    return () => {
      cancelled = true;
    };
  }, [
    notify,
    refreshAccounts,
    refreshLiveState,
    setActiveTab,
    setConfig,
    setDebugMode,
    setInterfaces,
    setLanguagePref,
    setLogLevel,
    setLogs,
    setSelectedLanIp,
    setSelectedWifi,
    setShowWizard,
    setVersionInfo,
    setWifiInterfaces,
  ]);

  // Auto-load phone apps when switching to Apps tab
  useEffect(() => {
    if (activeTab === 'apps' && sessionConnected && appsCount === 0 && !appsLoading) {
      void handleRefreshApps();
    }
  }, [activeTab, appsCount, appsLoading, handleRefreshApps, sessionConnected]);
}
