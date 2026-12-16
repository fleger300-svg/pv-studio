import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { create } from 'zustand';
import { Button, Panel } from '@pv/ui';
import type { PlanItem } from '../bindings';
import {
  applyEdits,
  hasEdits,
  itemBox,
  itemKey,
  loadEdits,
  moveItem,
  noteItems,
  NO_EDITS,
  pick,
  storeEdits,
  type Note,
  type Picked,
  type PlanEdits,
} from './edits';
import { planText, toSvg, type Sheet } from './model';
import type { PlanKind } from './prefs';

type P = [number, number];
export type EditTool = 'select' | 'text' | 'line' | 'rect';

/** Tools of the plan retouching (UI only). */
interface PlanEditState {
  editing: boolean;
  tool: EditTool;
  text: string;
  size: number;
  color: string;
  selected: Picked | null;
  set: (patch: Partial<Omit<PlanEditState, 'set'>>) => void;
}

export const usePlanEditStore = create<PlanEditState>()((set) => ({
  editing: false,
  tool: 'select',
  text: '',
  size: 3.5,
  color: '#000000',
  selected: null,
  set: (patch) => {
    set(patch);
  },
}));

const COLORS = ['#000000', '#d32f2f', '#1565c0', '#2e7d32'];
const SIZES = [2.5, 3.5, 5, 7];
const HIGHLIGHT = '#0a84ff';

/** Retouches of the sheet shown, with their undo history; stored as they change. */
export function usePlanEdits(projectId: string, kind: PlanKind, page: number) {
  const id = `${projectId}|${kind}|${String(page)}`;
  const [state, setState] = useState<{ id: string; edits: PlanEdits; past: PlanEdits[] }>(() => ({
    id,
    edits: loadEdits(projectId, kind, page),
    past: [],
  }));
  const current =
    state.id === id ? state : { id, edits: loadEdits(projectId, kind, page), past: [] };
  const commit = useCallback(
    (next: PlanEdits) => {
      storeEdits(projectId, kind, page, next);
      setState((s) => {
        const base = s.id === id ? s : { id, edits: loadEdits(projectId, kind, page), past: [] };
        return { id, edits: next, past: [...base.past.slice(-49), base.edits] };
      });
    },
    [id, projectId, kind, page],
  );
  const undo = useCallback(() => {
    setState((s) => {
      if (s.id !== id) return s;
      const prev = s.past[s.past.length - 1];
      if (!prev) return s;
      storeEdits(projectId, kind, page, prev);
      return { id, edits: prev, past: s.past.slice(0, -1) };
    });
  }, [id, projectId, kind, page]);
  return { edits: current.edits, canUndo: current.past.length > 0, commit, undo };
}

type Drag =
  | { kind: 'move'; picked: Picked; from: P; to: P }
  | { kind: 'rect'; from: P; to: P }
  | { kind: 'line'; points: P[]; to: P };

/**
 * The plan drawing; in retouch mode, clicks select, move, hide or add notes (texts, lines,
 * rectangles) on the sheet.
 */
