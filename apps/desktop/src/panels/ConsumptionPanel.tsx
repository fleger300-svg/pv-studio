import { useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Button, Panel, Select, Stat, Toggle } from '@pv/ui';
import type {
  Battery_Serialize,
  ComponentSummary_Serialize,
  ConsumptionReport_Serialize,
  Economics_Serialize,
  LoadImport_Serialize,
  LoadImportOptions_Deserialize,
  LoadProfileKind,
  LoadSource,
  LoadUnit,
  ProjectSummary,
  Sheet,
  SizeResult,
  Totals,
} from '../bindings';
import { runCommand, toCommandError } from '../commands/runCommand';
import { NumberField } from '../forms/fields';
import { decodeText, isTextFile } from '../consumption/loadCurve';
import { api, unwrap } from '../ipc';
import { base64ToBytes } from '../library/priceList';
import { useProjectStore } from '../store/project';
import { useToastStore } from '../store/toast';
import type { LoadCurveResponse } from '../workers/loadCurve.worker';
import { QuoteInvestmentButton } from '../quote/QuoteInvestmentButton';
import { PublicTariffs } from './PublicTariffs';

function report(e: unknown) {
  useToastStore.getState().push(toCommandError(e));
}

const KINDS: readonly LoadProfileKind[] = [
  'household',
  'householdHeatPump',
  'commerce',
  'office',
  'industry',
];

/** As `pv_model::Economics::default()`. */
const DEFAULT_ECONOMICS: Economics_Serialize = {
  investmentChf: 0,
  subsidyChf: 0,
  purchaseChfKwh: 0,
  feedInChfKwh: 0,
  maintenanceChfYear: 0,
  inverterReplacementChf: 0,
  inverterReplacementYear: 15,
  lifetimeYears: 25,
  discountRate: 0.02,
  degradation: 0.005,
  priceEscalation: 0,
  powerChfKwMonth: 0,
  tariff: { type: 'flat' },
  feedInTariff: 'flat',
};

/** Starting values of the high/low tariff (the user sets the real ones). */
const TIME_OF_USE = { type: 'timeOfUse' as const, lowChfKwh: 0, highStartH: 7, highEndH: 20 };

const DEFAULT_BATTERY: Battery_Serialize = {
  capacityKwh: 10,
  powerKw: 5,
  roundTripEfficiency: 0.9,
  minSoc: 0.1,
  priceChf: 0,
  lifeYears: 15,
};

/** Starting grid limit when peak shaving is chosen [kW]; the user sets the real one. */
const PEAK_LIMIT_KW = 10;

type Consumption = ProjectSummary['consumption'];

export function economicsOf(c: Consumption): Economics_Serialize {
  const { tariffSource, ...rest } = c.economics;
  return { ...DEFAULT_ECONOMICS, ...rest, ...(tariffSource ? { tariffSource } : {}) };
}

export function batteryOf(c: Consumption): Battery_Serialize | null {
  const b = c.battery;
  if (!b) return null;
  const { component, modules, peakLimitKw, priceOptimised, ...rest } = b;
  return {
    ...DEFAULT_BATTERY,
    ...rest,
    ...(component ? { component } : {}),
    ...(modules != null ? { modules } : {}),
    ...(peakLimitKw != null ? { peakLimitKw } : {}),
    ...(priceOptimised ? { priceOptimised } : {}),
  };
}

const ok = (r: unknown) => r !== null;

let worker: Worker | null = null;
let nextId = 1;

/** The sheets of a load curve workbook, read off the main thread. */
function readInWorker(bytes: ArrayBuffer): Promise<Sheet[]> {
  worker ??= new Worker(new URL('../workers/loadCurve.worker.ts', import.meta.url), {
    type: 'module',
  });
  const w = worker;
  const requestId = nextId++;
  return new Promise((resolve, reject) => {
    const onMessage = (e: MessageEvent<LoadCurveResponse>) => {
      if (e.data.requestId !== requestId) return;
      w.removeEventListener('message', onMessage);
      if (e.data.ok) resolve(e.data.sheets);
      else reject(new Error(e.data.error));
    };
    w.addEventListener('message', onMessage);
    w.postMessage({ requestId, bytes }, [bytes]);
  });
}

const UNITS: readonly LoadUnit[] = ['kwh', 'kw', 'wh', 'w'];

/**
 * Step 5 (M8): the site's consumption (standard profile or measured curve), the battery
 * (sized from the library), the economic parameters, and the study: self-consumption,
 * autarky, the battery's effect, payback, net present value, cost of the kWh.
 */
