import type { TFunction } from 'i18next';
import type { PlanItem, PlanText, StringPlan_Serialize } from '../bindings';

/** What every house sheet has (string plan, ballast plan). */
export type Sheet = Pick<StringPlan_Serialize, 'width' | 'height' | 'items'> & {
  /** Sheet mm per plan metre (hand dimensions). */
  scale?: number;
};

/** Translates a plan text (plain, or an i18n key with parameters). */
export function planText(t: TFunction, x: PlanText): string {
  return x.kind === 'plain' ? x.value : t(x.key, x.params);
}

function esc(s: string): string {
  return s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
}

function n(v: number): string {
  return String(Math.round(v * 100) / 100);
}

const ANCHOR = { start: 'start', middle: 'middle', end: 'end' } as const;

/** The sheet as a standalone SVG document (millimetres). */
export function toSvg(d: Sheet, t: TFunction, hidden: ReadonlySet<string> = new Set()): string {
  const out: string[] = [
    `<svg xmlns="http://www.w3.org/2000/svg" width="${n(d.width)}mm" height="${n(d.height)}mm" viewBox="0 0 ${n(d.width)} ${n(d.height)}" font-family="Arial, Helvetica, sans-serif">`,
    `<rect x="0" y="0" width="${n(d.width)}" height="${n(d.height)}" fill="#ffffff"/>`,
  ];
  for (const it of d.items) if (!hidden.has(it.layer)) out.push(itemSvg(it, t));
  out.push('</svg>');
  return out.join('\n');
}

function itemSvg(it: PlanItem, t: TFunction): string {
  switch (it.type) {
    case 'poly': {
      const pts = it.points.map((p) => `${n(p[0])},${n(p[1])}`).join(' ');
      const tag = it.closed ? 'polygon' : 'polyline';
      return `<${tag} points="${pts}" fill="${it.fill ?? 'none'}" stroke="${it.stroke ?? 'none'}" stroke-width="${n(it.width)}" stroke-linejoin="round"/>`;
    }
    case 'shape': {
      const path = it.rings
        .map((r) => `M${r.map((p) => `${n(p[0])},${n(p[1])}`).join('L')}Z`)
        .join('');
      return `<path d="${path}" fill="${it.fill}" fill-rule="evenodd"/>`;
    }
    case 'circle':
      return `<circle cx="${n(it.c[0])}" cy="${n(it.c[1])}" r="${n(it.r)}" fill="${it.fill ?? 'none'}" stroke="${it.stroke ?? 'none'}" stroke-width="0.2"/>`;
    case 'text': {
      const rot = it.angle
        ? ` transform="rotate(${n(-it.angle)} ${n(it.at[0])} ${n(it.at[1])})"`
        : '';
      return `<text x="${n(it.at[0])}" y="${n(it.at[1])}"${rot} font-size="${n(it.size)}" text-anchor="${ANCHOR[it.anchor]}" fill="${it.color}"${it.bold ? ' font-weight="bold"' : ''}>${esc(planText(t, it.text))}</text>`;
    }
  }
}

/** RGB of an AutoCAD colour index (10–249 follow the hue / shade pattern of the palette). */
export function aciRgb(i: number): [number, number, number] {
  const basic: Record<number, [number, number, number]> = {
    1: [255, 0, 0],
    2: [255, 255, 0],
    3: [0, 255, 0],
    4: [0, 255, 255],
    5: [0, 0, 255],
    6: [255, 0, 255],
    7: [0, 0, 0],
    8: [65, 65, 65],
    9: [128, 128, 128],
    250: [51, 51, 51],
    251: [80, 80, 80],
    252: [105, 105, 105],
    253: [130, 130, 130],
    254: [190, 190, 190],
    255: [255, 255, 255],
  };
  const b = basic[i];
  if (b) return b;
  const h = Math.floor((i - 10) / 10) * 15;
  const k = i % 10;
  const v = [1, 0.74, 0.506, 0.408, 0.31][k >> 1] ?? 1;
  const s = k % 2 === 0 ? 1 : 1 / 3;
  const c = v * s;
  const x = c * (1 - Math.abs(((h / 60) % 2) - 1));
  const m = v - c;
  const [r, g, bl] =
    h < 60
      ? [c, x, 0]
      : h < 120
        ? [x, c, 0]
        : h < 180
          ? [0, c, x]
          : h < 240
            ? [0, x, c]
            : h < 300
              ? [x, 0, c]
              : [c, 0, x];
  return [r, g, bl].map((q) => Math.round((q + m) * 255)) as [number, number, number];
}

