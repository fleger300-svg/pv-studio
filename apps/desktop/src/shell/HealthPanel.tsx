import { useTranslation } from 'react-i18next';
import { Select } from '@pv/ui';
import type { Purpose } from '../bindings';
import { runCommand } from '../commands/runCommand';
import { useQuoteStore } from '../quote/QuoteView';
import { useHealthStore } from '../store/health';
import { useProjectStore } from '../store/project';
import { useWorkflowStore } from '../store/workflow';
import { HealthMark } from './WorkflowSteps';

/** Purposes of a project, in the order offered. */
const PURPOSES: readonly Purpose[] = [
  'full',
  'quickOffer',
  'statics',
  'production',
  'selfConsumption',
  'plans',
];

/**
 * Project health: what is missing or wrong, step by step; a finding opens its step.
 */
export function HealthPanel() {
  const { t } = useTranslation();
  const open = useProjectStore((s) => s.summary !== null);
  const health = useHealthStore((s) => s.health);
  const setStep = useWorkflowStore((s) => s.setStep);
  if (!open || !health) return null;
  const steps = health.steps.filter((s) => s.relevant);
  const done = steps.filter((s) => s.worst == null).length;
  return (
    <section className="health" aria-labelledby="health-title">
      <h2 id="health-title" className="workflow__title">
        {t('health.title')}
      </h2>
      <Select<Purpose>
        label={t('health.purpose')}
        value={health.purpose}
        options={PURPOSES.map((p) => ({ value: p, label: t(`health.purposes.${p}`) }))}
        onChange={(purpose) => void runCommand('apply', { type: 'SetGoal', goal: { purpose } })}
      />
      <p className="health__summary">
        {health.items.length === 0
          ? t('health.allGood')
          : t('health.progress', { done, total: steps.length })}
      </p>
      <ul className="health__list">
        {health.items.map((item, i) => (
          <li key={`${item.step}-${item.key}-${String(i)}`}>
            <button
              type="button"
              className="health__item"
              onClick={() => {
                setStep(item.step);
                // The quick offer's quote findings open the quote.
                if (item.key.startsWith('health.quick')) useQuoteStore.getState().setOpen(true);
              }}
            >
              <HealthMark level={item.level} />
              <span>{t(item.key, item.params)}</span>
            </button>
          </li>
        ))}
      </ul>
    </section>
  );
}
