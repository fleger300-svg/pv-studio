import ExcelJS from 'exceljs';
import { describe, expect, it } from 'vitest';
import type { Quote_Serialize, QuoteLine_Serialize } from '../bindings';
import { createI18n } from '../i18n/config';
import { investmentCommands } from './investment';
import { buildQuoteWorkbook, writeQuoteWorkbook } from './quoteXlsx';

const fr = createI18n('fr');
const t = (key: string, params?: Record<string, unknown>) => fr.t(key, params);

/** A line with invented prices (never the company's). */
function line(
  id: string,
  section: string,
  quantity: number,
  unitCost: number,
): QuoteLine_Serialize {
  const cost = quantity * unitCost;
  const overhead = cost * 0.1;
  const margin = (cost + overhead) * 0.2;
  return {
    id,
    section,
    item: `Item ${id}`,
    product: `P-${id}`,
    supplier: 'ACME',
    unit: '#',
    quantity,
    unitCost,
    cost,
    overhead,
    margin,
    price: Math.round(cost + overhead + margin),
    overheadPct: 10,
    marginPct: 20,
    note: '',
    autoQuantity: quantity,
    autoUnitCost: unitCost,
    corrected: false,
    manualOnly: false,
    hidden: false,
    comment: '',
  };
}

function quote(): Quote_Serialize {
  const lines = [
    line('pv.a', 'pv', 10, 100),
    line('wf.dc', 'workforce', 2, 500),
    { ...line('log.waste', 'logistics', 1, 80), hidden: true },
    { ...line('civil.slab', 'civil', 0, 0), manualOnly: true },
  ];
  const sec = (key: string) => {
    const ls = lines.filter((l) => l.section === key && !l.hidden);
    const sum = (f: (l: QuoteLine_Serialize) => number) => ls.reduce((a, l) => a + f(l), 0);
    return {
      key,
      title: key,
      cost: sum((l) => l.cost),
      overhead: sum((l) => l.overhead),
      margin: sum((l) => l.margin),
      price: sum((l) => l.price),
    };
  };
  const sections = ['pv', 'workforce', 'logistics', 'civil'].map(sec);
  const price = sections.reduce((a, s) => a + s.price, 0);
  const cost = sections.reduce((a, s) => a + s.cost, 0);
  return {
    lines,
    sections,
    cost,
    price,
    vatPct: 8.1,
    vat: Math.round(price * 0.081),
    total: price + Math.round(price * 0.081),
    grossMarginPct: 25,
    minMarginPct: 20,
    materialCost: 1000,
    installCost: 1000,
    kwp: 4.9,
    acKw: 5,
    modules: 10,
    pricePerKwp: price / 4.9,
    dcAcRatio: 0.98,
    warnings: [],
    catalogSource: 'test.xlsm',
    catalogVersion: 'V4',
    catalogImported: '2026-12-14 10:00 UTC',
  };
}

/** The value, which the test requires to be there. */
function must<T>(v: T | undefined | null): T {
  if (v == null) throw new Error('missing');
  return v;
}

async function roundTrip(q: Quote_Serialize) {
  const bytes = await writeQuoteWorkbook(
    ExcelJS,
    buildQuoteWorkbook(q, { project: 'Test', date: '14.12.2026' }, t),
  );
  const wb = new ExcelJS.Workbook();
  await wb.xlsx.load(bytes);
  return wb;
}

describe('quote workbook', () => {
  it('lists the counted lines by section with their prices, and the totals', async () => {
    const q = quote();
    const wb = await roundTrip(q);
    expect(wb.worksheets.map((w) => w.name)).toEqual(['Chiffrage', 'Sections']);
    const ws = must(wb.getWorksheet('Chiffrage'));
    const rows: unknown[][] = [];
    ws.eachRow((r) => rows.push((r.values as unknown[]).slice(1)));
    const items = rows.map((r) => r[0]);
    expect(items).toContain('Item pv.a');
    expect(items).toContain('Item wf.dc');
    // Removed lines and empty placeholders are not in the quote.
    expect(items).not.toContain('Item log.waste');
    expect(items).not.toContain('Item civil.slab');
    const pv = must(rows.find((r) => r[0] === 'Item pv.a'));
    expect(pv[3]).toBe(10);
    expect(pv[11]).toBe(must(q.lines[0]).price);
    const total = must(rows.find((r) => r[0] === 'Total HT'));
    expect(total[6]).toBe(q.cost);
    expect(total[11]).toBe(q.price);
    expect(must(rows.find((r) => r[0] === 'Total TTC'))[11]).toBe(q.total);

    const sums: unknown[][] = [];
    must(wb.getWorksheet('Sections')).eachRow((r) => sums.push((r.values as unknown[]).slice(1)));
    // Header, two priced sections (logistics only has a removed line, civil nothing), 3 totals.
    expect(sums).toHaveLength(6);
    expect(must(sums.find((r) => r[0] === 'Total HT'))[4]).toBe(q.price);
  });
});

describe('quote price as investment', () => {
  const economics = {
    investmentChf: 0,
    subsidyChf: 1000,
    purchaseChfKwh: 0.3,
    feedInChfKwh: 0.1,
    maintenanceChfYear: 0,
    inverterReplacementChf: 0,
    inverterReplacementYear: 15,
    lifetimeYears: 25,
    discountRate: 0.02,
    degradation: 0.005,
    priceEscalation: 0,
    powerChfKwMonth: 0,
    tariff: { type: 'flat' as const },
    feedInTariff: 'flat' as const,
  };
  const battery = {
    capacityKwh: 10,
    powerKw: 5,
    roundTripEfficiency: 0.9,
    minSoc: 0.1,
    priceChf: 0,
    lifeYears: 15,
  };

  it('puts the PV part in the investment and the battery part on the battery', () => {
    const c = investmentCommands(
      { pvChf: 20000, batteryChf: 7000, vatPct: 8.1 },
      economics,
      battery,
      false,
    );
    expect(c).toEqual([
      { type: 'SetEconomics', economics: { ...economics, investmentChf: 20000 } },
      { type: 'SetBattery', battery: { ...battery, priceChf: 7000 } },
    ]);
  });

  it('adds the VAT when asked, and leaves a project without battery alone', () => {
    const c = investmentCommands({ pvChf: 20000, vatPct: 8.1 }, economics, null, true);
    expect(c).toEqual([
      { type: 'SetEconomics', economics: { ...economics, investmentChf: 21620 } },
    ]);
  });
});
