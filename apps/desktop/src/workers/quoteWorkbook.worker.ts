/// Pricing workbook reader worker: ExcelJS is loaded here only, as for the price lists.
import ExcelJS from 'exceljs';
import type { ImportSheet } from '../bindings';
import { readPricingWorkbook } from '../quote/workbook';

export interface QuoteWorkbookRequest {
  requestId: number;
  bytes: ArrayBuffer;
}

export type QuoteWorkbookResponse =
  | { requestId: number; ok: true; sheets: ImportSheet[] }
  | { requestId: number; ok: false; error: string };

self.onmessage = async (event: MessageEvent<QuoteWorkbookRequest>) => {
  const { requestId, bytes } = event.data;
  try {
    const sheets = await readPricingWorkbook(ExcelJS, bytes);
    const reply: QuoteWorkbookResponse = { requestId, ok: true, sheets };
    self.postMessage(reply);
  } catch (e) {
    const reply: QuoteWorkbookResponse = { requestId, ok: false, error: String(e) };
    self.postMessage(reply);
  }
};