const aciCache = new Map<string, number>();

/** Nearest AutoCAD colour index of `#RRGGBB` (black is 7). */
export function nearestAci(hex: string): number {
  const cached = aciCache.get(hex);
  if (cached !== undefined) return cached;
  const v = parseInt(hex.replace('#', ''), 16);
  const rgb = [(v >> 16) & 255, (v >> 8) & 255, v & 255];
  let best = 7;
  let bestD = Infinity;
  if (rgb.every((c) => c === 0)) {
    aciCache.set(hex, 7);
    return 7;
  }
  for (let i = 1; i <= 255; i++) {
    if (i === 7) continue;
    const q = aciRgb(i);
    const d =
      (q[0] - (rgb[0] ?? 0)) ** 2 + (q[1] - (rgb[1] ?? 0)) ** 2 + (q[2] - (rgb[2] ?? 0)) ** 2;
    if (d < bestD) {
      bestD = d;
      best = i;
    }
  }
  aciCache.set(hex, best);
  return best;
}

/** Height of the horizontal strips that fill a shape in DXF, mm. */
const SCAN_STEP = 0.1;

/**
 * Even-odd fill of `rings` as horizontal strips `[x0, x1, yTop, yBottom]` of height `step`
 * (DXF R12 has no hatch with holes).
 */
export function scanFill(
  rings: [number, number][][],
  step: number,
): [number, number, number, number][] {
  const ys = rings.flat().map((p) => p[1]);
  if (ys.length === 0) return [];
  const top = Math.min(...ys);
  const bottom = Math.max(...ys);
  const strips: [number, number, number, number][] = [];
  for (let ya = top; ya < bottom; ya += step) {
    const yb = Math.min(ya + step, bottom);
    const yc = (ya + yb) / 2;
    const xs: number[] = [];
    for (const r of rings)
      r.forEach((a, i) => {
        const b = r[(i + 1) % r.length] ?? a;
        if (a[1] <= yc !== b[1] <= yc)
          xs.push(a[0] + ((yc - a[1]) / (b[1] - a[1])) * (b[0] - a[0]));
      });
    xs.sort((p, q) => p - q);
    for (let i = 0; i + 1 < xs.length; i += 2) {
      const x0 = xs[i] ?? 0;
      const x1 = xs[i + 1] ?? 0;
      if (x1 > x0) strips.push([x0, x1, ya, yb]);
    }
  }
  return strips;
}

/** DXF R12 text: non-ASCII characters as `\U+XXXX`. */
function dxfText(s: string): string {
  let out = '';
  for (const ch of s) {
    const c = ch.codePointAt(0) ?? 63;
    out += c < 128 ? ch : `\\U+${c.toString(16).toUpperCase().padStart(4, '0')}`;
  }
  return out;
}

/** Layers of a sheet: the known ones in their order, then any other the sheet uses. */
/** Every sheet of a plan: the plan, then its continuation sheets (string plan tables). */
export function planPages(d: Sheet & { morePages?: PlanItem[][] }): Sheet[] {
  const first: Sheet = {
    width: d.width,
    height: d.height,
    items: d.items,
    ...(d.scale !== undefined ? { scale: d.scale } : {}),
  };
  return [first, ...(d.morePages ?? []).map((items) => ({ ...first, items }))];
}

/** Gap between sheets laid side by side, mm. */
export const SHEET_GAP = 20;