export function PlanDrawing({
  sheet,
  edits,
  commit,
  undo,
  hidden,
}: {
  sheet: Sheet;
  edits: PlanEdits;
  commit: (e: PlanEdits) => void;
  undo: () => void;
  hidden: ReadonlySet<string>;
}) {
  const { t, i18n } = useTranslation();
  const { editing, tool, text, size, color, selected, set } = usePlanEditStore();
  const ref = useRef<HTMLDivElement>(null);
  const [drag, setDrag] = useState<Drag | null>(null);
  const label = useCallback(
    (it: PlanItem) => (it.type === 'text' ? planText(t, it.text) : ''),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [t, i18n.language],
  );

  // What is shown: the retouches, the move under way, the selection and the draft.
  const preview = useMemo(() => {
    if (drag?.kind !== 'move') return edits;
    return moved(sheet, edits, drag.picked, [drag.to[0] - drag.from[0], drag.to[1] - drag.from[1]]);
  }, [sheet, edits, drag]);
  const svg = useMemo(() => {
    const shown = applyEdits(sheet, preview);
    const extra: PlanItem[] = [];
    if (editing && selected) {
      const its = selectedItems(sheet, preview, selected);
      for (const it of its) {
        const [x0, y0, x1, y1] = itemBox(it, label(it));
        extra.push(box([x0 - 0.8, y0 - 0.8], [x1 + 0.8, y1 + 0.8], HIGHLIGHT));
      }
    }
    if (drag?.kind === 'rect') extra.push(box(drag.from, drag.to, color));
    if (drag?.kind === 'line')
      extra.push({
        type: 'poly',
        layer: '__draft',
        points: [...drag.points, drag.to],
        closed: false,
        stroke: color,
        width: 0.35,
      });
    return toSvg({ ...shown, items: [...shown.items, ...extra] }, t, hidden);
  }, [sheet, preview, editing, selected, drag, color, t, hidden, label]);

  const toSheet = (e: { clientX: number; clientY: number }): P | null => {
    const el = ref.current?.querySelector('svg');
    const m = el?.getScreenCTM();
    if (!el || !m) return null;
    const p = new DOMPoint(e.clientX, e.clientY).matrixTransform(m.inverse());
    return [p.x, p.y];
  };

  const remove = useCallback(() => {
    if (!selected) return;
    if (selected.kind === 'note')
      commit({ ...edits, notes: edits.notes.filter((n) => n.id !== selected.id) });
    else commit({ ...edits, hidden: [...edits.hidden, selected.key] });
    set({ selected: null });
  }, [selected, edits, commit, set]);

  const finishLine = useCallback(() => {
    if (drag?.kind !== 'line') return;
    // (A double click also pressed twice on its last point.)
    const points = drag.points.filter(
      (p, i) =>
        i === 0 ||
        Math.hypot(p[0] - (drag.points[i - 1]?.[0] ?? 0), p[1] - (drag.points[i - 1]?.[1] ?? 0)) >
          0.2,
    );
    if (points.length >= 2)
      commit({ ...edits, notes: [...edits.notes, newNote('line', points, color)] });
    setDrag(null);
  }, [drag, edits, commit, color]);

  useEffect(() => {
    if (!editing) return;
    const onKey = (e: KeyboardEvent) => {
      const target = e.target as HTMLElement | null;
      if (target && (target.tagName === 'INPUT' || target.tagName === 'TEXTAREA')) return;
      if ((e.key === 'Delete' || e.key === 'Backspace') && selected) remove();
      else if (e.key === 'Enter' && drag?.kind === 'line') finishLine();
      else if (e.key === 'Escape') {
        setDrag(null);
        set({ selected: null });
      } else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'z') undo();
      else return;
      e.preventDefault();
    };
    window.addEventListener('keydown', onKey);
    return () => {
      window.removeEventListener('keydown', onKey);
    };
  }, [editing, selected, drag, remove, finishLine, undo, set]);

  const onDown = (e: React.PointerEvent) => {
    if (!editing || e.button !== 0) return;
    const p = toSheet(e);
    if (!p) return;
    if (tool === 'select') {
      const hit = pick(sheet, edits, p, label, hidden);
      set({ selected: hit });
      if (hit) {
        setDrag({ kind: 'move', picked: hit, from: p, to: p });
        ref.current?.setPointerCapture(e.pointerId);
      }
    } else if (tool === 'text') {
      const value = text.trim() || t('stringPlan.edit.defaultText');
      const note = { ...newNote('text', [p], color), text: value, size };
      commit({ ...edits, notes: [...edits.notes, note] });
      set({ selected: { kind: 'note', id: note.id } });
    } else if (tool === 'rect') {
      setDrag({ kind: 'rect', from: p, to: p });
      ref.current?.setPointerCapture(e.pointerId);
    } else if (drag?.kind === 'line') {
      setDrag({ ...drag, points: [...drag.points, p], to: p });
    } else {
      setDrag({ kind: 'line', points: [p], to: p });
    }
  };
  const onMove = (e: React.PointerEvent) => {
    if (!drag) return;
    const p = toSheet(e);
    if (p) setDrag({ ...drag, to: p });
  };
  const onUp = () => {
    if (drag?.kind === 'move') {
      const d: P = [drag.to[0] - drag.from[0], drag.to[1] - drag.from[1]];
      if (Math.hypot(d[0], d[1]) > 0.2) commit(moved(sheet, edits, drag.picked, d));
      setDrag(null);
    } else if (drag?.kind === 'rect') {
      const { from, to } = drag;
      if (Math.abs(to[0] - from[0]) > 1 && Math.abs(to[1] - from[1]) > 1)
        commit({ ...edits, notes: [...edits.notes, newNote('rect', [from, to], color)] });
      setDrag(null);
    }
  };

  return (
    <div
      ref={ref}
      className={`nibt__drawing${editing ? ' plan-edit' : ''}`}
      role="img"
      aria-label={t('stringPlan.ui.drawing')}
      data-tool={editing ? tool : undefined}
      onPointerDown={onDown}
      onPointerMove={onMove}
      onPointerUp={onUp}
      onDoubleClick={finishLine}
      dangerouslySetInnerHTML={{ __html: svg }}
    />
  );
}

