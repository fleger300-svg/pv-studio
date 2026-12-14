import { useTranslation } from 'react-i18next';
import { Button, Panel, Select, Stat, Toggle } from '@pv/ui';
import type { QuickArray_Serialize as QuickArray, QuickDesign_Serialize } from '../bindings';
import { runCommand } from '../commands/runCommand';
import { NumberField, TextField } from '../forms/fields';
import { useProjectStore } from '../store/project';
import { useQuoteStore } from '../quote/QuoteView';

/** Orientation presets: compass azimuth the modules face. */
const PRESETS = [
  ['S', 180],
  ['SE', 135],
  ['SW', 225],
  ['E', 90],
  ['W', 270],
] as const;

const DEFAULT_QUICK: QuickDesign_Serialize = {
  arrays: [],
  tempCoeffPctPerK: -0.3,
  inverterEfficiencyPct: 97.5,
};

const field = (name: string, peakKw: number, azimuthDeg: number, tiltDeg: number): QuickArray => ({
  name,
  peakKw,
  tiltDeg,
  azimuthDeg,
  freeStanding: false,
});

/**
 * Quick estimate without 3-D: the PV fields typed in by hand (peak power, tilt, orientation).
 * The yield simulation uses them while no module is laid out in 3-D.
 */
export function QuickPanel() {
  const { t, i18n } = useTranslation();
  const raw = useProjectStore((s) => s.summary?.quick);
  const quick: QuickDesign_Serialize = {
    arrays: (raw?.arrays ?? []).map((a) => ({ ...a, freeStanding: a.freeStanding ?? false })),
    tempCoeffPctPerK: raw?.tempCoeffPctPerK ?? DEFAULT_QUICK.tempCoeffPctPerK,
    inverterEfficiencyPct: raw?.inverterEfficiencyPct ?? DEFAULT_QUICK.inverterEfficiencyPct,
    inverterAcKw: raw?.inverterAcKw ?? null,
  };
  const laidOut = useProjectStore((s) => (s.summary?.activeModuleCount ?? 0) > 0);
  const fmt = (v: number, digits = 1) =>
    new Intl.NumberFormat(i18n.language, { maximumFractionDigits: digits }).format(v);
  const save = async (next: QuickDesign_Serialize) =>
    (await runCommand('apply', { type: 'SetQuick', quick: next })) !== null;
  const setArrays = (arrays: QuickArray[]) => save({ ...quick, arrays });
  const patchArray = (i: number, p: Partial<QuickArray>) =>
    setArrays(quick.arrays.map((a, k) => (k === i ? { ...a, ...p } : a)));
  const num =
    (apply: (v: number) => Promise<boolean>) =>
    (v: number | null): Promise<boolean> =>
      v === null ? Promise.resolve(false) : apply(v);
  const total = quick.arrays.reduce((s, a) => s + a.peakKw, 0);
  const presetOf = (az: number) => PRESETS.find(([, a]) => a === az)?.[0] ?? 'custom';

  return (
    <Panel title={t('quick.title')}>
      <p className="panel-hint">{laidOut ? t('quick.laidOut') : t('quick.hint')}</p>
      {quick.arrays.map((a, i) => (
        <fieldset
          key={i}
          className="quick-array"
          aria-label={a.name || t('quick.field', { n: i + 1 })}
        >
          <div className="form-grid">
            <TextField
              label={t('quick.name')}
              value={a.name}
              onCommit={(v) => patchArray(i, { name: v })}
            />
            <NumberField
              label={t('quick.peak')}
              unit="kWc"
              decimals={2}
              min={0.1}
              max={100000}
              value={a.peakKw}
              onCommit={num((v) => patchArray(i, { peakKw: v }))}
            />
            <NumberField
              label={t('quick.tilt')}
              unit="°"
              decimals={0}
              min={0}
              max={90}
              value={a.tiltDeg}
              onCommit={num((v) => patchArray(i, { tiltDeg: v }))}
            />
            <Select
              label={t('quick.orientation')}
              value={presetOf(a.azimuthDeg)}
              options={[
                ...PRESETS.map(([k]) => ({ value: k, label: t(`quick.presets.${k}`) })),
                { value: 'custom', label: t('quick.presets.custom') },
              ]}
              onChange={(k) => {
                const preset = PRESETS.find(([p]) => p === k);
                if (preset) void patchArray(i, { azimuthDeg: preset[1] });
              }}
            />
            <NumberField
              label={t('quick.azimuth')}
              unit="°"
              decimals={0}
              min={0}
              max={360}
              value={a.azimuthDeg}
              onCommit={num((v) => patchArray(i, { azimuthDeg: v }))}
            />
          </div>
          <Toggle
            label={t('quick.freeStanding')}
            checked={a.freeStanding}
            onChange={(v) => void patchArray(i, { freeStanding: v })}
          />
          <Button
            variant="secondary"
            onClick={() => void setArrays(quick.arrays.filter((_, k) => k !== i))}
          >
            {t('quick.remove')}
          </Button>
        </fieldset>
      ))}
      <div className="button-row">
        <Button
          onClick={() =>
            void setArrays([
              ...quick.arrays,
              field(t('quick.field', { n: quick.arrays.length + 1 }), 10, 180, 30),
            ])
          }
        >
          {t('quick.add')}
        </Button>
        <Button
          variant="secondary"
          onClick={() =>
            void setArrays([
              ...quick.arrays,
              field(t('quick.presets.E'), 5, 90, 10),
              field(t('quick.presets.W'), 5, 270, 10),
            ])
          }
        >
          {t('quick.addEastWest')}
        </Button>
      </div>
      {quick.arrays.length > 0 && (
        <>
          <Stat label={t('quick.total')} value={`${fmt(total, 2)} kWc`} />
          <div className="form-grid">
            <NumberField
              label={t('quick.tempCoeff')}
              unit="%/K"
              decimals={2}
              min={-1}
              max={0}
              value={quick.tempCoeffPctPerK}
              onCommit={num((v) => save({ ...quick, tempCoeffPctPerK: v }))}
            />
            <NumberField
              label={t('quick.inverterEfficiency')}
              unit="%"
              decimals={1}
              min={50}
              max={100}
              value={quick.inverterEfficiencyPct}
              onCommit={num((v) => save({ ...quick, inverterEfficiencyPct: v }))}
            />
            <NumberField
              label={t('quick.inverterAc')}
              unit="kW"
              decimals={1}
              min={0.1}
              max={100000}
              allowEmpty
              placeholder={t('quick.noClipping')}
              value={quick.inverterAcKw ?? null}
              onCommit={(v) => save({ ...quick, inverterAcKw: v })}
            />
          </div>
          {quick.inverterAcKw != null && (
            <p className="panel-hint">
              {t('quick.dcAcRatio', { ratio: fmt(total / quick.inverterAcKw, 2) })}
            </p>
          )}
          {!laidOut && (
            <Button
              onClick={() => {
                useQuoteStore.getState().setOpen(true);
              }}
            >
              {t('quick.toQuote')}
            </Button>
          )}
        </>
      )}
    </Panel>
  );
}
