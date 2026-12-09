/// Load curve workbook reader worker: ExcelJS is loaded here only, as for the price lists.
import ExcelJS from 'exceljs';
import type { Sheet } from '../bindings';
import { readLoadWorkbook } from '../consumption/loadCurve';

export interface LoadCurveRequest {
  requestId: number;
  bytes: ArrayBuffer;
}

export type LoadCurveResponse =
  | { requestId: number; ok: true; sheets: Sheet[] }
  | { requestId: number; ok: false; error: string };

self.onmessage = async (event: MessageEvent<LoadCurveRequest>) => {
  const { requestId, bytes } = event.data;
  try {
    const sheets = await readLoadWorkbook(ExcelJS, bytes);
    const reply: LoadCurveResponse = { requestId, ok: true, sheets };
    self.postMessage(reply);
  } catch (e) {
    const reply: LoadCurveResponse = { requestId, ok: false, error: String(e) };
    self.postMessage(reply);
  }
};
