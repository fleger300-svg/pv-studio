import { useEffect, useMemo, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { create } from 'zustand';
import { Button, Panel, Toggle } from '@pv/ui';
import type { BallastSheet_Serialize, StringPlan_Serialize } from '../bindings';
import { toCommandError } from '../commands/runCommand';
import { api, unwrap } from '../ipc';
import { useProjectStore } from '../store/project';
import { useToastStore } from '../store/toast';
import { applyEdits, loadEdits } from './edits';
import { PlanDrawing, PlanEditPanel, usePlanEdits, usePlanEditStore } from './PlanEditor';
import { planPages, sheetLayers, sideBySide, toDxf, toSvg } from './model';
import {
  hiddenKey,
  loadHidden,
  loadTitle,
  storeTitle,
  type PlanKind,
  type TitleFields,
} from './prefs';

export type { PlanKind } from './prefs';

/** String plan view state (UI only). */

interface StringPlanViewState {
  open: boolean;
  kind: PlanKind;
  setOpen: (open: boolean) => void;
  setKind: (kind: PlanKind) => void;
}

export const useStringPlanStore = create<StringPlanViewState>()((set) => ({
  open: false,
  kind: 'strings',
  setOpen: (open) => {
    set({ open });
  },
  setKind: (kind) => {
    set({ kind });
  },
}));

function report(e: unknown) {
  useToastStore.getState().push(toCommandError(e));
}

/**
 * House-format plans on an A3 sheet with the Younergy title block: the string plan (modules
 * coloured per string, wires and terminals, inverter tables) and the ballast plan (blocks
 * per position of east-west fields, edge zones); SVG preview, DXF / SVG export.
 */
export function StringPlanView() {
  const { t, i18n } = useTranslation();
  const open = useStringPlanStore((s) => s.open);
  const setOpen = useStringPlanStore((s) => s.setOpen);
  const kind = useStringPlanStore((s) => s.kind);
  const setKind = useStringPlanStore((s) => s.setKind);
  const summary = useProjectStore((s) => s.summary);
  const projectId = summary?.projectId ?? '';
  const [stored, setStored] = useState<{ id: string; f: TitleFields } | null>(null);
  // The fields of the open project (read again when another project opens).
  const fields = useMemo(
    () => (stored?.id === projectId ? stored.f : loadTitle(projectId)),
    [stored, projectId],
  );
  const [plan, setPlan] = useState<StringPlan_Serialize | null>(null);
  const [ballast, setBallast] = useState<BallastSheet_Serialize | null>(null);

  useEffect(() => {
    if (!open || !summary) return;
    const title = { ...fields, date: new Date().toLocaleDateString('fr-CH') };
    if (kind === 'strings')
      unwrap(api.stringPlan(title))
        .then(setPlan)
        .catch((e: unknown) => {
          setPlan(null);
          report(e);
        });
    else
      unwrap(api.ballastPlan(title))
        .then(setBallast)
        .catch((e: unknown) => {
          setBallast(null);
          report(e);
        });
  }, [open, summary, fields, kind]);

  const full = kind === 'strings' ? plan : ballast;
  // Sheets of the plan (the string plan's tables may go on to more sheets); one shown.
  const pages = useMemo(() => (full ? planPages(full) : []), [full]);
  const [pageNo, setPageNo] = useState(0);
  const page = Math.min(pageNo, Math.max(pages.length - 1, 0));
  const raw = full ? (pages[page] ?? null) : null;
  // Hand retouches of the sheet shown (notes, moved or hidden items).
  const { edits, canUndo, commit: commitEdits, undo } = usePlanEdits(projectId, kind, page);
  const sheet = useMemo(() => (raw ? applyEdits(raw, edits) : null), [raw, edits]);
  // Leaving the view, another plan or sheet ends the retouching.
  useEffect(() => {
    usePlanEditStore.getState().set({ editing: false, selected: null });
  }, [open, kind, page, projectId]);
  const [hiddenByKind, setHiddenByKind] = useState<Record<PlanKind, Set<string>>>(() => ({
    strings: loadHidden('strings'),
    ballast: loadHidden('ballast'),
  }));
  const hidden = hiddenByKind[kind];
  const setLayer = (layer: string, shown: boolean) => {
    const next = new Set(hidden);
    if (shown) next.delete(layer);
    else next.add(layer);
    localStorage.setItem(hiddenKey(kind), JSON.stringify([...next]));
    setHiddenByKind({ ...hiddenByKind, [kind]: next });
  };
  const svg = useMemo(
    () => (sheet ? toSvg(sheet, t, hidden) : ''),
    // The texts follow the language.
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [sheet, t, i18n.language, hidden],
  );

  const save = async (format: 'dxf' | 'svg', path: string | null = null) => {
    if (!sheet || !summary) return;
    // The DXF holds every sheet side by side; the SVG is the sheet shown.
    const all = sideBySide(pages.map((p, k) => applyEdits(p, loadEdits(projectId, kind, k))));
    const text = format === 'dxf' ? toDxf(all, t, sheetLayers(all), hidden) : svg;
    const name = t(kind === 'strings' ? 'stringPlan.ui.fileName' : 'stringPlan.ui.ballastFileName');
    try {
      const saved = await unwrap(
        api.saveDrawing(`${summary.name} - ${name}.${format}`, format, text, path),
      );
      if (saved)
        useToastStore.getState().push({ key: 'stringPlan.ui.saved', params: { path: saved } });
    } catch (e) {
      report(e);
    }
  };

  // Development builds: automated checks export without the native dialog.
  useEffect(() => {
    if (!import.meta.env.DEV || !open) return;
    const w = window as unknown as {
      __pvStringPlanSave?: (kind: 'dxf' | 'svg', p: string) => Promise<void>;
    };
    w.__pvStringPlanSave = (format, p) => save(format, p);
    return () => {
      delete w.__pvStringPlanSave;
    };
  });

  if (!open || !summary) return null;
  const commit = (patch: Partial<TitleFields>) => {
    const next = { ...fields, ...patch };
    storeTitle(projectId, next);
    setStored({ id: projectId, f: next });
  };
  return (
    <section className="library quote nibt" aria-label={t('stringPlan.ui.title')}>
      <header className="library__bar">
        <h2 className="library__title">{t('stringPlan.ui.title')}</h2>
        <span className="quote__source">{t('stringPlan.ui.subtitle')}</span>
        {(['strings', 'ballast'] as const).map((k) => (
          <Button
            key={k}
            variant={kind === k ? 'primary' : 'secondary'}
            aria-pressed={kind === k}
            onClick={() => {
              setKind(k);
            }}
          >
            {t(`stringPlan.ui.kinds.${k}`)}
          </Button>
        ))}
        <div className="topbar__spacer" />
        {pages.length > 1 &&
          pages.map((_, k) => (
            <Button
              key={k}
              variant={page === k ? 'primary' : 'secondary'}
              aria-pressed={page === k}
              onClick={() => {
                setPageNo(k);
              }}
            >
              {t('stringPlan.ui.page', { n: k + 1, total: pages.length })}
            </Button>
          ))}
        <Button variant="secondary" disabled={!sheet} onClick={() => void save('svg')}>
          {t('stringPlan.ui.exportSvg')}
        </Button>
        <Button variant="secondary" disabled={!sheet} onClick={() => void save('dxf')}>
          {t('stringPlan.ui.exportDxf')}
        </Button>
        <Button
          onClick={() => {
            setOpen(false);
          }}
        >
          {t('stringPlan.ui.close')}
        </Button>
      </header>
      <div className="quote__body">
        <div className="quote__side">
          <Panel title={t('stringPlan.ui.cartouche')}>
            {(['author', 'projectNo', 'index', 'description'] as const).map((k) => (
              <PlainField
                key={`${projectId}-${k}`}
                label={t(`stringPlan.ui.fields.${k}`)}
                value={fields[k] ?? ''}
                onCommit={(v) => {
                  commit({ [k]: v });
                }}
              />
            ))}
            <Toggle
              label={t('stringPlan.ui.alignRoof')}
              checked={fields.alignRoof === true}
              onChange={(v) => {
                commit({ alignRoof: v });
              }}
            />
          </Panel>
          {kind === 'strings' && plan && (
            <Panel title={t('stringPlan.ui.strings')}>
              {plan.strings.length === 0 && (
                <p className="quote__note">{t('stringPlan.ui.noStrings')}</p>
              )}
              <ul className="obstacle-list string-plan__list">
                {plan.strings.map((s) => (
                  <li key={s.label} className="obstacle-list__item">
                    <span className="string-plan__chip" style={{ background: s.color }} />
                    <span>{s.label}</span>
                    <span className="string-plan__count">
                      {t('stringPlan.ui.modules', { count: s.modules })}
                    </span>
                  </li>
                ))}
              </ul>
              {plan.unstrung > 0 && (
                <p className="quote__note">
                  {t('stringPlan.ui.unstrung', { count: plan.unstrung })}
                </p>
              )}
            </Panel>
          )}
          {kind === 'ballast' && ballast && <BallastFields sheet={ballast} />}
          {raw && (
            <PlanEditPanel
              sheet={raw}
              edits={edits}
              commit={commitEdits}
              undo={undo}
              canUndo={canUndo}
            />
          )}
          {sheet && (
            <Panel title={t('stringPlan.ui.layers')}>
              {sheetLayers(sheet).map((l) => (
                <Toggle
                  key={l}
                  label={t(`stringPlan.layers.${l}`, { defaultValue: l })}
                  checked={!hidden.has(l)}
                  onChange={(v) => {
                    setLayer(l, v);
                  }}
                />
              ))}
              {!sheetLayers(sheet).includes('PV-DC-CABLES') && (
                <p className="quote__note">{t('stringPlan.ui.noCables')}</p>
              )}
            </Panel>
          )}
        </div>
        <div className="quote__main">
          {raw && (
            <PlanDrawing
              sheet={raw}
              edits={edits}
              commit={commitEdits}
              undo={undo}
              hidden={hidden}
            />
          )}
        </div>
      </div>
    </section>
  );
}

function BallastFields({ sheet }: { sheet: BallastSheet_Serialize }) {
  const { t } = useTranslation();
  return (
    <Panel title={t('stringPlan.ui.ballastFields')}>
      {sheet.fields.length === 0 && <p className="quote__note">{t('stringPlan.ui.noBallast')}</p>}
      <ul className="obstacle-list string-plan__list">
        {sheet.fields.map((f, i) => (
          <li key={i} className="obstacle-list__item">
            <span>{f.product}</span>
            <span className="string-plan__count">
              {t('stringPlan.ui.blocks', { count: f.blocks, kg: Math.round(f.massKg) })}
            </span>
          </li>
        ))}
      </ul>
      {sheet.fields.length > 0 && (
        <p className="quote__note">
          {t('stringPlan.ui.ballastTotal', {
            count: sheet.totalBlocks,
            kg: Math.round(sheet.totalMassKg),
          })}
        </p>
      )}
    </Panel>
  );
}

/** A text input that commits on blur or Enter (empty allowed). */
function PlainField({
  label,
  value,
  onCommit,
}: {
  label: string;
  value: string;
  onCommit: (v: string) => void;
}) {
  const [draft, setDraft] = useState<string | null>(null);
  const commit = () => {
    if (draft !== null && draft.trim() !== value) onCommit(draft.trim());
    setDraft(null);
  };
  return (
    <label className="pv-field form-field">
      <span className="pv-field__label">{label}</span>
      <input
        className="form-input"
        value={draft ?? value}
        onChange={(e) => {
          setDraft(e.target.value);
        }}
        onBlur={commit}
        onKeyDown={(e) => {
          if (e.key === 'Enter') commit();
          if (e.key === 'Escape') setDraft(null);
        }}
      />
    </label>
  );
}
