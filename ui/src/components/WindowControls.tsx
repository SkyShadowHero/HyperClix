import { getCurrentWindow } from '@tauri-apps/api/window';
import { Minus, X } from 'lucide-react';
import { useI18n } from '../lib/i18n';

interface WindowControlsProps {
  onBeforeClose?: () => void | Promise<void>;
}

export function WindowControls({ onBeforeClose }: WindowControlsProps) {
  const { t } = useI18n();

  const handleMinimize = () => {
    void getCurrentWindow().minimize();
  };

  const handleClose = async () => {
    if (onBeforeClose) {
      await onBeforeClose();
    }
    await getCurrentWindow().close();
  };

  return (
    <div className="flex items-center gap-0.5 shrink-0">
      <button
        type="button"
        onClick={handleMinimize}
        className="ln-icon-btn"
        title={t('common.minimize')}
      >
        <Minus size={13} strokeWidth={1.9} />
      </button>
      <button
        type="button"
        onClick={() => void handleClose()}
        className="ln-icon-btn"
        title={t('common.closeWindow')}
      >
        <X size={13} strokeWidth={1.9} />
      </button>
    </div>
  );
}
