import type ExcelJS from 'exceljs';
import type { Quote_Serialize, QuoteLine_Serialize } from '../bindings';
import { QUOTE_SECTIONS } from './sections';

type Translate = (key: string, params?: Record<string, unknown>) => string;

/** One cell: text, number (with its column format) or empty. */
export type QuoteCell = string | number | null;

/** Row kinds, styled by the writer. */
export type QuoteRowKind = 'meta' | 'header' | 'section' | 'line' | 'total' | 'blank';

export interface QuoteRow {
  kind: QuoteRowKind;
  cells: QuoteCell[];
}

export interface QuoteSheet {
  name: string;
  /** Width (characters) and number format of each column. */
  columns: { width: number; numFmt?: string }[];
  rows: QuoteRow[];
}

/** The internal quote workbook: plain data, built in the main thread (translations), written in the worker. */
export interface QuoteWorkbookModel {
  sheets: QuoteSheet[];
}

const CHF = '#,##0.00';
const CHF0 = '#,##0';
const QTY = '#,##0.##';
const PCT = '0.0#';

/** Lines that are in the quote: not removed, and not an empty placeholder. */
export function countedLines(lines: QuoteLine_Serialize[], section: string): QuoteLine_Serialize[] {
  return lines.filter(
    (l) => l.section === section && !l.hidden && !(l.cost === 0 && l.price === 0),
  );
}

/**
 * The internal quote (« chiffrage ») as a workbook: every counted line with its cost,
 * overhead, margin and price, section subtotals, then the totals and the margin check; a
 * second sheet sums the sections. Values only (no formulas): the file is the app's quote as
 * computed, to the franc.
 */
export function buildQuoteWorkbook(
  quote: Quote_Serialize,
  info: { project: string; date: string },
  t: Translate,
): QuoteWorkbookModel {
  const c = (k: string) => t(`quote.xlsx.${k}`);
  const meta: QuoteRow[] = [
    { kind: 'meta', cells: [c('project'), info.project] },
    { kind: 'meta', cells: [c('date'), info.date] },
    {
      kind: 'meta',
      cells: [
        c('workbook'),
        `${quote.catalogSource} ${quote.catalogVersion}`.trim(),
        quote.catalogImported,
      ],
    },
    {
      kind: 'meta',
      cells: [
        c('size'),
        t('quote.sizeValue', {
          kwp: quote.kwp.toFixed(2),
          kw: quote.acKw.toFixed(1),
          modules: quote.modules,
          ratio: quote.dcAcRatio != null ? quote.dcAcRatio.toFixed(2) : '—',
        }),
      ],
    },
    { kind: 'blank', cells: [] },
  ];

  const header: QuoteRow = {
    kind: 'header',
    cells: [
      'item',
      'product',
      'supplier',
      'qty',
      'unit',
      'unitCost',
      'cost',
      'overheadPct',
      'overhead',
      'marginPct',
      'margin',
      'price',
      'note',
    ].map(c),
  };
  const rows: QuoteRow[] = [...meta, header];
  for (const key of QUOTE_SECTIONS) {
    const lines = countedLines(quote.lines, key);
    if (lines.length === 0) continue;
    const s = quote.sections.find((x) => x.key === key);
    rows.push({
      kind: 'section',
      cells: [
        t(`quote.sections.${key}`),
        null,
        null,
        null,
        null,
        null,
        s?.cost ?? 0,
        null,
        s?.overhead ?? 0,
        null,
        s?.margin ?? 0,
        s?.price ?? 0,
        null,
      ],
    });
    for (const l of lines) {
      rows.push({
        kind: 'line',
        cells: [
          l.item,
          l.product ?? '',
          l.supplier,
          l.quantity,
          l.unit,
          l.unitCost,
          l.cost,
          l.overheadPct,
          l.overhead,
          l.marginPct,
          l.margin,
          l.price,
          [l.comment, l.corrected ? c('corrected') : '', l.note].filter(Boolean).join(' · '),
        ],
      });
    }
  }
  const total = (label: string, cost: number | null, price: number | null): QuoteRow => ({
    kind: 'total',
    cells: [label, null, null, null, null, null, cost, null, null, null, null, price, null],
  });
  rows.push(
    { kind: 'blank', cells: [] },
    total(c('totalExcl'), quote.cost, quote.price),
    total(t('quote.vat', { pct: quote.vatPct }), null, quote.vat),
    total(c('totalIncl'), null, quote.total),
    { kind: 'blank', cells: [] },
    {
      kind: 'meta',
      cells: [
        c('grossMargin'),
        `${quote.grossMarginPct.toFixed(1)} %`,
        `min. ${quote.minMarginPct} %`,
      ],
    },
    {
      kind: 'meta',
      cells: [c('perKwp'), quote.pricePerKwp != null ? Math.round(quote.pricePerKwp) : '—'],
    },
    { kind: 'meta', cells: [c('material'), Math.round(quote.materialCost)] },
    { kind: 'meta', cells: [c('install'), Math.round(quote.installCost)] },
  );
  for (const w of quote.warnings)
    rows.push({
      kind: 'meta',
      cells: [
        c('warning'),
        t(`quote.warnings.${w.code.replace(/^quote\./, '')}`, { subject: w.subject }),
      ],
    });

  const detail: QuoteSheet = {
    name: c('sheetDetail'),
    columns: [
      { width: 44 },
      { width: 34 },
      { width: 16 },
      { width: 9, numFmt: QTY },
      { width: 7 },
      { width: 12, numFmt: CHF },
      { width: 12, numFmt: CHF },
      { width: 8, numFmt: PCT },
      { width: 11, numFmt: CHF },
      { width: 8, numFmt: PCT },
      { width: 11, numFmt: CHF },
      { width: 12, numFmt: CHF0 },
      { width: 50 },
    ],
    rows,
  };

  const sum: QuoteRow[] = [
    { kind: 'header', cells: ['section', 'cost', 'overhead', 'margin', 'price'].map(c) },
  ];
  for (const key of QUOTE_SECTIONS) {
    const s = quote.sections.find((x) => x.key === key);
    if (!s || (s.cost === 0 && s.price === 0)) continue;
    sum.push({
      kind: 'line',
      cells: [t(`quote.sections.${key}`), s.cost, s.overhead, s.margin, s.price],
    });
  }
  sum.push(
    {
      kind: 'total',
      cells: [
        c('totalExcl'),
        quote.cost,
        quote.sections.reduce((a, s) => a + s.overhead, 0),
        quote.sections.reduce((a, s) => a + s.margin, 0),
        quote.price,
      ],
    },
    { kind: 'total', cells: [t('quote.vat', { pct: quote.vatPct }), null, null, null, quote.vat] },
    { kind: 'total', cells: [c('totalIncl'), null, null, null, quote.total] },
  );
  const sections: QuoteSheet = {
    name: c('sheetSections'),
    columns: [
      { width: 44 },
      { width: 13, numFmt: CHF0 },
      { width: 13, numFmt: CHF0 },
      { width: 13, numFmt: CHF0 },
      { width: 13, numFmt: CHF0 },
    ],
    rows: sum,
  };
  return { sheets: [detail, sections] };
}

