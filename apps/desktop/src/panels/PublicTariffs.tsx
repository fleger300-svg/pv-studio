import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Button, Select } from '@pv/ui';
import type {
  DynamicProvider,
  Economics_Serialize,
  ElcomReport,
  ElcomTariff,
  LoadProfileSummary,
} from '../bindings';
import { runCommand, toCommandError } from '../commands/runCommand';
import { api, unwrap } from '../ipc';
import { useToastStore } from '../store/toast';

function report(e: unknown) {
  useToastStore.getState().push(toCommandError(e));
}

/** Annual consumption of the ElCom typical customers [kWh]. */
const CATEGORY_KWH: Record<string, number> = {
  H1: 1600,
  H2: 2500,
  H3: 4500,
  H4: 4500,
  H5: 7500,
  H6: 25000,
  H7: 13000,
  H8: 7500,
  C1: 8000,
  C2: 30000,
  C3: 150000,
  C4: 500000,
  C5: 500000,
  C6: 1500000,
  C7: 7500000,
};

/** The category closest to the project's consumption: households for the household
 * profiles (H7 with a heat pump), businesses otherwise; H4 without a profile. */
export function suggestedCategory(
  profile: LoadProfileSummary | null | undefined,
  available: string[],
): string {
  const pick = (want: string) => (available.includes(want) ? want : (available[0] ?? want));
  if (!profile) return pick('H4');
  if (profile.type === 'standard' && profile.kind === 'householdHeatPump') return pick('H7');
  const household = profile.type === 'standard' && profile.kind === 'household';
  const kwh = profile.annualKwh;
  // H4, ElCom's reference household, first: it wins the tie with H3.
  const candidates = available
    .filter((c) => c.startsWith(household ? 'H' : 'C'))
    .sort((a, b) => Number(b === 'H4') - Number(a === 'H4'));
  if (candidates.length === 0) return pick('H4');
  return candidates.reduce((best, c) =>
    Math.abs(Math.log((CATEGORY_KWH[c] ?? 1) / Math.max(kwh, 1))) <
    Math.abs(Math.log((CATEGORY_KWH[best] ?? 1) / Math.max(kwh, 1)))
      ? c
      : best,
  );
}

