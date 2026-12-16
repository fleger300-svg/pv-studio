//! A roof model from a survey provider (Airteam and others): a Wavefront OBJ in a local
//! frame in metres, `y` up, centred near the building, with its baked photo texture.
//!
//! The model has no coordinates: it is placed on swisstopo's surface model
//! (swissSURFACE3D) by [`register`] (turn, shift and altitude that best line up the two
//! roofs). Placed, it becomes what a drone survey gives: a fine surface model with its
//! colours ([`raster`], so chimneys, vents and roof windows are found as on the drone's) and
//! the exact planes of its faces ([`faces`], one per flat piece of the model).

use std::collections::BTreeMap;

use crate::drone::Surface;
use crate::roofs::{SurveyFace, MIN_FACE_M2};
use crate::{Grid, SurveyError};

/// A triangle: its corners and their texture coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Triangle {
    pub corners: [usize; 3],
    pub uv: [Option<usize>; 3],
}

/// A triangulated model, `z` up [m].
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Model {
    pub points: Vec<[f64; 3]>,
    pub uvs: Vec<[f64; 2]>,
    pub triangles: Vec<Triangle>,
    /// Material libraries named by the file (`mtllib`).
    pub libraries: Vec<String>,
}

/// An OBJ model (`v`, `vt`, `f`; polygons as fans), turned from its `y`-up frame to `z` up
/// (`east = x`, `north = −z`, `up = y`).
///
/// # Errors
/// [`SurveyError::Format`] when an index or a number does not read, or no triangle is left.
pub fn read_obj(text: &str) -> Result<Model, SurveyError> {
    let mut m = Model::default();
    let num = |s: Option<&str>| -> Result<f64, SurveyError> {
        s.and_then(|x| x.parse::<f64>().ok())
            .filter(|x| x.is_finite())
            .ok_or(SurveyError::Format("OBJ number"))
    };
    for line in text.lines() {
        let mut w = line.split_whitespace();
        match w.next() {
            Some("v") => {
                let (x, y, z) = (num(w.next())?, num(w.next())?, num(w.next())?);
                m.points.push([x, -z, y]);
            }
            Some("vt") => {
                let (u, v) = (num(w.next())?, num(w.next())?);
                m.uvs.push([u, v]);
            }
            Some("mtllib") => m.libraries.push(w.collect::<Vec<_>>().join(" ")),
            Some("f") => {
                let mut corners = Vec::new();
                for item in w {
                    let mut parts = item.split('/');
                    let at = |p: Option<&str>, n: usize| -> Result<Option<usize>, SurveyError> {
                        let Some(s) = p.filter(|s| !s.is_empty()) else {
                            return Ok(None);
                        };
                        let i: i64 = s.parse().map_err(|_| SurveyError::Format("OBJ index"))?;
                        let i = if i < 0 { n as i64 + i } else { i - 1 };
                        usize::try_from(i)
                            .ok()
                            .filter(|&i| i < n)
                            .map(Some)
                            .ok_or(SurveyError::Format("OBJ index"))
                    };
                    let v = at(parts.next(), m.points.len())?
                        .ok_or(SurveyError::Format("OBJ index"))?;
                    let t = at(parts.next(), m.uvs.len())?;
                    corners.push((v, t));
                }
                for k in 1..corners.len().saturating_sub(1) {
                    let c = [corners[0], corners[k], corners[k + 1]];
                    m.triangles.push(Triangle {
                        corners: c.map(|x| x.0),
                        uv: c.map(|x| x.1),
                    });
                }
            }
            _ => {}
        }
    }
    if m.triangles.is_empty() {
        return Err(SurveyError::Format("OBJ without faces"));
    }
    Ok(m)
}

/// The texture named by a material library (`map_Kd` of its first material).
#[must_use]
pub fn texture_name(mtl: &str) -> Option<String> {
    mtl.lines().find_map(|l| {
        let l = l.trim();
        l.strip_prefix("map_Kd")
            .map(|rest| rest.split_whitespace().last().unwrap_or("").to_owned())
            .filter(|s| !s.is_empty())
    })
}

