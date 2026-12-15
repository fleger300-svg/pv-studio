import { useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Button, Select } from '@pv/ui';
import type {
  ComponentSummary_Serialize,
  OptimizerScope,
  OptimizerStudy_Serialize,
  ProjectSummary,
} from '../bindings';
import { runApplied, toCommandError } from '../commands/runCommand';
import { NumberField } from '../forms/fields';
import { api, unwrap } from '../ipc';
import { useProjectStore } from '../store/project';
import { useToastStore } from '../store/toast';

function report(e: unknown) {
  useToastStore.getState().push(toCommandError(e));
}

/** Module optimizers against shading: gain, price and profitability of optimizers on the
 * shaded modules or on all of them; one click fits them (one undo step). */
export function OptimizerSection({ open }: { open: boolean }) {
  const { t, i18n } = useTranslation();
  const summary = useProjectStore((s) => s.summary);
  const [library, setLibrary] = useState<ComponentSummary_Serialize[]>([]);
  const [chosen, setChosen] = useState('');
  const [value, setValue] = useState<number | null>(null);
  const [unitPrice, setUnitPrice] = useState<number | null>(null);
  // The study and the summary it was computed on: a changed project makes it stale.
  const [study, setStudy] = useState<{
    of: ProjectSummary;
    result: OptimizerStudy_Serialize;
  } | null>(null);
  const [busy, setBusy] = useState(false);
  // Opened by the proposal, then left as the user puts it.
  const [isOpen, setOpen] = useState(open);
  const [proposed, setProposed] = useState(open);
  if (open !== proposed) {
    setProposed(open);
    if (open) setOpen(true);
  }
  useEffect(() => {
    unwrap(api.librarySearch({ text: '', family: 'optimizer', includeArchived: false, limit: 200 }))
      .then((l) => {
        setLibrary(l);
        setChosen((c) => c || (l[0]?.id ?? ''));
      })
      .catch(report);
  }, []);
  const result = study && study.of === summary ? study.result : null;
  // The case with the highest positive net present value.
  const best =
    result?.offers
      .filter((o) => (o.npvChf ?? 0) > 0)
      .reduce<(typeof result.offers)[number] | null>(
        (a, o) => (a && (a.npvChf ?? 0) >= (o.npvChf ?? 0) ? a : o),
        null,
      ) ?? null;
  const fmt = (v: number, digits = 0) =>
    new Intl.NumberFormat(i18n.language, { maximumFractionDigits: digits }).format(v);
  const run = async () => {
    if (!chosen || !summary) return;
    setBusy(true);
    try {
      const r = await unwrap(api.optimizerStudy(chosen, value, unitPrice));
      setStudy({ of: summary, result: r });
    } catch (e) {
      report(e);
    } finally {
      setBusy(false);
    }
  };
  const fit = (scope: OptimizerScope | null) =>
    runApplied('apply', () => unwrap(api.optimizersApply(chosen, scope)));
  const strings = summary?.wiring.strings.length ?? 0;

  return (
    <details
      className="optimizers"
      open={isOpen}
      onToggle={(e) => {
        setOpen(e.currentTarget.open);
      }}
    >
      <summary>{t('optimizers.title')}</summary>
      {strings === 0 ? (
        <p className="panel-hint">{t('optimizers.noStrings')}</p>
      ) : (
        <>
          <div className="form-grid">
            <Select
              label={t('optimizers.optimizer')}
              value={chosen}
              options={library.map((c) => ({ value: c.id, label: c.label }))}
              onChange={(v) => {
                setChosen(v);
              }}
            />
            <NumberField
              label={t('optimizers.value')}
              unit="CHF/kWh"
              decimals={4}
              min={0}
              max={5}
              value={value}
              allowEmpty
              placeholder={t('optimizers.auto')}
              onCommit={(v) => {
                setValue(v);
                return Promise.resolve(true);
              }}
            />
            <NumberField
              label={t('optimizers.unitPrice')}
              unit="CHF"
              decimals={0}
              min={0}
              max={10000}
              value={unitPrice}
              allowEmpty
              placeholder={t('optimizers.fromWorkbook')}
              onCommit={(v) => {
                setUnitPrice(v);
                return Promise.resolve(true);
              }}
            />
          </div>
          <div className="library__actions">
            <Button disabled={busy || !chosen} onClick={() => void run()}>
              {busy ? t('optimizers.running') : t('optimizers.run')}
            </Button>
            {(summary?.wiring.strings.some((s) => s.optimizer) ?? false) && (
              <Button variant="secondary" onClick={() => void fit(null)}>
                {t('optimizers.remove')}
              </Button>
            )}
          </div>
          {result && (
            <>
              <p className="panel-hint">
                {t('optimizers.shading', {
                  near: fmt(result.nearShading * 100, 1),
                  shaded: result.shadedModules,
                  modules: result.modules,
                })}{' '}
                {t(result.worthALook ? 'optimizers.worthALook' : 'optimizers.littleShading')}
              </p>
              <ul className="optimizers__offers">
                {result.offers.map((o) => (
                  <li
                    key={o.case.scope}
                    className={
                      o === best ? 'optimizers__offer optimizers__offer--best' : 'optimizers__offer'
                    }
                  >
                    <div className="optimizers__head">
                      <strong>{t(`optimizers.scope.${o.case.scope}`)}</strong>
                      <span>{t('optimizers.count', { n: o.case.optimizers })}</span>
                      <Button variant="secondary" onClick={() => void fit(o.case.scope)}>
                        {t('optimizers.fit')}
                      </Button>
                    </div>
                    <div>
                      {t('optimizers.gain', {
                        kwh: fmt(o.case.gainKwh),
                        pct: fmt((o.case.gainKwh / result.baseAcKwh) * 100, 1),
                        chf: fmt(o.yearlyChf),
                      })}
                    </div>
                    {o.priceChf != null && (
                      <div className="optimizers__money">
                        {t('optimizers.money', {
                          price: fmt(o.priceChf),
                          payback: o.paybackYears != null ? fmt(o.paybackYears, 1) : '—',
                          npv: o.npvChf != null ? fmt(o.npvChf) : '—',
                        })}
                      </div>
                    )}
                  </li>
                ))}
              </ul>
              <p className="panel-hint">
                {t(`optimizers.valueSource.${result.valueSource}`, {
                  value: fmt(result.valueChfKwh, 3),
                })}{' '}
                {result.offers.some((o) => o.priceChf != null)
                  ? t(
                      result.pricedFromWorkbook
                        ? 'optimizers.pricedWorkbook'
                        : 'optimizers.pricedTyped',
                    )
                  : t('optimizers.noPrice')}
              </p>
            </>
          )}
          <p className="panel-hint">{t('optimizers.hint')}</p>
        </>
      )}
    </details>
  );
}