export function ConsumptionPanel() {
  const summary = useProjectStore((s) => s.summary);
  if (!summary) return null;
  return (
    <>
      <ProfilePanel consumption={summary.consumption} />
      <BatteryPanel consumption={summary.consumption} />
      <EconomicsPanel consumption={summary.consumption} />
      <ResultsPanel summary={summary} />
    </>
  );
}

function ProfilePanel({ consumption }: { consumption: Consumption }) {
  const { t, i18n } = useTranslation();
  const p = consumption.profile ?? null;
  const fmt = (v: number) =>
    new Intl.NumberFormat(i18n.language, { maximumFractionDigits: 0 }).format(v);
  const setStandard = async (kind: LoadProfileKind, annualKwh: number) =>
    ok(
      await runCommand('apply', {
        type: 'SetLoadProfile',
        profile: { type: 'standard', kind, annualKwh },
      }),
    );
  const kind = p?.type === 'standard' ? p.kind : 'household';
  const annual = p?.annualKwh ?? null;
  const [preview, setPreview] = useState<LoadImport_Serialize | null>(null);
  const [busy, setBusy] = useState(false);
  const openCurve = async (path: string | null = null) => {
    setBusy(true);
    try {
      const picked = await unwrap(api.libraryPickFile('loadCurve', path));
      if (!picked) return;
      const bytes = base64ToBytes(picked.base64);
      const source: LoadSource = isTextFile(picked.name)
        ? { type: 'text', text: decodeText(bytes) }
        : { type: 'sheets', sheets: await readInWorker(bytes.buffer) };
      setPreview(await unwrap(api.loadCurveOpen(picked.name, source, {})));
    } catch (e) {
      report(e);
    } finally {
      setBusy(false);
    }
  };
  const rechoose = async (patch: LoadImportOptions_Deserialize) => {
    if (!preview) return;
    const r = preview.report;
    setBusy(true);
    try {
      setPreview(
        await unwrap(
          api.loadCurveOptions({
            sheet: r.sheet,
            column: r.column,
            unit: r.unit,
            endOfInterval: r.endOfInterval,
            ...patch,
          }),
        ),
      );
    } catch (e) {
      report(e);
    } finally {
      setBusy(false);
    }
  };
  const accept = async () => {
    if (!preview) return;
    if (ok(await runCommand('apply', { type: 'SetLoadProfile', profile: preview.profile }))) {
      setPreview(null);
    }
  };
  // Development builds: automated checks open a file without the native dialog.
  useEffect(() => {
    if (!import.meta.env.DEV) return;
    const w = window as unknown as { __pvLoadCurveOpen?: (p: string) => Promise<void> };
    w.__pvLoadCurveOpen = (path: string) => openCurve(path);
    return () => {
      delete w.__pvLoadCurveOpen;
    };
  });
  if (preview) {
    return (
      <LoadPreview
        preview={preview}
        busy={busy}
        onChange={(o) => void rechoose(o)}
        onAccept={() => void accept()}
        onCancel={() => {
          setPreview(null);
        }}
      />
    );
  }
  return (
    <Panel title={t('consumption.profileTitle')}>
      {p?.type === 'measured' ? (
        <>
          <div className="form-grid">
            <Stat label={t('consumption.source')} value={p.source} />
            <Stat label={t('consumption.annual')} value={`${fmt(p.annualKwh)} kWh`} />
            <Stat
              label={t('consumption.stepPeak')}
              value={t('consumption.stepPeakValue', {
                step: p.stepMin ?? 60,
                peak: fmt(p.peakKw ?? 0),
              })}
            />
          </div>
          {p.filledHours > 0 && (
            <p className="panel-hint">
              {t('consumption.filled', {
                hours: p.filledHours,
                pct: fmt((p.filledHours / 8760) * 100),
              })}
            </p>
          )}
          <div className="library__actions">
            <Button variant="secondary" onClick={() => void setStandard('household', p.annualKwh)}>
              {t('consumption.backToStandard')}
            </Button>
          </div>
        </>
      ) : (
        <div className="form-grid">
          <Select
            label={t('consumption.kind')}
            value={kind}
            options={KINDS.map((k) => ({ value: k, label: t(`consumption.kinds.${k}`) }))}
            onChange={(k) => void setStandard(k, annual ?? 4500)}
          />
          <NumberField
            label={t('consumption.annual')}
            unit="kWh"
            decimals={0}
            min={0}
            max={1e9}
            value={annual}
            placeholder={t('consumption.annualPlaceholder')}
            onCommit={(v) => (v === null ? Promise.resolve(false) : setStandard(kind, v))}
          />
        </div>
      )}
      <div className="library__actions">
        <Button variant="secondary" disabled={busy} onClick={() => void openCurve()}>
          {busy ? t('consumption.reading') : t('consumption.importCurve')}
        </Button>
        {p && (
          <Button
            variant="secondary"
            onClick={() => void runCommand('apply', { type: 'SetLoadProfile', profile: null })}
          >
            {t('consumption.removeProfile')}
          </Button>
        )}
      </div>
      <p className="panel-hint">{t('consumption.profileHint')}</p>
    </Panel>
  );
}