/// A decoded texture, RGB, rows from the top.
#[derive(Debug, Clone, PartialEq)]
pub struct Texture {
    pub width: usize,
    pub height: usize,
    pub rgb: Vec<[u8; 3]>,
}

impl Texture {
    /// A PNG texture.
    ///
    /// # Errors
    /// [`SurveyError::Format`] when the PNG does not decode.
    pub fn png(bytes: &[u8]) -> Result<Self, SurveyError> {
        let bad = |_| SurveyError::Format("texture PNG");
        let mut dec = png::Decoder::new(std::io::Cursor::new(bytes));
        dec.set_transformations(png::Transformations::normalize_to_color8());
        let mut reader = dec.read_info().map_err(bad)?;
        let size = reader
            .output_buffer_size()
            .ok_or(SurveyError::Format("texture PNG"))?;
        let mut buf = vec![0u8; size];
        let info = reader.next_frame(&mut buf).map_err(bad)?;
        let step = match info.color_type {
            png::ColorType::Rgb => 3,
            png::ColorType::Rgba => 4,
            png::ColorType::Grayscale => 1,
            png::ColorType::GrayscaleAlpha => 2,
            png::ColorType::Indexed => return Err(SurveyError::Format("texture PNG")),
        };
        let (width, height) = (info.width as usize, info.height as usize);
        let rgb = buf[..width * height * step]
            .chunks_exact(step)
            .map(|p| {
                if step < 3 {
                    [p[0]; 3]
                } else {
                    [p[0], p[1], p[2]]
                }
            })
            .collect();
        Ok(Self { width, height, rgb })
    }

    /// The colour at texture coordinates `uv` (`v` up), nearest pixel, repeated.
    #[must_use]
    pub fn at(&self, uv: [f64; 2]) -> [u8; 3] {
        let wrap = |x: f64| x - x.floor();
        let c = ((wrap(uv[0]) * self.width as f64) as usize).min(self.width - 1);
        let r = (((1.0 - wrap(uv[1])) * self.height as f64) as usize).min(self.height - 1);
        self.rgb[r * self.width + c]
    }
}

/// Where the model stands: turned by `turn_deg` (counter-clockwise seen from above) about
/// its origin, the origin at LV95 `(east_m, north_m)` and its `z = 0` at `base_m`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    pub turn_deg: f64,
    pub east_m: f64,
    pub north_m: f64,
    pub base_m: f64,
    /// Share of the model's roof that lies on the surface model.
    pub score: f64,
    /// Mean gap between the two roofs (gaps over 0.3 m count as 0.3 m) [m].
    pub spread_m: f64,
}

impl Placement {
    /// A model point in LV95 and altitude.
    #[must_use]
    pub fn place(&self, p: [f64; 3]) -> [f64; 3] {
        let (s, c) = self.turn_deg.to_radians().sin_cos();
        [
            self.east_m + p[0] * c - p[1] * s,
            self.north_m + p[0] * s + p[1] * c,
            self.base_m + p[2],
        ]
    }
}

/// The model's plan extent once placed `[west, south, east, north]`.
#[must_use]
pub fn extent(m: &Model, pl: &Placement) -> [f64; 4] {
    let mut w = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    for p in &m.points {
        let q = pl.place(*p);
        w = [
            w[0].min(q[0]),
            w[1].min(q[1]),
            w[2].max(q[0]),
            w[3].max(q[1]),
        ];
    }
    w
}

