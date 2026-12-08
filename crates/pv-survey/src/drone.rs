//! Drone photogrammetry: the photos' positions (EXIF GPS, DJI XMP altitude) as the
//! reconstruction's reference, and the registration of the reconstructed cloud on
//! swisstopo's surface model (a consumer drone's GPS is metres off and slightly tilted).

use crate::ply::Cloud;
use crate::Grid;

/// Where and when a photo was taken.
#[derive(Debug, Clone, PartialEq)]
pub struct Shot {
    pub lat_deg: f64,
    pub lon_deg: f64,
    /// Altitude above sea level [m] (DJI's `AbsoluteAltitude`, else EXIF `GPSAltitude`).
    pub altitude_m: f64,
    /// `YYYY-MM-DD`.
    pub date: Option<String>,
}

struct Tiff<'a> {
    t: &'a [u8],
    le: bool,
}

impl Tiff<'_> {
    fn u16(&self, o: usize) -> Option<u16> {
        let b: [u8; 2] = self.t.get(o..o + 2)?.try_into().ok()?;
        Some(if self.le {
            u16::from_le_bytes(b)
        } else {
            u16::from_be_bytes(b)
        })
    }
    fn u32(&self, o: usize) -> Option<u32> {
        let b: [u8; 4] = self.t.get(o..o + 4)?.try_into().ok()?;
        Some(if self.le {
            u32::from_le_bytes(b)
        } else {
            u32::from_be_bytes(b)
        })
    }
    /// Tag → (type, count, offset of the value field) of the directory at `o`.
    fn entries(&self, o: usize) -> Option<Vec<(u16, u16, u32, usize)>> {
        let n = usize::from(self.u16(o)?);
        (0..n)
            .map(|k| {
                let e = o + 2 + 12 * k;
                Some((self.u16(e)?, self.u16(e + 2)?, self.u32(e + 4)?, e + 8))
            })
            .collect()
    }
    fn rationals(&self, at: usize, n: usize) -> Option<Vec<f64>> {
        let o = self.u32(at)? as usize;
        (0..n)
            .map(|k| {
                let d = self.u32(o + 8 * k + 4)?;
                (d != 0).then(|| f64::from(self.u32(o + 8 * k).unwrap_or(0)) / f64::from(d))
            })
            .collect()
    }
}

fn xmp_number(head: &[u8], key: &str) -> Option<f64> {
    let text = String::from_utf8_lossy(head);
    let at = text.find(&format!("{key}=\""))? + key.len() + 2;
    let end = text[at..].find('"')? + at;
    text[at..end].trim().parse().ok()
}

/// The shot of a JPEG's head (its first ~128 kB: EXIF and XMP), `None` without GPS.
#[must_use]
pub fn shot(head: &[u8]) -> Option<Shot> {
    let start = head.windows(6).position(|w| w == b"Exif\0\0")? + 6;
    let t = Tiff {
        t: &head[start..],
        le: head.get(start..start + 2)? == b"II",
    };
    let root = t.entries(t.u32(4)? as usize)?;
    let gps_at = root.iter().find(|e| e.0 == 0x8825)?;
    let gps = t.entries(t.u32(gps_at.3)? as usize)?;
    let tag = |id: u16| gps.iter().find(|e| e.0 == id);
    let dms = |id: u16| -> Option<f64> {
        let v = t.rationals(tag(id)?.3, 3)?;
        Some(v[0] + v[1] / 60.0 + v[2] / 3600.0)
    };
    let sign = |id: u16, neg: u8| {
        tag(id)
            .and_then(|e| t.t.get(e.3).copied())
            .map_or(1.0, |c| if c == neg { -1.0 } else { 1.0 })
    };
    let lat = dms(2)? * sign(1, b'S');
    let lon = dms(4)? * sign(3, b'W');
    let exif_alt = tag(6).and_then(|e| t.rationals(e.3, 1)).map(|v| v[0]);
    let altitude_m = xmp_number(head, "drone-dji:AbsoluteAltitude").or(exif_alt)?;
    // DateTimeOriginal lives in the EXIF directory; DateTime (0x0132) in the root.
    let date = root.iter().find(|e| e.0 == 0x0132).and_then(|e| {
        let o = t.u32(e.3)? as usize;
        let s = String::from_utf8_lossy(t.t.get(o..o + 10)?).replace(':', "-");
        (s.len() == 10).then_some(s)
    });
    (lat.is_finite() && lon.is_finite()).then_some(Shot {
        lat_deg: lat,
        lon_deg: lon,
        altitude_m,
        date,
    })
}

