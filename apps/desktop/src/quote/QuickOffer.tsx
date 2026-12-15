import { useTranslation } from 'react-i18next';
import { Button, Panel, Select } from '@pv/ui';
import type {
  BatteryCoupling,
  InverterSet,
  QuickBattery,
  QuickDesign_Serialize,
  QuickSizing_Serialize,
  QuoteSettings_Serialize,
} from '../bindings';
import { runCommand } from '../commands/runCommand';
import { NumberField } from '../forms/fields';
import { useProjectStore } from '../store/project';

/** Short name of a catalog key (`Huawei SUN2000-10K | 10kW` → `Huawei SUN2000-10K`). */
const short = (key: string) => key.split(' | ')[0] ?? key;

const sameSet = (a: [string, number][], b: [string, number][]) =>
  a.length === b.length &&
  a.every(([k, n], i) => {
    const o = b[i];
    return o !== undefined && o[0] === k && o[1] === n;
  });

/**
 * Quick offer (project designed without 3-D): modules counted from the peak power typed in,
 * inverters chosen around a target DC/AC ratio — the cheapest set, another brand's, or the
 * user's — and the AC power handed to the quick simulation.
 */
export function QuickOffer({
  q,
  sizing,
  setQuote,
}: {
  q: QuoteSettings_Serialize;
  sizing: QuickSizing_Serialize;
  setQuote: (
    q: QuoteSettings_Serialize,
    patch: Partial<QuoteSettings_Serialize>,
  ) => Promise<boolean>;
}) {
  const { t, i18n } = useTranslation();
  const quick = useProjectStore((s) => s.summary?.quick);
  const f = (v: number, d = 1) =>
    new Intl.NumberFormat(i18n.language, { maximumFractionDigits: d }).format(v);
  const typed = (quick?.arrays ?? []).reduce((s, a) => s + a.peakKw, 0);
  const auto = '__auto__';
  const coupling = (c: BatteryCoupling) => t(c === 'dc' ? 'quote.quick.dc' : 'quote.quick.ac');
  const battery = (b: QuickBattery) =>
    t('quote.quick.setBattery', {
      packs: b.packs,
      name: short(b.key),
      kwh: f(b.kwh),
      coupling: coupling(b.coupling),
    });
  const set = (o: InverterSet) =>
    o.inverters.map(([k, n]) => `${String(n)} × ${short(k)}`).join(' + ') +
    (o.battery ? ` ${battery(o.battery)}` : '');
  const wantsBattery = q.quickBatteryKwh > 0;
  const simAc = quick?.inverterAcKw ?? null;
  const toSimulation = async () => {
    if (!quick) return false;
    const next: QuickDesign_Serialize = {
      arrays: (quick.arrays ?? []).map((a) => ({ ...a, freeStanding: a.freeStanding ?? false })),
      tempCoeffPctPerK: quick.tempCoeffPctPerK ?? -0.3,
      inverterEfficiencyPct: quick.inverterEfficiencyPct ?? 97.5,
      inverterAcKw: sizing.acKw,
    };
    return (await runCommand('apply', { type: 'SetQuick', quick: next })) !== null;
  };
  return (
    <Panel title={t('quote.quick.title')}>
      <p className="panel-hint">
        {t('quote.quick.modules', {
          n: sizing.modules,
          wp: f(sizing.moduleWp, 0),
          kwp: f(sizing.kwp, 2),
          typed: f(typed, 2),
        })}
      </p>
      <div className="form-grid">
        <NumberField
          label={t('quote.quick.ratio')}
          decimals={2}
          min={0.8}
          max={2}
          value={q.quickRatio}
          onCommit={(v) =>
            v === null ? Promise.resolve(false) : setQuote(q, { quickRatio: v, quickInverters: [] })
          }
        />
        <Select<string>
          label={t('quote.quick.brand')}
          value={q.quickBrand ?? auto}
          options={[
            { value: auto, label: t('quote.quick.anyBrand') },
            ...sizing.brands.map((b) => ({
              value: b,
              label: b.charAt(0).toUpperCase() + b.slice(1),
            })),
          ]}
          onChange={(v) =>
            void setQuote(q, { quickBrand: v === auto ? null : v, quickInverters: [] })
          }
        />
        <NumberField
          label={t('quote.quick.batteryKwh')}
          decimals={1}
          min={0}
          max={5000}
          value={q.quickBatteryKwh}
          onCommit={(v) =>
            setQuote(q, { quickBatteryKwh: v ?? 0, quickInverters: [], quickBattery: null })
          }
        />
        {wantsBattery && (
          <>
            <Select<string>
              label={t('quote.quick.coupling')}
              value={q.quickCoupling ?? auto}
              options={[
                { value: auto, label: t('quote.quick.couplingAuto') },
                { value: 'dc', label: t('quote.quick.couplingDc') },
                { value: 'ac', label: t('quote.quick.couplingAc') },
              ]}
              onChange={(v) =>
                void setQuote(q, {
                  quickCoupling: v === auto ? null : (v as BatteryCoupling),
                  quickInverters: [],
                })
              }
            />
            <Select<string>
              label={t('quote.quick.batteryProduct')}
              value={q.quickBattery ?? auto}
              options={[
                { value: auto, label: t('quote.quick.anyBattery') },
                ...sizing.batteries.map((k) => ({ value: k, label: short(k) })),
              ]}
              onChange={(v) =>
                void setQuote(q, { quickBattery: v === auto ? null : v, quickInverters: [] })
              }
            />
          </>
        )}
      </div>
      {sizing.options.length === 0 ? (
        <p role="alert" className="panel-hint quote__low">
          {t('quote.quick.none')}
        </p>
      ) : (
        <ul className="quick-offer__sets" aria-label={t('quote.quick.sets')}>
          {sizing.options.map((o, i) => {
            const chosen =
              sameSet(o.inverters, sizing.chosen) &&
              (o.battery?.key ?? null) === (sizing.battery?.key ?? null);
            return (
              <li key={`${o.brand}-${String(i)}`}>
                <button
                  type="button"
                  className="quick-offer__set"
                  aria-pressed={chosen}
                  onClick={() =>
                    void setQuote(
                      q,
                      i === 0 && !q.quickBrand
                        ? { quickInverters: [], quickBattery: q.quickBattery ?? null }
                        : { quickInverters: o.inverters, quickBattery: o.battery?.key ?? null },
                    )
                  }
                >
                  <span>{set(o)}</span>
                  <small>
                    {t('quote.quick.setFigures', {
                      ac: f(o.acKw),
                      ratio: f(sizing.kwp / o.acKw, 2),
                      cost: f(o.cost, 0),
                    })}
                  </small>
                </button>
              </li>
            );
          })}
        </ul>
      )}
      <p className="panel-hint">
        {t('quote.quick.chosen', {
          ac: f(sizing.acKw),
          ratio: sizing.acKw > 0 ? f(sizing.kwp / sizing.acKw, 2) : '—',
        })}{' '}
        {sizing.picked ? t('quote.quick.picked') : t('quote.quick.cheapest')}
      </p>
      {wantsBattery &&
        (sizing.battery ? (
          <p className="panel-hint">
            {t('quote.quick.batteryChosen', {
              packs: sizing.battery.packs,
              name: short(sizing.battery.key),
              kwh: f(sizing.battery.kwh),
              coupling: coupling(sizing.battery.coupling),
              kw: f(sizing.battery.powerKw),
              cost: f(sizing.battery.cost, 0),
            })}
          </p>
        ) : (
          <p role="alert" className="panel-hint quote__low">
            {t('quote.quick.noBattery')}
          </p>
        ))}
      {wantsBattery && <p className="panel-hint">{t('quote.quick.batteryHint')}</p>}
      <Button
        variant="secondary"
        disabled={sizing.acKw <= 0 || simAc === sizing.acKw}
        onClick={() => void toSimulation()}
      >
        {simAc === sizing.acKw ? t('quote.quick.inSimulation') : t('quote.quick.toSimulation')}
      </Button>
      <p className="panel-hint">{t('quote.quick.hint')}</p>
    </Panel>
  );
}
