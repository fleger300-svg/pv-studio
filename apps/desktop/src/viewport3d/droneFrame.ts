import { type Matrix4 as M4, Matrix4 } from 'three';
import type { DroneSurvey, GeoLocation, ProjectSummary } from '../bindings';

/**
 * Where the drone model lies in the project frame (ENU from the location, z = 0 at its
 * altitude): the registration's shift and level plane, plus the offset between the model's
 * origin (the location when it was imported) and the current location. Model point
 * `(x, y, z)` → `(x + tx, y + ty, z + a·x + b·y + tz)`. Pure.
 */
export function droneMatrix(d: DroneSurvey, loc: GeoLocation): Matrix4 {
  const [a, b, c] = d.level;
  const tx = d.originEastM - loc.eastM + d.shiftEastM;
  const ty = d.originNorthM - loc.northM + d.shiftNorthM;
  const tz = d.originAltitudeM - loc.altitudeM + c;
  // Row-major: x' = x + tx, y' = y + ty, z' = a·x + b·y + z + tz.
  return new Matrix4().set(1, 0, 0, tx, 0, 1, 0, ty, a, b, 1, tz, 0, 0, 0, 1);
}

/** URL of a file of a reconstruction, served by the app's `drone:` protocol. */
export function droneUrl(id: string, file: string): string {
  const windows = typeof navigator !== 'undefined' && /Windows/i.test(navigator.userAgent);
  return windows ? `http://drone.localhost/${id}/${file}` : `drone://localhost/${id}/${file}`;
}

/** Ground rectangle `[minX, minY, maxX, maxY]` (project frame) the drone model is cut to. */
export type CropRect = [number, number, number, number];

/** Margin kept around the project's buildings: the yard, the neighbours' near walls. */
export const CROP_MARGIN_M = 8;
/** Half size of the square kept around the location when the project has no building. */
export const CROP_HALF_M = 25;

/** The project's buildings with a margin, or a square around the location. Pure. */
export function cropRect(summary: Pick<ProjectSummary, 'buildings'>): CropRect {
  let [x0, y0, x1, y1] = [Infinity, Infinity, -Infinity, -Infinity];
  for (const b of summary.buildings) {
    for (const [dx, dy] of b.footprint) {
      const x = b.origin[0] + dx;
      const y = b.origin[1] + dy;
      x0 = Math.min(x0, x);
      y0 = Math.min(y0, y);
      x1 = Math.max(x1, x);
      y1 = Math.max(y1, y);
    }
  }
  if (!(x0 <= x1)) return [-CROP_HALF_M, -CROP_HALF_M, CROP_HALF_M, CROP_HALF_M];
  const m = CROP_MARGIN_M;
  return [x0 - m, y0 - m, x1 + m, y1 + m];
}

/**
 * The triangles whose centroid, placed by `matrix`, falls inside `rect`: a new index
 * buffer. Without `index`, the vertices are taken three by three. Pure.
 */
export function cropIndex(
  positions: ArrayLike<number>,
  index: ArrayLike<number> | null,
  matrix: M4,
  rect: CropRect,
): Uint32Array {
  const e = matrix.elements; // column-major
  const n = index ? index.length : positions.length / 3;
  const out = new Uint32Array(n);
  let k = 0;
  for (let t = 0; t + 2 < n; t += 3) {
    let cx = 0;
    let cy = 0;
    for (let j = 0; j < 3; j++) {
      const v = index ? (index[t + j] ?? 0) : t + j;
      cx += positions[v * 3] ?? 0;
      cy += positions[v * 3 + 1] ?? 0;
    }
    cx /= 3;
    cy /= 3;
    // x' and y' do not depend on z (the matrix only shifts and levels).
    const x = e[0] * cx + e[4] * cy + e[12];
    const y = e[1] * cx + e[5] * cy + e[13];
    if (x < rect[0] || x > rect[2] || y < rect[1] || y > rect[3]) continue;
    for (let j = 0; j < 3; j++) out[k++] = index ? (index[t + j] ?? 0) : t + j;
  }
  return out.slice(0, k);
}