/** What was read from a load curve file, to check (column, unit, interval) before use. */
function LoadPreview({
  preview,
  busy,
  onChange,
  onAccept,
  onCancel,
}: {
  preview: LoadImport_Serialize;
  busy: boolean;
  onChange: (o: LoadImportOptions_Deserialize) => void;
  onAccept: () => void;
  onCancel: () => void;
}) {
  const { t, i18n } = useTranslation();
  const r = preview.report;
  const fmt = (v: number, digits = 0) =>
    new Intl.NumberFormat(i18n.language, { maximumFractionDigits: digits }).format(v);
  const source = preview.profile.type === 'measured' ? preview.profile.source : '';
  const power = r.unit === 'kw' || r.unit === 'w';
  return (
    <Panel title={t('consumption.previewTitle')}>
      <p className="panel-hint">{t('consumption.previewHint', { file: source })}</p>
      <div className="form-grid">
        {r.sheets.length > 1 && (
          <Select<string>
            label={t('consumption.sheet')}
            value={r.sheet}
            options={r.sheets.map((n) => ({ value: n, label: n }))}
            onChange={(v) => {
              onChange({ sheet: v, column: null, unit: null, endOfInterval: null });
            }}
          />
        )}
        <Select<string>
          label={t('consumption.column')}
          value={String(r.column)}
          options={r.columns.map((c) => ({ value: String(c.index), label: c.name }))}
          onChange={(v) => {
            onChange({ column: Number(v), unit: null });
          }}
        />
        <Select<LoadUnit>
          label={t('consumption.unit')}
          value={r.unit}
          options={UNITS.map((u) => ({ value: u, label: t(`consumption.units.${u}`) }))}
          onChange={(v) => {
            onChange({ unit: v });
          }}
        />
      </div>
      <Toggle
        label={t('consumption.endOfInterval')}
        checked={r.endOfInterval}
        onChange={(v) => {
          onChange({ endOfInterval: v });
        }}
      />
      <p className="panel-hint">
        {r.unitFromFile ? t('consumption.unitFromFile') : t('consumption.unitGuessed')}{' '}
        {t(power ? 'consumption.ifEnergy' : 'consumption.ifPower', {
          kwh: fmt(r.otherUnitAnnualKwh),
        })}
      </p>
      <table className="library__table result-table">
        <tbody>
          <Row label={t('consumption.annual')} value={`${fmt(r.annualKwh)} kWh`} />
          <Row label={t('consumption.peak')} value={`${fmt(r.peakKw, 1)} kW`} />
          <Row
            label={t('consumption.layout')}
            value={t(`consumption.layouts.${r.layout}`, { step: r.stepMin })}
          />
          <Row label={t('consumption.period')} value={`${r.first} → ${r.last}`} />
          <Row
            label={t('consumption.lines')}
            value={t('consumption.linesValue', {
              rows: fmt(r.rows),
              skipped: fmt(r.skippedRows),
            })}
          />
        </tbody>
      </table>
      {r.continuedRows > 0 && (
        <p className="panel-hint">{t('consumption.continued', { rows: r.continuedRows })}</p>
      )}
      {r.droppedRows > 0 && (
        <p className="panel-hint">{t('consumption.dropped', { rows: fmt(r.droppedRows) })}</p>
      )}
      {r.filledHours > 0 && (
        <p className="panel-hint">
          {t('consumption.filled', {
            hours: r.filledHours,
            pct: fmt((r.filledHours / 8760) * 100),
          })}
        </p>
      )}
      {r.stepMin > 15 && <p className="panel-hint">{t('consumption.coarseStep')}</p>}
      <div className="library__actions">
        <Button disabled={busy} onClick={onAccept}>
          {t('consumption.useCurve')}
        </Button>
        <Button variant="secondary" onClick={onCancel}>
          {t('consumption.cancel')}
        </Button>
      </div>
    </Panel>
  );
}