/** The side panel of the retouching: tools, note style, actions. */
export function PlanEditPanel({
  sheet,
  edits,
  commit,
  undo,
  canUndo,
}: {
  sheet: Sheet;
  edits: PlanEdits;
  commit: (e: PlanEdits) => void;
  undo: () => void;
  canUndo: boolean;
}) {
  const { t } = useTranslation();
  const { editing, tool, text, size, color, selected, set } = usePlanEditStore();
  const note =
    selected?.kind === 'note' ? edits.notes.find((n) => n.id === selected.id) : undefined;
  // A selected note takes the style chosen; otherwise the style is for the next note.
  const style = (patch: Partial<Note>) => {
    if (note)
      commit({ ...edits, notes: edits.notes.map((n) => (n === note ? { ...n, ...patch } : n)) });
  };
  const isMoved = selected?.kind === 'item' && edits.moved[selected.key] !== undefined;
  return (
    <Panel title={t('stringPlan.edit.title')}>
      <div className="library__actions">
        <Button
          variant={editing ? 'primary' : 'secondary'}
          aria-pressed={editing}
          onClick={() => {
            set({ editing: !editing, selected: null });
          }}
        >
          {t(editing ? 'stringPlan.edit.stop' : 'stringPlan.edit.start')}
        </Button>
        <Button variant="secondary" disabled={!canUndo} onClick={undo}>
          {t('stringPlan.edit.undo')}
        </Button>
      </div>
      {editing && (
        <>
          <div className="library__actions" role="group" aria-label={t('stringPlan.edit.tools')}>
            {(['select', 'text', 'line', 'rect'] as const).map((k) => (
              <Button
                key={k}
                variant={tool === k ? 'primary' : 'secondary'}
                aria-pressed={tool === k}
                onClick={() => {
                  set({ tool: k });
                }}
              >
                {t(`stringPlan.edit.tool.${k}`)}
              </Button>
            ))}
          </div>
          <p className="quote__note">{t(`stringPlan.edit.hint.${tool}`)}</p>
          <label className="pv-field form-field">
            <span className="pv-field__label">{t('stringPlan.edit.text')}</span>
            <input
              className="form-input"
              value={note?.kind === 'text' ? (note.text ?? '') : text}
              placeholder={t('stringPlan.edit.defaultText')}
              onChange={(e) => {
                if (note?.kind === 'text') style({ text: e.target.value });
                else set({ text: e.target.value });
              }}
            />
          </label>
          <label className="pv-field form-field">
            <span className="pv-field__label">{t('stringPlan.edit.size')}</span>
            <select
              className="form-input"
              value={note?.size ?? size}
              onChange={(e) => {
                const v = Number(e.target.value);
                if (note?.kind === 'text') style({ size: v });
                else set({ size: v });
              }}
            >
              {SIZES.map((s) => (
                <option key={s} value={s}>
                  {s} mm
                </option>
              ))}
            </select>
          </label>
          <div className="library__actions" role="group" aria-label={t('stringPlan.edit.color')}>
            {COLORS.map((c) => (
              <button
                key={c}
                type="button"
                className="string-plan__chip plan-edit__color"
                style={{ background: c }}
                aria-pressed={(note?.color ?? color) === c}
                title={t(`stringPlan.edit.colors.${c.slice(1)}`)}
                aria-label={t(`stringPlan.edit.colors.${c.slice(1)}`)}
                onClick={() => {
                  if (note) style({ color: c });
                  else set({ color: c });
                }}
              />
            ))}
          </div>
          <div className="library__actions">
            <Button
              variant="secondary"
              disabled={!selected}
              onClick={() => {
                if (!selected) return;
                if (selected.kind === 'note')
                  commit({ ...edits, notes: edits.notes.filter((n) => n.id !== selected.id) });
                else commit({ ...edits, hidden: [...edits.hidden, selected.key] });
                set({ selected: null });
              }}
            >
              {t(selected?.kind === 'item' ? 'stringPlan.edit.hide' : 'stringPlan.edit.delete')}
            </Button>
            <Button
              variant="secondary"
              disabled={!isMoved}
              onClick={() => {
                if (selected?.kind !== 'item') return;
                const key = selected.key;
                const rest = Object.fromEntries(
                  Object.entries(edits.moved).filter(([k]) => k !== key),
                );
                commit({ ...edits, moved: rest });
              }}
            >
              {t('stringPlan.edit.resetMove')}
            </Button>
          </div>
        </>
      )}
      {(edits.hidden.length > 0 || hasEdits(edits)) && (
        <div className="library__actions">
          {edits.hidden.length > 0 && (
            <Button
              variant="secondary"
              onClick={() => {
                commit({ ...edits, hidden: [] });
              }}
            >
              {t('stringPlan.edit.showHidden', { count: edits.hidden.length })}
            </Button>
          )}
          <Button
            variant="secondary"
            onClick={() => {
              commit(NO_EDITS);
              set({ selected: null });
            }}
          >
            {t('stringPlan.edit.clear')}
          </Button>
        </div>
      )}
      <p className="quote__note">
        {t('stringPlan.edit.summary', {
          notes: edits.notes.length,
          moved: Object.keys(edits.moved).length,
          hidden: edits.hidden.length,
        })}
        {stale(sheet, edits) > 0 &&
          ` ${t('stringPlan.edit.stale', { count: stale(sheet, edits) })}`}
      </p>
    </Panel>
  );
}

