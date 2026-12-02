import { ArrowRight, Bluetooth, RefreshCw, Smartphone, Wifi, X } from 'lucide-react';
import type { DiscoveredDevice } from '../../lib/deviceDiscovery';
import { useI18n } from '../../lib/i18n';

interface NearbyDiscoveryCardProps {
  discovered: DiscoveredDevice[];
  scanning: boolean;
  connecting: boolean;
  hasActiveAccount: boolean;
  debugMode: boolean;
  isPcProfile: boolean;
  selectedWifi: string;
  onScan: () => void;
  onCancelConnect: () => void;
  onConnectDevice: (dev: DiscoveredDevice) => void;
  onConnectBleLan: (address: string, name?: string) => void;
  onConnectBleP2p: (address: string, name?: string) => void;
}

export function NearbyDiscoveryCard({
  discovered,
  scanning,
  connecting,
  hasActiveAccount,
  debugMode,
  isPcProfile,
  selectedWifi,
  onScan,
  onCancelConnect,
  onConnectDevice,
  onConnectBleLan,
  onConnectBleP2p,
}: NearbyDiscoveryCardProps) {
  const { t } = useI18n();

  return (
    <>
      {/* Radar Bar */}
      <div className="ln-card p-4 flex items-center justify-between gap-4">
        <div className="flex items-center gap-3.5">
          <div className="relative w-10 h-10 flex items-center justify-center shrink-0">
            {(scanning || connecting) && (
              <>
                <span
                  className="radar-ring absolute inset-0 rounded-full"
                  style={{ border: '1.5px solid var(--hc-primary)' }}
                />
                <span
                  className="radar-ring-delay absolute inset-0 rounded-full"
                  style={{ border: '1.5px solid var(--hc-primary)' }}
                />
              </>
            )}
            <div
              className="w-8 h-8 rounded-full flex items-center justify-center relative z-10"
              style={{
                background: 'var(--hc-sub)',
                border: '1px solid var(--hc-border-strong)',
                color: 'var(--hc-primary)',
              }}
            >
              <Bluetooth size={14} />
            </div>
          </div>
          <div className="text-[13px] font-medium">
            {connecting
              ? t('dashboard.connecting')
              : scanning
                ? t('dashboard.scanning')
                : t('dashboard.nearbyDevices', { count: discovered.length })}
          </div>
        </div>

        {connecting ? (
          <button
            type="button"
            onClick={onCancelConnect}
            className="ln-btn-sec px-3 py-1.5 text-xs flex items-center gap-1.5"
          >
            <X size={12} />
            <span>{t('common.cancel')}</span>
          </button>
        ) : (
          <button
            type="button"
            disabled={scanning || !hasActiveAccount}
            onClick={onScan}
            className="ln-btn-sec px-3 py-1.5 text-xs flex items-center gap-1.5"
          >
            <RefreshCw size={12} className={scanning ? 'animate-spin' : ''} />
            <span>{scanning ? t('dashboard.scanningBtn') : t('dashboard.scanBtn')}</span>
          </button>
        )}
      </div>

      {/* Unified Discovered Devices (LAN direct preferred, BLE auto-upgrades when needed) */}
      {discovered.length > 0 && (
        <div className="space-y-2">
          {discovered.map((dev) => (
            <div
              key={dev.key}
              className="ln-card p-3.5 flex items-center justify-between gap-4"
            >
              <div className="flex items-center gap-3 min-w-0">
                <div
                  className="w-8 h-8 rounded-[6px] flex items-center justify-center shrink-0"
                  style={{ background: 'var(--hc-sub)', border: '1px solid var(--hc-border)' }}
                >
                  {dev.lan ? <Wifi size={14} /> : <Smartphone size={14} />}
                </div>
                <div className="min-w-0">
                  <div className="flex items-center gap-2">
                    <span className="text-[13px] font-medium truncate">{dev.name}</span>
                    {dev.lan && (
                      <span
                        className="text-[11px] px-1.5 py-0.5 rounded-full shrink-0"
                        style={{
                          background: 'var(--hc-success-bg)',
                          color: 'var(--hc-success)',
                          border: '1px solid var(--hc-success-border)',
                        }}
                      >
                        {t('common.lan')}
                      </span>
                    )}
                    {dev.sameAccount && (
                      <span
                        className="text-[11px] px-1.5 py-0.5 rounded-full shrink-0"
                        style={{
                          background: 'var(--hc-success-bg)',
                          color: 'var(--hc-success)',
                          border: '1px solid var(--hc-success-border)',
                        }}
                      >
                        {t('common.sameAccount')}
                      </span>
                    )}
                  </div>
                  <div
                    className="text-[11px] font-mono tabular mt-0.5 truncate"
                    style={{ color: 'var(--hc-text-subtle)' }}
                  >
                    {dev.lan
                      ? `${dev.lan.ip}:${dev.lan.port}${dev.ble ? ` · ${dev.ble.address}` : ''}`
                      : dev.ble
                        ? `${dev.ble.address}${dev.ble.rssi !== null ? ` · ${dev.ble.rssi} dBm` : ''}`
                        : ''}
                  </div>
                </div>
              </div>

              <div className="flex items-center gap-2 shrink-0">
                {debugMode && dev.ble && (
                  <>
                    <button
                      type="button"
                      disabled={connecting}
                      onClick={() => onConnectBleLan(dev.ble!.address, dev.name)}
                      className="ln-btn-sec px-2.5 py-1.5 text-xs flex items-center gap-1"
                    >
                      <Wifi size={12} />
                      <span>BLE → LAN</span>
                    </button>
                    {isPcProfile && (
                      <button
                        type="button"
                        disabled={connecting || !selectedWifi}
                        onClick={() => onConnectBleP2p(dev.ble!.address, dev.name)}
                        className="ln-btn-sec px-2.5 py-1.5 text-xs"
                      >
                        BLE → P2P
                      </button>
                    )}
                  </>
                )}
                <button
                  type="button"
                  disabled={connecting}
                  onClick={() => onConnectDevice(dev)}
                  className="ln-btn-primary px-3.5 py-1.5 text-xs flex items-center gap-1.5"
                >
                  <span>{t('common.connect')}</span>
                  <ArrowRight size={12} />
                </button>
              </div>
            </div>
          ))}
        </div>
      )}
    </>
  );
}
