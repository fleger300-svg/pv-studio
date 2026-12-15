import { type ReactNode, useCallback, useEffect, useMemo, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { create } from 'zustand';
import { Button, Panel, Select, Stat, Toggle } from '@pv/ui';
import type {
  AcBoard,
  CatalogStatus_Serialize,
  Category,
  DesignItem_Serialize,
  ImportSheet,
  LineOverride_Serialize,
  Product_Serialize,
  QuoteLine_Serialize,
  QuoteReport_Serialize,
  QuoteSettings_Serialize,
  StructurePricing,
} from '../bindings';
import { runCommand, toCommandError } from '../commands/runCommand';
import { NumberField } from '../forms/fields';
import { api, unwrap } from '../ipc';
import { base64ToBytes } from '../library/priceList';
import { useBomStore } from '../store/bom';
import { useProjectStore } from '../store/project';
import { useToastStore } from '../store/toast';
import type { QuoteWorkbookResponse } from '../workers/quoteWorkbook.worker';
import { batteryOf, economicsOf } from '../panels/ConsumptionPanel';
import { exportQuoteExcel } from './exportQuote';
import { QuoteDocument } from './QuoteDocument';
import { QuoteInvestmentButton } from './QuoteInvestmentButton';
import { QuickOffer } from './QuickOffer';
import { QUOTE_SECTIONS } from './sections';

/** Quote view state (UI only). */
interface QuoteViewState {
  open: boolean;
  setOpen: (open: boolean) => void;
}

export const useQuoteStore = create<QuoteViewState>()((set) => ({
  open: false,
  setOpen: (open) => {
    set({ open });
  },
}));

function report(e: unknown) {
  useToastStore.getState().push(toCommandError(e));
}

let worker: Worker | null = null;
let nextId = 1;

/** Reads the pricing workbook in its worker (created on first use). */
function readInWorker(bytes: ArrayBuffer): Promise<ImportSheet[]> {
  worker ??= new Worker(new URL('../workers/quoteWorkbook.worker.ts', import.meta.url), {
    type: 'module',
  });
  const w = worker;
  const requestId = nextId++;
  return new Promise((resolve, reject) => {
    const onMessage = (e: MessageEvent<QuoteWorkbookResponse>) => {
      if (e.data.requestId !== requestId) return;
      w.removeEventListener('message', onMessage);
      if (e.data.ok) resolve(e.data.sheets);
      else reject(new Error(e.data.error));
    };
    w.addEventListener('message', onMessage);
    w.postMessage({ requestId, bytes }, [bytes]);
  });
}

const SECTIONS = QUOTE_SECTIONS;

/** Quote settings with every default filled (as `pv_model::QuoteSettings::default()`). */
export const DEFAULT_QUOTE: QuoteSettings_Serialize = {
  travelMin: 30,
  buildingHeightM: 10,
  scaffoldM: 0,
  scaffoldTowers: 0,
  lifelineM: 0,
  trenchM: 0,
  trenchKind: '1 x PE120',
  slabM2: 0,
  holes: 0,
  snowbarM: 0,
  lifting: { kind: 'none' },
  structurePricing: 'auto',
  acBoard: 'new',
  premiumStickers: false,
  accessoriesOnePct: false,
  rcp: false,
  acElectricians: 2,
  sparePanels: 0,
  contingencyPct: 0,
  insurance: false,
  insurancePrepaymentPct: 0.673,
  insuranceCompletionPct: 1.346,
  insuranceDefectsPct: 0.4,
  picks: {},
  lines: {},
  extras: [],
  quickRatio: 1.2,
  quickInverters: [],
  quickBatteryKwh: 0,
};

/** Sends the whole settings with `patch` applied (one undoable command). */
export async function setQuote(
  q: QuoteSettings_Serialize,
  patch: Partial<QuoteSettings_Serialize>,
) {
  return (await runCommand('apply', { type: 'SetQuote', quote: { ...q, ...patch } })) !== null;
}

/** A line's correction with `patch` applied; an empty correction is removed. */
export function withLine(
  q: QuoteSettings_Serialize,
  id: string,
  patch: Partial<LineOverride_Serialize> | null,
): QuoteSettings_Serialize['lines'] {
  const lines = { ...q.lines };
  const next: LineOverride_Serialize = patch
    ? { hidden: false, comment: '', ...lines[id], ...patch }
    : { hidden: false, comment: '' };
  const empty =
    next.quantity == null &&
    next.unitCost == null &&
    next.overheadPct == null &&
    next.marginPct == null &&
    next.product == null &&
    !next.hidden &&
    next.comment === '';
  return Object.fromEntries(
    Object.entries(lines)
      .filter(([key]) => key !== id)
      .concat(empty ? [] : [[id, next]]),
  );
}

/**
 * Quote (« chiffrage »): the Younergy pricing workbook imported on this computer, the project's
 * site figures and options, and the quote line by line — computed in Rust from the design.
 */
export function QuoteView() {
  const { t, i18n } = useTranslation();
  const open = useQuoteStore((s) => s.open);
  const setOpen = useQuoteStore((s) => s.setOpen);
  const summary = useProjectStore((s) => s.summary);
  const bomSeq = useBomStore((s) => s.report?.seq ?? 0);
  const [status, setStatus] = useState<CatalogStatus_Serialize | null>(null);
  const [result, setResult] = useState<QuoteReport_Serialize | null>(null);
  const [busy, setBusy] = useState(false);
  const [doc, setDoc] = useState(false);
  const q: QuoteSettings_Serialize = useMemo(() => {
    const saved = summary?.quote;
    const lines = Object.fromEntries(
      Object.entries(saved?.lines ?? {}).flatMap(([id, l]) => [
        [id, { ...l, hidden: l.hidden ?? false, comment: l.comment ?? '' }],
      ]),
    );
    return { ...DEFAULT_QUOTE, ...saved, lines };
  }, [summary?.quote]);
  const settingsKey = JSON.stringify([summary?.quote ?? null, summary?.quick ?? null]);

  useEffect(() => {
    if (!open) return;
    unwrap(api.quoteCatalogStatus()).then(setStatus).catch(report);
  }, [open]);

  const compute = useCallback(() => {
    if (!status) return;
    unwrap(api.quoteCompute())
      .then(setResult)
      .catch((e: unknown) => {
        setResult(null);
        report(e);
      });
  }, [status]);

  // Recomputed when the settings, the design (its bill of materials) or the catalog change.
  useEffect(() => {
    if (open) compute();
  }, [open, compute, settingsKey, bomSeq]);

  const importWorkbook = async (path: string | null = null) => {
    setBusy(true);
    try {
      const picked = await unwrap(api.libraryPickFile('pricingWorkbook', path));
      if (!picked) return;
      const sheets = await readInWorker(base64ToBytes(picked.base64).buffer);
      const s = await unwrap(api.quoteImportWorkbook(picked.name, sheets));
      setStatus(s);
      useToastStore
        .getState()
        .push({ key: 'quote.imported', params: { products: s.products, file: s.source } });
    } catch (e) {
      report(e);
    } finally {
      setBusy(false);
    }
  };

  const exportExcel = async (path: string | null = null) => {
    if (!summary) return;
    try {
      // Computed now: the file always matches the project, even right after a change.
      const fresh = await unwrap(api.quoteCompute());
      const saved = await exportQuoteExcel(fresh.quote, summary.name, i18n.language, t, path);
      if (saved) useToastStore.getState().push({ key: 'quote.saved', params: { path: saved } });
    } catch (e) {
      report(e);
    }
  };

  // Development builds: automated checks import and export without the native dialogs.
  useEffect(() => {
    if (!import.meta.env.DEV || !open) return;
    const w = window as unknown as {
      __pvQuoteImport?: (p: string) => Promise<void>;
      __pvQuoteExcel?: (p: string) => Promise<void>;
    };
    w.__pvQuoteImport = (p: string) => importWorkbook(p);
    w.__pvQuoteExcel = (p: string) => exportExcel(p);
    return () => {
      delete w.__pvQuoteImport;
      delete w.__pvQuoteExcel;
    };
  });

  if (!open || !summary) return null;
  return (
    <section className="library quote" aria-label={t('quote.title')}>
      <header className="library__bar">
        <h2 className="library__title">{t('quote.title')}</h2>
        <span className="quote__source">
          {status
            ? t('quote.source', {
                file: status.source,
                version: status.version || '—',
                date: status.imported,
                products: status.products,
              })
            : t('quote.noCatalog')}
        </span>
        <div className="topbar__spacer" />
        {result && (
          <>
            <Button variant="secondary" onClick={() => void exportExcel()}>
              {t('quote.exportExcel')}
            </Button>
            <Button
              variant="secondary"
              onClick={() => {
                setDoc(true);
              }}
            >
              {t('quote.offerPdf')}
            </Button>
          </>
        )}
        <Button variant="secondary" disabled={busy} onClick={() => void importWorkbook()}>
          {busy ? t('quote.importing') : t('quote.import')}
        </Button>
        <Button
          onClick={() => {
            setOpen(false);
          }}
        >
          {t('quote.close')}
        </Button>
      </header>
      {!status ? (
        <div className="settings__body">
          <p>{t('quote.noCatalogHint')}</p>
        </div>
      ) : (
        <div className="quote__body">
          <div className="quote__side">
            {result && (
              <Totals result={result}>
                <QuoteInvestmentButton
                  economics={economicsOf(summary.consumption)}
                  battery={batteryOf(summary.consumption)}
                />
              </Totals>
            )}
            {result?.quick && <QuickOffer q={q} sizing={result.quick} setQuote={setQuote} />}
            {result && result.quote.warnings.length > 0 && <Warnings result={result} />}
            {result && <DesignMatches q={q} input={result.input} />}
            <SiteSettings q={q} status={status} />
            <CommercialSettings q={q} />
          </div>
          <div className="quote__main">{result && <Lines q={q} result={result} />}</div>
        </div>
      )}
      {doc && result && (
        <QuoteDocument
          quote={result.quote}
          onClose={() => {
            setDoc(false);
          }}
        />
      )}
    </section>
  );
}

function useChf() {
  const { i18n } = useTranslation();
  return useMemo(() => {
    const f0 = new Intl.NumberFormat(i18n.language, { maximumFractionDigits: 0 });
    const f2 = new Intl.NumberFormat(i18n.language, {
      minimumFractionDigits: 2,
      maximumFractionDigits: 2,
    });
    return { chf: (v: number) => f0.format(v), chf2: (v: number) => f2.format(v) };
  }, [i18n.language]);
}

function Totals({ result, children }: { result: QuoteReport_Serialize; children?: ReactNode }) {
  const { t } = useTranslation();
  const { chf } = useChf();
  const r = result.quote;
  const low = r.price > 0 && r.grossMarginPct < r.minMarginPct;
  return (
    <Panel title={t('quote.totalsTitle')}>
      <Stat label={t('quote.priceExcl')} value={`${chf(r.price)} CHF`} />
      <Stat label={t('quote.vat', { pct: r.vatPct })} value={`${chf(r.vat)} CHF`} />
      <Stat label={t('quote.priceIncl')} value={`${chf(r.total)} CHF`} />
      <Stat
        label={t('quote.perKwp')}
        value={r.pricePerKwp != null ? `${chf(r.pricePerKwp)} CHF/kWp` : '—'}
      />
      <Stat label={t('quote.cost')} value={`${chf(r.cost)} CHF`} />
      <Stat
        label={t('quote.grossMargin', { min: r.minMarginPct })}
        value={
          <span
            className={low ? 'quote__low' : undefined}
          >{`${r.grossMarginPct.toFixed(1)} %`}</span>
        }
      />
      <Stat label={t('quote.material')} value={`${chf(r.materialCost)} CHF`} />
      <Stat label={t('quote.install')} value={`${chf(r.installCost)} CHF`} />
      <Stat
        label={t('quote.size')}
        value={t('quote.sizeValue', {
          kwp: r.kwp.toFixed(2),
          kw: r.acKw.toFixed(1),
          modules: r.modules,
          ratio: r.dcAcRatio != null ? r.dcAcRatio.toFixed(2) : '—',
        })}
      />
      {children}
    </Panel>
  );
}

function Warnings({ result }: { result: QuoteReport_Serialize }) {
  const { t } = useTranslation();
  return (
    <Panel title={t('quote.warningsTitle')}>
      <ul className="quote__warnings">
        {result.quote.warnings.map((w, i) => (
          <li key={i}>
            {t(`quote.warnings.${w.code.replace(/^quote\./, '')}`, { subject: w.subject })}
          </li>
        ))}
      </ul>
    </Panel>
  );
}

const PICK_CATEGORY: Record<string, Category> = {
  module: 'modules',
  structure: 'structures',
  inverter: 'inverters',
  optimizer: 'optimizers',
  battery: 'bess',
};

/** Products of a family, fetched once per opening. */
function useProducts(category: Category | null): Product_Serialize[] {
  const [list, setList] = useState<Product_Serialize[]>([]);
  useEffect(() => {
    if (!category) return;
    unwrap(api.quoteProducts(category)).then(setList).catch(report);
  }, [category]);
  return list;
}

function DesignMatches({
  q,
  input,
}: {
  q: QuoteSettings_Serialize;
  input: QuoteReport_Serialize['input'];
}) {
  const { t } = useTranslation();
  const items = [
    ...input.modules,
    ...input.structures,
    ...input.inverters,
    ...input.optimizers,
    ...input.batteries,
  ];
  if (items.length === 0) return null;
  return (
    <Panel title={t('quote.matchTitle')}>
      {items.map((it) => (
        <MatchRow key={it.pick} q={q} item={it} />
      ))}
      <p className="panel-hint">{t('quote.matchHint')}</p>
    </Panel>
  );
}

function MatchRow({ q, item }: { q: QuoteSettings_Serialize; item: DesignItem_Serialize }) {
  const { t } = useTranslation();
  const category = PICK_CATEGORY[item.pick.split(':')[0] ?? ''] ?? null;
  const products = useProducts(category);
  const none = '__none__';
  const value = item.key ?? none;
  const options = [
    ...(item.key ? [] : [{ value: none, label: t('quote.notInCatalog') }]),
    ...products.map((p) => ({ value: p.key, label: p.key })),
  ];
  if (item.key && !products.some((p) => p.key === item.key))
    options.unshift({ value: item.key, label: item.key });
  return (
    <div className="quote__match">
      <span className="quote__match-label">
        {t('quote.designItem', {
          label:
            item.pick === 'module:quick'
              ? t('quote.quick.moduleItem')
              : item.pick === 'structure:quick'
                ? t('quote.quick.structureItem')
                : item.pick.startsWith('structure:quick:')
                  ? t('quote.quick.fieldStructure', { label: item.label })
                  : item.label,
          qty: item.quantity,
        })}
        {!item.picked && item.key && <em className="quote__auto">{t('quote.autoMatch')}</em>}
      </span>
      <Select<string>
        label={t('quote.catalogProduct')}
        value={value}
        options={options}
        onChange={(v) => {
          if (v === none) return;
          // The quick offer's battery is sized from its product (modules, coupling).
          if (item.pick === 'battery:quick') void setQuote(q, { quickBattery: v });
          else void setQuote(q, { picks: { ...q.picks, [item.pick]: v } });
        }}
      />
    </div>
  );
}

function SiteSettings({
  q,
  status,
}: {
  q: QuoteSettings_Serialize;
  status: CatalogStatus_Serialize;
}) {
  const { t } = useTranslation();
  const num = (
    key:
      | 'travelMin'
      | 'buildingHeightM'
      | 'scaffoldM'
      | 'scaffoldTowers'
      | 'trenchM'
      | 'slabM2'
      | 'holes'
      | 'snowbarM'
      | 'sparePanels'
      | 'acElectricians',
    unit: string,
    decimals: number,
    max: number,
  ) => (
    <NumberField
      key={key}
      label={t(`quote.fields.${key}`)}
      unit={unit}
      decimals={decimals}
      min={0}
      max={max}
      value={q[key]}
      onCommit={(v) => (v === null ? Promise.resolve(false) : setQuote(q, { [key]: v }))}
    />
  );
  const optional = (key: 'pvToInverterM' | 'inverterToBoardM' | 'dcPanelsPerDay', unit: string) => (
    <NumberField
      key={key}
      label={t(`quote.fields.${key}`)}
      unit={unit}
      decimals={1}
      min={key === 'dcPanelsPerDay' ? 0.1 : 0}
      max={10000}
      allowEmpty
      placeholder={t('quote.fromDesign')}
      value={q[key] ?? null}
      onCommit={(v) => setQuote(q, { [key]: v })}
    />
  );
  const lifting = q.lifting.kind === 'crane' ? `crane:${q.lifting.name}` : q.lifting.kind;
  return (
    <Panel title={t('quote.siteTitle')}>
      <div className="form-grid">
        {num('travelMin', 'min', 0, 600)}
        {num('buildingHeightM', 'm', 1, 300)}
        {optional('pvToInverterM', 'm')}
        {optional('inverterToBoardM', 'm')}
        {num('scaffoldM', 'm', 0, 10000)}
        {num('scaffoldTowers', '', 0, 50)}
        {num('trenchM', 'm', 0, 10000)}
        {num('slabM2', 'm²', 1, 1000)}
        {num('holes', '', 0, 100)}
        {num('snowbarM', 'm', 0, 10000)}
        {num('sparePanels', '', 0, 1000)}
        {num('acElectricians', '', 0, 10)}
        {optional('dcPanelsPerDay', '')}
      </div>
      <Select<string>
        label={t('quote.fields.lifting')}
        value={lifting}
        options={[
          { value: 'none', label: t('quote.liftNone') },
          { value: 'drone', label: t('quote.liftDrone') },
          ...status.cranes.map((n) => ({ value: `crane:${n}`, label: n })),
        ]}
        onChange={(v) =>
          void setQuote(q, {
            lifting: v.startsWith('crane:')
              ? { kind: 'crane', name: v.slice(6) }
              : v === 'drone'
                ? { kind: 'drone' }
                : { kind: 'none' },
          })
        }
      />
      {status.trenches.length > 0 && (
        <Select<string>
          label={t('quote.fields.trenchKind')}
          value={status.trenches.includes(q.trenchKind) ? q.trenchKind : (status.trenches[0] ?? '')}
          options={status.trenches.map((n) => ({ value: n, label: n }))}
          onChange={(v) => void setQuote(q, { trenchKind: v })}
        />
      )}
      <Select<StructurePricing>
        label={t('quote.fields.structurePricing')}
        value={q.structurePricing}
        options={(['auto', 'bom', 'perPanel'] as const).map((v) => ({
          value: v,
          label: t(`quote.structure.${v}`),
        }))}
        onChange={(v) => void setQuote(q, { structurePricing: v })}
      />
      <Select<AcBoard>
        label={t('quote.fields.acBoard')}
        value={q.acBoard}
        options={(['new', 'upgrade', 'none'] as const).map((v) => ({
          value: v,
          label: t(`quote.board.${v}`),
        }))}
        onChange={(v) => void setQuote(q, { acBoard: v })}
      />
      <Toggle
        label={t('quote.fields.premiumStickers')}
        checked={q.premiumStickers}
        onChange={(v) => void setQuote(q, { premiumStickers: v })}
      />
      <Toggle
        label={t('quote.fields.accessoriesOnePct')}
        checked={q.accessoriesOnePct}
        onChange={(v) => void setQuote(q, { accessoriesOnePct: v })}
      />
      <Toggle
        label={t('quote.fields.rcp')}
        checked={q.rcp}
        onChange={(v) => void setQuote(q, { rcp: v })}
      />
    </Panel>
  );
}

function CommercialSettings({ q }: { q: QuoteSettings_Serialize }) {
  const { t } = useTranslation();
  const pct = (key: 'overheadPct' | 'marginPct' | 'vatPct' | 'minMarginPct') => (
    <NumberField
      key={key}
      label={t(`quote.fields.${key}`)}
      unit="%"
      decimals={2}
      min={0}
      max={100}
      allowEmpty
      placeholder={t('quote.fromWorkbook')}
      value={q[key] ?? null}
      onCommit={(v) => setQuote(q, { [key]: v })}
    />
  );
  const plain = (
    key:
      | 'contingencyPct'
      | 'insurancePrepaymentPct'
      | 'insuranceCompletionPct'
      | 'insuranceDefectsPct',
  ) => (
    <NumberField
      key={key}
      label={t(`quote.fields.${key}`)}
      unit="%"
      decimals={3}
      min={0}
      max={100}
      value={q[key]}
      onCommit={(v) => (v === null ? Promise.resolve(false) : setQuote(q, { [key]: v }))}
    />
  );
  return (
    <Panel title={t('quote.commercialTitle')}>
      <div className="form-grid">
        {pct('overheadPct')}
        {pct('marginPct')}
        {pct('vatPct')}
        {pct('minMarginPct')}
        {plain('contingencyPct')}
      </div>
      <Toggle
        label={t('quote.fields.insurance')}
        checked={q.insurance}
        onChange={(v) => void setQuote(q, { insurance: v })}
      />
      {q.insurance && (
        <div className="form-grid">
          {plain('insurancePrepaymentPct')}
          {plain('insuranceCompletionPct')}
          {plain('insuranceDefectsPct')}
        </div>
      )}
    </Panel>
  );
}

function Lines({ q, result }: { q: QuoteSettings_Serialize; result: QuoteReport_Serialize }) {
  const { t } = useTranslation();
  const { chf } = useChf();
  const r = result.quote;
  const [extraSection, setExtraSection] = useState<string>('utility');
  return (
    <div className="quote__lines">
      <table className="quote__table">
        <thead>
          <tr>
            <th>{t('quote.col.item')}</th>
            <th>{t('quote.col.product')}</th>
            <th className="num">{t('quote.col.qty')}</th>
            <th>{t('quote.col.unit')}</th>
            <th className="num">{t('quote.col.unitCost')}</th>
            <th className="num">{t('quote.col.cost')}</th>
            <th className="num">{t('quote.col.price')}</th>
            <th />
          </tr>
        </thead>
        {SECTIONS.map((key) => {
          const lines = r.lines.filter((l) => l.section === key);
          if (lines.length === 0) return null;
          const total = r.sections.find((s) => s.key === key);
          return (
            <tbody key={key}>
              <tr className="quote__section">
                <th colSpan={5}>{t(`quote.sections.${key}`)}</th>
                <th className="num">{chf(total?.cost ?? 0)}</th>
                <th className="num">{chf(total?.price ?? 0)}</th>
                <th />
              </tr>
              {lines.map((l) => (
                <LineRow key={l.id} q={q} line={l} />
              ))}
            </tbody>
          );
        })}
        <tfoot>
          <tr>
            <th colSpan={5}>{t('quote.totalExcl')}</th>
            <th className="num">{chf(r.cost)}</th>
            <th className="num">{chf(r.price)}</th>
            <th />
          </tr>
        </tfoot>
      </table>
      <div className="quote__add">
        <Select<string>
          label={t('quote.addIn')}
          value={extraSection}
          options={SECTIONS.map((s) => ({ value: s, label: t(`quote.sections.${s}`) }))}
          onChange={setExtraSection}
        />
        <Button
          variant="secondary"
          onClick={() =>
            void setQuote(q, {
              extras: [
                ...q.extras,
                {
                  section: extraSection,
                  item: t('quote.newLine'),
                  unit: '#',
                  quantity: 1,
                  unitCost: 0,
                },
              ],
            })
          }
        >
          {t('quote.addLine')}
        </Button>
      </div>
      <p className="panel-hint">{t('quote.linesHint')}</p>
    </div>
  );
}

function LineRow({ q, line }: { q: QuoteSettings_Serialize; line: QuoteLine_Serialize }) {
  const { t } = useTranslation();
  const { chf, chf2 } = useChf();
  const [edit, setEdit] = useState(false);
  const extra = line.extra ?? null;
  const setExtra = (patch: Partial<QuoteSettings_Serialize['extras'][number]>) =>
    setQuote(q, {
      extras: q.extras.map((e, i) => (i === extra ? { ...e, ...patch } : e)),
    });
  const commitQty = (v: number | null) =>
    extra !== null
      ? v === null
        ? Promise.resolve(false)
        : setExtra({ quantity: v })
      : setQuote(q, { lines: withLine(q, line.id, { quantity: v }) });
  const commitUc = (v: number | null) =>
    extra !== null
      ? v === null
        ? Promise.resolve(false)
        : setExtra({ unitCost: v })
      : setQuote(q, { lines: withLine(q, line.id, { unitCost: v }) });
  const cls = [
    line.hidden ? 'quote__line--hidden' : '',
    line.corrected ? 'quote__line--corrected' : '',
  ].join(' ');
  return (
    <tr className={cls} title={line.note || undefined}>
      <td>
        {line.item}
        {line.note && !edit && <div className="quote__note">{line.note}</div>}
      </td>
      <td className="quote__product">
        {line.product ?? ''}
        {line.supplier && <div className="quote__note">{line.supplier}</div>}
      </td>
      {edit ? (
        <>
          <td className="num" colSpan={2}>
            <NumberField
              label={t('quote.col.qty')}
              decimals={2}
              min={0}
              max={1e9}
              allowEmpty={extra === null}
              placeholder={String(line.autoQuantity)}
              value={line.quantity}
              onCommit={commitQty}
            />
          </td>
          <td className="num">
            <NumberField
              label={t('quote.col.unitCost')}
              decimals={2}
              min={extra === null ? 0 : -1e9}
              max={1e9}
              allowEmpty={extra === null}
              placeholder={chf2(line.autoUnitCost)}
              value={line.unitCost}
              onCommit={commitUc}
            />
          </td>
        </>
      ) : (
        <>
          <td className="num">
            {line.quantity === 0 && line.manualOnly ? '' : chf2(line.quantity)}
          </td>
          <td>{line.unit}</td>
          <td className="num">
            {line.unitCost === 0 && line.manualOnly ? '' : chf2(line.unitCost)}
          </td>
        </>
      )}
      <td className="num">{chf(line.cost)}</td>
      <td className="num">{chf(line.price)}</td>
      <td className="quote__actions">
        <button
          type="button"
          className="quote__icon"
          onClick={() => {
            setEdit(!edit);
          }}
        >
          {edit ? t('quote.done') : t('quote.edit')}
        </button>
        {extra !== null ? (
          <button
            type="button"
            className="quote__icon"
            onClick={() => void setQuote(q, { extras: q.extras.filter((_, i) => i !== extra) })}
          >
            {t('quote.remove')}
          </button>
        ) : (
          <>
            <button
              type="button"
              className="quote__icon"
              onClick={() =>
                void setQuote(q, { lines: withLine(q, line.id, { hidden: !line.hidden }) })
              }
            >
              {line.hidden ? t('quote.restore') : t('quote.hide')}
            </button>
            {line.corrected && (
              <button
                type="button"
                className="quote__icon"
                onClick={() => void setQuote(q, { lines: withLine(q, line.id, null) })}
              >
                {t('quote.reset')}
              </button>
            )}
          </>
        )}
      </td>
    </tr>
  );
}