/** Moved or hidden retouches whose item is no longer on the sheet (the design changed). */
export function stale(sheet: Sheet, e: PlanEdits): number {
  const keys = new Set(sheet.items.map(itemKey));
  return (
    Object.keys(e.moved).filter((k) => !keys.has(k)).length +
    e.hidden.filter((k) => !keys.has(k)).length
  );
}

function box(a: P, b: P, stroke: string): PlanItem {
  return {
    type: 'poly',
    layer: '__draft',
    points: [a, [b[0], a[1]], b, [a[0], b[1]]],
    closed: true,
    stroke,
    width: 0.25,
  };
}

function newNote(kind: Note['kind'], points: P[], color: string): Note {
  return { id: crypto.randomUUID(), kind, points, color };
}

/** The retouches with the picked note or item moved by `d` more. */
function moved(sheet: Sheet, e: PlanEdits, picked: Picked, d: P): PlanEdits {
  if (picked.kind === 'note')
    return {
      ...e,
      notes: e.notes.map((n) =>
        n.id === picked.id
          ? { ...n, points: n.points.map((p): P => [p[0] + d[0], p[1] + d[1]]) }
          : n,
      ),
    };
  const was = e.moved[picked.key] ?? [0, 0];
  // A generated item exists on the sheet only once its key is known.
  if (!sheet.items.some((it) => itemKey(it) === picked.key)) return e;
  return { ...e, moved: { ...e.moved, [picked.key]: [was[0] + d[0], was[1] + d[1]] } };
}

/** The drawn items of the selection (moved where they are shown). */
function selectedItems(sheet: Sheet, e: PlanEdits, s: Picked): PlanItem[] {
  if (s.kind === 'note') {
    const n = e.notes.find((x) => x.id === s.id);
    return n ? noteItems(n) : [];
  }
  const it = sheet.items.find((x) => itemKey(x) === s.key);
  if (!it) return [];
  const d = e.moved[s.key];
  return [d ? moveItem(it, d) : it];
}
