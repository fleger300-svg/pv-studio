import { useEffect, useState } from 'react';
import { createPortal } from 'react-dom';
import { useTranslation } from 'react-i18next';
import { create } from 'zustand';
import { Button } from '@pv/ui';
import type {
  BallastSheet_Serialize,
  NibtReport,
  StringPlan_Serialize,
  VariantList,
  CablingReport,
  BomReport_Serialize,
  ConsumptionReport_Serialize,
  FieldReport_Serialize,
  WiringReport_Serialize,
  YieldReport,
} from '../bindings';
import { api, unwrap } from '../ipc';
import { CABLE_TOTAL_KEYS } from '../panels/wiringModel';
import { toCommandError } from '../commands/runCommand';
import { toSvg as nibtSvg } from '../nibt/model';
import { planPages, toSvg } from '../stringPlan/model';
import { loadHidden, loadTitle } from '../stringPlan/prefs';
import { applyEdits, loadEdits } from '../stringPlan/edits';
import { useProjectStore } from '../store/project';
import { useToastStore } from '../store/toast';
import { VARIANT_ROWS, variantCell } from '../variants/rows';
import { StaticsNote } from './StaticsNote';
import { bannerUrl, logoDataUri, pageRules } from './brand';

interface ReportState {
  open: boolean;
  setOpen: (open: boolean) => void;
}

export const useReportStore = create<ReportState>()((set) => ({
  open: false,
  setOpen: (open) => {
    set({ open });
  },
}));

/**
 * Project report (A4, printable; « Imprimer → Enregistrer en PDF »): location and weather,
 * buildings and fields, statics per field, bill of materials (quantities), inverters and
 * string plan (Voc × kT), yield and energy balance, the house plans (strings, ballast) and
 * the comparison of the variants. Built from the same engines as the screens: the report
 * always matches the model. Saved as PDF by the webview's printer (`save_pdf`).
 */
