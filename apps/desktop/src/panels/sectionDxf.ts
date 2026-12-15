import type { ContainmentFit, PlanItem } from '../bindings';
import type { Sheet } from '../stringPlan/model';

/** Layers of the containment section drawing (English, like the plans). */
export const SECTION_LAYERS = {
  containment: 'CONTAINMENT',
  'dc+': 'CABLE-DC-POS',
  'dc-': 'CABLE-DC-NEG',
  pe: 'CABLE-PE',
  text: 'TEXT',
} as const;

const COLOURS: Record<string, string> = { 'dc+': '#C62828', 'dc-': '#1565C0', pe: '#2E7D32' };
const CABLE_LAYERS: Record<string, string> = {
  'dc+': SECTION_LAYERS['dc+'],
  'dc-': SECTION_LAYERS['dc-'],
  pe: SECTION_LAYERS.pe,
};
const INK = '#000000';
/** Margin around the section, mm. */
const MARGIN = 10;

/**
 * The containment section at full size (millimetres), for the DXF: the tube (two circles) or
 * the tray / duct (open box, the duct with its lid), every cable of the fullest run as a
 * circle on its own layer, and `caption` under it.
 */
export function sectionSheet(fit: ContainmentFit, caption: string): Sheet {
  const tube = fit.kind === 'tube' || fit.kind === 'tubeInGround';
  const w = fit.size.outerMm;
  const h = tube ? fit.size.outerMm : fit.size.innerMm;
  const width = w + 2 * MARGIN;
  const height = h + 3 * MARGIN;
  const items: PlanItem[] = [];
  // Cable coordinates: from the centre of a tube, from the bottom left inside a tray (y up).
  const at = (x: number, y: number): [number, number] =>
    tube ? [MARGIN + w / 2 + x, MARGIN + h / 2 - y] : [MARGIN + x, MARGIN + h - y];
  if (tube) {
    for (const r of [fit.size.outerMm / 2, fit.size.innerMm / 2]) {
      items.push({
        type: 'circle',
        layer: SECTION_LAYERS.containment,
        c: at(0, 0),
        r,
        stroke: INK,
      });
    }
  } else {
    items.push({
      type: 'poly',
      layer: SECTION_LAYERS.containment,
      points: [at(0, h), at(0, 0), at(w, 0), at(w, h)],
      closed: false,
      stroke: INK,
      width: 0.5,
    });
    if (fit.kind === 'duct')
      items.push({
        type: 'poly',
        layer: SECTION_LAYERS.containment,
        points: [at(0, h), at(w, h)],
        closed: false,
        stroke: INK,
        width: 0.35,
      });
  }
  for (const c of fit.cables) {
    items.push({
      type: 'circle',
      layer: CABLE_LAYERS[c.kind] ?? SECTION_LAYERS.containment,
      c: at(c.x, c.y),
      r: c.r,
      stroke: COLOURS[c.kind] ?? INK,
    });
  }
  items.push({
    type: 'text',
    layer: SECTION_LAYERS.text,
    at: [MARGIN, height - MARGIN / 2],
    size: 3,
    anchor: 'start',
    color: INK,
    bold: false,
    text: { kind: 'plain', value: caption },
    angle: 0,
  });
  return { width, height, items };
}
