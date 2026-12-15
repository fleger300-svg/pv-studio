import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Button, Panel, Stat } from '@pv/ui';
import type { YieldReport } from '../bindings';
import { toCommandError } from '../commands/runCommand';
import { api, unwrap } from '../ipc';
import { useProjectStore } from '../store/project';
import { useToastStore } from '../store/toast';
import { useViewStore } from '../store/view';
import { AssumptionsSection } from './AssumptionsSection';
import { OptimizerSection } from './OptimizerSection';

const BALANCE = [
  'horizonKwh',
  'shadingKwh',
  'iamKwh',
  'soilingKwh',
  'lowLightKwh',
  'temperatureKwh',
  'mismatchKwh',
  'wiringMismatchKwh',
  'optimizerKwh',
  'dcCableKwh',
  'inverterKwh',
  'clippingKwh',
  'acCableKwh',
] as const;

/** Annual yield of the project (simulated on demand), monthly bars and energy balance. */
export function ProductionPanel() {
  const { t, i18n } = useTranslation();
  const [report, setReport] = useState<YieldReport | null>(null);
  const [busy, setBusy] = useState(false);
  const quickOnly = useProjectStore((s) => s.summary?.activeModuleCount === 0);
  const fmt = (v: number, digits = 0) =>
    new Intl.NumberFormat(i18n.language, { maximumFractionDigits: digits }).format(v);
  const run = async () => {
    setBusy(true);
    try {
      setReport(await unwrap(api.simulateYield()));
    } catch (e) {
      useToastStore.getState().push(toCommandError(e));
    } finally {
      setBusy(false);
    }
  };
  const optimized = useProjectStore(
    (s) => s.summary?.wiring.strings.some((x) => x.optimizer) ?? false,
  );
  // Near shading worth a look at optimizers (as `pv_solar::optimizers::WORTH_A_LOOK`).
  const shadingShare = report
    ? report.balance.shadingKwh / Math.max(report.balance.nominalKwh, 1)
    : 0;
  const proposeOptimizers = !quickOnly && !optimized && shadingShare >= 0.02;
  const months = report?.monthlyAcKwh ?? [];
  const max = Math.max(1, ...months);
  return (
    <Panel title={t('production.title')}>
      <Button disabled={busy} onClick={() => void run()}>
        {busy ? t('production.running') : report ? t('production.rerun') : t('production.run')}
      </Button>
      {!quickOnly && (
        <Button
          variant="secondary"
          onClick={() => {
            useViewStore.getState().setColorMode('shading');
          }}
        >
          {t('production.showShading')}
        </Button>
      )}
      {report && (
        <>
          <div className="form-grid">
            <Stat label={t('production.energy')} value={`${fmt(report.acEnergyKwh)} kWh`} />
            <Stat label={t('production.specific')} value={`${fmt(report.specificYield)} kWh/kWc`} />
            <Stat label={t('production.pr')} value={`${fmt(report.performanceRatio * 100, 1)} %`} />
            <Stat label={t('production.poa')} value={`${fmt(report.poaKwhM2)} kWh/m²`} />
          </div>
          <div className="month-bars" role="img" aria-label={t('production.monthly')}>
            {months.map((m, i) => (
              <div key={i} className="month-bars__bar" title={`${fmt(m)} kWh`}>
                <span style={{ height: `${String((m / max) * 100)}%` }} />
                <small>{t(`production.months.${String(i)}`)}</small>
              </div>
            ))}
          </div>
          <table className="library__table">
            <tbody>
              <tr>
                <td>{t('production.balance.nominal')}</td>
                <td>{fmt(report.balance.nominalKwh)} kWh</td>
              </tr>
              {BALANCE.map((k) => (
                <tr key={k}>
                  <td>{t(`production.balance.${k}`)}</td>
                  <td>
                    −{fmt(report.balance[k])} kWh (
                    {fmt((report.balance[k] / report.balance.nominalKwh) * 100, 1)} %)
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
          {proposeOptimizers && (
            <p className="panel-hint optimizers__proposal">
              {t('optimizers.proposal', { pct: fmt(shadingShare * 100, 1) })}
            </p>
          )}
          <p className="panel-hint">
            {t(report.quick ? 'production.quickNote' : 'production.note', {
              source: report.weatherSource,
            })}
          </p>
        </>
      )}
      {!quickOnly && <OptimizerSection open={proposeOptimizers} />}
      <AssumptionsSection
        onSaved={() => {
          // A yield already shown follows the new assumptions.
          if (report) void run();
        }}
      />
    </Panel>
  );
}
