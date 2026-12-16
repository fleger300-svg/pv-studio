import type { PlanItem, PlanRetouches, PlanRetouches_Serialize, PlanText } from '../bindings';
import type { Sheet } from './model';
import type { PlanKind } from './prefs';

type P = [number, number];

/** Layer of the notes drawn by hand on a plan. */
export const NOTE_LAYER = 'PV-NOTES';

/**
 * A note drawn by hand: a text, a line (open polyline), a rectangle (two corners) or a
 * dimension (two points, measured at the plan's scale).
 */
export interface Note {
  id: string;
  kind: 'text' | 'line' | 'rect' | 'dim';
  points: P[];
  text?: string;
  /** Text height, mm. */
  size?: number;
  color: string;
}

/**
 * Hand retouches of one sheet: notes added, generated items moved (by their key) or hidden.
 * A generated item that is no longer drawn the same way (the design changed) loses its
 * retouch: its key no longer matches.
 */
export interface PlanEdits {
  notes: Note[];
  moved: Record<string, P>;
  hidden: string[];
}

export const NO_EDITS: PlanEdits = { notes: [], moved: {}, hidden: [] };

export function hasEdits(e: PlanEdits): boolean {
  return e.notes.length > 0 || Object.keys(e.moved).length > 0 || e.hidden.length > 0;
}

const r1 = (v: number) => (Math.round(v * 10) / 10).toFixed(1);
const pk = (p: P) => `${r1(p[0])},${r1(p[1])}`;
const textKey = (x: PlanText) =>
  x.kind === 'plain' ? x.value : `${x.key}${JSON.stringify(x.params)}`;

/** Identity of a generated item: its kind, layer, position (0.1 mm) and text. */
export function itemKey(it: PlanItem): string {
  switch (it.type) {
    case 'text':
      return `text|${it.layer}|${pk(it.at)}|${textKey(it.text)}`;
    case 'circle':
      return `circle|${it.layer}|${pk(it.c)}|${r1(it.r)}`;
    case 'poly':
      return `poly|${it.layer}|${it.points.map(pk).join(';')}`;
    case 'shape':
      return `shape|${it.layer}|${it.rings.map((r) => r.map(pk).join(';')).join('/')}`;
  }
}

/** `it` moved by `d` (mm). */
export function moveItem(it: PlanItem, d: P): PlanItem {
  const m = (p: P): P => [p[0] + d[0], p[1] + d[1]];
  switch (it.type) {
    case 'poly':
      return { ...it, points: it.points.map(m) };
    case 'shape':
      return { ...it, rings: it.rings.map((r) => r.map(m)) };
    case 'circle':
      return { ...it, c: m(it.c) };
    case 'text':
      return { ...it, at: m(it.at) };
  }
}

/** Length of a hand dimension as written on the plan: centimetres, like the plan's own. */
export function dimText(a: P, b: P, scale: number | undefined): string {
  if (!scale || !(scale > 0)) return '?';
  return ((Math.hypot(b[0] - a[0], b[1] - a[1]) / scale) * 100).toFixed(0);
}

/** Size of the ticks and gap of a hand dimension, mm. */
const DIM_TICK = 1.2;

