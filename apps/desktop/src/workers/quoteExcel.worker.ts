/// Quote Excel export worker: ExcelJS is loaded here only, as for the bill of materials.
import ExcelJS from 'exceljs';
import { writeQuoteWorkbook, type QuoteWorkbookModel } from '../quote/quoteXlsx';

export interface QuoteExcelRequest {
  requestId: number;
  model: QuoteWorkbookModel;
}

export type QuoteExcelResponse =
  | { requestId: number; ok: true; bytes: ArrayBuffer }
  | { requestId: number; ok: false; error: string };

self.onmessage = async (event: MessageEvent<QuoteExcelRequest>) => {
  const { requestId, model } = event.data;
  try {
    const bytes = await writeQuoteWorkbook(ExcelJS, model);
    const reply: QuoteExcelResponse = { requestId, ok: true, bytes };
    self.postMessage(reply, { transfer: [bytes] });
  } catch (e) {
    const reply: QuoteExcelResponse = { requestId, ok: false, error: String(e) };
    self.postMessage(reply);
  }
};