/// COLMAP's alignment reference (`name east north up` per line, metres from the origin).
#[must_use]
pub fn reference(shots: &[(String, Shot)], origin: [f64; 3]) -> String {
    let mut out = String::new();
    for (name, s) in shots {
        let (e, n) = pv_model::wgs84_to_lv95(s.lat_deg, s.lon_deg);
        out.push_str(&format!(
            "{name} {:.3} {:.3} {:.3}\n",
            e - origin[0],
            n - origin[1],
            s.altitude_m - origin[2]
        ));
    }
    out
}

/// How a drone cloud lines up with swisstopo's surface model.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Registration {
    pub shift_east_m: f64,
    pub shift_north_m: f64,
    /// Height correction `a·x + b·y + c` (model `x`, `y`) [m].
    pub level: [f64; 3],
    /// Median deviation from swisstopo after the registration [m].
    pub spread_m: f64,
    /// Cells compared.
    pub cells: usize,
}

fn median(mut v: Vec<f64>) -> f64 {
    if v.is_empty() {
        return f64::NAN;
    }
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}

/// Least-squares plane `z = a·x + b·y + c` through `[x, y, z]`, dropping outliers (beyond
/// 3 × the median deviation, at least `floor`) over a few rounds; the inliers stay in `pts`.
pub fn robust_plane(pts: &mut Vec<[f64; 3]>, floor: f64) -> Option<[f64; 3]> {
    let mut plane = None;
    for _ in 0..8 {
        if pts.len() < 20 {
            return None;
        }
        let n = pts.len() as f64;
        let (mx, my) = (
            pts.iter().map(|p| p[0]).sum::<f64>() / n,
            pts.iter().map(|p| p[1]).sum::<f64>() / n,
        );
        let (mut sxx, mut sxy, mut syy, mut sxz, mut syz, mut sz) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
        for p in pts.iter() {
            let (x, y) = (p[0] - mx, p[1] - my);
            sxx += x * x;
            sxy += x * y;
            syy += y * y;
            sxz += x * p[2];
            syz += y * p[2];
            sz += p[2];
        }
        let det = sxx * syy - sxy * sxy;
        if det.abs() < 1e-12 {
            return None;
        }
        let a = (sxz * syy - syz * sxy) / det;
        let b = (syz * sxx - sxz * sxy) / det;
        let p = [a, b, sz / n - a * mx - b * my];
        let res: Vec<f64> = pts
            .iter()
            .map(|q| (q[2] - (p[0] * q[0] + p[1] * q[1] + p[2])).abs())
            .collect();
        let cut = (3.0 * median(res.clone())).max(floor);
        let before = pts.len();
        let mut i = 0;
        pts.retain(|_| {
            i += 1;
            res[i - 1] <= cut
        });
        plane = Some(p);
        if pts.len() == before {
            break;
        }
    }
    plane
}

