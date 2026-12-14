import { useTranslation } from 'react-i18next';
import { Button, Toggle } from '@pv/ui';
import type { Assumptions_Serialize as Assumptions } from '../bindings';
import { runCommand } from '../commands/runCommand';
import { NumberField } from '../forms/fields';
import { useProjectStore } from '../store/project';

/** PV Studio's defaults (as `pv_model::Assumptions::default()`). */
export const DEFAULT_ASSUMPTIONS: Assumptions = {
  albedo: 0.2,
  iamB0: 0.03,
  iamDiffuse: 0.97,
  soilingLoss: 0.02,
  mismatchLoss: 0.01,
  dcCableLoss: 0.01,
  computedCables: true,
  uRoof: 27.5,
  uFree: 29,
  lowLightA: 0.0275,
  defaultInverterEfficiency: 0.96,
};

type NumericKey = Exclude<keyof Assumptions, 'computedCables'>;

/** Field: key, shown as a percentage, unit, decimals, bounds (in the stored unit). */
const FIELDS: readonly [NumericKey, boolean, string, number, number, number][] = [
  ['albedo', false, '', 2, 0, 1],
  ['soilingLoss', true, '%', 1, 0, 0.5],
  ['mismatchLoss', true, '%', 1, 0, 0.2],
  ['dcCableLoss', true, '%', 1, 0, 0.2],
  ['uRoof', false, 'W/(m²·K)', 1, 5, 100],
  ['uFree', false, 'W/(m²·K)', 1, 5, 100],
  ['iamB0', false, '', 3, 0, 0.2],
  ['iamDiffuse', false, '', 2, 0.5, 1],
  ['lowLightA', false, '', 4, -0.1, 0.1],
  ['defaultInverterEfficiency', true, '%', 1, 0.5, 1],
];

const close = (a: number, b: number) => Math.abs(a - b) < 1e-9;

/**
 * The fixed assumptions of the yield simulation, adjustable per project (B7): albedo, losses,
 * module temperature, incidence and low-light models. Folded by default; the number of values
 * changed from PV Studio's defaults is shown on the fold.
 */
export function AssumptionsSection({ onSaved }: { onSaved?: () => void }) {
  const { t, i18n } = useTranslation();
  const saved = useProjectStore((s) => s.summary?.assumptions);
  const a: Assumptions = { ...DEFAULT_ASSUMPTIONS, ...saved };
  const save = async (next: Assumptions) => {
    const ok = (await runCommand('apply', { type: 'SetAssumptions', assumptions: next })) !== null;
    if (ok) onSaved?.();
    return ok;
  };
  const changed =
    FIELDS.filter(([k]) => !close(a[k], DEFAULT_ASSUMPTIONS[k])).length +
    (a.computedCables === DEFAULT_ASSUMPTIONS.computedCables ? 0 : 1);
  const fmt = (v: number, d: number) =>
    new Intl.NumberFormat(i18n.language, { maximumFractionDigits: d }).format(v);
  return (
    <details className="assumptions">
      <summary>
        {t('assumptions.title')}
        {changed > 0 && (
          <span className="assumptions__changed">
            {t('assumptions.changed', { count: changed })}
          </span>
        )}
      </summary>
      <div className="form-grid">
        {FIELDS.map(([key, pct, unit, decimals, min, max]) => {
          const k = pct ? 100 : 1;
          return (
            <NumberField
              key={key}
              label={t(`assumptions.fields.${key}`)}
              unit={unit}
              decimals={decimals}
              min={min * k}
              max={max * k}
              value={a[key] * k}
              placeholder={fmt(DEFAULT_ASSUMPTIONS[key] * k, decimals)}
              onCommit={(v) => (v === null ? Promise.resolve(false) : save({ ...a, [key]: v / k }))}
            />
          );
        })}
      </div>
      <Toggle
        label={t('assumptions.fields.computedCables')}
        checked={a.computedCables}
        onChange={(v) => void save({ ...a, computedCables: v })}
      />
      <p className="panel-hint">{t('assumptions.hint')}</p>
      <Button
        variant="secondary"
        disabled={changed === 0}
        onClick={() => void save(DEFAULT_ASSUMPTIONS)}
      >
        {t('assumptions.reset')}
      </Button>
    </details>
  );
}