function BatteryPanel({ consumption }: { consumption: Consumption }) {
  const { t, i18n } = useTranslation();
  const b = batteryOf(consumption);
  const [library, setLibrary] = useState<ComponentSummary_Serialize[]>([]);
  const [chosen, setChosen] = useState<string>('');
  const [sizes, setSizes] = useState<SizeResult[] | null>(null);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    unwrap(api.librarySearch({ text: '', family: 'battery', includeArchived: false, limit: 200 }))
      .then(setLibrary)
      .catch(report);
  }, []);
  const fmt = (v: number, digits = 1) =>
    new Intl.NumberFormat(i18n.language, { maximumFractionDigits: digits }).format(v);
  const setBattery = async (next: Battery_Serialize | null) =>
    ok(await runCommand('apply', { type: 'SetBattery', battery: next }));
  const patch = (p: Partial<Battery_Serialize>) => setBattery({ ...(b ?? DEFAULT_BATTERY), ...p });
  const num =
    (apply: (v: number) => Promise<boolean>) =>
    (v: number | null): Promise<boolean> =>
      v === null ? Promise.resolve(false) : apply(v);
  const priced = sizes?.some((s) => s.priceChf != null) ?? false;
  // The size with the highest positive net present value.
  const bestSize = (sizes ?? [])
    .filter((s) => (s.npvChf ?? 0) > 0)
    .reduce<SizeResult | null>((a, s) => (a && (a.npvChf ?? 0) >= (s.npvChf ?? 0) ? a : s), null);
  const best = bestSize ? bestSize.size.modules : null;
  const sweep = async () => {
    if (!chosen) return;
    setBusy(true);
    try {
      setSizes(await unwrap(api.batterySizes(chosen)));
    } catch (e) {
      report(e);
    } finally {
      setBusy(false);
    }
  };
  return (
    <Panel title={t('consumption.batteryTitle')}>
      <Toggle
        label={t('consumption.withBattery')}
        checked={b !== null}
        onChange={(v) => void setBattery(v ? DEFAULT_BATTERY : null)}
      />
      {b && (
        <div className="form-grid">
          <NumberField
            label={t('consumption.capacity')}
            unit="kWh"
            decimals={1}
            min={0.1}
            max={100000}
            value={b.capacityKwh}
            onCommit={num((v) => patch({ capacityKwh: v }))}
          />
          <NumberField
            label={t('consumption.power')}
            unit="kW"
            decimals={1}
            min={0.1}
            max={100000}
            value={b.powerKw}
            onCommit={num((v) => patch({ powerKw: v }))}
          />
          <NumberField
            label={t('consumption.efficiency')}
            unit="%"
            decimals={0}
            min={50}
            max={100}
            value={b.roundTripEfficiency * 100}
            onCommit={num((v) => patch({ roundTripEfficiency: v / 100 }))}
          />
          <NumberField
            label={t('consumption.reserve')}
            unit="%"
            decimals={0}
            min={0}
            max={89}
            value={b.minSoc * 100}
            onCommit={num((v) => patch({ minSoc: v / 100 }))}
          />
          <NumberField
            label={t('consumption.batteryPrice')}
            unit="CHF"
            decimals={0}
            min={0}
            max={1e8}
            value={b.priceChf}
            onCommit={num((v) => patch({ priceChf: v }))}
          />
          <NumberField
            label={t('consumption.batteryLife')}
            unit={t('consumption.years')}
            decimals={0}
            min={1}
            max={50}
            value={b.lifeYears}
            onCommit={num((v) => patch({ lifeYears: v }))}
          />
          <Select
            label={t('consumption.strategy')}
            value={b.peakLimitKw != null ? 'peak' : b.priceOptimised ? 'price' : 'self'}
            options={[
              { value: 'self', label: t('consumption.strategySelf') },
              { value: 'peak', label: t('consumption.strategyPeak') },
              { value: 'price', label: t('consumption.strategyPrice') },
            ]}
            onChange={(v) => {
              const next = { ...b };
              delete next.peakLimitKw;
              delete next.priceOptimised;
              void setBattery(
                v === 'peak'
                  ? { ...next, peakLimitKw: PEAK_LIMIT_KW }
                  : v === 'price'
                    ? { ...next, priceOptimised: true }
                    : next,
              );
            }}
          />
          {b.peakLimitKw != null && (
            <NumberField
              label={t('consumption.peakLimit')}
              unit="kW"
              decimals={1}
              min={0.1}
              max={100000}
              value={b.peakLimitKw}
              onCommit={num((v) => patch({ peakLimitKw: v }))}
            />
          )}
        </div>
      )}
      {b?.peakLimitKw != null && <p className="panel-hint">{t('consumption.peakHint')}</p>}
      {b?.priceOptimised && <p className="panel-hint">{t('consumption.priceHint')}</p>}
      <h3 className="panel-subtitle">{t('consumption.sizeTitle')}</h3>
      <div className="form-grid">
        <Select
          label={t('consumption.libraryBattery')}
          value={chosen}
          options={[
            { value: '', label: t('consumption.chooseBattery') },
            ...library.map((c) => ({ value: c.id, label: c.label })),
          ]}
          onChange={(v) => {
            setChosen(v);
            setSizes(null);
          }}
        />
      </div>
      <div className="library__actions">
        <Button disabled={!chosen || busy} onClick={() => void sweep()}>
          {busy ? t('consumption.computing') : t('consumption.compareSizes')}
        </Button>
      </div>
      {sizes && sizes.length === 0 && <p className="panel-hint">{t('consumption.noSizes')}</p>}
      {sizes && sizes.length > 0 && (
        <div className="size-table__scroll">
          <table className="library__table size-table">
            <thead>
              <tr>
                <th title={t('consumption.modules')}>kWh</th>
                <th title={t('consumption.selfConsumption')}>{t('consumption.selfShort')}</th>
                <th title={t('consumption.yearlyGain')}>{t('consumption.gainShort')}</th>
                {priced && <th title={t('consumption.sizeNpvTip')}>{t('consumption.npvShort')}</th>}
                <th />
              </tr>
            </thead>
            <tbody>
              {sizes.map((s) => (
                <tr
                  key={s.size.modules}
                  className={s.size.modules === best ? 'size--best' : undefined}
                >
                  <td title={`${fmt(s.size.powerKw)} kW`}>
                    {s.size.modules} × {fmt(s.size.capacityKwh / s.size.modules)}
                  </td>
                  <td title={`${t('consumption.autarky')} ${fmt(s.autarkyRate * 100, 0)} %`}>
                    {fmt(s.selfConsumptionRate * 100, 0)} %
                  </td>
                  <td
                    title={`${fmt(s.cycles, 0)} ${t('consumption.cyclesUnit')}, ${t('consumption.peakGrid')} ${fmt(s.peakGridKw)} kW`}
                  >
                    {fmt(s.yearlyGainChf, 0)}
                  </td>
                  {priced && (
                    <td
                      title={[
                        s.priceChf != null
                          ? t('consumption.sizePrice', { chf: fmt(s.priceChf, 0) })
                          : '',
                        s.paybackYears != null
                          ? t('consumption.sizePayback', { years: fmt(s.paybackYears) })
                          : '',
                      ]
                        .filter(Boolean)
                        .join(', ')}
                    >
                      {s.npvChf != null ? fmt(s.npvChf, 0) : '—'}
                    </td>
                  )}
                  <td>
                    <Button
                      variant="secondary"
                      onClick={() =>
                        void setBattery({
                          ...(b ?? DEFAULT_BATTERY),
                          component: chosen,
                          modules: s.size.modules,
                          capacityKwh: s.size.capacityKwh,
                          powerKw: s.size.powerKw,
                          // The datasheet's standby draw of its cabinets (0: not given).
                          standbyKw: s.size.standbyKw,
                          ...(s.priceChf != null ? { priceChf: Math.round(s.priceChf) } : {}),
                        })
                      }
                    >
                      {t('consumption.choose')}
                    </Button>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
      {sizes && sizes.length > 0 && (
        <p className="panel-hint">
          {priced
            ? best != null
              ? t('consumption.sizeBest', { modules: best })
              : t('consumption.sizeNoneProfitable')
            : t('consumption.sizeNoPrices')}
        </p>
      )}
      <p className="panel-hint">{t('consumption.batteryHint')}</p>
    </Panel>
  );
}

type NumberKey = Exclude<keyof Economics_Serialize, 'tariff' | 'feedInTariff' | 'tariffSource'>;

function EconomicsPanel({ consumption }: { consumption: Consumption }) {
  const { t, i18n } = useTranslation();
  const e = economicsOf(consumption);
  const tariff = e.tariff;
  const curve = consumption.priceCurve ?? null;
  const feedInCurve = consumption.feedInCurve ?? null;
  const fmt = (v: number, digits = 3) =>
    new Intl.NumberFormat(i18n.language, { maximumFractionDigits: digits }).format(v);
  const set = async (p: Partial<Economics_Serialize>) =>
    ok(await runCommand('apply', { type: 'SetEconomics', economics: { ...e, ...p } }));
  const importPrices = async () => {
    try {
      const c = await unwrap(api.readPriceCurve(null));
      if (c) await runCommand('apply', { type: 'SetPriceCurve', curve: c });
    } catch (err) {
      report(err);
    }
  };
  const importFeedIn = async () => {
    try {
      const c = await unwrap(api.readPriceCurve(null));
      if (c) await runCommand('apply', { type: 'SetFeedInCurve', curve: c });
    } catch (err) {
      report(err);
    }
  };
  const tou = tariff.type === 'timeOfUse' ? tariff : null;
  const setTou = (p: Partial<typeof TIME_OF_USE>) =>
    set({ tariff: { ...TIME_OF_USE, ...tou, ...p, type: 'timeOfUse' } });
  const field = (key: NumberKey, unit: string, decimals: number, max: number, scale = 1) => (
    <NumberField
      key={key}
      label={t(`consumption.economics.${key}`)}
      unit={unit}
      decimals={decimals}
      min={0}
      max={max}
      value={e[key] * scale}
      onCommit={(v) =>
        v === null
          ? Promise.resolve(false)
          : // A price typed in replaces the one taken from a public tariff.
            set({
              [key]: v / scale,
              ...(key === 'purchaseChfKwh' ? { tariffSource: undefined } : {}),
            })
      }
    />
  );
  return (
    <Panel title={t('consumption.economicsTitle')}>
      <div className="form-grid">
        {field('investmentChf', 'CHF', 0, 1e9)}
        {field('subsidyChf', 'CHF', 0, 1e9)}
        {field('purchaseChfKwh', 'CHF/kWh', 4, 5)}
        {field('feedInChfKwh', 'CHF/kWh', 4, 5)}
        {field('maintenanceChfYear', 'CHF', 0, 1e8)}
        {field('inverterReplacementChf', 'CHF', 0, 1e8)}
        {field('inverterReplacementYear', t('consumption.years'), 0, 50)}
        {field('lifetimeYears', t('consumption.years'), 0, 50)}
        {field('discountRate', '%', 1, 49, 100)}
        {field('degradation', '%', 2, 9, 100)}
        {field('priceEscalation', '%', 1, 19, 100)}
        {field('powerChfKwMonth', t('consumption.powerTariffUnit'), 2, 1000)}
      </div>
      <h3 className="panel-subtitle">{t('consumption.tariffTitle')}</h3>
      <div className="form-grid">
        <Select
          label={t('consumption.tariff')}
          value={tariff.type}
          options={[
            { value: 'flat', label: t('consumption.tariffFlat') },
            { value: 'timeOfUse', label: t('consumption.tariffTimeOfUse') },
            { value: 'hourly', label: t('consumption.tariffHourly') },
          ]}
          onChange={(v) =>
            void set({
              tariff:
                v === 'timeOfUse'
                  ? { ...TIME_OF_USE, lowChfKwh: e.purchaseChfKwh }
                  : { type: v === 'hourly' ? 'hourly' : 'flat' },
            })
          }
        />
        {tou && (
          <>
            <NumberField
              label={t('consumption.lowPrice')}
              unit="CHF/kWh"
              decimals={4}
              min={0}
              max={5}
              value={tou.lowChfKwh}
              onCommit={(v) => (v === null ? Promise.resolve(false) : setTou({ lowChfKwh: v }))}
            />
            <NumberField
              label={t('consumption.highStart')}
              unit="h"
              decimals={0}
              min={0}
              max={23}
              value={tou.highStartH}
              onCommit={(v) => (v === null ? Promise.resolve(false) : setTou({ highStartH: v }))}
            />
            <NumberField
              label={t('consumption.highEnd')}
              unit="h"
              decimals={0}
              min={1}
              max={24}
              value={tou.highEndH}
              onCommit={(v) => (v === null ? Promise.resolve(false) : setTou({ highEndH: v }))}
            />
          </>
        )}
      </div>
      {tou && <p className="panel-hint">{t('consumption.timeOfUseHint')}</p>}
      {tariff.type === 'hourly' && (
        <>
          {curve ? (
            <table className="library__table result-table">
              <tbody>
                <Row label={t('consumption.source')} value={curve.source} />
                <Row
                  label={t('consumption.priceRange')}
                  value={`${fmt(curve.minChfKwh)} / ${fmt(curve.meanChfKwh)} / ${fmt(curve.maxChfKwh)} CHF/kWh`}
                />
              </tbody>
            </table>
          ) : (
            <p className="panel-hint">{t('consumption.noPriceCurve')}</p>
          )}
          {curve && curve.filledHours > 0 && (
            <p className="panel-hint">
              {t('consumption.filledShort', { hours: curve.filledHours })}
            </p>
          )}
          <div className="library__actions">
            <Button variant="secondary" onClick={() => void importPrices()}>
              {t('consumption.importPrices')}
            </Button>
            {curve && (
              <Button
                variant="secondary"
                onClick={() => void runCommand('apply', { type: 'SetPriceCurve', curve: null })}
              >
                {t('consumption.removePrices')}
              </Button>
            )}
          </div>
        </>
      )}
      <PublicTariffs economics={e} profile={consumption.profile} />
      <h3 className="panel-subtitle">{t('consumption.feedInTariff')}</h3>
      <div className="form-grid">
        <Select
          label={t('consumption.feedInMode')}
          value={e.feedInTariff}
          options={[
            { value: 'flat', label: t('consumption.feedInFlat') },
            { value: 'hourly', label: t('consumption.feedInHourly') },
          ]}
          onChange={(v) => void set({ feedInTariff: v === 'hourly' ? 'hourly' : 'flat' })}
        />
      </div>
      {e.feedInTariff === 'hourly' && (
        <>
          {feedInCurve ? (
            <table className="library__table result-table">
              <tbody>
                <Row label={t('consumption.source')} value={feedInCurve.source} />
                <Row
                  label={t('consumption.priceRange')}
                  value={`${fmt(feedInCurve.minChfKwh)} / ${fmt(feedInCurve.meanChfKwh)} / ${fmt(feedInCurve.maxChfKwh)} CHF/kWh`}
                />
              </tbody>
            </table>
          ) : (
            <p className="panel-hint">{t('consumption.noFeedInCurve')}</p>
          )}
          <div className="library__actions">
            <Button variant="secondary" onClick={() => void importFeedIn()}>
              {t('consumption.importFeedIn')}
            </Button>
            {feedInCurve && (
              <Button
                variant="secondary"
                onClick={() => void runCommand('apply', { type: 'SetFeedInCurve', curve: null })}
              >
                {t('consumption.removeFeedIn')}
              </Button>
            )}
          </div>
          <p className="panel-hint">{t('consumption.feedInHint')}</p>
        </>
      )}
      <QuoteInvestmentButton economics={e} battery={batteryOf(consumption)} />
      <p className="panel-hint">{t('consumption.economicsHint')}</p>
    </Panel>
  );
}

function ResultsPanel({ summary }: { summary: ProjectSummary }) {
  const { t, i18n } = useTranslation();
  // The study and the summary it was computed on: a changed project makes it stale.
  const [study, setStudy] = useState<{
    of: ProjectSummary;
    report: ConsumptionReport_Serialize;
  } | null>(null);
  const result = study?.of === summary ? study.report : null;
  const [busy, setBusy] = useState(false);
  const fmt = (v: number, digits = 0) =>
    new Intl.NumberFormat(i18n.language, { maximumFractionDigits: digits }).format(v);
  const pct = (v: number) => `${fmt(v * 100, 1)} %`;
  const run = async () => {
    setBusy(true);
    try {
      setStudy({ of: summary, report: await unwrap(api.consumptionReport()) });
    } catch (e) {
      report(e);
    } finally {
      setBusy(false);
    }
  };
  const f = result?.flows;
  const y: Totals | undefined = f?.year;
  const w = result?.withoutBattery ?? null;
  const eco = result?.economics;
  const hasTariffs = summary.consumption.economics.purchaseChfKwh
    ? summary.consumption.economics.purchaseChfKwh > 0
    : false;
  return (
    <Panel title={t('consumption.resultsTitle')}>
      <Button disabled={busy} onClick={() => void run()}>
        {busy ? t('consumption.computing') : t('consumption.run')}
      </Button>
      {f && y && (
        <>
          <table className="library__table result-table">
            <tbody>
              <Row label={t('consumption.pv')} value={`${fmt(y.pvKwh)} kWh`} />
              <Row label={t('consumption.load')} value={`${fmt(y.loadKwh)} kWh`} />
              <Row label={t('consumption.selfConsumption')} value={pct(f.selfConsumptionRate)} />
              <Row label={t('consumption.autarky')} value={pct(f.autarkyRate)} />
              <Row label={t('consumption.feedIn')} value={`${fmt(y.feedInKwh)} kWh`} />
              <Row label={t('consumption.grid')} value={`${fmt(y.gridKwh)} kWh`} />
              <Row label={t('consumption.peakGrid')} value={`${fmt(f.peakGridKw, 1)} kW`} />
              <Row
                label={t('consumption.peakLoad')}
                value={`${fmt(Math.max(0, ...f.monthlyLoadPeakKw), 1)} kW`}
              />
              {(y.gridChargeKwh ?? 0) > 0 && (
                <Row
                  label={t('consumption.gridCharge')}
                  value={`${fmt(y.gridChargeKwh ?? 0)} kWh`}
                />
              )}
              {w && (
                <>
                  <Row label={t('consumption.battery')} value={`${fmt(y.dischargeKwh)} kWh`} />
                  <Row label={t('consumption.cycles')} value={fmt(f.batteryCycles)} />
                  <Row
                    label={t('consumption.batteryLoss')}
                    value={`${fmt(f.batteryLossKwh)} kWh`}
                  />
                  {f.batteryStandbyKwh > 0 && (
                    <Row
                      label={t('consumption.batteryStandby')}
                      value={`${fmt(f.batteryStandbyKwh)} kWh`}
                    />
                  )}
                </>
              )}
            </tbody>
          </table>
          {w && (
            <p className="panel-hint">
              {t('consumption.withoutBattery', {
                self: pct(w.selfConsumptionRate),
                autarky: pct(w.autarkyRate),
              })}
            </p>
          )}
          <MonthlyFlows monthly={f.monthly} />
          {result.filledHours > 0 && (
            <p className="panel-hint">
              {t('consumption.filledShort', { hours: result.filledHours })}
            </p>
          )}
        </>
      )}
      {eco && hasTariffs && (
        <>
          <h3 className="panel-subtitle">{t('consumption.economicsResults')}</h3>
          <table className="library__table result-table">
            <tbody>
              <Row
                label={t('consumption.netInvestment')}
                value={`${fmt(eco.netInvestmentChf)} CHF`}
              />
              <Row
                label={t('consumption.billWithout')}
                value={`${fmt(eco.billWithoutPvChf)} CHF`}
              />
              <Row label={t('consumption.billWith')} value={`${fmt(eco.billWithPvChf)} CHF`} />
              <Row
                label={t('consumption.payback')}
                value={
                  eco.paybackYears != null
                    ? `${fmt(eco.paybackYears, 1)} ${t('consumption.years')}`
                    : t('consumption.never')
                }
              />
              <Row label={t('consumption.npv')} value={`${fmt(eco.npvChf)} CHF`} />
              <Row
                label={t('consumption.lcoe')}
                value={`${fmt(eco.lcoeChfKwh * 100, 1)} ct./kWh`}
              />
            </tbody>
          </table>
        </>
      )}
      {eco && !hasTariffs && <p className="panel-hint">{t('consumption.noTariffs')}</p>}
    </Panel>
  );
}

/** One result line: label and value (long amounts do not fit two stats a row). */
function Row({ label, value }: { label: string; value: string }) {
  return (
    <tr>
      <td>{label}</td>
      <td className="result-table__value">{value}</td>
    </tr>
  );
}

/** Monthly bars: the PV (used on site, fed in) next to the consumption. */
function MonthlyFlows({ monthly }: { monthly: Totals[] }) {
  const { t, i18n } = useTranslation();
  const max = Math.max(1, ...monthly.map((m) => Math.max(m.pvKwh, m.loadKwh)));
  const fmt = (v: number) =>
    new Intl.NumberFormat(i18n.language, { maximumFractionDigits: 0 }).format(v);
  const h = (v: number) => `${String((v / max) * 100)}%`;
  return (
    <>
      <div className="flow-bars" role="img" aria-label={t('consumption.monthly')}>
        {monthly.map((m, i) => {
          const self = m.directKwh + m.dischargeKwh;
          return (
            <div
              key={i}
              className="flow-bars__month"
              title={t('consumption.monthTip', {
                self: fmt(self),
                feed: fmt(m.feedInKwh),
                load: fmt(m.loadKwh),
              })}
            >
              <div className="flow-bars__pair">
                <div className="flow-bars__pv">
                  <span className="flow-bars__feed" style={{ height: h(m.feedInKwh) }} />
                  <span className="flow-bars__self" style={{ height: h(self) }} />
                </div>
                <span className="flow-bars__load" style={{ height: h(m.loadKwh) }} />
              </div>
              <small>{t(`production.months.${String(i)}`)}</small>
            </div>
          );
        })}
      </div>
      <div className="flow-bars__legend">
        <span className="flow-bars__key flow-bars__key--self">{t('consumption.selfUsed')}</span>
        <span className="flow-bars__key flow-bars__key--feed">{t('consumption.feedIn')}</span>
        <span className="flow-bars__key flow-bars__key--load">{t('consumption.load')}</span>
      </div>
    </>
  );
}
