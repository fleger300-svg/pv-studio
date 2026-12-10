import { describe, expect, it } from 'vitest';
import type { TFunction } from 'i18next';
import type { Sld } from '../bindings';
import { normalizeNibt, tMsg, toDxf, toSvg } from './model';

/** Echoes the key and its parameters. */
const t = ((key: string, params?: Record<string, unknown>) =>
  params && Object.keys(params).length > 0
    ? `${key}(${Object.entries(params)
        .map(([k, v]) => `${k}=${String(v)}`)
        .join(',')})`
    : key) as unknown as TFunction;

const sld: Sld = {
  width: 420,
  height: 297,
  items: [
    { type: 'line', layer: 'dc', a: [10, 20], b: [30, 20], dashed: false },
    { type: 'rect', layer: 'device', at: [5, 5], size: [10, 4], dashed: true },
    { type: 'circle', layer: 'pe', c: [50, 50], r: 2 },
    {
      type: 'text',
      layer: 'text',
      at: [100, 10],
      size: 2.5,
      anchor: 'middle',
      text: { kind: 'plain', value: 'Câble <A&B>' },
    },
  ],
};

describe('nibt model', () => {
  it('fills the defaults of older files', () => {
    const n = normalizeNibt({ lightning: 'separationKept', ev: { powerKw: 22 } });
    expect(n.lightning).toBe('separationKept');
    expect(n.serviceFuseA).toBe(63);
    expect(n.ev).toEqual({ model: '', powerKw: 22, phases: 3 });
    expect(normalizeNibt(undefined).earthing).toBe('TN-C-S');
  });

  it('translates a wrapped message into detail', () => {
    const s = tMsg(t, { key: 'nibt.err.cableOf', params: { key: 'nibt.cable.drop', pct: 3.2 } });
    expect(s).toContain('detail=nibt.cable.drop(');
  });

  it('writes SVG with escaped text', () => {
    const svg = toSvg(sld, t);
    expect(svg.startsWith('<svg')).toBe(true);
    expect(svg).toContain('Câble &lt;A&amp;B&gt;');
    expect(svg).toContain('stroke-dasharray');
  });

  it('writes DXF R12 with flipped y and escaped text', () => {
    const dxf = toDxf(sld, t).split('\n');
    expect(dxf.filter((l) => l === 'LINE')).toHaveLength(5);
    expect(dxf).toContain('SLD_DC');
    // y of the DC line: 297 − 20.
    expect(dxf).toContain('277.0000');
    expect(dxf).toContain('C\\U+00E2ble <A&B>');
    expect(dxf.at(-2)).toBe('EOF');
  });
});