/// The model's top surface on a grid of `cell` over `window` (LV95), with the texture's
/// colours (grey without texture): the highest triangle over each cell centre.
#[must_use]
pub fn raster(
    m: &Model,
    pl: &Placement,
    texture: Option<&Texture>,
    window: [f64; 4],
    cell: f64,
) -> Surface {
    let [w, s, e, n] = window;
    let mut grid = Grid::new(w, s, e, n, cell);
    let mut rgb = vec![[0u8; 3]; grid.cols * grid.rows];
    let placed: Vec<[f64; 3]> = m.points.iter().map(|p| pl.place(*p)).collect();
    for t in &m.triangles {
        let [a, b, c] = t.corners.map(|i| placed[i]);
        let det = (b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1]);
        if det.abs() < 1e-9 {
            continue;
        }
        let lo = |k: usize| a[k].min(b[k]).min(c[k]);
        let hi = |k: usize| a[k].max(b[k]).max(c[k]);
        let c0 = ((lo(0) - grid.west) / cell).floor().max(0.0) as usize;
        let c1 = (((hi(0) - grid.west) / cell).ceil().max(0.0) as usize).min(grid.cols);
        let r0 = ((grid.north - hi(1)) / cell).floor().max(0.0) as usize;
        let r1 = (((grid.north - lo(1)) / cell).ceil().max(0.0) as usize).min(grid.rows);
        for r in r0..r1 {
            for col in c0..c1 {
                let x = grid.west + (col as f64 + 0.5) * cell;
                let y = grid.north - (r as f64 + 0.5) * cell;
                let l1 = ((b[1] - c[1]) * (x - c[0]) + (c[0] - b[0]) * (y - c[1])) / det;
                let l2 = ((c[1] - a[1]) * (x - c[0]) + (a[0] - c[0]) * (y - c[1])) / det;
                let l3 = 1.0 - l1 - l2;
                if l1 < -1e-9 || l2 < -1e-9 || l3 < -1e-9 {
                    continue;
                }
                let z = l1 * a[2] + l2 * b[2] + l3 * c[2];
                let i = r * grid.cols + col;
                let old = grid.alt[i];
                if old.is_finite() && f64::from(old) >= z {
                    continue;
                }
                grid.alt[i] = z as f32;
                rgb[i] = match (texture, t.uv) {
                    (Some(tex), [Some(ua), Some(ub), Some(uc)]) => {
                        let (ua, ub, uc) = (m.uvs[ua], m.uvs[ub], m.uvs[uc]);
                        tex.at([
                            l1 * ua[0] + l2 * ub[0] + l3 * uc[0],
                            l1 * ua[1] + l2 * ub[1] + l3 * uc[1],
                        ])
                    }
                    _ => [160, 160, 160],
                };
            }
        }
    }
    Surface { grid, rgb }
}

/// Two triangles are on one face when their normals are within this angle [°]...
const SAME_PLANE_DEG: f64 = 2.0;
/// ...and each one's corners within this distance of the other's plane [m].
const SAME_PLANE_M: f64 = 0.03;
/// A face is part of the roof when its points lie this close to the top surface [m].
const ON_TOP_M: f64 = 0.05;

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn find(parent: &mut [usize], i: usize) -> usize {
    let mut r = i;
    while parent[r] != r {
        r = parent[r];
    }
    let mut j = i;
    while parent[j] != r {
        let next = parent[j];
        parent[j] = r;
        j = next;
    }
    r
}

/// Twice the signed plan area of a ring.
fn ring_area2(p: &[[f64; 2]]) -> f64 {
    (0..p.len())
        .map(|i| {
            let (a, b) = (p[i], p[(i + 1) % p.len()]);
            a[0] * b[1] - b[0] * a[1]
        })
        .sum()
}