/** Light fill of the section rows (Younergy orange, very light). */
const SECTION_FILL = 'FFFDE9DC';

/**
 * Writes the model to `.xlsx` bytes. ExcelJS is passed in: the worker loads its browser build,
 * the tests its Node build.
 */
export async function writeQuoteWorkbook(
  excel: typeof ExcelJS,
  model: QuoteWorkbookModel,
): Promise<ArrayBuffer> {
  const wb = new excel.Workbook();
  wb.creator = 'PV Studio';
  for (const sheet of model.sheets) {
    const ws = wb.addWorksheet(sheet.name);
    ws.columns = sheet.columns.map((col) => ({
      width: col.width,
      style: col.numFmt ? { numFmt: col.numFmt } : {},
    }));
    for (const r of sheet.rows) {
      const row = ws.addRow(r.cells);
      if (r.kind === 'meta') {
        row.getCell(1).font = { bold: true };
        // Meta values are free text or plain numbers, not in the column's format.
        row.eachCell((cell, i) => {
          if (i > 1) cell.numFmt = typeof cell.value === 'number' ? CHF0 : '@';
        });
      }
      if (r.kind === 'header') {
        row.font = { bold: true };
        row.border = { bottom: { style: 'thin' } };
        ws.views = [{ state: 'frozen', ySplit: row.number }];
      }
      if (r.kind === 'section') {
        row.font = { bold: true };
        row.eachCell({ includeEmpty: true }, (cell, i) => {
          if (i <= r.cells.length)
            cell.fill = { type: 'pattern', pattern: 'solid', fgColor: { argb: SECTION_FILL } };
        });
      }
      if (r.kind === 'total') row.font = { bold: true };
    }
  }
  const out = await wb.xlsx.writeBuffer();
  // ExcelJS returns a Node Buffer in Node and an ArrayBuffer in the browser: copy into a
  // fresh, exactly sized ArrayBuffer either way.
  return new Uint8Array(out).slice().buffer;
}
