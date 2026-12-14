import type { QuoteLine_Serialize } from '../bindings';

type Translate = (key: string, params?: Record<string, unknown>) => string;

/**
 * The key of a quote line's client wording (`quote.offer.items.<key>`), from its id: the
 * engine writes its labels in English (the workbook's words); the offer speaks the client's
 * language. `null` for lines written by hand (kept as typed) and ids the offer does not know.
 */
export function offerItemKey(
  id: string,
  item: string,
): { key: string; params?: Record<string, string> } | null {
  if (id.startsWith('extra.')) return null;
  let m = /^dc\.cable\.(.+)$/.exec(id);
  if (m) return { key: 'dc_cableSize', params: { mm2: m[1] ?? '' } };
  m = /^ac\.cable\.(\d+)G(.+)$/.exec(id);
  if (m) return { key: 'ac_cableSpec', params: { spec: `${m[1] ?? ''}×${m[2] ?? ''} mm²` } };
  if (id === 'ac.board')
    return { key: item.includes('upgrade') ? 'ac_boardUpgrade' : 'ac_boardNew' };
  // One line per product of the design: `pv.module.0`, `inv.1`, `bess.bms.0`, `dc.box.2`…
  const base = id.replace(/\.\d+$/, '');
  return { key: base.replace(/\./g, '_') };
}

/** The line's designation in the offer's language (its English label when unknown). */
export function offerItem(line: QuoteLine_Serialize, t: Translate): string {
  const k = offerItemKey(line.id, line.item);
  if (!k) return line.item;
  return t(`quote.offer.items.${k.key}`, { ...k.params, defaultValue: line.item });
}

/** Units shown in the offer; lump sums and percentages show no quantity. */
export function offerUnit(unit: string, t: Translate): string | null {
  if (unit === '' || unit === '%') return null;
  const key = {
    '#': 'pcs',
    days: 'days',
    'person-days': 'personDays',
    'team-days': 'teamDays',
    years: 'years',
    kWp: 'kwp',
  }[unit];
  return key ? t(`quote.offer.units.${key}`) : unit;
}