/// The roof faces of the placed model (LV95), as the roof survey gives them: one per flat
/// piece of the model that faces up and is seen from above on `top` (its [`raster`]), its
/// exact outline, tilt and orientation. Walls, the underside and pieces hidden under others
/// are left out, as are faces under [`MIN_FACE_M2`].
#[must_use]
pub fn faces(m: &Model, pl: &Placement, top: &Grid) -> Vec<SurveyFace> {
    let placed: Vec<[f64; 3]> = m.points.iter().map(|p| pl.place(*p)).collect();
    // Corners at the same place are one corner (the OBJ repeats them along texture seams).
    let key = |p: [f64; 3]| {
        [
            (p[0] * 1000.0).round() as i64,
            (p[1] * 1000.0).round() as i64,
            (p[2] * 1000.0).round() as i64,
        ]
    };
    let mut ids: BTreeMap<[i64; 3], usize> = BTreeMap::new();
    let corner: Vec<usize> = placed
        .iter()
        .map(|p| {
            let n = ids.len();
            *ids.entry(key(*p)).or_insert(n)
        })
        .collect();
    // Triangles facing up, with their unit normal.
    let tris: Vec<([usize; 3], [f64; 3], f64)> = m
        .triangles
        .iter()
        .filter_map(|t| {
            let [a, b, c] = t.corners.map(|i| placed[i]);
            let n = cross(sub(b, a), sub(c, a));
            let len = dot(n, n).sqrt();
            if len < 1e-9 {
                return None;
            }
            let n = n.map(|x| x / len);
            (n[2] > 0.0).then_some((t.corners, n, len / 2.0))
        })
        .collect();
    // Neighbours across an edge on the same plane are one face.
    let mut parent: Vec<usize> = (0..tris.len()).collect();
    let mut by_edge: BTreeMap<(usize, usize), Vec<usize>> = BTreeMap::new();
    for (k, (c, _, _)) in tris.iter().enumerate() {
        for i in 0..3 {
            let (a, b) = (corner[c[i]], corner[c[(i + 1) % 3]]);
            by_edge.entry((a.min(b), a.max(b))).or_default().push(k);
        }
    }
    let cos_max = SAME_PLANE_DEG.to_radians().cos();
    for list in by_edge.values() {
        for (x, &i) in list.iter().enumerate() {
            for &j in &list[x + 1..] {
                let (ci, ni, _) = tris[i];
                let (cj, nj, _) = tris[j];
                let off = |c: [usize; 3], n: [f64; 3], from: [usize; 3]| {
                    let d = dot(n, placed[from[0]]);
                    c.iter()
                        .map(|&q| (dot(n, placed[q]) - d).abs())
                        .fold(0.0f64, f64::max)
                };
                if dot(ni, nj) >= cos_max
                    && off(cj, ni, ci) <= SAME_PLANE_M
                    && off(ci, nj, cj) <= SAME_PLANE_M
                {
                    let (ri, rj) = (find(&mut parent, i), find(&mut parent, j));
                    parent[ri] = rj;
                }
            }
        }
    }
    let mut groups: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for k in 0..tris.len() {
        let r = find(&mut parent, k);
        groups.entry(r).or_default().push(k);
    }
    let mut out = Vec::new();
    let mut keys: Vec<usize> = groups.keys().copied().collect();
    keys.sort_unstable();
    for g in keys {
        let members = &groups[&g];
        let area: f64 = members.iter().map(|&k| tris[k].2).sum();
        if area < MIN_FACE_M2 {
            continue;
        }
        let mut n = [0.0; 3];
        for &k in members {
            for (s, x) in n.iter_mut().zip(tris[k].1) {
                *s += x * tris[k].2;
            }
        }
        let len = dot(n, n).sqrt();
        let n = n.map(|x| x / len);
        // Seen from above: the triangles' centres on the top surface.
        let seen = members
            .iter()
            .filter(|&&k| {
                let c = tris[k].0.map(|i| placed[i]);
                let mid = [0, 1, 2].map(|i| (c[0][i] + c[1][i] + c[2][i]) / 3.0);
                top.at(mid[0], mid[1])
                    .is_some_and(|z| (z - mid[2]).abs() <= ON_TOP_M + n[2].recip() * top.cell)
            })
            .count();
        if seen * 2 < members.len() {
            continue;
        }
        // Outline: the edges that belong to one triangle of the face, chained.
        let mut count: BTreeMap<(usize, usize), (usize, usize, u32)> = BTreeMap::new();
        for &k in members {
            let c = tris[k].0;
            for i in 0..3 {
                let (a, b) = (c[i], c[(i + 1) % 3]);
                let (ka, kb) = (corner[a], corner[b]);
                let e = count.entry((ka.min(kb), ka.max(kb))).or_insert((a, b, 0));
                e.2 += 1;
            }
        }
        let mut next: BTreeMap<usize, (usize, usize)> = BTreeMap::new();
        for &(a, b, k) in count.values() {
            if k == 1 {
                next.insert(corner[a], (corner[b], b));
            }
        }
        let first_of = |c: usize| placed[corner.iter().position(|&x| x == c).unwrap_or(0)];
        let mut rings: Vec<Vec<[f64; 2]>> = Vec::new();
        let mut left = next.clone();
        while let Some(&start) = left.keys().min() {
            let mut ring = Vec::new();
            let mut at = start;
            while let Some((to, _)) = left.remove(&at) {
                let p = first_of(at);
                ring.push([p[0], p[1]]);
                at = to;
                if at == start {
                    break;
                }
            }
            if ring.len() >= 3 {
                rings.push(ring);
            }
        }
        let Some(mut ring) = rings
            .into_iter()
            .max_by(|a, b| ring_area2(a).abs().total_cmp(&ring_area2(b).abs()))
        else {
            continue;
        };
        if ring_area2(&ring) < 0.0 {
            ring.reverse();
        }
        let ring = drop_straight(ring);
        if ring.len() < 3 {
            continue;
        }
        let tilt = n[2].clamp(-1.0, 1.0).acos().to_degrees();
        let azimuth = if tilt < 0.5 {
            180.0
        } else {
            n[0].atan2(n[1]).to_degrees().rem_euclid(360.0)
        };
        out.push(SurveyFace {
            building_id: 0,
            outline: ring,
            tilt_deg: tilt,
            azimuth_deg: azimuth,
            area_m2: area,
        });
    }
    out.sort_by(|a, b| b.area_m2.total_cmp(&a.area_m2));
    out
}