/** Sheets side by side, left to right (one DXF holds them all, like AutoCAD model space). */
export function sideBySide(pages: Sheet[]): Sheet {
  const first = pages[0];
  if (!first || pages.length === 1) return first ?? { width: 0, height: 0, items: [] };
  const step = first.width + SHEET_GAP;
  const move = (p: [number, number], dx: number): [number, number] => [p[0] + dx, p[1]];
  const items = pages.flatMap((page, k) =>
    page.items.map((it): PlanItem => {
      const dx = k * step;
      switch (it.type) {
        case 'poly':
          return { ...it, points: it.points.map((p) => move(p, dx)) };
        case 'shape':
          return { ...it, rings: it.rings.map((r) => r.map((p) => move(p, dx))) };
        case 'circle':
          return { ...it, c: move(it.c, dx) };
        case 'text':
          return { ...it, at: move(it.at, dx) };
      }
    }),
  );
  return { ...first, width: step * pages.length - SHEET_GAP, items };
}

export function sheetLayers(d: Sheet): string[] {
  const used = new Set(d.items.map((i) => i.layer));
  return [
    ...PLAN_LAYERS.filter((l) => used.has(l)),
    ...[...used].filter((l) => !PLAN_LAYERS.includes(l)),
  ];
}

/**
 * The sheet as DXF (AutoCAD R12 ASCII, millimetres, y up). Fills are SOLID entities and
 * filled circles donuts, in the nearest AutoCAD colour. Every layer is written; the `hidden`
 * ones are switched off (negative colour), as in AutoCAD.
 */