function dimItems(a: P, b: P, color: string, scale: number | undefined): PlanItem[] {
  const len = Math.hypot(b[0] - a[0], b[1] - a[1]);
  if (len < 1e-6) return [];
  const [ux, uy] = [(b[0] - a[0]) / len, (b[1] - a[1]) / len];
  // Normal pointing up on the sheet (y down): the text sits on that side.
  let [nx, ny] = [uy, -ux];
  if (ny > 0 || (ny === 0 && nx < 0)) [nx, ny] = [-nx, -ny];
  const tick = (p: P): PlanItem => ({
    type: 'poly',
    layer: NOTE_LAYER,
    points: [
      [p[0] - DIM_TICK * (ux + nx) * 0.7, p[1] - DIM_TICK * (uy + ny) * 0.7],
      [p[0] + DIM_TICK * (ux + nx) * 0.7, p[1] + DIM_TICK * (uy + ny) * 0.7],
    ],
    closed: false,
    stroke: color,
    width: 0.35,
  });
  // Readable angle (texts turn counter-clockwise, the sheet's y points down).
  let angle = (Math.atan2(-(b[1] - a[1]), b[0] - a[0]) * 180) / Math.PI;
  if (angle > 90) angle -= 180;
  if (angle <= -90) angle += 180;
  const mid: P = [(a[0] + b[0]) / 2 + nx * DIM_TICK, (a[1] + b[1]) / 2 + ny * DIM_TICK];
  return [
    { type: 'poly', layer: NOTE_LAYER, points: [a, b], closed: false, stroke: color, width: 0.25 },
    tick(a),
    tick(b),
    {
      type: 'text',
      layer: NOTE_LAYER,
      at: mid,
      size: 2.5,
      anchor: 'middle',
      color,
      bold: false,
      text: { kind: 'plain', value: dimText(a, b, scale) },
      angle,
    },
  ];
}

/** A note as drawing items (`scale`: sheet mm per plan metre, for dimensions). */
export function noteItems(n: Note, scale?: number): PlanItem[] {
  const [a, b] = n.points;
  if (!a) return [];
  switch (n.kind) {
    case 'dim':
      return b ? dimItems(a, b, n.color, scale) : [];
    case 'text':
      return [
        {
          type: 'text',
          layer: NOTE_LAYER,
          at: a,
          size: n.size ?? 3.5,
          anchor: 'start',
          color: n.color,
          bold: false,
          text: { kind: 'plain', value: n.text ?? '' },
          angle: 0,
        },
      ];
    case 'line':
      return n.points.length < 2
        ? []
        : [
            {
              type: 'poly',
              layer: NOTE_LAYER,
              points: n.points,
              closed: false,
              stroke: n.color,
              width: 0.35,
            },
          ];
    case 'rect':
      return b
        ? [
            {
              type: 'poly',
              layer: NOTE_LAYER,
              points: [a, [b[0], a[1]], b, [a[0], b[1]]],
              closed: true,
              stroke: n.color,
              width: 0.35,
            },
          ]
        : [];
  }
}

/** The sheet with its retouches: hidden items dropped, moved ones moved, notes on top. */
export function applyEdits(sheet: Sheet, e: PlanEdits): Sheet {
  if (!hasEdits(e)) return sheet;
  const hidden = new Set(e.hidden);
  const items: PlanItem[] = [];
  for (const it of sheet.items) {
    const key = itemKey(it);
    if (hidden.has(key)) continue;
    const d = e.moved[key];
    items.push(d ? moveItem(it, d) : it);
  }
  return { ...sheet, items: [...items, ...e.notes.flatMap((n) => noteItems(n, sheet.scale))] };
}

/** Bounding box `[x0, y0, x1, y1]` of an item (texts: estimated from their size). */
export function itemBox(it: PlanItem, label: string): [number, number, number, number] {
  const box = (pts: P[]): [number, number, number, number] => [
    Math.min(...pts.map((p) => p[0])),
    Math.min(...pts.map((p) => p[1])),
    Math.max(...pts.map((p) => p[0])),
    Math.max(...pts.map((p) => p[1])),
  ];
  switch (it.type) {
    case 'poly':
      return box(it.points);
    case 'shape':
      return box(it.rings.flat());
    case 'circle':
      return [it.c[0] - it.r, it.c[1] - it.r, it.c[0] + it.r, it.c[1] + it.r];
    case 'text': {
      const w = Math.max(label.length, 1) * it.size * 0.6;
      const x0 = it.anchor === 'start' ? 0 : it.anchor === 'middle' ? -w / 2 : -w;
      // In the text's own frame (baseline at y = 0, y down), then turned.
      const a = (-it.angle * Math.PI) / 180;
      const corners: P[] = [
        [x0, -it.size],
        [x0 + w, -it.size],
        [x0 + w, it.size * 0.25],
        [x0, it.size * 0.25],
      ].map(([x, y]) => [
        it.at[0] + (x ?? 0) * Math.cos(a) - (y ?? 0) * Math.sin(a),
        it.at[1] + (x ?? 0) * Math.sin(a) + (y ?? 0) * Math.cos(a),
      ]);
      return box(corners);
    }
  }
}

