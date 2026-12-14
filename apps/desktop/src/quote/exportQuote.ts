import type { Quote_Serialize } from '../bindings';
import { api, unwrap } from '../ipc';
import type { QuoteExcelRequest, QuoteExcelResponse } from '../workers/quoteExcel.worker';
import { buildQuoteWorkbook, type QuoteWorkbookModel } from './quoteXlsx';

type Translate = (key: string, params?: Record<string, unknown>) => string;

let worker: Worker | null = null;
let nextId = 1;

/** Builds the `.xlsx` bytes in the export worker (created on first use). */
function buildInWorker(model: QuoteWorkbookModel): Promise<ArrayBuffer> {
  worker ??= new Worker(new URL('../workers/quoteExcel.worker.ts', import.meta.url), {
    type: 'module',
  });
  const w = worker;
  const requestId = nextId++;
  return new Promise((resolve, reject) => {
    const onMessage = (e: MessageEvent<QuoteExcelResponse>) => {
      if (e.data.requestId !== requestId) return;
      w.removeEventListener('message', onMessage);
      if (e.data.ok) resolve(e.data.bytes);
      else reject(new Error(e.data.error));
    };
    w.addEventListener('message', onMessage);
    const request: QuoteExcelRequest = { requestId, model };
    w.postMessage(request);
  });
}

/**
 * Saves the internal quote (costs, overheads, margins) as an Excel file where the user
 * chooses (`path` skips the dialog: automation). The saved path, `null` when cancelled.
 */
export async function exportQuoteExcel(
  quote: Quote_Serialize,
  projectName: string,
  lang: string,
  t: Translate,
  path: string | null = null,
): Promise<string | null> {
  const date = new Date().toLocaleDateString(lang);
  const bytes = await buildInWorker(buildQuoteWorkbook(quote, { project: projectName, date }, t));
  const name = `${projectName} - ${t('quote.xlsx.fileName')}.xlsx`;
  return unwrap(api.saveExport(name, Array.from(new Uint8Array(bytes)), path));
}