/// The ring without its corners on a straight line (within 1 cm).
fn drop_straight(ring: Vec<[f64; 2]>) -> Vec<[f64; 2]> {
    let mut r = ring;
    loop {
        let n = r.len();
        if n <= 3 {
            return r;
        }
        let bent = (0..n).find(|&i| {
            let (a, b, c) = (r[(i + n - 1) % n], r[i], r[(i + 1) % n]);
            let ac = [c[0] - a[0], c[1] - a[1]];
            let len = ac[0].hypot(ac[1]);
            len > 0.0 && ((b[0] - a[0]) * ac[1] - (b[1] - a[1]) * ac[0]).abs() / len < 0.01
        });
        match bent {
            Some(i) => {
                r.remove(i);
            }
            None => return r,
        }
    }
}

/// Least share of the model's roof that must lie on the surface model.
pub const MIN_SCORE: f64 = 0.5;
/// A model point lies on the surface model within this height [m].
const ON_SURFACE_M: f64 = 0.3;

/// The model's top surface every `every` m in its own frame `[x, y, z]`.
fn samples(m: &Model, every: f64) -> Vec<[f64; 3]> {
    let id = Placement {
        turn_deg: 0.0,
        east_m: 0.0,
        north_m: 0.0,
        base_m: 0.0,
        score: 0.0,
        spread_m: 0.0,
    };
    let w = extent(m, &id);
    let s = raster(m, &id, None, [w[0], w[1], w[2], w[3]], every);
    let g = &s.grid;
    let mut out = Vec::new();
    for r in 0..g.rows {
        for c in 0..g.cols {
            let z = g.alt[r * g.cols + c];
            if z.is_finite() {
                out.push([
                    g.west + (c as f64 + 0.5) * every,
                    g.north - (r as f64 + 0.5) * every,
                    f64::from(z),
                ]);
            }
        }
    }
    out
}

/// Share of `pts` on `dsm` with the model turned by `turn` [rad] and its origin at `origin`,
/// the model's base altitude and the typical gap.
fn fit(
    pts: &[[f64; 3]],
    dsm: &Grid,
    turn: f64,
    origin: [f64; 2],
    gaps: &mut Vec<f64>,
) -> Option<(f64, f64, f64)> {
    let (s, c) = turn.sin_cos();
    gaps.clear();
    for p in pts {
        let e = origin[0] + p[0] * c - p[1] * s;
        let n = origin[1] + p[0] * s + p[1] * c;
        if let Some(z) = between(dsm, e, n) {
            gaps.push(z - p[2]);
        }
    }
    if gaps.len() * 2 < pts.len() {
        return None;
    }
    let mid = gaps.len() / 2;
    let base = *gaps.select_nth_unstable_by(mid, f64::total_cmp).1;
    let mut on = 0usize;
    let mut sum = 0.0;
    for g in gaps.iter() {
        let d = (g - base).abs();
        if d <= ON_SURFACE_M {
            on += 1;
        }
        sum += d.min(ON_SURFACE_M);
    }
    Some((on as f64 / pts.len() as f64, base, sum / gaps.len() as f64))
}

