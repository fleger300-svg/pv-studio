import { useEffect, useMemo, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { create } from 'zustand';
import { Button, Panel, Select, Toggle } from '@pv/ui';
import type {
  BuildingCategory,
  Device,
  Earthing,
  InstallMethod,
  LightningProtection,
  NibtReport,
  NibtSettings_Serialize,
  RcdType,
  SpdType,
  Status,
} from '../bindings';
import { runCommand, toCommandError } from '../commands/runCommand';
import { NumberField, TextField } from '../forms/fields';
import { api, unwrap } from '../ipc';
import { normalizeWiring } from '../panels/wiringModel';
import { useProjectStore } from '../store/project';
import { useToastStore } from '../store/toast';
import { DEFAULT_NIBT, tMsg, toDxf, toSvg } from './model';

/** NIBT view state (UI only). */
interface NibtViewState {
  open: boolean;
  setOpen: (open: boolean) => void;
}

export const useNibtStore = create<NibtViewState>()((set) => ({
  open: false,
  setOpen: (open) => {
    set({ open });
  },
}));

function report(e: unknown) {
  useToastStore.getState().push(toCommandError(e));
}

/** Writes the NIBT facts into the wiring: one `SetWiring`, one undo step. */
async function setNibt(patch: Partial<NibtSettings_Serialize>): Promise<boolean> {
  const summary = useProjectStore.getState().summary;
  if (!summary) return false;
  const wiring = normalizeWiring(summary.wiring);
  const next = { ...wiring, nibt: { ...wiring.nibt, ...patch } };
  return (await runCommand('apply', { type: 'SetWiring', wiring: next })) !== null;
}

const STATUS_ORDER: Status[] = ['mandatory', 'companyStandard', 'optional', 'notRequired'];

/**
 * Protections required by the NIBT (SN 411000) for the design, the site facts they depend
 * on, and the single-line diagram (SVG preview, DXF / SVG export).
 */
export function NibtView() {
  const { t, i18n } = useTranslation();
  const open = useNibtStore((s) => s.open);
  const setOpen = useNibtStore((s) => s.setOpen);
  const summary = useProjectStore((s) => s.summary);
  const [result, setResult] = useState<NibtReport | null>(null);
  const n = useMemo(
    () => (summary ? normalizeWiring(summary.wiring).nibt : DEFAULT_NIBT),
    [summary],
  );

  useEffect(() => {
    if (!open || !summary) return;
    const date = new Date().toLocaleDateString('fr-CH');
    unwrap(api.nibtReport(date))
      .then(setResult)
      .catch((e: unknown) => {
        setResult(null);
        report(e);
      });
  }, [open, summary]);

  const svg = useMemo(
    () => (result ? toSvg(result.diagram, t) : ''),
    // The texts follow the language.
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [result, t, i18n.language],
  );

  const save = async (kind: 'dxf' | 'svg', path: string | null = null) => {
    if (!result || !summary) return;
    const text = kind === 'dxf' ? toDxf(result.diagram, t) : svg;
    try {
      const saved = await unwrap(
        api.saveDrawing(`${summary.name} - ${t('nibt.ui.fileName')}.${kind}`, kind, text, path),
      );
      if (saved) useToastStore.getState().push({ key: 'nibt.ui.saved', params: { path: saved } });
    } catch (e) {
      report(e);
    }
  };

  // Development builds: automated checks export without the native dialog.
  useEffect(() => {
    if (!import.meta.env.DEV || !open) return;
    const w = window as unknown as {
      __pvNibtSave?: (kind: 'dxf' | 'svg', p: string) => Promise<void>;
    };
    w.__pvNibtSave = (kind, p) => save(kind, p);
    return () => {
      delete w.__pvNibtSave;
    };
  });

  if (!open || !summary) return null;
  const ev = result?.evaluation;
  const blocking = ev ? ev.errors.length + ev.earthingFailures.length : 0;
  return (
    <section className="library quote nibt" aria-label={t('nibt.ui.title')}>
      <header className="library__bar">
        <h2 className="library__title">{t('nibt.ui.title')}</h2>
        <span className="quote__source">{t('nibt.ui.subtitle')}</span>
        <div className="topbar__spacer" />
        <Button variant="secondary" disabled={!result} onClick={() => void save('svg')}>
          {t('nibt.ui.exportSvg')}
        </Button>
        <Button variant="secondary" disabled={!result} onClick={() => void save('dxf')}>
          {t('nibt.ui.exportDxf')}
        </Button>
        <Button
          onClick={() => {
            setOpen(false);
          }}
        >
          {t('nibt.ui.close')}
        </Button>
      </header>
      <div className="quote__body">
        <div className="quote__side">
          {result && <Findings result={result} blocking={blocking} />}
          <SiteFacts n={n} />
          <BoardFacts n={n} />
          <StorageFacts n={n} />
        </div>
        <div className="quote__main">
          {result && result.evaluation.devices.length > 0 && <Devices result={result} />}
          {result && (
            <div
              className="nibt__drawing"
              role="img"
              aria-label={t('nibt.ui.drawing')}
              dangerouslySetInnerHTML={{ __html: svg }}
            />
          )}
        </div>
      </div>
    </section>
  );
}

function Findings({ result, blocking }: { result: NibtReport; blocking: number }) {
  const { t } = useTranslation();
  const ev = result.evaluation;
  return (
    <Panel title={t('nibt.ui.findings')}>
      <p className={blocking > 0 ? 'nibt__verdict nibt__verdict--bad' : 'nibt__verdict'}>
        {blocking > 0 ? t('nibt.ui.blocking', { count: blocking }) : t('nibt.ui.ok')}
      </p>
      {result.skipped.length > 0 && (
        <p className="quote__note">{t('nibt.ui.skipped', { names: result.skipped.join(', ') })}</p>
      )}
      {ev.devices.length === 0 && <p className="quote__note">{t('nibt.ui.noInverter')}</p>}
      <ul className="quote__warnings nibt__list">
        {ev.errors.map((m, i) => (
          <li key={`e${String(i)}`} className="nibt__error">
            {tMsg(t, m)}
          </li>
        ))}
        {ev.earthingFailures.map((m, i) => (
          <li key={`g${String(i)}`} className="nibt__error">
            {tMsg(t, m)}
          </li>
        ))}
        {ev.warnings.map((m, i) => (
          <li key={`w${String(i)}`}>{tMsg(t, m)}</li>
        ))}
      </ul>
      {ev.devices.length > 0 && (
        <p className="quote__note">
          {t('nibt.ui.scheme', { scheme: ev.spdScheme, lcrit: Math.round(ev.lCritM) })}
        </p>
      )}
    </Panel>
  );
}

function Devices({ result }: { result: NibtReport }) {
  const { t } = useTranslation();
  const names = result.inverters.map(([name]) => name);
  const sorted = [...result.evaluation.devices].sort(
    (a, b) => STATUS_ORDER.indexOf(a.status) - STATUS_ORDER.indexOf(b.status),
  );
  const where = (d: Device) =>
    d.inverter != null ? (names[d.inverter] ?? '') : t('nibt.ui.building');
  return (
    <table className="quote__table nibt__devices">
      <thead>
        <tr>
          <th>{t('nibt.ui.status')}</th>
          <th>{t('nibt.ui.device')}</th>
          <th>{t('nibt.ui.where')}</th>
          <th>{t('nibt.ui.ref')}</th>
          <th>{t('nibt.ui.reason')}</th>
        </tr>
      </thead>
      <tbody>
        {sorted.map((d, i) => (
          <tr key={i} className={`nibt__device nibt__device--${d.status}`}>
            <td>{t(`nibt.ui.statuses.${d.status}`)}</td>
            <td>{tMsg(t, d.label)}</td>
            <td>{where(d)}</td>
            <td>{d.nibtRef}</td>
            <td>{d.reason.map((m) => tMsg(t, m)).join(' ')}</td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}

function num(
  t: (k: string) => string,
  n: NibtSettings_Serialize,
  key:
    | 'serviceFuseA'
    | 'subscriberBreakerA'
    | 'mainCableMm2'
    | 'mainCableParallel'
    | 'foundationEarthMm2'
    | 'dcInsideM'
    | 'inverterToOriginM'
    | 'ambientC'
    | 'groupedCircuits'
    | 'spdMaxBackupA'
    | 'batteryAcKw',
  unit: string,
  min: number,
  max: number,
  decimals = 0,
) {
  return (
    <NumberField
      key={key}
      label={t(`nibt.ui.fields.${key}`)}
      unit={unit}
      min={min}
      max={max}
      decimals={decimals}
      value={n[key]}
      onCommit={(v) => (v === null ? Promise.resolve(false) : setNibt({ [key]: v }))}
    />
  );
}

function SiteFacts({ n }: { n: NibtSettings_Serialize }) {
  const { t } = useTranslation();
  const opts = <T extends string>(values: readonly T[], prefix: string) =>
    values.map((v) => ({ value: v, label: t(`${prefix}.${v}`) }));
  return (
    <Panel title={t('nibt.ui.site')}>
      <Select<Earthing>
        label={t('nibt.ui.fields.earthing')}
        value={n.earthing}
        options={(['TN-C-S', 'TN-S', 'TT'] as const).map((v) => ({ value: v, label: v }))}
        onChange={(v) => void setNibt({ earthing: v })}
      />
      <Select<BuildingCategory>
        label={t('nibt.ui.fields.building')}
        value={n.building}
        options={opts(
          ['villa', 'multi', 'public', 'safety', 'medical', 'risk', 'commercial'] as const,
          'nibt.ui.buildings',
        )}
        onChange={(v) => void setNibt({ building: v })}
      />
      <Select<LightningProtection>
        label={t('nibt.ui.fields.lightning')}
        value={n.lightning}
        options={opts(
          ['none', 'separationKept', 'separationNotKept'] as const,
          'nibt.ui.lightnings',
        )}
        onChange={(v) => void setNibt({ lightning: v })}
      />
      <Select<'north' | 'south'>
        label={t('nibt.ui.fields.alps')}
        value={n.alps}
        options={opts(['north', 'south'] as const, 'nibt.ui.alpsSides')}
        onChange={(v) => void setNibt({ alps: v })}
      />
      <Toggle
        label={t('nibt.ui.fields.valueAbove50xSpd')}
        checked={n.valueAbove50xSpd}
        onChange={(v) => void setNibt({ valueAbove50xSpd: v })}
      />
      <div className="form-grid">
        {num(t, n, 'dcInsideM', 'm', 0, 500, 1)}
        {num(t, n, 'inverterToOriginM', 'm', 0, 500, 1)}
      </div>
      <Toggle
        label={t('nibt.ui.fields.combinerBox')}
        checked={n.combinerBox}
        onChange={(v) => void setNibt({ combinerBox: v })}
      />
    </Panel>
  );
}

function BoardFacts({ n }: { n: NibtSettings_Serialize }) {
  const { t } = useTranslation();
  const spd = (key: 'existingOriginSpd' | 'gridOperatorSpd') => (
    <Select<'none' | SpdType>
      label={t(`nibt.ui.fields.${key}`)}
      value={n[key] ?? 'none'}
      options={[
        { value: 'none', label: t('nibt.ui.noSpd') },
        ...(['1', '2', '1+2'] as const).map((v) => ({
          value: v,
          label: t('nibt.ui.spdType', { type: v }),
        })),
      ]}
      onChange={(v) => {
        const { existingOriginSpd, gridOperatorSpd, ...rest } = n;
        const spds = { existingOriginSpd, gridOperatorSpd, [key]: v === 'none' ? undefined : v };
        void runSet({
          ...rest,
          ...(spds.existingOriginSpd ? { existingOriginSpd: spds.existingOriginSpd } : {}),
          ...(spds.gridOperatorSpd ? { gridOperatorSpd: spds.gridOperatorSpd } : {}),
        });
      }}
    />
  );
  return (
    <Panel title={t('nibt.ui.board')}>
      <div className="form-grid">
        {num(t, n, 'serviceFuseA', 'A', 6, 1600)}
        {num(t, n, 'subscriberBreakerA', 'A', 6, 1600)}
        {num(t, n, 'mainCableMm2', 'mm²', 1.5, 300, 1)}
        {num(t, n, 'mainCableParallel', '', 1, 8)}
        {num(t, n, 'foundationEarthMm2', 'mm²', 6, 95)}
        {num(t, n, 'spdMaxBackupA', 'A', 16, 630)}
        {num(t, n, 'ambientC', '°C', -10, 70)}
        {num(t, n, 'groupedCircuits', '', 1, 20)}
      </div>
      <Select<InstallMethod>
        label={t('nibt.ui.fields.installMethod')}
        value={n.installMethod}
        options={(['A1', 'A2', 'B1', 'B2', 'C', 'E', 'D1'] as const).map((v) => ({
          value: v,
          label: v,
        }))}
        onChange={(v) => void setNibt({ installMethod: v })}
      />
      {spd('existingOriginSpd')}
      {spd('gridOperatorSpd')}
      <Toggle
        label={t('nibt.ui.fields.rcdUpstreamOfSpd')}
        checked={n.rcdUpstreamOfSpd}
        onChange={(v) => void setNibt({ rcdUpstreamOfSpd: v })}
      />
      <RcdSelect n={n} field="inverterRcd" />
      <TextField
        label={t('nibt.ui.fields.meterNumber')}
        value={n.meterNumber}
        allowEmpty
        onCommit={(v) => setNibt({ meterNumber: v })}
      />
    </Panel>
  );
}

/** Replaces the whole NIBT facts (to remove an optional field). */
async function runSet(nibt: NibtSettings_Serialize): Promise<boolean> {
  const summary = useProjectStore.getState().summary;
  if (!summary) return false;
  const wiring = { ...normalizeWiring(summary.wiring), nibt };
  return (await runCommand('apply', { type: 'SetWiring', wiring })) !== null;
}

/** RCD choices: the datasheet's, or a type and sensitivity chosen by hand. */
const RCD_CHOICES: readonly [RcdType, number][] = [
  ['A', 30],
  ['A', 100],
  ['A', 300],
  ['F', 30],
  ['F', 300],
  ['B', 30],
  ['B', 300],
];

function RcdSelect({
  n,
  field,
}: {
  n: NibtSettings_Serialize;
  field: 'inverterRcd' | 'batteryRcd';
}) {
  const { t } = useTranslation();
  const auto = '__auto__';
  const value = n[field];
  return (
    <Select<string>
      label={t(`nibt.ui.fields.${field}`)}
      value={value ? `${value[0]}:${String(value[1])}` : auto}
      options={[
        { value: auto, label: t('nibt.ui.rcdAuto') },
        ...RCD_CHOICES.map(([type, ma]) => ({
          value: `${type}:${String(ma)}`,
          label: t('nibt.ui.rcdChoice', { type, ma }),
        })),
      ]}
      onChange={(v) => {
        const { inverterRcd, batteryRcd, ...rest } = n;
        const rcds = { inverterRcd, batteryRcd };
        if (v === auto) rcds[field] = undefined;
        else {
          const [type, ma] = v.split(':');
          rcds[field] = [type as RcdType, Number(ma)];
        }
        void runSet({
          ...rest,
          ...(rcds.inverterRcd ? { inverterRcd: rcds.inverterRcd } : {}),
          ...(rcds.batteryRcd ? { batteryRcd: rcds.batteryRcd } : {}),
        });
      }}
    />
  );
}

function StorageFacts({ n }: { n: NibtSettings_Serialize }) {
  const { t } = useTranslation();
  const ev = n.ev;
  return (
    <Panel title={t('nibt.ui.storage')}>
      <Select<'dc' | 'ac'>
        label={t('nibt.ui.fields.batteryCoupling')}
        value={n.batteryCoupling}
        options={(['dc', 'ac'] as const).map((v) => ({
          value: v,
          label: t(`nibt.ui.couplings.${v}`),
        }))}
        onChange={(v) => void setNibt({ batteryCoupling: v })}
      />
      {n.batteryCoupling === 'ac' && (
        <>
          <div className="form-grid">{num(t, n, 'batteryAcKw', 'kW', 0, 1000, 1)}</div>
          <RcdSelect n={n} field="batteryRcd" />
        </>
      )}
      <Toggle
        label={t('nibt.ui.fields.ev')}
        checked={ev != null}
        onChange={(on) => {
          const next = { ...n };
          if (on) next.ev = { model: '', powerKw: 11, phases: 3 };
          else delete next.ev;
          void runSet(next);
        }}
      />
      {ev && (
        <div className="form-grid">
          <NumberField
            label={t('nibt.ui.fields.evPowerKw')}
            unit="kW"
            min={1}
            max={350}
            decimals={1}
            value={ev.powerKw}
            onCommit={(v) =>
              v === null ? Promise.resolve(false) : setNibt({ ev: { ...ev, powerKw: v } })
            }
          />
          <NumberField
            label={t('nibt.ui.fields.evCableM')}
            unit="m"
            min={0}
            max={500}
            decimals={1}
            allowEmpty
            value={ev.cableM ?? null}
            onCommit={(v) => {
              const next = { ...ev };
              if (v === null) delete next.cableM;
              else next.cableM = v;
              return setNibt({ ev: next });
            }}
          />
        </div>
      )}
      {ev && (
        <Select<'1' | '3'>
          label={t('nibt.ui.fields.evPhases')}
          value={ev.phases === 1 ? '1' : '3'}
          options={[
            { value: '1', label: t('nibt.ui.phases', { count: 1 }) },
            { value: '3', label: t('nibt.ui.phases', { count: 3 }) },
          ]}
          onChange={(v) => void setNibt({ ev: { ...ev, phases: Number(v) } })}
        />
      )}
    </Panel>
  );
}
