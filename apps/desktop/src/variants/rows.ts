import type { VariantFigures } from '../bindings';

/** One line of the comparison: label key, value, decimals, unit scale. */
export type VariantRow = {
  key: string;
  value: (f: VariantFigures) => number | string | null | undefined;
  decimals?: number;
};

export const VARIANT_ROWS: VariantRow[] = [
  { key: 'modules', value: (f) => f.modules, decimals: 0 },
  { key: 'peakKwp', value: (f) => f.peakKwp, decimals: 2 },
  { key: 'moduleLabels', value: (f) => f.moduleLabels.join(', ') },
  { key: 'inverters', value: (f) => f.inverters.join(', ') },
  { key: 'inverterAcKw', value: (f) => f.inverterAcKw, decimals: 1 },
  { key: 'yieldKwh', value: (f) => f.yieldKwh, decimals: 0 },
  { key: 'specificYield', value: (f) => f.specificYield, decimals: 0 },
  {
    key: 'performanceRatio',
    value: (f) => (f.performanceRatio == null ? null : f.performanceRatio * 100),
    decimals: 1,
  },
  { key: 'batteryKwh', value: (f) => f.batteryKwh, decimals: 1 },
  {
    key: 'selfConsumption',
    value: (f) => (f.selfConsumptionRate == null ? null : f.selfConsumptionRate * 100),
    decimals: 1,
  },
  {
    key: 'autarky',
    value: (f) => (f.autarkyRate == null ? null : f.autarkyRate * 100),
    decimals: 1,
  },
  { key: 'quoteTotal', value: (f) => f.quoteTotalChf, decimals: 0 },
  { key: 'npv', value: (f) => f.npvChf, decimals: 0 },
  { key: 'payback', value: (f) => f.paybackYears, decimals: 1 },
];

/** A row's value for one variant, formatted (`—` when unknown). */
export function variantCell(row: VariantRow, f: VariantFigures | null, lang: string): string {
  const v = f ? row.value(f) : null;
  if (v == null || v === '') return '—';
  return typeof v === 'number'
    ? new Intl.NumberFormat(lang, { maximumFractionDigits: row.decimals ?? 0 }).format(v)
    : v;
}
