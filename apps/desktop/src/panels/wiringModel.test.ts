import { describe, expect, it } from 'vitest';
import { addRoutePoint, finishRoute } from './wiringModel';

describe('route drawing', () => {
  it('adds the corner above the ground point when the route leaves the roof', () => {
    const roof: [number, number, number] = [5, 5, 8];
    const pts = addRoutePoint([roof], [7, 2, 0], 0);
    expect(pts).toEqual([roof, [7, 2, 8], [7, 2, 0]]);
  });

  it('merges a point clicked twice (double click)', () => {
    const pts = addRoutePoint([[1, 1, 6]], [1.1, 1, 6], 0);
    expect(pts).toHaveLength(1);
  });

  it('ends a DC route at its inverter and an AC line from the inverter to the board', () => {
    const inv: [number, number, number] = [0, 0, 1.5];
    const board: [number, number, number] = [3, 0, -2];
    expect(finishRoute('dc', [[4, 4, 6]], inv, null)).toEqual([[4, 4, 6], inv]);
    expect(finishRoute('ac', [[1, 0, 1.5]], inv, board)).toEqual([inv, [1, 0, 1.5], board]);
    expect(finishRoute('dc', [], null, null)).toBeNull();
  });
});
