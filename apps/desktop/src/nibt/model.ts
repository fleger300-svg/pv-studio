import type { TFunction } from 'i18next';
import type {
  Item,
  Label,
  Layer,
  Msg,
  NibtSettings_Serialize,
  ProjectSummary,
  Sld,
} from '../bindings';

/** Defaults of the NIBT site facts (as `NibtSettings::default` in Rust). */
export const DEFAULT_NIBT: NibtSettings_Serialize = {
  earthing: 'TN-C-S',
  building: 'villa',
  valueAbove50xSpd: false,
  alps: 'north',
  lightning: 'none',
  serviceFuseA: 63,
  subscriberBreakerA: 50,
  mainCableMm2: 16,
  mainCableParallel: 1,
  foundationEarthMm2: 10,
  dcInsideM: 5,
  inverterToOriginM: 5,
  installMethod: 'C',
  ambientC: 30,
  groupedCircuits: 1,
  rcdUpstreamOfSpd: false,
  spdMaxBackupA: 125,
  combinerBox: true,
  batteryCoupling: 'dc',
  batteryAcKw: 0,
  meterNumber: '',
};

/** The project's NIBT facts with every field (older files lack some). */
export function normalizeNibt(raw: ProjectSummary['wiring']['nibt']): NibtSettings_Serialize {
  const { ev, ...rest } = raw ?? {};
  const n: NibtSettings_Serialize = { ...DEFAULT_NIBT, ...rest };
  if (ev) {
    n.ev = {
      model: ev.model ?? '',
      powerKw: ev.powerKw ?? 11,
      phases: ev.phases ?? 3,
      ...(ev.rdcDd != null ? { rdcDd: ev.rdcDd } : {}),
      ...(ev.cableM != null ? { cableM: ev.cableM } : {}),
      ...(ev.rcdType != null ? { rcdType: ev.rcdType } : {}),
    };
  }
  return n;
}

/** Translates a message; a wrapped message (`key` parameter) becomes `detail`. */
export function tMsg(t: TFunction, m: Msg): string {
  const params: Record<string, string | number> = {};
  for (const [k, v] of Object.entries(m.params)) params[k] = v;
  if (typeof params.key === 'string') params.detail = t(params.key, params);
  return t(m.key, params);
}

export function labelText(t: TFunction, l: Label): string {
  return l.kind === 'plain' ? l.value : tMsg(t, l.value);
}

const COLORS: Record<Layer, string> = {
  dc: '#c62828',
  ac: '#1f2328',
  pe: '#2e7d32',
  device: '#1f2328',
  text: '#1f2328',
  frame: '#8a8f98',
};

function esc(s: string): string {
  return s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
}

const ANCHOR = { start: 'start', middle: 'middle', end: 'end' } as const;

/** The diagram as a standalone SVG document (millimetres). */
export function toSvg(d: Sld, t: TFunction): string {
  const out: string[] = [
    `<svg xmlns="http://www.w3.org/2000/svg" width="${String(d.width)}mm" height="${String(d.height)}mm" viewBox="0 0 ${String(d.width)} ${String(d.height)}" font-family="Arial, Helvetica, sans-serif">`,
    `<rect x="0" y="0" width="${String(d.width)}" height="${String(d.height)}" fill="#ffffff"/>`,
  ];
  for (const it of d.items) out.push(itemSvg(it, t));
  out.push('</svg>');
  return out.join('\n');
}

function n(v: number): string {
  return String(Math.round(v * 100) / 100);
}

function itemSvg(it: Item, t: TFunction): string {
  switch (it.type) {
    case 'line': {
      const dash = it.dashed ? ' stroke-dasharray="1.5 1"' : '';
      return `<line x1="${n(it.a[0])}" y1="${n(it.a[1])}" x2="${n(it.b[0])}" y2="${n(it.b[1])}" stroke="${COLORS[it.layer]}" stroke-width="${it.layer === 'frame' ? '0.35' : '0.3'}"${dash}/>`;
    }
    case 'rect': {
      const dash = it.dashed ? ' stroke-dasharray="1.5 1"' : '';
      return `<rect x="${n(it.at[0])}" y="${n(it.at[1])}" width="${n(it.size[0])}" height="${n(it.size[1])}" fill="none" stroke="${COLORS[it.layer]}" stroke-width="0.3"${dash}/>`;
    }
    case 'circle':
      return `<circle cx="${n(it.c[0])}" cy="${n(it.c[1])}" r="${n(it.r)}" fill="none" stroke="${COLORS[it.layer]}" stroke-width="0.3"/>`;
    case 'text':
      return `<text x="${n(it.at[0])}" y="${n(it.at[1])}" font-size="${n(it.size)}" text-anchor="${ANCHOR[it.anchor]}" fill="${COLORS[it.layer]}">${esc(labelText(t, it.text))}</text>`;
  }
}

