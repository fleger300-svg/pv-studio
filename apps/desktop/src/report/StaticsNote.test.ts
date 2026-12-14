import { describe, expect, it } from 'vitest';
import { governing, isTraced, tracedOf, type Traced } from './StaticsNote';

const tr = (symbol: string, value: number): Traced => ({
  symbol,
  value,
  unit: 'dimensionless',
  formula: '',
  reference: null,
  inputs: [],
  assumptions: [],
});

const zone = (name: string, rail: number, fix: number) => ({
  zone: name,
  result: {
    top_rail: null,
    bottom_rail: {
      bending_utilisation: tr('η_M', rail),
      deflection_utilisation: tr('η_δ', 0),
      max_span: tr('L_max', 1),
    },
    fixation_spacing: tr('s_fix', 1),
    bottom_rail_spacing: null,
    fixation_forces: { tributary_area: tr('A', 1), uls_pressure_perp: 1, uls_uplift_perp: -1 },
    fixation_check: {
      perpendicular_utilisation: tr('η_F', fix),
      parallel_utilisation: tr('η_F∥', 0),
    },
  },
});

describe('statics note', () => {
  it('keeps the traced values of a result, in order', () => {
    const items = tracedOf({ a: tr('s_k', 1), b: 3, c: { x: 1 }, d: tr('μ', 0.8) });
    expect(items.map((v) => v.symbol)).toEqual(['s_k', 'μ']);
    expect(isTraced(null)).toBe(false);
  });

  it('details the zone with the largest utilisation, rails or fixation', () => {
    const zones = [
      zone('interior', 0.4, 0.5),
      zone('eave_corner', 0.3, 0.9),
      zone('ridge', 0.8, 0.2),
    ];
    expect(governing(zones)?.zone).toBe('eave_corner');
    expect(governing([])).toBeUndefined();
  });
});
