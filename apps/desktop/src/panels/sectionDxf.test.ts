import { describe, expect, it } from 'vitest';
import type { TFunction } from 'i18next';
import type { ContainmentFit } from '../bindings';
import { sheetLayers, toDxf } from '../stringPlan/model';
import { SECTION_LAYERS, sectionSheet } from './sectionDxf';

const t = ((key: string) => key) as unknown as TFunction;

const fit = (kind: ContainmentFit['kind']): ContainmentFit => ({
  kind,
  size: { outerMm: 100, innerMm: 60 },
  runs: 1,
  circuits: 1,
  fillPct: 20,
  fillLimitPct: 50,
  kGroup: 1,
  iZA: 40,
  iBA: 15,
  fits: true,
  cables: [
    { kind: 'dc+', x: 10, y: 5, r: 3, sectionMm2: 6 },
    { kind: 'dc-', x: 20, y: 5, r: 3, sectionMm2: 6 },
    { kind: 'pe', x: 30, y: 5, r: 4, sectionMm2: 16 },
  ],
});

describe('containment section as DXF', () => {
  it('draws a tray at full size with its cables on their layers', () => {
    const s = sectionSheet(fit('meshTray'), 'WR1 tray');
    expect(s.width).toBe(120);
    const box = s.items.find((i) => i.type === 'poly');
    // Open box: 100 mm wide, 60 mm high, from the margin.
    expect(box?.type === 'poly' && box.points).toEqual([
      [10, 10],
      [10, 70],
      [110, 70],
      [110, 10],
    ]);
    const pos = s.items.find((i) => i.layer === SECTION_LAYERS['dc+']);
    // 10 mm from the left, 5 mm up from the bottom (y down on the sheet).
    expect(pos?.type === 'circle' && pos.c).toEqual([20, 65]);
    const dxf = toDxf(s, t, sheetLayers(s));
    expect(dxf).toContain('0\nCIRCLE\n8\nCABLE-PE\n');
    expect(dxf).toContain('WR1 tray');
  });

  it('draws a tube as two circles around its cables', () => {
    const s = sectionSheet(fit('tube'), 'WR1 tube');
    const rings = s.items.filter((i) => i.layer === SECTION_LAYERS.containment);
    expect(rings.map((i) => i.type === 'circle' && i.r)).toEqual([50, 30]);
    const pos = s.items.find((i) => i.layer === SECTION_LAYERS['dc+']);
    // From the tube's centre (60, 60), y up.
    expect(pos?.type === 'circle' && pos.c).toEqual([70, 55]);
  });
});