export function toDxf(
  d: Sheet,
  t: TFunction,
  layers: string[],
  hidden: ReadonlySet<string> = new Set(),
): string {
  const o: string[] = [];
  const pair = (code: number, v: string | number) => {
    o.push(String(code), typeof v === 'number' ? v.toFixed(4) : v);
  };
  const int = (code: number, v: number) => {
    o.push(String(code), String(v));
  };
  const y = (v: number) => d.height - v;
  pair(0, 'SECTION');
  pair(2, 'HEADER');
  pair(9, '$INSUNITS');
  int(70, 4);
  pair(0, 'ENDSEC');
  pair(0, 'SECTION');
  pair(2, 'TABLES');
  pair(0, 'TABLE');
  pair(2, 'LTYPE');
  int(70, 1);
  pair(0, 'LTYPE');
  pair(2, 'CONTINUOUS');
  int(70, 0);
  pair(3, 'Solid line');
  int(72, 65);
  int(73, 0);
  pair(40, 0);
  pair(0, 'ENDTAB');
  pair(0, 'TABLE');
  pair(2, 'LAYER');
  int(70, layers.length);
  for (const name of layers) {
    pair(0, 'LAYER');
    pair(2, name);
    int(70, 0);
    int(62, hidden.has(name) ? -7 : 7);
    pair(6, 'CONTINUOUS');
  }
  pair(0, 'ENDTAB');
  pair(0, 'ENDSEC');
  pair(0, 'SECTION');
  pair(2, 'ENTITIES');
  const solid = (layer: string, colour: number, p: [number, number][]) => {
    // Corner order 1-2-4-3 (DXF SOLID); a triangle repeats its third corner.
    const [a, b, c, e] = [p[0], p[1], p[3] ?? p[2], p[2]];
    if (!a || !b || !c || !e) return;
    pair(0, 'SOLID');
    pair(8, layer);
    int(62, colour);
    pair(10, a[0]);
    pair(20, y(a[1]));
    pair(11, b[0]);
    pair(21, y(b[1]));
    pair(12, c[0]);
    pair(22, y(c[1]));
    pair(13, e[0]);
    pair(23, y(e[1]));
  };
  for (const it of d.items) {
    switch (it.type) {
      case 'poly': {
        const pts = it.points;
        if (it.fill && it.fill.toUpperCase() !== '#FFFFFF' && pts.length >= 3 && it.closed) {
          const colour = nearestAci(it.fill);
          const p0 = pts[0];
          if (p0) {
            if (pts.length === 4) solid(it.layer, colour, pts);
            else
              for (let i = 1; i + 1 < pts.length; i++) {
                const p1 = pts[i];
                const p2 = pts[i + 1];
                if (p1 && p2) solid(it.layer, colour, [p0, p1, p2]);
              }
          }
        }
        if (it.stroke && pts.length >= 2) {
          pair(0, 'POLYLINE');
          pair(8, it.layer);
          int(62, nearestAci(it.stroke));
          int(66, 1);
          int(70, it.closed ? 1 : 0);
          for (const p of pts) {
            pair(0, 'VERTEX');
            pair(8, it.layer);
            pair(10, p[0]);
            pair(20, y(p[1]));
          }
          pair(0, 'SEQEND');
          pair(8, it.layer);
        }
        break;
      }
      case 'shape': {
        const colour = nearestAci(it.fill);
        for (const [x0, x1, ya, yb] of scanFill(it.rings, SCAN_STEP))
          solid(it.layer, colour, [
            [x0, ya],
            [x1, ya],
            [x1, yb],
            [x0, yb],
          ]);
        for (const r of it.rings) {
          pair(0, 'POLYLINE');
          pair(8, it.layer);
          int(62, colour);
          int(66, 1);
          int(70, 1);
          for (const p of r) {
            pair(0, 'VERTEX');
            pair(8, it.layer);
            pair(10, p[0]);
            pair(20, y(p[1]));
          }
          pair(0, 'SEQEND');
          pair(8, it.layer);
        }
        break;
      }
      case 'circle': {
        const [cx, cy] = it.c;
        if (it.fill) {
          // Donut: two half-circle arcs of width r around radius r/2.
          pair(0, 'POLYLINE');
          pair(8, it.layer);
          int(62, nearestAci(it.fill));
          int(66, 1);
          int(70, 1);
          pair(40, it.r);
          pair(41, it.r);
          for (const x of [cx - it.r / 2, cx + it.r / 2]) {
            pair(0, 'VERTEX');
            pair(8, it.layer);
            pair(10, x);
            pair(20, y(cy));
            pair(42, 1);
          }
          pair(0, 'SEQEND');
          pair(8, it.layer);
        }
        if (it.stroke) {
          pair(0, 'CIRCLE');
          pair(8, it.layer);
          int(62, nearestAci(it.stroke));
          pair(10, cx);
          pair(20, y(cy));
          pair(40, it.r);
        }
        break;
      }
      case 'text': {
        const just = it.anchor === 'start' ? 0 : it.anchor === 'middle' ? 1 : 2;
        pair(0, 'TEXT');
        pair(8, it.layer);
        int(62, nearestAci(it.color));
        pair(10, it.at[0]);
        pair(20, y(it.at[1]));
        pair(40, it.size * 0.72);
        pair(1, dxfText(planText(t, it.text)));
        if (it.angle) pair(50, it.angle);
        if (just) {
          int(72, just);
          pair(11, it.at[0]);
          pair(21, y(it.at[1]));
        }
        break;
      }
    }
  }
  pair(0, 'ENDSEC');
  pair(0, 'EOF');
  return o.join('\n') + '\n';
}

/** DXF layers of the string plan (as `pv_cad::strings::layer::ALL`). */
export const PLAN_LAYERS = [
  'PV-ROOF',
  'PV-MODULES',
  'PV-STRING-COLOR',
  'PV-UNUSED-MODULES',
  'PV-STRING-WIRING',
  'PV-POLARITY',
  'PV-STRING-LABELS',
  'PV-TABLE',
  'PV-NORTH',
  'PV-FRAME',
  'PV-TEXT',
  'PV-LOGO',
  'PV-OPTIMIZER',
  'PV-BALLAST',
  'PV-EDGE-ZONE',
  'PV-SECTION',
  'PV-CABLE-ROUTES',
  'PV-DC-CABLES',
  'PV-INVERTER',
  'PV-DIMENSIONS',
  'PV-OBSTACLES',
  'PV-GUARDRAIL',
  'PV-LIFELINE',
  'PV-NOTES',
];