function segDist(p: P, a: P, b: P): number {
  const [dx, dy] = [b[0] - a[0], b[1] - a[1]];
  const l2 = dx * dx + dy * dy;
  const s = l2 > 0 ? Math.max(0, Math.min(1, ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l2)) : 0;
  return Math.hypot(p[0] - a[0] - s * dx, p[1] - a[1] - s * dy);
}

function inside(p: P, ring: P[]): boolean {
  let c = false;
  for (let i = 0, j = ring.length - 1; i < ring.length; j = i++) {
    const [a, b] = [ring[i], ring[j]];
    if (!a || !b) continue;
    if (
      a[1] > p[1] !== b[1] > p[1] &&
      p[0] < ((b[0] - a[0]) * (p[1] - a[1])) / (b[1] - a[1]) + a[0]
    )
      c = !c;
  }
  return c;
}

/** Pick tolerance, mm. */
export const PICK_MM = 1.5;

/** Whether point `p` (mm) touches the item. */
export function touches(it: PlanItem, p: P, label: string, tol = PICK_MM): boolean {
  switch (it.type) {
    case 'text': {
      const [x0, y0, x1, y1] = itemBox(it, label);
      return p[0] >= x0 - tol && p[0] <= x1 + tol && p[1] >= y0 - tol && p[1] <= y1 + tol;
    }
    case 'circle':
      return Math.hypot(p[0] - it.c[0], p[1] - it.c[1]) <= it.r + tol;
    case 'shape':
      return it.rings.reduce((c, r) => (inside(p, r) ? !c : c), false);
    case 'poly': {
      const pts = it.points;
      if (it.closed && it.fill && inside(p, pts)) return true;
      const n = it.closed ? pts.length : pts.length - 1;
      for (let i = 0; i < n; i++) {
        const a = pts[i];
        const b = pts[(i + 1) % pts.length];
        if (a && b && segDist(p, a, b) <= Math.max(it.width / 2, tol)) return true;
      }
      return false;
    }
  }
}

/** What a click on a retouched sheet picks: a note, else the topmost generated item. */
export type Picked = { kind: 'note'; id: string } | { kind: 'item'; key: string };

export function pick(
  sheet: Sheet,
  e: PlanEdits,
  p: P,
  label: (it: PlanItem) => string,
  hiddenLayers: ReadonlySet<string> = new Set(),
): Picked | null {
  if (!hiddenLayers.has(NOTE_LAYER))
    for (let i = e.notes.length - 1; i >= 0; i--) {
      const n = e.notes[i];
      if (n && noteItems(n, sheet.scale).some((it) => touches(it, p, label(it))))
        return { kind: 'note', id: n.id };
    }
  const hidden = new Set(e.hidden);
  // Texts and terminals first: they sit on top of what they label.
  const candidates = sheet.items
    .map((it) => ({ it, key: itemKey(it) }))
    .filter(({ it, key }) => !hidden.has(key) && !hiddenLayers.has(it.layer))
    .reverse();
  const rank = (it: PlanItem) => (it.type === 'text' ? 0 : it.type === 'circle' ? 1 : 2);
  candidates.sort((a, b) => rank(a.it) - rank(b.it));
  for (const { it, key } of candidates) {
    const d = e.moved[key];
    const shown = d ? moveItem(it, d) : it;
    if (touches(shown, p, label(shown))) return { kind: 'item', key };
  }
  return null;
}

