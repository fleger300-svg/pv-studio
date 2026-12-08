import { describe, expect, it } from 'vitest';
import { Vector3 } from 'three';
import { surroundingsFloor, surroundingsGeometry } from './surroundingsGeometry';

/** The value, failing the test when it is missing. */
function must<T>(x: T | null | undefined): T {
  if (x == null) throw new Error('missing');
  return x;
}

const view = (heightsCm: (number | null)[], cols: number, rows: number) => ({
  originEastM: 10,
  originNorthM: 20,
  cellM: 2,
  cols,
  rows,
  heightsCm,
});

describe('surroundingsGeometry', () => {
  it('lays a vertex on each cell centre at its height, facing up', () => {
    const g = must(surroundingsGeometry(view([100, 200, 300, 400], 2, 2)));
    const p = g.getAttribute('position');
    // Cell (row 1, col 0): centre (11, 17), 3 m.
    expect([p.getX(2), p.getY(2), p.getZ(2)]).toEqual([11, 17, 3]);
    expect(must(g.getIndex()).count).toBe(6);
    const flat = must(surroundingsGeometry(view([0, 0, 0, 0], 2, 2)));
    const n = new Vector3().fromBufferAttribute(flat.getAttribute('normal'), 0);
    expect(n.z).toBeCloseTo(1);
  });

  it('drapes the aerial photo seen from above', () => {
    const photo = { minEastM: 10, minNorthM: 10, sideM: 20 };
    const g = must(surroundingsGeometry(view([100, 200, 300, 400], 2, 2), photo));
    const uv = g.getAttribute('uv');
    // Cell (row 1, col 0): centre (11, 17) → 5 % east, 35 % north of the photo's corner.
    expect(uv.getX(2)).toBeCloseTo(0.05);
    expect(uv.getY(2)).toBeCloseTo(0.35);
    expect(must(surroundingsGeometry(view([0, 0, 0, 0], 2, 2))).getAttribute('uv')).toBeUndefined();
  });

  it('puts the walls in their own group', () => {
    // A 10 m step between the west and east cells (2 m apart): both triangles are walls.
    const g = must(surroundingsGeometry(view([0, 1000, 0, 1000], 2, 2)));
    expect(g.groups).toEqual([
      { start: 0, count: 0, materialIndex: 0 },
      { start: 0, count: 6, materialIndex: 1 },
    ]);
    const flat = must(surroundingsGeometry(view([0, 50, 0, 50], 2, 2)));
    expect(flat.groups[0]?.count).toBe(6);
  });

  it('leaves the squares touching a hole out', () => {
    // 3 × 2 cells, the middle top one a hole: no square left on either side.
    expect(surroundingsGeometry(view([0, null, 0, 0, 0, 0], 3, 2))).toBeNull();
    // 3 × 2, a corner hole: the other square stays.
    expect(
      must(must(surroundingsGeometry(view([null, 0, 0, 0, 0, 0], 3, 2))).getIndex()).count,
    ).toBe(6);
  });

  it('finds the lowest cell', () => {
    expect(surroundingsFloor(view([250, null, -120, 30], 2, 2))).toBe(-1.2);
    expect(surroundingsFloor(view([null], 1, 1))).toBeNull();
  });
});
