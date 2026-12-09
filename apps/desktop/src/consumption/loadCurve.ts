/// Load curve files (Excel or CSV) for the import of step « 5. Consommation »: the sheets are
/// read here, cell by cell, and sent to Rust (`pv_storage::table`), which finds the time, the
/// consumption column and the unit.
import type ExcelJSNamespace from 'exceljs';
import type { Cell, Sheet } from '../bindings';

type ExcelJS = typeof ExcelJSNamespace;

/** Lines read per sheet (several years of quarter hours). */
const MAX_ROWS = 400_000;
/** Columns read per line. */
const MAX_COLS = 40;

const pad = (n: number, w = 2) => String(n).padStart(w, '0');

/**
 * An Excel date as `YYYY-MM-DD HH:MM:SS`. Excel dates have no time zone: ExcelJS gives them
 * as UTC instants of the written wall-clock time, so the UTC fields are the written ones. A
 * time alone is Excel's day 0 (1899-12-30).
 */
export function excelDate(d: Date): string {
  return (
    `${pad(d.getUTCFullYear(), 4)}-${pad(d.getUTCMonth() + 1)}-${pad(d.getUTCDate())} ` +
    `${pad(d.getUTCHours())}:${pad(d.getUTCMinutes())}:${pad(d.getUTCSeconds())}`
  );
}

/** One cell; dates keep their time (the price-list reader keeps the day only). */
export function loadCell(value: unknown): Cell {
  if (value === null || value === undefined || value === '') return { kind: 'empty' };
  if (typeof value === 'number') return { kind: 'number', value };
  if (typeof value === 'string') return { kind: 'text', value };
  if (typeof value === 'boolean') return { kind: 'text', value: String(value) };
  if (value instanceof Date) {
    return Number.isNaN(value.getTime())
      ? { kind: 'empty' }
      : { kind: 'text', value: excelDate(value) };
  }
  if (typeof value === 'object') {
    const v = value as { result?: unknown; richText?: { text: string }[]; text?: string };
    // Formulas: their cached result.
    if ('result' in v) return loadCell(v.result);
    if (v.richText) return { kind: 'text', value: v.richText.map((t) => t.text).join('') };
    if (typeof v.text === 'string') return { kind: 'text', value: v.text };
  }
  return { kind: 'empty' };
}

/** Every sheet of an `.xlsx` / `.xlsm` file. */
export async function readLoadWorkbook(excel: ExcelJS, bytes: ArrayBuffer): Promise<Sheet[]> {
  const workbook = new excel.Workbook();
  await workbook.xlsx.load(bytes);
  return workbook.worksheets.map((ws) => {
    const rows: Cell[][] = [];
    ws.eachRow({ includeEmpty: false }, (row) => {
      if (rows.length >= MAX_ROWS) return;
      const values = Array.isArray(row.values) ? row.values.slice(1, MAX_COLS + 1) : [];
      // `Array.from` visits the holes of ExcelJS's sparse rows (`map` would skip them).
      rows.push(Array.from(values, loadCell));
    });
    return { name: ws.name, rows };
  });
}

/** A CSV file's text: UTF-8, else Windows-1252 (Excel exports). */
export function decodeText(bytes: Uint8Array): string {
  try {
    return new TextDecoder('utf-8', { fatal: true }).decode(bytes);
  } catch {
    return new TextDecoder('windows-1252').decode(bytes);
  }
}

/** The file is a text table (CSV) rather than a workbook. */
export function isTextFile(name: string): boolean {
  return /\.(csv|txt)$/i.test(name);
}
