import { Fragment, useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { api, unwrap } from '../ipc';

/** A value of the statics engine with everything that explains it (pv-statics `Traced`). */
export interface Traced {
  symbol: string;
  value: number;
  unit: string;
  formula: string;
  reference: { document: string; clause: string } | null;
  inputs: { symbol: string; value: number; unit: string }[];
  assumptions: { key: string; detail: string }[];
}

interface ZoneLoads {
  zone: string;
  cp: { pressure: Traced; suction: Traced };
  wind_pressure: Traced;
  wind_suction: Traced;
  uls: { pressure_perp: Traced; uplift_perp: Traced };
}

interface RailCheck {
  bending_utilisation: Traced;
  deflection_utilisation: Traced;
  max_span: Traced;
}

interface ZoneDescent {
  zone: string;
  result: {
    top_rail: RailCheck | null;
    bottom_rail: RailCheck;
    fixation_spacing: Traced;
    bottom_rail_spacing: Traced | null;
    fixation_forces: {
      tributary_area: Traced;
      uls_pressure_perp: number;
      uls_uplift_perp: number;
    };
    fixation_check: { perpendicular_utilisation: Traced; parallel_utilisation: Traced } | null;
  };
}

export interface NoteData {
  loads: {
    snow: Record<string, unknown>;
    wind: Record<string, unknown>;
    dead_load: Record<string, unknown>;
    importance_factor: Traced;
    zones: ZoneLoads[];
  } | null;
  descent: ZoneDescent[] | null;
  ballast: { total_blocks: number } | null;
}

const UNITS: Record<string, string> = {
  dimensionless: '',
  metre: 'm',
  square_metre: 'm²',
  degree: '°',
  year: 'a',
  kilogram: 'kg',
  kilogram_per_square_metre: 'kg/m²',
  kilo_newton: 'kN',
  kilo_newton_per_square_metre: 'kN/m²',
};

export function isTraced(v: unknown): v is Traced {
  return typeof v === 'object' && v !== null && 'symbol' in v && 'formula' in v && 'value' in v;
}

/** The traced values of an engine result, in field order (nested results are not walked). */
export function tracedOf(o: Record<string, unknown>): Traced[] {
  return Object.values(o).filter(isTraced);
}

/** Zone that governs a field: its largest utilisation (rails and fixation). */
export function governing(zones: ZoneDescent[]): ZoneDescent | undefined {
  const eta = (z: ZoneDescent) =>
    Math.max(
      z.result.bottom_rail.bending_utilisation.value,
      z.result.bottom_rail.deflection_utilisation.value,
      z.result.top_rail?.bending_utilisation.value ?? 0,
      z.result.top_rail?.deflection_utilisation.value ?? 0,
      z.result.fixation_check?.perpendicular_utilisation.value ?? 0,
    );
  return zones.reduce<ZoneDescent | undefined>(
    (g, z) => (!g || eta(z) > eta(g) ? z : g),
    undefined,
  );
}

function num(v: number, digits: number, lang: string) {
  return Number.isFinite(v)
    ? v.toLocaleString(lang, { minimumFractionDigits: digits, maximumFractionDigits: digits })
    : '—';
}

function digitsFor(v: number) {
  const a = Math.abs(v);
  return a >= 100 ? 0 : a >= 10 ? 1 : a >= 1 ? 2 : 3;
}

function TracedRow({ v, lang }: { v: Traced; lang: string }) {
  const value = `${num(v.value, digitsFor(v.value), lang)} ${UNITS[v.unit] ?? ''}`.trim();
  return (
    <tr>
      <th>{v.symbol}</th>
      <td className="report__num">{value}</td>
      <td>
        {v.formula}
        {v.inputs.length > 0 && (
          <div className="report__small">
            {v.inputs
              .map((i) =>
                `${i.symbol} = ${num(i.value, digitsFor(i.value), lang)} ${UNITS[i.unit] ?? ''}`.trim(),
              )
              .join(' · ')}
          </div>
        )}
        {v.assumptions.map((a) => (
          <div key={a.key + a.detail} className="report__small">
            {a.detail}
          </div>
        ))}
      </td>
      <td>{v.reference ? `${v.reference.document}, ${v.reference.clause}` : ''}</td>
    </tr>
  );
}

function TracedTable({ items, lang }: { items: Traced[]; lang: string }) {
  const { t } = useTranslation();
  return (
    <table className="report__note-table">
      <thead>
        <tr>
          <th>{t('note.symbol')}</th>
          <th>{t('note.value')}</th>
          <th>{t('note.formula')}</th>
          <th>{t('note.reference')}</th>
        </tr>
      </thead>
      <tbody>
        {items.map((v, k) => (
          <TracedRow key={`${v.symbol}-${String(k)}`} v={v} lang={lang} />
        ))}
      </tbody>
    </table>
  );
}

/** Calculation note of one field: load basis, every zone, the governing zone in detail. */
export function FieldNote({ title, data }: { title: string; data: NoteData }) {
  const { t, i18n } = useTranslation();
  const lang = i18n.language;
  const pct = (v: number | undefined) => (v === undefined ? '—' : `${num(v * 100, 0, lang)} %`);
  const loads = data.loads;
  const descent = data.descent ?? [];
  const g = governing(descent);
  const gz = g ? loads?.zones.find((z) => z.zone === g.zone) : undefined;
  const tag = (v: Traced, label: string): Traced => ({ ...v, symbol: `${v.symbol} (${label})` });
  return (
    <section className="report__note-field">
      <h3>{title}</h3>
      {loads ? (
        <>
          <h4>{t('note.basis')}</h4>
          <TracedTable
            lang={lang}
            items={[
              ...tracedOf(loads.snow),
              ...tracedOf(loads.wind),
              ...tracedOf(loads.dead_load),
              loads.importance_factor,
            ]}
          />
          <h4>{t('note.zones')}</h4>
          <table className="report__note-table">
            <thead>
              <tr>
                <th>{t('note.zone')}</th>
                <th>c_pe,+ / c_pe,−</th>
                <th>
                  q_d,⊥ ({t('note.pressure')} / {t('note.uplift')}) [kN/m²]
                </th>
                {descent.length > 0 && (
                  <>
                    <th>s_fix [m]</th>
                    <th>F_d,⊥ [kN]</th>
                    <th>η {t('note.rails')}</th>
                    <th>η {t('note.fixation')}</th>
                  </>
                )}
              </tr>
            </thead>
            <tbody>
              {loads.zones.map((z) => {
                const d = descent.find((x) => x.zone === z.zone);
                const rail = d
                  ? Math.max(
                      d.result.bottom_rail.bending_utilisation.value,
                      d.result.bottom_rail.deflection_utilisation.value,
                      d.result.top_rail?.bending_utilisation.value ?? 0,
                      d.result.top_rail?.deflection_utilisation.value ?? 0,
                    )
                  : undefined;
                return (
                  <tr key={z.zone}>
                    <th>{t(`note.zone_${z.zone}`)}</th>
                    <td className="report__num">
                      {num(z.cp.pressure.value, 2, lang)} / {num(z.cp.suction.value, 2, lang)}
                    </td>
                    <td className="report__num">
                      {num(z.uls.pressure_perp.value, 3, lang)} /{' '}
                      {num(z.uls.uplift_perp.value, 3, lang)}
                    </td>
                    {descent.length > 0 && (
                      <>
                        <td className="report__num">
                          {d ? num(d.result.fixation_spacing.value, 3, lang) : '—'}
                        </td>
                        <td className="report__num">
                          {d
                            ? `${num(d.result.fixation_forces.uls_pressure_perp, 3, lang)} / ${num(
                                d.result.fixation_forces.uls_uplift_perp,
                                3,
                                lang,
                              )}`
                            : '—'}
                        </td>
                        <td className="report__num">{pct(rail)}</td>
                        <td className="report__num">
                          {pct(d?.result.fixation_check?.perpendicular_utilisation.value)}
                        </td>
                      </>
                    )}
                  </tr>
                );
              })}
            </tbody>
          </table>
        </>
      ) : (
        <p>{t('note.unavailable')}</p>
      )}
      {g && (
        <>
          <h4>{t('note.governing', { zone: t(`note.zone_${g.zone}`) })}</h4>
          <TracedTable
            lang={lang}
            items={[
              ...(gz
                ? [
                    gz.cp.pressure,
                    gz.cp.suction,
                    gz.wind_pressure,
                    gz.wind_suction,
                    gz.uls.pressure_perp,
                    gz.uls.uplift_perp,
                  ]
                : []),
              ...(g.result.top_rail
                ? [
                    g.result.top_rail.bending_utilisation,
                    g.result.top_rail.deflection_utilisation,
                    g.result.top_rail.max_span,
                  ].map((v) => tag(v, t('note.topRail')))
                : []),
              ...(g.result.bottom_rail_spacing ? [g.result.bottom_rail_spacing] : []),
              ...[
                g.result.bottom_rail.bending_utilisation,
                g.result.bottom_rail.deflection_utilisation,
                g.result.bottom_rail.max_span,
              ].map((v) => tag(v, t('note.bottomRail'))),
              g.result.fixation_spacing,
              g.result.fixation_forces.tributary_area,
              ...(g.result.fixation_check
                ? [
                    g.result.fixation_check.perpendicular_utilisation,
                    g.result.fixation_check.parallel_utilisation,
                  ]
                : []),
            ]}
          />
        </>
      )}
      {data.ballast && <p>{t('report.ballast', { count: data.ballast.total_blocks })}</p>}
    </section>
  );
}

/** Statics calculation note of every field of the project (report section). */
export function StaticsNote({ fieldName }: { fieldName: (arrayId: string) => string }) {
  const { t } = useTranslation();
  const [notes, setNotes] = useState<{ arrayId: string; data: NoteData }[] | null>(null);
  useEffect(() => {
    unwrap(api.staticsNote())
      .then((list) => {
        setNotes(list.map((n) => ({ arrayId: n.arrayId, data: JSON.parse(n.json) as NoteData })));
      })
      .catch(() => {
        setNotes(null);
      });
  }, []);
  if (!notes || notes.length === 0) return null;
  return (
    <section className="report__calc">
      <h2>{t('note.title')}</h2>
      <p>{t('note.intro')}</p>
      {notes.map((n) => (
        <Fragment key={n.arrayId}>
          <FieldNote title={fieldName(n.arrayId)} data={n.data} />
        </Fragment>
      ))}
    </section>
  );
}
