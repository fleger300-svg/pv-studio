import ExcelJS from 'exceljs';
import { describe, expect, it } from 'vitest';
import { isPricingSheet, positionalRows, readPricingWorkbook } from './workbook';

const env = (globalThis as { process?: { env: Record<string, string | undefined> } }).process?.env;

describe('pricing workbook', () => {
  it('keeps rows and columns at their place', () => {
    const rows = positionalRows([
      ['Title'],
      undefined,
      [null, '', 3, { formula: 'A1*2', result: 0.081 }, null],
      [],
      [],
    ]);
    expect(rows).toEqual([
      [{ kind: 'text', value: 'Title' }],
      [],
      [
        { kind: 'empty' },
        { kind: 'empty' },
        { kind: 'number', value: 3 },
        { kind: 'number', value: 0.081 },
      ],
    ]);
  });

  it('reads the pricing and data sheets only', () => {
    expect(isPricingSheet('Pricing')).toBe(true);
    expect(isPricingSheet('data_PV')).toBe(true);
    expect(isPricingSheet('README')).toBe(false);
    expect(isPricingSheet('Translations')).toBe(false);
  });

  /**
   * Optional: the real workbook, which stays out of git (`PRICING_XLSM=<path>`); with
   * `PRICING_SHEETS_OUT=<path>` the sheets are written as JSON for the Rust check
   * (`PV_QUOTE_SHEETS`), so both halves are tested on what the app really sends.
   */
  it.skipIf(!env?.PRICING_XLSM)('reads the real workbook', async () => {
    const fs = await import('node:fs');
    const bytes = fs.readFileSync(env?.PRICING_XLSM ?? '');
    const sheets = await readPricingWorkbook(
      ExcelJS,
      bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength),
    );
    const pricing = sheets.find((s) => s.name === 'Pricing');
    expect(pricing?.rows[2]?.[14]).toEqual({ kind: 'number', value: 0.081 });
    expect(pricing?.rows[11]?.[9]).toEqual({ kind: 'number', value: 0.16 });
    const out = env?.PRICING_SHEETS_OUT;
    if (out) {
      fs.writeFileSync(
        out,
        JSON.stringify(Object.fromEntries(sheets.map((s) => [s.name, s.rows]))),
      );
    }
  });
});