export function ReportView() {
  const { t, i18n } = useTranslation();
  const open = useReportStore((s) => s.open);
  const setOpen = useReportStore((s) => s.setOpen);
  const summary = useProjectStore((s) => s.summary);
  const [statics, setStatics] = useState<FieldReport_Serialize[]>([]);
  const [bom, setBom] = useState<BomReport_Serialize | null>(null);
  const [wiring, setWiring] = useState<WiringReport_Serialize | null>(null);
  const [cabling, setCabling] = useState<CablingReport | null>(null);
  const [yieldReport, setYield] = useState<YieldReport | null>(null);
  const [consumption, setConsumption] = useState<ConsumptionReport_Serialize | null>(null);
  const [plan, setPlan] = useState<StringPlan_Serialize | null>(null);
  const [ballast, setBallast] = useState<BallastSheet_Serialize | null>(null);
  const [variants, setVariants] = useState<VariantList | null>(null);
  const [nibt, setNibt] = useState<NibtReport | null>(null);
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    if (!open) return;
    void unwrap(api.getStaticsSnapshot()).then((s) => {
      setStatics(s.fields);
    });
    void unwrap(api.getBom()).then(setBom);
    void unwrap(api.wiringReport()).then(setWiring);
    void unwrap(api.cablingReport()).then(setCabling);
    unwrap(api.simulateYield())
      .then(setYield)
      .catch(() => {
        setYield(null);
      });
    // The plans with the title block of the « Plans » view; a plan that fails is left out.
    const projectId = useProjectStore.getState().summary?.projectId ?? '';
    const title = { ...loadTitle(projectId), date: new Date().toLocaleDateString('fr-CH') };
    unwrap(api.stringPlan(title))
      .then(setPlan)
      .catch(() => {
        setPlan(null);
      });
    unwrap(api.ballastPlan(title))
      .then(setBallast)
      .catch(() => {
        setBallast(null);
      });
    // The single-line diagram once inverters are wired; left out when it cannot be drawn.
    unwrap(api.nibtReport(title.date))
      .then(setNibt)
      .catch(() => {
        setNibt(null);
      });
    unwrap(api.variantList())
      .then(setVariants)
      .catch(() => {
        setVariants(null);
      });
    // No profile or no weather: the report has no consumption section.
    unwrap(api.consumptionReport())
      .then(setConsumption)
      .catch(() => {
        setConsumption(null);
      });
  }, [open]);

  const savePdf = async (path: string | null = null) => {
    if (!summary) return;
    setSaving(true);
    try {
      const saved = await unwrap(
        api.savePdf(`${summary.name} - ${t('report.fileName')}.pdf`, path, true),
      );
      if (saved) useToastStore.getState().push({ key: 'report.saved', params: { path: saved } });
    } catch (e) {
      useToastStore.getState().push(toCommandError(e));
    } finally {
      setSaving(false);
    }
  };

  // Development builds: automated checks save without the native dialog.
  useEffect(() => {
    if (!import.meta.env.DEV || !open) return;
    const w = window as unknown as { __pvReportPdf?: (p: string) => Promise<void> };
    w.__pvReportPdf = (p: string) => savePdf(p);
    return () => {
      delete w.__pvReportPdf;
    };
  });

  if (!open || !summary) return null;
  const n = (v: number, d = 1) =>
    new Intl.NumberFormat(i18n.language, { maximumFractionDigits: d }).format(v);
  const faceName = (id: string) => summary.roofFaces.find((f) => f.face.id === id)?.face.name ?? '';
  const total = bom?.outcome.status === 'ok' ? bom.outcome.bom.total : null;

  // On the page itself, not in the app's frame: the print style sheet lays it out alone.
  return createPortal(
    <div className="report-overlay">
      <div className="report-toolbar">
        <Button disabled={saving} onClick={() => void savePdf()}>
          {saving ? t('report.saving') : t('report.savePdf')}
        </Button>
        <Button
          variant="secondary"
          onClick={() => {
            window.print();
          }}
        >
          {t('report.print')}
        </Button>
        <Button
          variant="secondary"
          onClick={() => {
            setOpen(false);
          }}
        >
          {t('report.close')}
        </Button>
      </div>
      <style>
        {pageRules({
          category: t('report.category'),
          title: summary.name,
          footer: t('report.footer', { name: summary.name }),
        })}
      </style>
      <article className="report report--brand">
        {/* On screen only: in print, the page header draws it on every page. */}
        <div className="report__screen-head">
          <img src={logoDataUri(38)} alt="Younergy" />
          <div>
            <span>{t('report.category')}</span>
            <strong>{summary.name}</strong>
          </div>
        </div>
        <header className="report__banner" style={{ backgroundImage: `url("${bannerUrl}")` }}>
          <p className="report__kicker">{t('report.kicker')}</p>
          <h1>{summary.name}</h1>
          {summary.location?.label && <p>{summary.location.label}</p>}
        </header>

        <dl className="report__infos">
          <div>
            <dt>{t('report.project')}</dt>
            <dd>{summary.name}</dd>
          </div>
          <div>
            <dt>{t('location.address')}</dt>
            <dd>{summary.location?.label ?? '—'}</dd>
          </div>
          <div>
            <dt>{t('location.altitude')}</dt>
            <dd>{summary.location ? `${n(summary.location.altitudeM, 0)} m` : '—'}</dd>
          </div>
          <div>
            <dt>{t('location.irradiation')}</dt>
            <dd>
              {summary.weather
                ? `${n(summary.weather.annualGhiKwhM2, 0)} kWh/m² (${summary.weather.source})`
                : '—'}
            </dd>
          </div>
          <div>
            <dt>{t('report.dateLabel')}</dt>
            <dd>{new Date().toLocaleDateString(i18n.language)}</dd>
          </div>
          <div>
            <dt>{t('report.madeWith')}</dt>
            <dd>PV Studio</dd>
          </div>
        </dl>

        <h2>{t('report.fields')}</h2>
        <table>
          <thead>
            <tr>
              <th>{t('report.face')}</th>
              <th>{t('report.module')}</th>
              <th>{t('report.mounting')}</th>
              <th>{t('arrays.modules')}</th>
              <th>kWc</th>
            </tr>
          </thead>
          <tbody>
            {summary.arrays.map((a) => (
              <tr key={a.array.id}>
                <td>{faceName(a.array.roofFaceId)}</td>
                <td>{a.moduleLabel ?? '—'}</td>
                <td>{a.mountingLabel ?? '—'}</td>
                <td>{a.moduleCount}</td>
                <td>{n((a.moduleCount * summary.modulePeakPowerWp) / 1000, 2)}</td>
              </tr>
            ))}
          </tbody>
        </table>

        <h2>{t('report.statics')}</h2>
        <table>
          <tbody>
            {statics.map((f) => {
              const a = summary.arrays.find((x) => x.array.id === f.arrayId);
              return (
                <tr key={f.arrayId}>
                  <th>{a ? faceName(a.array.roofFaceId) : ''}</th>
                  <td>
                    {f.outcome.status === 'ok'
                      ? `${f.outcome.result.ok ? t('report.ok') : t('report.notOk')} · η max ${n(
                          (f.outcome.result.maxUtilisation ?? 0) * 100,
                          0,
                        )} %${
                          f.outcome.result.ballastBlocks
                            ? ` · ${t('report.ballast', { count: f.outcome.result.ballastBlocks })}`
                            : ''
                        }`
                      : t(f.outcome.error.key, f.outcome.error.params)}
                  </td>
                </tr>
              );
            })}
          </tbody>
        </table>
        <p className="report__note">{t('report.staticsNote')}</p>

        {total && (
          <>
            <h2>{t('report.bom')}</h2>
            <table>
              <thead>
                <tr>
                  <th>{t('report.article')}</th>
                  <th>{t('report.label')}</th>
                  <th>{t('report.quantity')}</th>
                  <th>{t('report.mass')}</th>
                </tr>
              </thead>
              <tbody>
                {total.lines.map((l) => (
                  <tr key={l.articleNo + l.label}>
                    <td>{l.articleNo}</td>
                    <td>{l.descriptions[i18n.language] ?? l.label}</td>
                    <td>{l.quantity}</td>
                    <td>{n(l.massKg)} kg</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </>
        )}

        {wiring && wiring.inverters.length > 0 && (
          <>
            <h2>{t('report.wiring')}</h2>
            {wiring.inverters.map((inv) => (
              <div key={inv.id}>
                <h3>
                  {inv.name} · {inv.model} · {t('connection.ratio')} {n(inv.dcAcRatio * 100)} %
                </h3>
                <table>
                  <thead>
                    <tr>
                      <th>{t('connection.tracker')}</th>
                      <th>{t('connection.strings')}</th>
                      <th>Voc STC</th>
                      <th>{t('connection.vocPlan')}</th>
                    </tr>
                  </thead>
                  <tbody>
                    {inv.trackers.flatMap((tr) =>
                      tr.strings.map((s, k) => (
                        <tr key={s.id}>
                          <td>{k === 0 ? tr.index + 1 : ''}</td>
                          <td>{t('connection.stringModules', { count: s.modules })}</td>
                          <td>{n(s.vocStcV)} V</td>
                          <td>{n(s.vocPlanV)} V</td>
                        </tr>
                      )),
                    )}
                  </tbody>
                </table>
              </div>
            ))}
          </>
        )}

        {cabling && cabling.strings.length > 0 && (
          <>
            <h2>{t('cabling.title')}</h2>
            <table>
              <thead>
                <tr>
                  <th>{t('cabling.string')}</th>
                  <th>{t('cabling.length')}</th>
                  <th>{t('cabling.section')}</th>
                  <th>{t('cabling.drop')}</th>
                  <th>{t('cabling.loss')}</th>
                </tr>
              </thead>
              <tbody>
                {cabling.strings.map((c) => {
                  const inv = summary.wiring.inverters.find((i) => i.id === c.inverter);
                  const k = summary.wiring.strings
                    .filter((x) => x.inverter === c.inverter)
                    .findIndex((x) => x.id === c.string);
                  return (
                    <tr key={c.string}>
                      <td>
                        {inv?.name ?? ''}·{k + 1}
                      </td>
                      <td>
                        {n(c.lengthM)} m{c.placed ? '' : ` (${t('cabling.assumed')})`}
                      </td>
                      <td>{n(c.sectionMm2)} mm²</td>
                      <td>{n(c.dropPct, 2)} %</td>
                      <td>{n(c.lossW, 0)} W</td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
            <table>
              <thead>
                <tr>
                  <th>{t('cabling.inverter')}</th>
                  <th>{t('cabling.length')}</th>
                  <th>{t('cabling.breaker')}</th>
                  <th>{t('cabling.section')}</th>
                  <th>{t('cabling.drop')}</th>
                </tr>
              </thead>
              <tbody>
                {cabling.ac.map((a) => (
                  <tr key={a.inverter}>
                    <td>{summary.wiring.inverters.find((i) => i.id === a.inverter)?.name ?? ''}</td>
                    <td>
                      {n(a.lengthM)} m{a.given ? '' : ` (${t('cabling.assumed')})`}
                    </td>
                    <td>{n(a.breakerA, 0)} A</td>
                    <td>
                      {t(a.phases >= 3 ? 'cabling.acCable3' : 'cabling.acCable1', {
                        section: n(a.sectionMm2),
                      })}
                    </td>
                    <td>{n(a.dropPct, 2)} %</td>
                  </tr>
                ))}
              </tbody>
            </table>
            <h3>{t('cabling.totalsTitle')}</h3>
            <ul>
              {cabling.totals.map((c) => (
                <li key={`${c.kind}-${String(c.sectionMm2)}`}>
                  {t(CABLE_TOTAL_KEYS[c.kind] ?? 'cabling.totalAc', {
                    section: n(c.sectionMm2),
                    cores: c.cores,
                  })}{' '}
                  : {n(c.lengthM, 0)} m
                </li>
              ))}
            </ul>
            <h3>{t('cabling.protectionsTitle')}</h3>
            <ul>
              {cabling.fuses
                .filter((f) => f.fuseA != null)
                .map((f) => (
                  <li key={`${f.inverter}-${String(f.tracker)}`}>
                    {t('cabling.fuse', {
                      inverter:
                        summary.wiring.inverters.find((i) => i.id === f.inverter)?.name ?? '',
                      tracker: f.tracker + 1,
                      strings: f.strings,
                      fuse: f.fuseA ?? 0,
                    })}
                  </li>
                ))}
              {cabling.recommendations.map((r) => (
                <li key={r.key}>{t(r.key, r.params)}</li>
              ))}
            </ul>
          </>
        )}

        {yieldReport && (
          <>
            <h2>{t('production.title')}</h2>
            <table>
              <tbody>
                <tr>
                  <th>{t('production.energy')}</th>
                  <td>{n(yieldReport.acEnergyKwh, 0)} kWh</td>
                </tr>
                <tr>
                  <th>{t('production.specific')}</th>
                  <td>{n(yieldReport.specificYield, 0)} kWh/kWc</td>
                </tr>
                <tr>
                  <th>{t('production.pr')}</th>
                  <td>{n(yieldReport.performanceRatio * 100)} %</td>
                </tr>
              </tbody>
            </table>
            <p className="report__note">
              {t('production.note', { source: yieldReport.weatherSource })}
            </p>
          </>
        )}

        {consumption && (
          <>
            <h2>{t('consumption.resultsTitle')}</h2>
            <table>
              <tbody>
                <tr>
                  <th>{t('consumption.load')}</th>
                  <td>{n(consumption.flows.year.loadKwh, 0)} kWh</td>
                </tr>
                <tr>
                  <th>{t('consumption.selfConsumption')}</th>
                  <td>{n(consumption.flows.selfConsumptionRate * 100)} %</td>
                </tr>
                <tr>
                  <th>{t('consumption.autarky')}</th>
                  <td>{n(consumption.flows.autarkyRate * 100)} %</td>
                </tr>
                <tr>
                  <th>{t('consumption.feedIn')}</th>
                  <td>{n(consumption.flows.year.feedInKwh, 0)} kWh</td>
                </tr>
                <tr>
                  <th>{t('consumption.grid')}</th>
                  <td>{n(consumption.flows.year.gridKwh, 0)} kWh</td>
                </tr>
                {summary.consumption.battery && (
                  <>
                    <tr>
                      <th>{t('consumption.batteryTitle')}</th>
                      <td>
                        {n(summary.consumption.battery.capacityKwh)} kWh /{' '}
                        {n(summary.consumption.battery.powerKw)} kW
                      </td>
                    </tr>
                    <tr>
                      <th>{t('consumption.cycles')}</th>
                      <td>{n(consumption.flows.batteryCycles, 0)}</td>
                    </tr>
                  </>
                )}
                {summary.consumption.battery && (
                  <tr>
                    <th>{t('consumption.strategy')}</th>
                    <td>
                      {summary.consumption.battery.peakLimitKw != null
                        ? t('consumption.strategyPeak')
                        : summary.consumption.battery.priceOptimised
                          ? t('consumption.strategyPrice')
                          : t('consumption.strategySelf')}
                    </td>
                  </tr>
                )}
                <tr>
                  <th>{t('consumption.tariff')}</th>
                  <td>
                    {summary.consumption.economics.tariff?.type === 'timeOfUse'
                      ? t('consumption.tariffTimeOfUse')
                      : summary.consumption.economics.tariff?.type === 'hourly'
                        ? t('consumption.tariffHourly')
                        : t('consumption.tariffFlat')}
                  </td>
                </tr>
                {summary.consumption.battery?.peakLimitKw != null && (
                  <tr>
                    <th>{t('consumption.peakLimit')}</th>
                    <td>{n(summary.consumption.battery.peakLimitKw)} kW</td>
                  </tr>
                )}
                <tr>
                  <th>{t('consumption.peakGrid')}</th>
                  <td>
                    {n(consumption.flows.peakGridKw)} kW ({t('consumption.peakLoad')} :{' '}
                    {n(Math.max(0, ...consumption.flows.monthlyLoadPeakKw))} kW)
                  </td>
                </tr>
              </tbody>
            </table>
            {consumption.withoutBattery && (
              <p className="report__note">
                {t('consumption.withoutBattery', {
                  self: `${n(consumption.withoutBattery.selfConsumptionRate * 100)} %`,
                  autarky: `${n(consumption.withoutBattery.autarkyRate * 100)} %`,
                })}
              </p>
            )}
            {(summary.consumption.economics.purchaseChfKwh ?? 0) > 0 && (
              <>
                <h3>{t('consumption.economicsResults')}</h3>
                <table>
                  <tbody>
                    <tr>
                      <th>{t('consumption.netInvestment')}</th>
                      <td>{n(consumption.economics.netInvestmentChf, 0)} CHF</td>
                    </tr>
                    <tr>
                      <th>{t('consumption.billWithout')}</th>
                      <td>{n(consumption.economics.billWithoutPvChf, 0)} CHF</td>
                    </tr>
                    <tr>
                      <th>{t('consumption.billWith')}</th>
                      <td>{n(consumption.economics.billWithPvChf, 0)} CHF</td>
                    </tr>
                    <tr>
                      <th>{t('consumption.payback')}</th>
                      <td>
                        {consumption.economics.paybackYears != null
                          ? `${n(consumption.economics.paybackYears)} ${t('consumption.years')}`
                          : t('consumption.never')}
                      </td>
                    </tr>
                    <tr>
                      <th>{t('consumption.npv')}</th>
                      <td>{n(consumption.economics.npvChf, 0)} CHF</td>
                    </tr>
                    <tr>
                      <th>{t('consumption.lcoe')}</th>
                      <td>{n(consumption.economics.lcoeChfKwh * 100)} ct./kWh</td>
                    </tr>
                  </tbody>
                </table>
              </>
            )}
            {consumption.filledHours > 0 && (
              <p className="report__note">
                {t('consumption.filledShort', { hours: consumption.filledHours })}
              </p>
            )}
          </>
        )}

        {variants && variants.variants.length >= 2 && (
          <>
            <h2>{t('report.variants')}</h2>
            <table className="report__variants">
              <thead>
                <tr>
                  <th />
                  {variants.variants.map((v) => (
                    <th key={v.id} className="num">
                      {v.name}
                      {v.active ? ' *' : ''}
                    </th>
                  ))}
                </tr>
              </thead>
              <tbody>
                {VARIANT_ROWS.map((row) => (
                  <tr key={row.key}>
                    <th>{t(`variants.rows.${row.key}`)}</th>
                    {variants.variants.map((v) => (
                      <td key={v.id} className="num">
                        {variantCell(row, v.figures ?? null, i18n.language)}
                      </td>
                    ))}
                  </tr>
                ))}
              </tbody>
            </table>
            <p className="report__note">
              {t('report.variantsNote')}
              {variants.variants.some((v) => v.stale) ? ` ${t('report.variantsStale')}` : ''}
            </p>
          </>
        )}

        <StaticsNote
          fieldName={(id) => {
            const a = summary.arrays.find((x) => x.array.id === id);
            return a ? faceName(a.array.roofFaceId) : '';
          }}
        />

        {plan &&
          plan.strings.length > 0 &&
          planPages(plan).map((page, k, all) => (
            <PlanPage
              key={k}
              title={
                all.length > 1
                  ? `${t('report.stringPlan')} (${k + 1}/${all.length})`
                  : t('report.stringPlan')
              }
              svg={toSvg(
                applyEdits(page, loadEdits(summary.projectId, 'strings', k)),
                t,
                loadHidden('strings'),
              )}
              sheet={page}
            />
          ))}
        {ballast && ballast.fields.length > 0 && (
          <PlanPage
            title={t('report.ballastPlan')}
            svg={toSvg(
              applyEdits(ballast, loadEdits(summary.projectId, 'ballast', 0)),
              t,
              loadHidden('ballast'),
            )}
            sheet={ballast}
          />
        )}
        {nibt && nibt.inverters.length > 0 && (
          <PlanPage
            title={t('report.nibtDiagram')}
            svg={nibtSvg(nibt.diagram, t)}
            sheet={nibt.diagram}
          />
        )}
      </article>
    </div>,
    document.body,
  );
}

/**
 * A house plan (A3 landscape) on a page of its own, turned a quarter (top to the left, as
 * landscape pages of a bound document) to fill the A4 portrait page: flat, its text would
 * shrink to a third.
 */
function PlanPage({
  title,
  svg,
  sheet,
}: {
  title: string;
  svg: string;
  sheet: { width: number; height: number };
}) {
  const { width: w, height: h } = sheet;
  // A sheet taller than wide (a long single-line diagram) stands as it is.
  if (h > w)
    return (
      <section className="report__plan">
        <h2>{title}</h2>
        <div
          className="report__sheet report__sheet--upright"
          style={{
            aspectRatio: `${w} / ${h}`,
            width: `${String(Math.min(84, ((84 * w) / h) * 1.43))}%`,
          }}
          dangerouslySetInnerHTML={{ __html: svg }}
        />
      </section>
    );
  return (
    <section className="report__plan">
      <h2>{title}</h2>
      <div className="report__sheet" style={{ aspectRatio: `${h} / ${w}` }}>
        <div
          className="report__sheet-turned"
          style={{ width: `${(w / h) * 100}%`, height: `${(h / w) * 100}%` }}
          // The plan's SVG, drawn by PV Studio itself (stringPlan/model.ts).
          dangerouslySetInnerHTML={{ __html: svg }}
        />
      </div>
    </section>
  );
}
