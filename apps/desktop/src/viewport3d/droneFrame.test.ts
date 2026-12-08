import { describe, expect, it } from 'vitest';
import { Vector3 } from 'three';
import type { DroneSurvey, GeoLocation } from '../bindings';
import { CROP_MARGIN_M, cropIndex, cropRect, droneMatrix } from './droneFrame';

const survey: DroneSurvey = {
  id: '0123456789abcdef',
  photosUsed: 130,
  photos: 150,
  originEastM: 2_541_196,
  originNorthM: 1_150_833,
  originAltitudeM: 385,
  shiftEastM: 0.5,
  shiftNorthM: -5.5,
  level: [-0.006, -0.007, 4.1],
  spreadM: 0.1,
};
const loc = (east: number, north: number, alt: number): GeoLocation => ({
  label: 'x',
  latDeg: 46.5,
  lonDeg: 6.7,
  eastM: east,
  northM: north,
  altitudeM: alt,
});

describe('droneMatrix', () => {
  it('applies the registration', () => {
    const p = new Vector3(10, 20, 3).applyMatrix4(
      droneMatrix(survey, loc(2_541_196, 1_150_833, 385)),
    );
    expect(p.x).toBeCloseTo(10.5);
    expect(p.y).toBeCloseTo(14.5);
    expect(p.z).toBeCloseTo(3 + 4.1 - 0.06 - 0.14);
  });

  it('follows a location that moved', () => {
    const p = new Vector3(0, 0, 0).applyMatrix4(
      droneMatrix(survey, loc(2_541_200, 1_150_830, 380)),
    );
    expect(p.x).toBeCloseTo(-3.5);
    expect(p.y).toBeCloseTo(-2.5);
    expect(p.z).toBeCloseTo(9.1);
  });
});

describe('crop', () => {
  it('keeps the buildings with a margin', () => {
    const r = cropRect({
      buildings: [
        {
          origin: [5, 0, 0],
          footprint: [
            [0, 0],
            [10, 0],
            [10, 6],
            [0, 6],
          ],
        },
      ],
    } as never);
    expect(r).toEqual([5 - CROP_MARGIN_M, -CROP_MARGIN_M, 15 + CROP_MARGIN_M, 6 + CROP_MARGIN_M]);
    expect(cropRect({ buildings: [] })[0]).toBeLessThan(0);
  });

  it('keeps the triangles whose placed centroid is inside', () => {
    // Two triangles: one near the model origin, one 100 m east.
    const pos = [0, 0, 0, 1, 0, 0, 0, 1, 0, 100, 0, 0, 101, 0, 0, 100, 1, 0];
    const m = droneMatrix(survey, loc(2_541_196, 1_150_833, 385)); // shift (0.5, -5.5)
    expect([...cropIndex(pos, [0, 1, 2, 3, 4, 5], m, [-1, -6, 2, -4])]).toEqual([0, 1, 2]);
    expect([...cropIndex(pos, null, m, [99, -6, 102, -4])]).toEqual([3, 4, 5]);
    expect(cropIndex(pos, null, m, [-1, 0, 2, 2]).length).toBe(0);
  });
});