/** Regulated tariff of the municipality (ElCom) and dynamic tariffs (Groupe E, EKZ). */
export function PublicTariffs({
  economics,
  profile,
}: {
  economics: Economics_Serialize;
  profile: LoadProfileSummary | null | undefined;
}) {
  const { t, i18n } = useTranslation();
  const [elcom, setElcom] = useState<ElcomReport | null>(null);
  const [year, setYear] = useState<number | null>(null);
  const [category, setCategory] = useState<string | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const fmt = (v: number) =>
    new Intl.NumberFormat(i18n.language, {
      minimumFractionDigits: 2,
      maximumFractionDigits: 2,
    }).format(v);

  const loadElcom = async () => {
    setBusy('elcom');
    try {
      const r = await unwrap(api.tariffElcom());
      setElcom(r);
      const years = [...new Set(r.tariffs.map((x) => x.year))];
      setYear(years[0] ?? null);
      setCategory(suggestedCategory(profile, [...new Set(r.tariffs.map((x) => x.category))]));
    } catch (e) {
      report(e);
    } finally {
      setBusy(null);
    }
  };

  const apply = async (x: ElcomTariff) => {
    if (!elcom) return;
    const m = elcom.municipality;
    const product = t(
      `consumption.publicTariffs.${x.product === 'cheapest' ? 'cheapest' : 'standard'}`,
    );
    await runCommand('apply', {
      type: 'SetEconomics',
      economics: {
        ...economics,
        purchaseChfKwh: Math.round(x.variableRp * 100) / 10000,
        tariff: { type: 'flat' },
        tariffSource: `ElCom ${x.year} · ${m.name} (${m.canton}) · ${x.operator} · ${x.category} ${product}`,
      },
    });
  };

  const loadDynamic = async (provider: DynamicProvider) => {
    setBusy(provider);
    try {
      const curve = await unwrap(api.tariffDynamic(provider));
      await runCommand('apply', {
        type: 'Batch',
        commands: [
          { type: 'SetPriceCurve', curve },
          {
            type: 'SetEconomics',
            economics: { ...economics, tariff: { type: 'hourly' }, tariffSource: curve.source },
          },
        ],
      });
    } catch (e) {
      report(e);
    } finally {
      setBusy(null);
    }
  };

  const years = elcom ? [...new Set(elcom.tariffs.map((x) => x.year))] : [];
  const categories = elcom ? [...new Set(elcom.tariffs.map((x) => x.category))] : [];
  const rows = elcom ? elcom.tariffs.filter((x) => x.year === year && x.category === category) : [];

  return (
    <div className="public-tariffs">
      <h3 className="panel-subtitle">{t('consumption.publicTariffs.title')}</h3>
      {economics.tariffSource && (
        <p className="panel-hint public-tariffs__source">
          {t('consumption.publicTariffs.source', { source: economics.tariffSource })}
        </p>
      )}
      <div className="library__actions">
        <Button variant="secondary" disabled={busy !== null} onClick={() => void loadElcom()}>
          {busy === 'elcom'
            ? t('consumption.publicTariffs.loading')
            : t('consumption.publicTariffs.elcom')}
        </Button>
        <Button
          variant="secondary"
          disabled={busy !== null}
          onClick={() => void loadDynamic('groupeE')}
        >
          {busy === 'groupeE'
            ? t('consumption.publicTariffs.loading')
            : `${t('consumption.publicTariffs.dynamic')} ${t('consumption.publicTariffs.groupeE')}`}
        </Button>
        <Button
          variant="secondary"
          disabled={busy !== null}
          onClick={() => void loadDynamic('ekz')}
        >
          {busy === 'ekz'
            ? t('consumption.publicTariffs.loading')
            : `${t('consumption.publicTariffs.dynamic')} ${t('consumption.publicTariffs.ekz')}`}
        </Button>
      </div>
      {elcom && (
        <>
          <p className="panel-hint">
            {t('consumption.publicTariffs.elcomFor', {
              name: elcom.municipality.name,
              canton: elcom.municipality.canton,
              bfs: elcom.municipality.bfs,
            })}
          </p>
          <div className="form-grid">
            <Select
              label={t('consumption.publicTariffs.year')}
              value={String(year ?? '')}
              options={years.map((y) => ({ value: String(y), label: String(y) }))}
              onChange={(v) => {
                setYear(Number(v));
              }}
            />
            <Select
              label={t('consumption.publicTariffs.category')}
              value={category ?? ''}
              options={categories.map((c) => ({
                value: c,
                label: t(`consumption.publicTariffs.categories.${c}`, { defaultValue: c }),
              }))}
              onChange={(v) => {
                setCategory(v);
              }}
            />
          </div>
          <ul className="public-tariffs__offers">
            {rows.map((x) => (
              <li key={`${x.operator}-${x.product}`} className="public-tariffs__offer">
                <div className="public-tariffs__head">
                  <span>
                    {x.operator} ·{' '}
                    {t(
                      `consumption.publicTariffs.${x.product === 'cheapest' ? 'cheapest' : 'standard'}`,
                    )}
                  </span>
                  <strong className="public-tariffs__total">{fmt(x.variableRp)} ct./kWh</strong>
                  <Button variant="secondary" onClick={() => void apply(x)}>
                    {t('consumption.publicTariffs.apply')}
                  </Button>
                </div>
                <div className="public-tariffs__parts">
                  {t('consumption.publicTariffs.parts', {
                    total: fmt(x.totalRp),
                    fixed: fmt(x.totalRp - x.variableRp),
                    energy: fmt(x.energyRp),
                    grid: fmt(x.gridRp),
                    charges: fmt(x.chargesRp),
                    aidFee: fmt(x.aidFeeRp),
                  })}
                </div>
              </li>
            ))}
          </ul>
          <p className="panel-hint">{t('consumption.publicTariffs.elcomHint')}</p>
        </>
      )}
      <p className="panel-hint">{t('consumption.publicTariffs.dynamicHint')}</p>
    </div>
  );
}
