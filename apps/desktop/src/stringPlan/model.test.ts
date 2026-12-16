import { describe, expect, it } from 'vitest';
import type { TFunction } from 'i18next';
import type { StringPlan_Serialize } from '../bindings';
import {
  aciRgb,
  nearestAci,
  PLAN_LAYERS,
  planPages,
  scanFill,
  SHEET_GAP,
  sheetLayers,
  sideBySide,
  toDxf,
  toSvg,
} from './model';

const t = ((key: string, p?: Record<string, unknown>) =>
  p && 'kwp' in p ? `${String(p.kwp)} kWc` : key) as unknown as TFunction;

const plan: StringPlan_Serialize = {
  width: 420,
  height: 297,
  scale: 10,
  unstrung: 0,
  morePages: [],
  strings: [{ label: '1.1.1', color: '#D7263D', modules: 2 }],
  items: [
    {
      type: 'poly',
      layer: 'PV-STRING-COLOR',
      points: [
        [10, 10],
        [20, 10],
        [20, 30],
        [10, 30],
      ],
      closed: true,
      stroke: '#000000',
      fill: '#D7263D',
      width: 0.2,
    },
    { type: 'circle', layer: 'PV-POLARITY', c: [5, 5], r: 1, stroke: '#D21414', fill: '#D21414' },
    {
      type: 'text',
      layer: 'PV-TEXT',
      at: [50, 50],
      size: 2.5,
      anchor: 'middle',
      color: '#000000',
      bold: false,
      text: { kind: 'key', key: 'stringPlan.kwp', params: { kwp: 9.8 } },
      angle: 0,
    },
    {
      type: 'text',
      layer: 'PV-TEXT',
      at: [50, 60],
      size: 2.5,
      anchor: 'start',
      color: '#000000',
      bold: true,
      text: { kind: 'plain', value: 'Bâtiment' },
      angle: 90,
    },
  ],
};

describe('string plan drawing', () => {
  it('fills rings even-odd in strips', () => {
    const outer: [number, number][] = [
      [0, 0],
      [10, 0],
      [10, 10],
      [0, 10],
    ];
    const hole: [number, number][] = [
      [3, 3],
      [7, 3],
      [7, 7],
      [3, 7],
    ];
    const strips = scanFill([outer, hole], 1);
    const area = strips.reduce((a, [x0, x1, ya, yb]) => a + (x1 - x0) * (yb - ya), 0);
    expect(area).toBeCloseTo(100 - 16, 6);
  });

  it('maps colours to the nearest AutoCAD index', () => {
    expect(aciRgb(1)).toEqual([255, 0, 0]);
    expect(aciRgb(10)).toEqual([255, 0, 0]);
    expect(nearestAci('#000000')).toBe(7);
    expect(nearestAci('#FF0000')).toBe(1);
    expect(nearestAci('#0000FF')).toBe(5);
    expect(nearestAci('#FFFFFF')).toBe(255);
  });

  it('writes SVG with fills and translated texts', () => {
    const svg = toSvg(plan, t);
    expect(svg).toContain('fill="#D7263D"');
    expect(svg).toContain('9.8 kWc');
    expect(svg).toContain('font-weight="bold"');
    expect(svg).toContain('rotate(-90 50 60)');
  });

  it('hides layers: left out of the SVG, switched off in the DXF', () => {
    const hidden = new Set(['PV-POLARITY']);
    expect(toSvg(plan, t, hidden)).not.toContain('<circle');
    const dxf = toDxf(plan, t, sheetLayers(plan), hidden);
    expect(dxf).toContain('2\nPV-POLARITY\n70\n0\n62\n-7\n');
    expect(dxf).toContain('2\nPV-TEXT\n70\n0\n62\n7\n');
    expect(dxf).toContain('0\nCIRCLE\n8\nPV-POLARITY');
    expect(dxf).toContain('\n50\n90.0000\n');
    expect(sheetLayers(plan)).toEqual(['PV-STRING-COLOR', 'PV-POLARITY', 'PV-TEXT']);
  });

  it('writes DXF R12 with solids, donuts and escaped texts', () => {
    const dxf = toDxf(plan, t, PLAN_LAYERS);
    expect(dxf.startsWith('0\nSECTION\n2\nHEADER\n')).toBe(true);
    expect(dxf.endsWith('0\nEOF\n')).toBe(true);
    expect(dxf.split('\n').length % 2).toBe(1); // pairs + final newline
    expect(dxf).toContain('0\nSOLID\n8\nPV-STRING-COLOR\n');
    expect(dxf).toContain('B\\U+00E2timent');
    for (const l of PLAN_LAYERS) expect(dxf).toContain(`2\n${l}\n`);
    // SOLID corners in DXF order 1-2-4-3.
    const i = dxf.indexOf('0\nSOLID');
    const solid = dxf.slice(i, i + 200).split('\n');
    expect(solid[15]).toBe('10.0000'); // third corner x = 4th polygon point (10, 30)
    expect(solid[17]).toBe('267.0000'); // y flipped: 297 − 30
  });

  it('lays continuation sheets side by side', () => {
    const paged = { ...plan, morePages: [plan.items.slice(1, 2)] };
    const pages = planPages(paged);
    expect(pages).toHaveLength(2);
    const all = sideBySide(pages);
    expect(all.width).toBe(2 * 420 + SHEET_GAP);
    expect(all.items).toHaveLength(plan.items.length + 1);
    const moved = all.items.at(-1);
    expect(moved?.type === 'circle' && moved.c).toEqual([5 + 420 + SHEET_GAP, 5]);
    expect(sideBySide(planPages(plan))).toEqual({
      width: 420,
      height: 297,
      scale: 10,
      items: plan.items,
    });
  });
});
