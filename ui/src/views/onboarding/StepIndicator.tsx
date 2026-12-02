import { Check } from 'lucide-react';
import { useI18n } from '../../lib/i18n';

const STEP_KEYS = ['wizard.step1', 'wizard.step2', 'wizard.step3', 'wizard.step4'] as const;

interface StepIndicatorProps {
  step: number;
  onSelectStep: (num: number) => void;
}

export function StepIndicator({ step, onSelectStep }: StepIndicatorProps) {
  const { t } = useI18n();

  return (
    <div className="px-10 pt-6 pb-2 flex items-center justify-between gap-2 max-w-[660px] w-full mx-auto">
      {STEP_KEYS.map((key, idx) => {
        const label = t(key);
        const num = idx + 1;
        const done = num < step;
        const active = num === step;
        return (
          <div key={key} className="flex items-center gap-2 flex-1 last:flex-none">
            <button
              type="button"
              onClick={() => onSelectStep(num)}
              className="flex items-center gap-1.5 text-xs shrink-0"
            >
              <span
                className="w-5 h-5 rounded-full flex items-center justify-center text-[11px] font-medium tabular"
                style={{
                  background: active
                    ? 'var(--hc-primary)'
                    : done
                      ? 'var(--hc-success-bg)'
                      : 'var(--hc-sub)',
                  color: active
                    ? '#ffffff'
                    : done
                      ? 'var(--hc-success)'
                      : 'var(--hc-text-muted)',
                }}
              >
                {done ? <Check size={11} strokeWidth={2.5} /> : num}
              </span>
              <span
                style={{
                  color: active ? 'var(--hc-text)' : 'var(--hc-text-muted)',
                  fontWeight: active ? 510 : 400,
                }}
              >
                {label}
              </span>
            </button>
            {idx < STEP_KEYS.length - 1 && (
              <div className="flex-1 h-px" style={{ background: 'var(--hc-border)' }} />
            )}
          </div>
        );
      })}
    </div>
  );
}