/// Registers `cloud` (metres east / north / up from `origin`, LV95 and altitude) on `grid`
/// (swisstopo's surface model, LV95, altitudes): the shift within `reach_m` that makes the
/// two surfaces agree best, then the level as a plane. Compared on `half_m` around the
/// origin; `None` without enough overlap.
#[must_use]
pub fn register(
    cloud: &Cloud,
    grid: &Grid,
    origin: [f64; 3],
    half_m: f64,
    reach_m: f64,
) -> Option<Registration> {
    let cell = grid.cell;
    let side = (2.0 * half_m / cell).round() as usize;
    // The cloud's median height per grid cell.
    let mut bins: Vec<Vec<f32>> = vec![Vec::new(); side * side];
    for p in &cloud.xyz {
        let c = ((f64::from(p[0]) + half_m) / cell).floor();
        let r = ((half_m - f64::from(p[1])) / cell).floor();
        if c >= 0.0 && r >= 0.0 && c < side as f64 && r < side as f64 {
            bins[r as usize * side + c as usize].push(p[2]);
        }
    }
    let drone: Vec<(f64, f64, f64)> = bins
        .into_iter()
        .enumerate()
        .filter(|(_, v)| v.len() >= 4)
        .map(|(i, v)| {
            let x = -half_m + ((i % side) as f64 + 0.5) * cell;
            let y = half_m - ((i / side) as f64 + 0.5) * cell;
            (x, y, median(v.into_iter().map(f64::from).collect()))
        })
        .collect();
    if drone.len() < 200 {
        return None;
    }
    // Bilinear between cell centres: sub-cell shifts change the comparison.
    let sample = |east: f64, north: f64| -> Option<f64> {
        let fc = (east - grid.west) / grid.cell - 0.5;
        let fr = (grid.north - north) / grid.cell - 0.5;
        if fc < 0.0 || fr < 0.0 || fc >= (grid.cols - 1) as f64 || fr >= (grid.rows - 1) as f64 {
            return None;
        }
        let (c, r) = (fc.floor() as usize, fr.floor() as usize);
        let (tc, tr) = (fc - c as f64, fr - r as f64);
        let z = |r: usize, c: usize| f64::from(grid.alt[r * grid.cols + c]);
        let v = (1.0 - tr) * ((1.0 - tc) * z(r, c) + tc * z(r, c + 1))
            + tr * ((1.0 - tc) * z(r + 1, c) + tc * z(r + 1, c + 1));
        v.is_finite().then(|| v - origin[2])
    };
    let gaps = |dx: f64, dy: f64| -> Vec<f64> {
        drone
            .iter()
            .filter_map(|&(x, y, z)| Some(sample(origin[0] + x + dx, origin[1] + y + dy)? - z))
            .collect()
    };
    // Mean deviation from the median gap, the worst 10 % (trees, edges) left out: a
    // median alone would be blind to the few buildings in mostly flat surroundings.
    let spread = |v: &[f64]| {
        let m = median(v.to_vec());
        let mut d: Vec<f64> = v.iter().map(|x| (x - m).abs()).collect();
        d.sort_by(f64::total_cmp);
        d.truncate(d.len() * 9 / 10);
        d.iter().sum::<f64>() / d.len().max(1) as f64
    };
    let mut best = (f64::INFINITY, 0.0, 0.0);
    let (mut step, mut span) = (1.0, reach_m);
    while step >= 0.015 {
        let n = (span / step).round() as i32;
        let (bx, by) = (best.1, best.2);
        for i in -n..=n {
            for j in -n..=n {
                let (dx, dy) = (bx + f64::from(i) * step, by + f64::from(j) * step);
                let g = gaps(dx, dy);
                if g.len() * 2 < drone.len() {
                    continue;
                }
                let s = spread(&g);
                if s < best.0 {
                    best = (s, dx, dy);
                }
            }
        }
        span = 2.0 * step;
        step /= 4.0;
    }
    if !best.0.is_finite() {
        return None;
    }
    let (dx, dy) = (best.1, best.2);
    let mut rows: Vec<[f64; 3]> = drone
        .iter()
        .filter_map(|&(x, y, z)| Some([x, y, sample(origin[0] + x + dx, origin[1] + y + dy)? - z]))
        .collect();
    let level = robust_plane(&mut rows, 0.15)?;
    let cells = rows.len();
    let res: Vec<f64> = drone
        .iter()
        .filter_map(|&(x, y, z)| {
            Some(
                sample(origin[0] + x + dx, origin[1] + y + dy)?
                    - z
                    - (level[0] * x + level[1] * y + level[2]),
            )
        })
        .collect();
    Some(Registration {
        shift_east_m: dx,
        shift_north_m: dy,
        level,
        spread_m: median(res.iter().map(|r| r.abs()).collect()),
        cells,
    })
}

/// Cell size of the drone's surface model [m].
pub const FINE_CELL_M: f64 = 0.1;

/// A fine surface model and its colours, cell by cell.
#[derive(Debug, Clone, PartialEq)]
pub struct Surface {
    pub grid: Grid,
    /// Colour of the point at each cell's median height (black without point); a true
    /// orthophoto of the site.
    pub rgb: Vec<[u8; 3]>,
}