/** The note with its point `index` at `to` (vertex editing). */
export function withPoint(n: Note, index: number, to: P): Note {
  return { ...n, points: n.points.map((p, i) => (i === index ? to : p)) };
}

/** Index of the point of `n` within `tol` mm of `p` (lines, rectangles, dimensions). */
export function vertexAt(n: Note, p: P, tol = PICK_MM): number | null {
  if (n.kind === 'text') return null;
  let best: number | null = null;
  let bestD = tol;
  n.points.forEach((q, i) => {
    const d = Math.hypot(q[0] - p[0], q[1] - p[1]);
    if (d <= bestD) {
      best = i;
      bestD = d;
    }
  });
  return best;
}

/** Key of a sheet in the project's retouches: `strings.0`, `ballast.0`… */
export const sheetKey = (kind: PlanKind, page: number) => `${kind}.${String(page)}`;

/** Retouches of one sheet, as kept in the project. */
export function editsOf(plans: PlanRetouches | undefined, kind: PlanKind, page: number): PlanEdits {
  const s = plans?.sheets?.[sheetKey(kind, page)];
  if (!s) return NO_EDITS;
  return {
    notes: (s.notes ?? []).map((n) => ({
      id: n.id,
      kind: n.kind,
      points: n.points,
      color: n.color,
      ...(n.text != null ? { text: n.text } : {}),
      ...(n.size != null ? { size: n.size } : {}),
    })),
    moved: s.moved ?? {},
    hidden: s.hidden ?? [],
  };
}

/** The project's retouches with one sheet replaced (an empty sheet is dropped). */
export function withEdits(
  plans: PlanRetouches | undefined,
  kind: PlanKind,
  page: number,
  e: PlanEdits,
): PlanRetouches_Serialize {
  const key = sheetKey(kind, page);
  const others = Object.entries(copyRetouches(plans).sheets).filter(([k]) => k !== key);
  if (hasEdits(e)) others.push([key, { notes: e.notes, moved: e.moved, hidden: e.hidden }]);
  return { sheets: Object.fromEntries(others) };
}

/** The project's retouches as they are sent back. */
export function copyRetouches(plans: PlanRetouches | undefined): PlanRetouches_Serialize {
  const sheets: PlanRetouches_Serialize['sheets'] = {};
  for (const k of Object.keys(plans?.sheets ?? {})) {
    const [kind, page] = k.split('.');
    const e = editsOf(plans, kind as PlanKind, Number(page));
    sheets[k] = { notes: e.notes, moved: e.moved, hidden: e.hidden };
  }
  return { sheets };
}

/**
 * Retouches kept on this computer by the first version (before they went into the project
 * file): read once to move them into the project, then removed.
 */
export function takeLocalEdits(
  projectId: string,
): { kind: PlanKind; page: number; edits: PlanEdits }[] {
  const prefix = `pv.plans.edits.${projectId}.`;
  const out: { kind: PlanKind; page: number; edits: PlanEdits }[] = [];
  try {
    const keys: string[] = [];
    for (let i = 0; i < localStorage.length; i++) {
      const k = localStorage.key(i);
      if (k !== null) keys.push(k);
    }
    for (const key of keys) {
      if (!key.startsWith(prefix)) continue;
      const [kind, page] = key.slice(prefix.length).split('.');
      const raw = JSON.parse(localStorage.getItem(key) ?? 'null') as Partial<PlanEdits> | null;
      localStorage.removeItem(key);
      if ((kind !== 'strings' && kind !== 'ballast') || !raw) continue;
      const edits: PlanEdits = {
        notes: Array.isArray(raw.notes) ? raw.notes : [],
        moved: raw.moved && typeof raw.moved === 'object' ? raw.moved : {},
        hidden: Array.isArray(raw.hidden) ? raw.hidden : [],
      };
      if (hasEdits(edits)) out.push({ kind, page: Number(page) || 0, edits });
    }
  } catch {
    // No storage: nothing to move.
  }
  return out;
}
