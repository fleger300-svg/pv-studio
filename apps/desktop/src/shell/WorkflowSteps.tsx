import { useTranslation } from 'react-i18next';
import type { HealthLevel } from '../bindings';
import { useHealthStore } from '../store/health';
import { useProjectStore } from '../store/project';
import { STEPS, useWorkflowStore } from '../store/workflow';

/** Mark of a step's state: done, to do, to check, wrong. */
export function HealthMark({ level }: { level: HealthLevel | null }) {
  const { t } = useTranslation();
  const name = level ?? 'done';
  return (
    <span
      className={`health-mark health-mark--${name}`}
      role="img"
      aria-label={t(`health.levels.${name}`)}
    >
      {level === 'error' ? '✕' : level === 'warning' ? '!' : level === 'todo' ? '○' : '✓'}
    </span>
  );
}

/** Workflow steps, each with the state of its checks (Alt+1 … Alt+5). */
export function WorkflowSteps() {
  const { t } = useTranslation();
  const step = useWorkflowStore((s) => s.step);
  const setStep = useWorkflowStore((s) => s.setStep);
  const open = useProjectStore((s) => s.summary !== null);
  const health = useHealthStore((s) => s.health);
  return (
    <nav className="workflow" aria-label={t('workflow.title')}>
      <h2 className="workflow__title">{t('workflow.title')}</h2>
      <ol className="workflow__list">
        {STEPS.map((key, i) => {
          const state = health?.steps.find((s) => s.step === key);
          return (
            <li key={key}>
              <button
                type="button"
                className={`workflow__step${state && !state.relevant ? ' workflow__step--aside' : ''}`}
                disabled={!open}
                aria-current={open && step === key ? 'step' : undefined}
                title={t('workflow.shortcut', { key: i + 1 })}
                onClick={() => {
                  setStep(key);
                }}
              >
                <span>{t('workflow.step', { index: i + 1, label: t(`workflow.${key}`) })}</span>
                {open && state?.relevant && <HealthMark level={state.worst ?? null} />}
              </button>
            </li>
          );
        })}
      </ol>
    </nav>
  );
}
