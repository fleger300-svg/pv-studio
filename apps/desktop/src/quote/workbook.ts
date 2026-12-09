/// Pricing workbook (« pricing file.xlsm »): its sheets are read here, cell by cell at their
/// row and column (the quote reads fixed cells such as the VAT in Pricing!O3), and sent to
/// Rust (`pv_quote::workbook`), which recognises the products by their headers.
import type ExcelJSNamespace from 'exceljs';
import type { ImportCell, ImportSheet } from '../bindings';
import { toImportCell } from '../library/priceList';

type ExcelJS = typeof ExcelJSNamespace;

/** Sheets the quote reads: the Pricing sheet and the data sheets. */
export function isPricingSheet(name: string): boolean {
  return name === 'Pricing' || name.startsWith('data_');
}

/** Row and column limits (the workbook's lists stop well before). */
const MAX_ROWS = 1200;
const MAX_COLS = 120;

/**
 * Rows at their position (empty rows kept, trailing empty cells dropped) from raw row values
 * (`values[0]` = column A).
 */
export function positionalRows(rows: (unknown[] | undefined)[]): ImportCell[][] {
  const out: ImportCell[][] = rows.slice(0, MAX_ROWS).map((values) => {
    // `Array.from` visits the holes of ExcelJS's sparse rows (`map` would skip them).
    const cells = Array.from((values ?? []).slice(0, MAX_COLS), toImportCell);
    while (cells.length > 0 && cells[cells.length - 1]?.kind === 'empty') cells.pop();
    return cells;
  });
  while (out.length > 0 && out[out.length - 1]?.length === 0) out.pop();
  return out;
}

/** The pricing sheets of an `.xlsm` / `.xlsx` workbook. */
export async function readPricingWorkbook(
  excel: ExcelJS,
  bytes: ArrayBuffer,
): Promise<ImportSheet[]> {
  const workbook = new excel.Workbook();
  await workbook.xlsx.load(bytes);
  return workbook.worksheets
    .filter((ws) => isPricingSheet(ws.name))
    .map((ws) => {
      const raw: (unknown[] | undefined)[] = [];
      const last = Math.min(ws.rowCount, MAX_ROWS);
      for (let r = 1; r <= last; r++) {
        const values = ws.getRow(r).values;
        raw.push(Array.isArray(values) ? values.slice(1) : undefined);
      }
      return { name: ws.name, rows: positionalRows(raw) };
    });
}
