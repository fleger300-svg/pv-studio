import { useTranslation } from 'react-i18next';
import { useHealthStore } from '../store/health';
import { useProjectStore } from '../store/project';
import { useWorkflowStore } from '../store/workflow';
import { HealthMark } from './WorkflowSteps';

/**
 * Project health: what is missing or wrong, step by step; a finding opens its step.
 */
export function HealthPanel() {
  const { t } = useTranslation();
  const open = useProjectStore((s) => s.summary !== null);
  const health = useHealthStore((s) => s.health);
  const setStep = useWorkflowStore((s) => s.setStep);
  if (!open || !health) return null;
  const done = health.steps.filter((s) => s.worst == null).length;
  return (
    <section className="health" aria-labelledby="health-title">
      <h2 id="health-title" className="workflow__title">
        {t('health.title')}
      </h2>
      <p className="health__summary">
        {health.items.length === 0
          ? t('health.allGood')
          : t('health.progress', { done, total: health.steps.length })}
      </p>
      <ul className="health__list">
        {health.items.map((item, i) => (
          <li key={`${item.step}-${item.key}-${String(i)}`}>
            <button
              type="button"
              className="health__item"
              onClick={() => {
                setStep(item.step);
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
