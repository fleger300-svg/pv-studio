import { BufferGeometry, Float32BufferAttribute, Uint32BufferAttribute } from 'three';
import type { SurroundingsView } from '../bindings';

/** Triangles whose normal points up less than this (steeper than 60°) are walls. */
const STEEP_UP = 0.5;

/** Ground square of an aerial photo in the project frame [m] (see `Ortho`). */
export interface PhotoSquare {
  minEastM: number;
  minNorthM: number;
  sideM: number;
}

/**
 * Height field of the surroundings (terrain, neighbouring buildings of the surface model):
 * one vertex per cell centre at its height, two triangles per square of four cells that all
 * shade (none over the project's own buildings), in two groups: what is seen from above
 * (0), and walls steeper than 60° (1). With `photo`, texture coordinates drape the aerial
 * photo over it, seen from above. `null` without any such square. Pure.
 */
export function surroundingsGeometry(
  v: SurroundingsView,
  photo?: PhotoSquare,
): BufferGeometry | null {
  const { cols, rows, cellM } = v;
  const positions = new Float32Array(cols * rows * 3);
  for (let r = 0; r < rows; r++) {
    for (let c = 0; c < cols; c++) {
      const i = r * cols + c;
      positions[i * 3] = v.originEastM + (c + 0.5) * cellM;
      positions[i * 3 + 1] = v.originNorthM - (r + 0.5) * cellM;
      positions[i * 3 + 2] = (v.heightsCm[i] ?? 0) / 100;
    }
  }
  const has = (i: number) => v.heightsCm[i] != null;
  const z = (i: number) => (v.heightsCm[i] ?? 0) / 100;
  // Up-facing share of a triangle's normal (legs of one cell across and along).
  const up = (p: number, q: number, w: number, dx: [number, number], dy: [number, number]) => {
    const [ux, uy, uz] = [dx[0] * cellM, dx[1] * cellM, z(q) - z(p)];
    const [vx, vy, vz] = [dy[0] * cellM, dy[1] * cellM, z(w) - z(p)];
    const nx = uy * vz - uz * vy;
    const ny = uz * vx - ux * vz;
    const nz = ux * vy - uy * vx;
    return Math.abs(nz) / Math.hypot(nx, ny, nz);
  };
  const tops: number[] = [];
  const walls: number[] = [];
  const push = (t: [number, number, number], steep: boolean) => {
    (steep ? walls : tops).push(...t);
  };
  for (let r = 0; r + 1 < rows; r++) {
    for (let c = 0; c + 1 < cols; c++) {
      const a = r * cols + c; // north-west
      const b = a + 1; // north-east
      const d = a + cols; // south-west
      const e = d + 1; // south-east
      if (has(a) && has(b) && has(d) && has(e)) {
        // Counter-clockwise seen from above (z up): normals point up.
        push([a, d, e], up(a, d, e, [0, -1], [1, -1]) < STEEP_UP);
        push([a, e, b], up(a, e, b, [1, -1], [1, 0]) < STEEP_UP);
      }
    }
  }
  const index = [...tops, ...walls];
  if (index.length === 0) return null;
  const g = new BufferGeometry();
  g.setAttribute('position', new Float32BufferAttribute(positions, 3));
  if (photo) {
    const uv = new Float32Array(cols * rows * 2);
    for (let r = 0; r < rows; r++) {
      for (let c = 0; c < cols; c++) {
        const i = r * cols + c;
        uv[i * 2] = (v.originEastM + (c + 0.5) * cellM - photo.minEastM) / photo.sideM;
        uv[i * 2 + 1] = (v.originNorthM - (r + 0.5) * cellM - photo.minNorthM) / photo.sideM;
      }
    }
    g.setAttribute('uv', new Float32BufferAttribute(uv, 2));
  }
  g.setIndex(new Uint32BufferAttribute(index, 1));
  // Group 0: what is seen from above (roofs, ground, trees); group 1: walls.
  g.addGroup(0, tops.length, 0);
  g.addGroup(tops.length, walls.length, 1);
  g.computeVertexNormals();
  return g;
}

/** Lowest height of the surroundings [m]; null without any. Pure. */
export function surroundingsFloor(v: SurroundingsView): number | null {
  let low = Infinity;
  for (const h of v.heightsCm) if (h != null && h < low) low = h;
  return Number.isFinite(low) ? low / 100 : null;
}