impl Surface {
    /// The colours as an RGBA PNG, north up, transparent where the drone saw nothing; small
    /// gaps between the points are filled from their neighbours.
    #[must_use]
    pub fn ortho_png(&self) -> Vec<u8> {
        let (w, h) = (self.grid.cols, self.grid.rows);
        let mut px: Vec<Option<[u8; 3]>> = self
            .grid
            .alt
            .iter()
            .zip(&self.rgb)
            .map(|(a, c)| a.is_finite().then_some(*c))
            .collect();
        // Two passes: a gap with at least 3 known neighbours takes their mean.
        for _ in 0..2 {
            let prev = px.clone();
            for r in 0..h {
                for c in 0..w {
                    if prev[r * w + c].is_some() {
                        continue;
                    }
                    let (mut n, mut sum) = (0u32, [0u32; 3]);
                    for (dr, dc) in [
                        (-1i64, -1i64),
                        (-1, 0),
                        (-1, 1),
                        (0, -1),
                        (0, 1),
                        (1, -1),
                        (1, 0),
                        (1, 1),
                    ] {
                        let (rr, cc) = (r as i64 + dr, c as i64 + dc);
                        if rr < 0 || cc < 0 || rr >= h as i64 || cc >= w as i64 {
                            continue;
                        }
                        if let Some(q) = prev[rr as usize * w + cc as usize] {
                            n += 1;
                            for k in 0..3 {
                                sum[k] += u32::from(q[k]);
                            }
                        }
                    }
                    if n >= 3 {
                        px[r * w + c] = Some(sum.map(|s| (s / n) as u8));
                    }
                }
            }
        }
        let mut raw = Vec::with_capacity((w * 4 + 1) * h);
        for r in 0..h {
            raw.push(0);
            for p in &px[r * w..(r + 1) * w] {
                match p {
                    Some(c) => raw.extend_from_slice(&[c[0], c[1], c[2], 255]),
                    None => raw.extend_from_slice(&[0, 0, 0, 0]),
                }
            }
        }
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
        let _ = std::io::Write::write_all(&mut z, &raw);
        let idat = z.finish().unwrap_or_default();
        let mut out = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
        let mut chunk = |kind: &[u8], body: &[u8]| {
            out.extend_from_slice(&(body.len() as u32).to_be_bytes());
            let mut c = kind.to_vec();
            c.extend_from_slice(body);
            out.extend_from_slice(&c);
            out.extend_from_slice(&crc32(&c).to_be_bytes());
        };
        let mut ihdr = Vec::new();
        ihdr.extend_from_slice(&(w as u32).to_be_bytes());
        ihdr.extend_from_slice(&(h as u32).to_be_bytes());
        ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
        chunk(b"IHDR", &ihdr);
        chunk(b"IDAT", &idat);
        chunk(b"IEND", &[]);
        out
    }
}