/** DXF layers (English names, ACI colours). */
const DXF_LAYERS: Record<Layer, [string, number]> = {
  dc: ['SLD_DC', 1],
  ac: ['SLD_AC', 7],
  pe: ['SLD_PE', 3],
  device: ['SLD_DEVICE', 5],
  text: ['SLD_TEXT', 7],
  frame: ['SLD_FRAME', 8],
};

/** DXF R12 text: non-ASCII characters as `\U+XXXX`. */
function dxfText(s: string): string {
  let out = '';
  for (const ch of s) {
    const c = ch.codePointAt(0) ?? 63;
    out += c < 128 ? ch : `\\U+${c.toString(16).toUpperCase().padStart(4, '0')}`;
  }
  return out;
}

/** The diagram as DXF (AutoCAD R12 ASCII, millimetres, y up). */
export function toDxf(d: Sld, t: TFunction): string {
  const o: string[] = [];
  const pair = (code: number, v: string | number) => {
    o.push(String(code), typeof v === 'number' ? v.toFixed(4) : v);
  };
  const y = (v: number) => d.height - v;
  pair(0, 'SECTION');
  pair(2, 'HEADER');
  pair(9, '$INSUNITS');
  o.push('70', '4');
  pair(0, 'ENDSEC');
  pair(0, 'SECTION');
  pair(2, 'TABLES');
  pair(0, 'TABLE');
  pair(2, 'LTYPE');
  o.push('70', '2');
  pair(0, 'LTYPE');
  pair(2, 'CONTINUOUS');
  o.push('70', '0');
  pair(3, 'Solid line');
  o.push('72', '65', '73', '0');
  pair(40, 0);
  pair(0, 'LTYPE');
  pair(2, 'DASHED');
  o.push('70', '0');
  pair(3, '__ __ __');
  o.push('72', '65', '73', '2');
  pair(40, 2.5);
  pair(49, 1.5);
  pair(49, -1);
  pair(0, 'ENDTAB');
  pair(0, 'TABLE');
  pair(2, 'LAYER');
  o.push('70', String(Object.keys(DXF_LAYERS).length));
  for (const [name, color] of Object.values(DXF_LAYERS)) {
    pair(0, 'LAYER');
    pair(2, name);
    o.push('70', '0', '62', String(color));
    pair(6, 'CONTINUOUS');
  }
  pair(0, 'ENDTAB');
  pair(0, 'ENDSEC');
  pair(0, 'SECTION');
  pair(2, 'ENTITIES');
  const line = (layer: string, dashed: boolean, a: [number, number], b: [number, number]) => {
    pair(0, 'LINE');
    pair(8, layer);
    if (dashed) pair(6, 'DASHED');
    pair(10, a[0]);
    pair(20, y(a[1]));
    pair(11, b[0]);
    pair(21, y(b[1]));
  };
  for (const it of d.items) {
    const [layer] = DXF_LAYERS[it.layer];
    switch (it.type) {
      case 'line':
        line(layer, it.dashed, it.a, it.b);
        break;
      case 'rect': {
        const [x, yy] = it.at;
        const [w, h] = it.size;
        const p: [number, number][] = [
          [x, yy],
          [x + w, yy],
          [x + w, yy + h],
          [x, yy + h],
        ];
        p.forEach((a, i) => {
          line(layer, it.dashed, a, p[(i + 1) % 4] ?? a);
        });
        break;
      }
      case 'circle':
        pair(0, 'CIRCLE');
        pair(8, layer);
        pair(10, it.c[0]);
        pair(20, y(it.c[1]));
        pair(40, it.r);
        break;
      case 'text': {
        const just = it.anchor === 'start' ? 0 : it.anchor === 'middle' ? 1 : 2;
        pair(0, 'TEXT');
        pair(8, layer);
        pair(10, it.at[0]);
        pair(20, y(it.at[1]));
        pair(40, it.size * 0.8);
        pair(1, dxfText(labelText(t, it.text)));
        if (just) {
          o.push('72', String(just));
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
