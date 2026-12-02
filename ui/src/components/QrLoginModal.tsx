import { X } from 'lucide-react';
import { useI18n } from '../lib/i18n';
import { QrLoginPanel } from './QrLoginPanel';

interface QrLoginModalProps {
  open: boolean;
  onClose: () => void;
  onError: (msg: string) => void;
}

export function QrLoginModal({ open, onClose, onError }: QrLoginModalProps) {
  const { t } = useI18n();

  if (!open) return null;

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/55 backdrop-blur-[2px]">
      <div className="ln-popover w-[360px] p-5 flex flex-col gap-4">
        <div className="flex items-center justify-between">
          <span className="text-[13px] font-semibold tracking-[-0.02em]">
            {t('qr.title')}
          </span>
          <button type="button" onClick={onClose} className="ln-icon-btn">
            <X size={14} />
          </button>
        </div>

        <QrLoginPanel active={open} onError={onError} onSuccess={onClose} />
      </div>
    </div>
  );
}