/// The altitude at LV95 `(e, n)` between the cell centres around it (bilinear), if the four
/// are known.
fn between(g: &Grid, e: f64, n: f64) -> Option<f64> {
    let x = (e - g.west) / g.cell - 0.5;
    let y = (g.north - n) / g.cell - 0.5;
    if x < 0.0 || y < 0.0 {
        return None;
    }
    let (c, r) = (x.floor() as usize, y.floor() as usize);
    if c + 1 >= g.cols || r + 1 >= g.rows {
        return None;
    }
    let (fx, fy) = (x - c as f64, y - r as f64);
    let v = |r: usize, c: usize| f64::from(g.alt[r * g.cols + c]);
    let z = (v(r, c) * (1.0 - fx) + v(r, c + 1) * fx) * (1.0 - fy)
        + (v(r + 1, c) * (1.0 - fx) + v(r + 1, c + 1) * fx) * fy;
    z.is_finite().then_some(z)
}

/// The placement that lines the model up with the surface model `dsm` (LV95), its origin
/// within `reach_m` of `at`; `None` when no placement puts [`MIN_SCORE`] of the roof on it.
/// Every turn is tried; between turns that fit as well, the smaller turn wins (providers
/// export north up).
#[must_use]
pub fn register(m: &Model, dsm: &Grid, at: [f64; 2], reach_m: f64) -> Option<Placement> {
    let mut gaps = Vec::new();
    let coarse = samples(m, 1.0);
    let fine = samples(m, 0.25);
    if coarse.len() < 10 {
        return None;
    }
    // One best shift per turn, every 3°, shifts every 0.5 m.
    let steps = (reach_m / 0.5).round() as i32;
    let mut per_turn: Vec<(f64, f64, [f64; 2])> = Vec::new();
    for k in 0..120 {
        let turn = f64::from(k) * 3.0;
        let mut best = (-1.0, [0.0, 0.0]);
        for i in -steps..=steps {
            for j in -steps..=steps {
                let o = [at[0] + f64::from(i) * 0.5, at[1] + f64::from(j) * 0.5];
                if let Some((sc, _, _)) = fit(&coarse, dsm, turn.to_radians(), o, &mut gaps) {
                    if sc > best.0 {
                        best = (sc, o);
                    }
                }
            }
        }
        per_turn.push((best.0, turn, best.1));
    }
    per_turn.sort_by(|a, b| b.0.total_cmp(&a.0));
    // The best few turns, refined.
    let mut tried: Vec<f64> = Vec::new();
    let mut best: Option<Placement> = None;
    for &(_, turn0, o0) in &per_turn {
        if tried.len() == 4 {
            break;
        }
        if tried.iter().any(|t| {
            (t - turn0)
                .rem_euclid(360.0)
                .min((turn0 - t).rem_euclid(360.0))
                < 10.0
        }) {
            continue;
        }
        tried.push(turn0);
        let mut cur = (turn0, o0);
        for (dt, nt, ds, ns) in [(0.5, 6, 0.1, 6), (0.1, 5, 0.025, 4)] {
            let mut top = (-1.0, cur);
            for a in -nt..=nt {
                let turn = cur.0 + f64::from(a) * dt;
                for i in -ns..=ns {
                    for j in -ns..=ns {
                        let o = [cur.1[0] + f64::from(i) * ds, cur.1[1] + f64::from(j) * ds];
                        if let Some((sc, _, sp)) = fit(&fine, dsm, turn.to_radians(), o, &mut gaps)
                        {
                            // The share on the surface, then the tighter fit.
                            let sc = sc - sp;
                            if sc > top.0 {
                                top = (sc, (turn, o));
                            }
                        }
                    }
                }
            }
            cur = top.1;
        }
        let (turn, o) = cur;
        let Some((score, base, spread)) = fit(&fine, dsm, turn.to_radians(), o, &mut gaps) else {
            continue;
        };
        let turn = turn.rem_euclid(360.0);
        let p = Placement {
            turn_deg: if turn > 180.0 { turn - 360.0 } else { turn },
            east_m: o[0],
            north_m: o[1],
            base_m: base,
            score,
            spread_m: spread,
        };
        let better = best.is_none_or(|b| {
            p.score > b.score + 0.02
                || (p.score > b.score - 0.02 && p.turn_deg.abs() < b.turn_deg.abs())
        });
        if better {
            best = Some(p);
        }
    }
    best.filter(|p| p.score >= MIN_SCORE)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A gable roof 10 × 8 m, ridge along x at 3 m over eaves at 1 m, as a provider
    /// exports it (`y` up, north = −z), with two walls under it.
    fn gable() -> String {
        "mtllib roof.mtl\n\
         v -5 1 4\nv 5 1 4\nv 5 3 0\nv -5 3 0\nv -5 1 -4\nv 5 1 -4\n\
         v -5 0 4\nv 5 0 4\n\
         vt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\n\
         f 1/1 2/2 3/3 4/4\nf 4 3 6 5\nf 7 8 2 1\n"
            .to_owned()
    }

    #[test]
    fn reads_a_model_z_up() {
        let m = read_obj(&gable()).unwrap();
        assert_eq!(m.points.len(), 8);
        assert_eq!(m.triangles.len(), 6);
        assert_eq!(m.points[0], [-5.0, -4.0, 1.0]);
        assert_eq!(m.libraries, ["roof.mtl"]);
        assert_eq!(
            texture_name("newmtl M\nmap_Kd 114707_u1_v1_diffuse.png\n").as_deref(),
            Some("114707_u1_v1_diffuse.png")
        );
    }

    fn at(turn: f64) -> Placement {
        Placement {
            turn_deg: turn,
            east_m: 2_600_000.0,
            north_m: 1_200_000.0,
            base_m: 500.0,
            score: 1.0,
            spread_m: 0.0,
        }
    }

    #[test]
    fn finds_the_faces_of_the_roof() {
        let m = read_obj(&gable()).unwrap();
        let pl = at(30.0);
        let w = extent(&m, &pl);
        let top = raster(
            &m,
            &pl,
            None,
            [w[0] - 1.0, w[1] - 1.0, w[2] + 1.0, w[3] + 1.0],
            0.1,
        );
        let f = faces(&m, &pl, &top.grid);
        assert_eq!(f.len(), 2, "{f:?}");
        let tilt = 2.0f64.atan2(4.0).to_degrees();
        for face in &f {
            assert!((face.tilt_deg - tilt).abs() < 0.01);
            assert!((face.area_m2 - 10.0 * 20.0f64.sqrt()).abs() < 0.01);
            assert_eq!(face.outline.len(), 4);
        }
        // South face turned 30° counter-clockwise: it faces 150°.
        let mut az: Vec<f64> = f.iter().map(|x| x.azimuth_deg).collect();
        az.sort_by(f64::total_cmp);
        assert!(
            (az[0] - 150.0).abs() < 0.01 && (az[1] - 330.0).abs() < 0.01,
            "{az:?}"
        );
    }

    #[test]
    fn registers_the_model_on_the_surface() {
        let m = read_obj(&gable()).unwrap();
        // The surface model: the roof turned 20°, 3 m east and 2 m south of the address,
        // on flat ground at 500 m.
        let truth = Placement {
            east_m: 2_600_003.0,
            north_m: 1_199_998.0,
            ..at(20.0)
        };
        let (e, n) = (2_600_000.0, 1_200_000.0);
        let mut dsm = raster(
            &m,
            &truth,
            None,
            [e - 20.0, n - 20.0, e + 20.0, n + 20.0],
            0.5,
        )
        .grid;
        for z in &mut dsm.alt {
            if !z.is_finite() {
                *z = 500.0;
            }
        }
        let p = register(&m, &dsm, [e, n], 8.0).unwrap();
        // A gable roof is the same turned half a turn: the smaller turn wins.
        assert!((p.turn_deg - 20.0).abs() < 0.5, "{p:?}");
        assert!((p.east_m - truth.east_m).abs() < 0.15, "{p:?}");
        assert!((p.north_m - truth.north_m).abs() < 0.15, "{p:?}");
        assert!((p.base_m - 500.0).abs() < 0.1, "{p:?}");
        assert!(p.score > 0.9, "{p:?}");
    }
}