fn crc32(data: &[u8]) -> u32 {
    let mut c = 0xffff_ffffu32;
    for &b in data {
        c ^= u32::from(b);
        for _ in 0..8 {
            c = if c & 1 != 0 {
                0xedb8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
        }
    }
    !c
}

/// The registered `cloud` (metres east / north / up from `origin`) as a fine surface model
/// over `half_m` around the origin: LV95, altitudes [m], the median height of the points
/// of each `cell` (NaN without point), and that point's colour.
#[must_use]
pub fn surface(
    cloud: &Cloud,
    origin: [f64; 3],
    reg: &Registration,
    half_m: f64,
    cell: f64,
) -> Surface {
    let (e0, n0) = (origin[0] + reg.shift_east_m, origin[1] + reg.shift_north_m);
    let mut grid = Grid::new(e0 - half_m, n0 - half_m, e0 + half_m, n0 + half_m, cell);
    let (cols, rows) = (grid.cols, grid.rows);
    let mut rgb = vec![[0u8; 3]; cols * rows];
    let [a, b, c] = reg.level;
    // (cell, altitude, point) sorted: each cell's points in a run, by height.
    let mut keyed: Vec<(u32, f32, u32)> = cloud
        .xyz
        .iter()
        .enumerate()
        .filter_map(|(k, p)| {
            let (x, y) = (f64::from(p[0]), f64::from(p[1]));
            let col = ((x + half_m) / cell).floor();
            let row = ((half_m - y) / cell).floor();
            if col < 0.0 || row < 0.0 || col >= cols as f64 || row >= rows as f64 {
                return None;
            }
            let alt = origin[2] + f64::from(p[2]) + a * x + b * y + c;
            Some((
                (row as usize * cols + col as usize) as u32,
                alt as f32,
                k as u32,
            ))
        })
        .collect();
    keyed.sort_unstable_by(|p, q| p.0.cmp(&q.0).then(p.1.total_cmp(&q.1)));
    let mut i = 0;
    while i < keyed.len() {
        let mut j = i;
        while j < keyed.len() && keyed[j].0 == keyed[i].0 {
            j += 1;
        }
        let (cell, alt, k) = keyed[(i + j) / 2];
        grid.alt[cell as usize] = alt;
        if let Some(col) = cloud.rgb.get(k as usize) {
            rgb[cell as usize] = *col;
        }
        i = j;
    }
    Surface { grid, rgb }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registers_a_shifted_tilted_cloud() {
        // A gable house and a box on flat ground (altitude 500), seen by swisstopo…
        let h = |e: f64, n: f64| -> f64 {
            let roof = if (0.0..12.0).contains(&e) && (0.0..8.0).contains(&n) {
                6.0 + 4.0 - (n - 4.0).abs()
            } else {
                0.0
            };
            let shed = if (-15.0..-9.0).contains(&e) && (-10.0..-4.0).contains(&n) {
                3.0
            } else {
                0.0
            };
            500.0 + roof.max(shed)
        };
        let origin = [2_600_000.0, 1_200_000.0, 500.0];
        let mut grid = Grid::new(
            origin[0] - 40.0,
            origin[1] - 40.0,
            origin[0] + 40.0,
            origin[1] + 40.0,
            0.5,
        );
        for r in 0..grid.rows {
            for c in 0..grid.cols {
                let e = grid.west + (c as f64 + 0.5) * 0.5 - origin[0];
                let n = grid.north - (r as f64 + 0.5) * 0.5 - origin[1];
                grid.alt[r * grid.cols + c] = h(e, n) as f32;
            }
        }
        // …and by the drone: 2.3 m east / 3.1 m south off, 4 m low, tilted.
        let (sx, sy) = (2.3, -3.1);
        let mut cloud = Cloud::default();
        for i in 0..240 {
            for j in 0..240 {
                let (x, y) = (-30.0 + f64::from(i) * 0.25, -30.0 + f64::from(j) * 0.25);
                let z = h(x - sx, y - sy) - origin[2] - 4.0 - 0.006 * x + 0.004 * y;
                cloud.xyz.push([x as f32, y as f32, z as f32]);
            }
        }
        let r = register(&cloud, &grid, origin, 30.0, 6.0).unwrap();
        // Within a cell of swisstopo (0.5 m): the placement, not the measurement.
        assert!((r.shift_east_m + sx).abs() < 0.3, "{r:?}");
        assert!((r.shift_north_m + sy).abs() < 0.3, "{r:?}");
        assert!((r.level[2] - 4.0).abs() < 0.15, "{r:?}");
        assert!((r.level[0] - 0.006).abs() < 0.002, "{r:?}");
        assert!(r.spread_m < 0.1, "{r:?}");
    }

    #[test]
    fn reads_a_dji_photo_head() {
        // A minimal little-endian EXIF with a GPS directory and a DJI XMP altitude.
        let mut t: Vec<u8> = b"II*\0\x08\0\0\0".to_vec();
        // Root IFD: 1 entry (GPS pointer → 26).
        t.extend_from_slice(&[1, 0]);
        t.extend_from_slice(&0x8825u16.to_le_bytes());
        t.extend_from_slice(&4u16.to_le_bytes());
        t.extend_from_slice(&1u32.to_le_bytes());
        t.extend_from_slice(&26u32.to_le_bytes());
        t.extend_from_slice(&0u32.to_le_bytes());
        // GPS IFD at 26: N, lat → 80, E, lon → 104.
        t.extend_from_slice(&[4, 0]);
        let entry = |t: &mut Vec<u8>, tag: u16, ty: u16, n: u32, v: [u8; 4]| {
            t.extend_from_slice(&tag.to_le_bytes());
            t.extend_from_slice(&ty.to_le_bytes());
            t.extend_from_slice(&n.to_le_bytes());
            t.extend_from_slice(&v);
        };
        entry(&mut t, 1, 2, 2, *b"N\0\0\0");
        entry(&mut t, 2, 5, 3, 80u32.to_le_bytes());
        entry(&mut t, 3, 2, 2, *b"E\0\0\0");
        entry(&mut t, 4, 5, 3, 104u32.to_le_bytes());
        t.extend_from_slice(&0u32.to_le_bytes());
        t.resize(80, 0);
        for (num, den) in [
            (46u32, 1u32),
            (29, 1),
            (3000, 100),
            (6, 1),
            (40, 1),
            (1800, 100),
        ] {
            t.extend_from_slice(&num.to_le_bytes());
            t.extend_from_slice(&den.to_le_bytes());
        }
        let mut head = b"\xff\xd8\xff\xe1\0\0Exif\0\0".to_vec();
        head.extend_from_slice(&t);
        head.extend_from_slice(b"<x:xmpmeta drone-dji:AbsoluteAltitude=\"+417.81\" />");
        let s = shot(&head).unwrap();
        assert!((s.lat_deg - (46.0 + 29.0 / 60.0 + 30.0 / 3600.0)).abs() < 1e-9);
        assert!((s.lon_deg - (6.0 + 40.0 / 60.0 + 18.0 / 3600.0)).abs() < 1e-9);
        assert!((s.altitude_m - 417.81).abs() < 1e-9);
        assert!(shot(b"no exif here").is_none());
    }

    #[test]
    fn rasterises_the_registered_cloud() {
        let cloud = Cloud {
            xyz: vec![
                [0.05, 0.05, 1.0],
                [0.06, 0.04, 2.0],
                [0.07, 0.03, 9.0],
                [1.05, -0.95, 3.0],
            ],
            rgb: vec![[1, 1, 1], [2, 2, 2], [3, 3, 3], [4, 4, 4]],
        };
        let reg = Registration {
            shift_east_m: 10.0,
            shift_north_m: -5.0,
            level: [0.0, 0.0, 0.5],
            spread_m: 0.0,
            cells: 0,
        };
        let Surface { grid: g, rgb } =
            surface(&cloud, [2_600_000.0, 1_200_000.0, 400.0], &reg, 2.0, 0.1);
        assert_eq!(rgb[19 * 40 + 20], [2, 2, 2]);
        assert_eq!((g.cols, g.rows), (40, 40));
        assert!((g.west - 2_600_008.0).abs() < 1e-9 && (g.north - 1_199_997.0).abs() < 1e-9);
        // Median of the three points in the cell north-east of the origin.
        assert!((g.alt[19 * 40 + 20] - 402.5).abs() < 1e-4);
        assert!((g.alt[29 * 40 + 30] - 403.5).abs() < 1e-4);
        assert_eq!(g.alt.iter().filter(|v| v.is_finite()).count(), 2);
    }

    #[test]
    fn writes_the_orthophoto_as_png() {
        let mut grid = Grid::new(0.0, 0.0, 0.4, 0.3, 0.1);
        let mut rgb = vec![[0u8; 3]; 12];
        for i in [0, 1, 2, 4, 6, 8, 9, 10] {
            grid.alt[i] = 1.0;
            rgb[i] = [200, 100, 50];
        }
        let png = Surface { grid, rgb }.ortho_png();
        assert_eq!(&png[..8], &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);
        assert_eq!(&png[12..16], b"IHDR");
        assert_eq!(u32::from_be_bytes([png[16], png[17], png[18], png[19]]), 4);
        // CRC of the IHDR chunk checks out.
        let crc = u32::from_be_bytes([png[29], png[30], png[31], png[32]]);
        assert_eq!(crc, crc32(&png[12..29]));
        // The pixels: cell 5 (a gap with known neighbours) filled, cell 3 and 11 too or
        // transparent, never black and opaque.
        let start = png.windows(4).position(|w| w == b"IDAT").unwrap() + 4;
        let len = u32::from_be_bytes([
            png[start - 8],
            png[start - 7],
            png[start - 6],
            png[start - 5],
        ]) as usize;
        let mut raw = Vec::new();
        std::io::Read::read_to_end(
            &mut flate2::read::ZlibDecoder::new(&png[start..start + len]),
            &mut raw,
        )
        .unwrap();
        assert_eq!(raw.len(), 3 * (4 * 4 + 1));
        let px = |r: usize, c: usize| &raw[r * 17 + 1 + c * 4..r * 17 + 5 + c * 4];
        assert_eq!(px(1, 1), &[200, 100, 50, 255]);
        assert_eq!(px(0, 0), &[200, 100, 50, 255]);
    }
}
