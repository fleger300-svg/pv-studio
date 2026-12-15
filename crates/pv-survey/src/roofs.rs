//! A building of the project from swisstopo's open data: its roof faces from the Federal
//! Office of Energy's roof survey (« Sonnendach » / « Toits solaires »,
//! `ch.bfe.solarenergie-eignung-daecher`: outline, tilt and orientation of every face), their
//! height from the surface model (swissSURFACE3D) and the foot of the walls from the terrain
//! model (swissALTI3D).
//!
//! - **Faces**: each face's plane has the survey's tilt and orientation; its height is the
//!   median over the surface-model cells inside the outline (chimneys, dormers and
//!   overhanging trees do not move it). Faces smaller than [`MIN_FACE_M2`] are left out.
//! - **Building**: footprint = outline of the faces seen from above ([`crate::outline`]:
//!   L-shapes kept, courtyards filled); ground = low percentile of the terrain under it;
//!   eave = lowest face corner, ridge = highest.

use pv_geo::{convex_hull, min_area_rect, Vec2};
use pv_model::{
    Building, BuildingId, GeoLocation, RoofEdgeKind, RoofFace, RoofFaceId, RoofFrame, RoofKind,
    RoofOutlineSpec,
};

use crate::{Grid, SurveyError};

/// The roof survey's layer.
pub const LAYER: &str = "ch.bfe.solarenergie-eignung-daecher";
/// Faces smaller than this (sloped area) are left out [m²].
pub const MIN_FACE_M2: f64 = 2.0;
/// Below this tilt a face is flat [°].
const FLAT_DEG: f64 = 5.0;
/// Margin of the surveyed grids around the faces [m].
pub const MARGIN_M: f64 = 10.0;

/// One face of the roof survey (LV95).
#[derive(Debug, Clone, PartialEq)]
pub struct SurveyFace {
    pub building_id: i64,
    /// Outer ring, LV95 `[east, north]` [m], without the closing vertex.
    pub outline: Vec<[f64; 2]>,
    pub tilt_deg: f64,
    /// Compass direction the downslope side faces (0 = north, 90 = east) [°].
    pub azimuth_deg: f64,
    /// Sloped area [m²].
    pub area_m2: f64,
}

/// The faces of the survey's answer (`identify` or `find`, GeoJSON geometry).
#[must_use]
pub fn parse_faces(json: &str) -> Vec<SurveyFace> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(json) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for f in v["results"].as_array().into_iter().flatten() {
        let p = if f["properties"].is_object() {
            &f["properties"]
        } else {
            &f["attributes"]
        };
        let (Some(id), Some(tilt), Some(orient)) = (
            p["building_id"].as_i64(),
            p["neigung"].as_f64(),
            p["ausrichtung"].as_f64(),
        ) else {
            continue;
        };
        let g = &f["geometry"];
        // The first polygon's outer ring.
        let ring = match g["type"].as_str() {
            Some("MultiPolygon") => &g["coordinates"][0][0],
            Some("Polygon") => &g["coordinates"][0],
            _ => continue,
        };
        let mut outline: Vec<[f64; 2]> = ring
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|q| Some([q[0].as_f64()?, q[1].as_f64()?]))
            .collect();
        if outline.len() > 1 && outline.first() == outline.last() {
            outline.pop();
        }
        if outline.len() < 3 {
            continue;
        }
        out.push(SurveyFace {
            building_id: id,
            outline,
            tilt_deg: tilt,
            // The survey's orientation: 0 = south, −90 = east, 90 = west.
            azimuth_deg: (180.0 + orient).rem_euclid(360.0),
            area_m2: p["flaeche"].as_f64().unwrap_or(0.0),
        });
    }
    out
}

/// The building of the survey's face nearest to LV95 `p` (inside one: that one), within
/// `max_m`.
#[must_use]
pub fn nearest_building(faces: &[SurveyFace], p: [f64; 2], max_m: f64) -> Option<i64> {
    let dist = |f: &SurveyFace| {
        if inside(&f.outline, p) {
            return 0.0;
        }
        let n = f.outline.len();
        (0..n)
            .map(|i| {
                let (a, b) = (f.outline[i], f.outline[(i + 1) % n]);
                let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                let l2 = dx * dx + dy * dy;
                let t = if l2 > 0.0 {
                    (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l2).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                (p[0] - a[0] - t * dx).hypot(p[1] - a[1] - t * dy)
            })
            .fold(f64::INFINITY, f64::min)
    };
    faces
        .iter()
        .map(|f| (dist(f), f.building_id))
        .filter(|(d, _)| *d <= max_m)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|x| x.1)
}

/// The faces' bounding box with [`MARGIN_M`], LV95 `[west, south, east, north]` on the
/// 0.5 m grid; `None` without faces.
#[must_use]
pub fn window(faces: &[SurveyFace]) -> Option<[f64; 4]> {
    let pts = faces.iter().flat_map(|f| f.outline.iter());
    let (mut w, mut s, mut e, mut n) = (
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    );
    for p in pts {
        w = w.min(p[0]);
        s = s.min(p[1]);
        e = e.max(p[0]);
        n = n.max(p[1]);
    }
    if !w.is_finite() {
        return None;
    }
    let lo = |x: f64| ((x - MARGIN_M) / crate::CELL_M).floor() * crate::CELL_M;
    let hi = |x: f64| ((x + MARGIN_M) / crate::CELL_M).ceil() * crate::CELL_M;
    Some([lo(w), lo(s), hi(e), hi(n)])
}

fn inside(poly: &[[f64; 2]], p: [f64; 2]) -> bool {
    let mut c = false;
    let mut j = poly.len() - 1;
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[j]);
        if (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0]
        {
            c = !c;
        }
        j = i;
    }
    c
}

fn signed_area(poly: &[[f64; 2]]) -> f64 {
    let n = poly.len();
    (0..n)
        .map(|i| {
            let (a, b) = (poly[i], poly[(i + 1) % n]);
            a[0] * b[1] - b[0] * a[1]
        })
        .sum::<f64>()
        / 2.0
}

fn percentile(mut v: Vec<f64>, p: f64) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(f64::total_cmp);
    Some(v[((v.len() - 1) as f64 * p).round() as usize])
}

/// Values of `grid` at the cell centres inside `poly` (LV95).
fn cells_inside(grid: &Grid, poly: &[[f64; 2]]) -> Vec<([f64; 2], f64)> {
    let mut out = Vec::new();
    for r in 0..grid.rows {
        let y = grid.north - (r as f64 + 0.5) * grid.cell;
        for c in 0..grid.cols {
            let x = grid.west + (c as f64 + 0.5) * grid.cell;
            let v = grid.alt[r * grid.cols + c];
            if v.is_finite() && inside(poly, [x, y]) {
                out.push(([x, y], f64::from(v)));
            }
        }
    }
    out
}

/// A face's plane: altitude at LV95 `p` [m a.s.l.].
struct Plane {
    tilt: f64,
    down: [f64; 2],
    z0: f64,
}

impl Plane {
    fn at(&self, p: [f64; 2]) -> f64 {
        self.z0 - self.tilt.to_radians().tan() * (p[0] * self.down[0] + p[1] * self.down[1])
    }
}

/// Edge kinds of a face's outline in its `(u, v)` frame: horizontal edges at the bottom
/// are eaves, at the top ridges, sloped edges verges; a flat face has parapets.
fn edge_kinds(uv: &[[f64; 2]], height: f64, flat: bool) -> Vec<RoofEdgeKind> {
    let n = uv.len();
    (0..n)
        .map(|i| {
            if flat {
                return RoofEdgeKind::Parapet;
            }
            let (a, b) = (uv[i], uv[(i + 1) % n]);
            let (du, dv) = (b[0] - a[0], b[1] - a[1]);
            if dv.abs() > 0.2 * du.abs().max(1e-9) {
                RoofEdgeKind::Verge
            } else if (a[1] + b[1]) / 2.0 < height / 2.0 {
                RoofEdgeKind::Eave
            } else {
                RoofEdgeKind::Ridge
            }
        })
        .collect()
}

/// The building and its faces in the project frame (ENU around `loc`, `z` from
/// `loc.altitude_m`), from the survey's `faces` of one building, the surface model `dsm` and
/// the terrain model `dtm` over [`window`].
///
/// # Errors
/// [`SurveyError::NoBuilding`] when no face is large enough; [`SurveyError::NoData`] when
/// the models do not cover the faces.
pub fn building(
    faces: &[SurveyFace],
    dsm: &Grid,
    dtm: &Grid,
    loc: &GeoLocation,
    name: &str,
) -> Result<(Building, Vec<RoofFace>), SurveyError> {
    let kept: Vec<&SurveyFace> = faces
        .iter()
        .filter(|f| f.area_m2 >= MIN_FACE_M2 && f.tilt_deg < 89.0)
        .collect();
    if kept.is_empty() {
        return Err(SurveyError::NoBuilding);
    }
    // Planes from the surface model.
    let mut planes = Vec::with_capacity(kept.len());
    for f in &kept {
        let (sa, ca) = f.azimuth_deg.to_radians().sin_cos();
        let down = [sa, ca];
        let slope = f.tilt_deg.to_radians().tan();
        let offsets: Vec<f64> = cells_inside(dsm, &f.outline)
            .into_iter()
            .map(|(p, z)| z + slope * (p[0] * down[0] + p[1] * down[1]))
            .collect();
        let z0 = percentile(offsets, 0.5).ok_or(SurveyError::NoData)?;
        planes.push(Plane {
            tilt: f.tilt_deg,
            down,
            z0,
        });
    }
    // Footprint: the outline of the faces seen from above (their hull if it fails),
    // relative to the centre of its enclosing rectangle.
    let all: Vec<Vec2> = kept
        .iter()
        .flat_map(|f| f.outline.iter())
        .map(|p| Vec2::new(p[0] - loc.east_m, p[1] - loc.north_m))
        .collect();
    let hull = convex_hull(&all);
    if hull.len() < 3 {
        return Err(SurveyError::NoBuilding);
    }
    let rect = min_area_rect(&hull).ok_or(SurveyError::NoBuilding)?;
    let centre = rect.centre;
    let local = |p: [f64; 2]| [p[0] - loc.east_m - centre.u, p[1] - loc.north_m - centre.v];
    let traced = crate::outline::union_outline(
        &kept
            .iter()
            .map(|f| f.outline.iter().map(|&p| local(p)).collect())
            .collect::<Vec<_>>(),
    )
    .filter(|o| pv_model::roof::validate_footprint(o).is_ok());
    let mut footprint: Vec<[f64; 2]> = traced.unwrap_or_else(|| {
        hull.iter()
            .map(|p| [p.u - centre.u, p.v - centre.v])
            .collect()
    });
    if signed_area(&footprint) < 0.0 {
        footprint.reverse();
    }
    let hull_lv95: Vec<[f64; 2]> = footprint
        .iter()
        .map(|p| [p[0] + centre.u + loc.east_m, p[1] + centre.v + loc.north_m])
        .collect();
    let ground_alt = percentile(
        cells_inside(dtm, &hull_lv95)
            .into_iter()
            .map(|(_, z)| z)
            .collect(),
        0.1,
    )
    .ok_or(SurveyError::NoData)?;
    let ground = ground_alt - loc.altitude_m;
    let b_id = BuildingId::new();

    let mut out_faces = Vec::with_capacity(kept.len());
    let (mut low, mut high) = (f64::INFINITY, f64::NEG_INFINITY);
    for (f, plane) in kept.iter().zip(&planes) {
        let world: Vec<[f64; 3]> = f
            .outline
            .iter()
            .map(|&p| {
                [
                    p[0] - loc.east_m,
                    p[1] - loc.north_m,
                    plane.at(p) - loc.altitude_m,
                ]
            })
            .collect();
        for w in &world {
            low = low.min(w[2]);
            high = high.max(w[2]);
        }
        let flat = f.tilt_deg < FLAT_DEG;
        let frame0 = RoofFrame::new([0.0; 3], f.tilt_deg, f.azimuth_deg);
        let local: Vec<(f64, f64, f64)> = world.iter().map(|&w| frame0.to_local(w)).collect();
        let umin = local.iter().map(|l| l.0).fold(f64::INFINITY, f64::min);
        let vmin = local.iter().map(|l| l.1).fold(f64::INFINITY, f64::min);
        let umax = local.iter().map(|l| l.0).fold(f64::NEG_INFINITY, f64::max);
        let vmax = local.iter().map(|l| l.1).fold(f64::NEG_INFINITY, f64::max);
        let w0 = local.iter().map(|l| l.2).sum::<f64>() / local.len() as f64;
        let mut uv: Vec<[f64; 2]> = local.iter().map(|l| [l.0 - umin, l.1 - vmin]).collect();
        if signed_area(&uv) < 0.0 {
            uv.reverse();
        }
        let (width, height) = (umax - umin, vmax - vmin);
        if !(width > 0.1 && height > 0.1) {
            continue;
        }
        let kinds = edge_kinds(&uv, height, flat);
        out_faces.push(RoofFace {
            id: RoofFaceId::new(),
            building_id: b_id,
            name: String::new(),
            origin: frame0.to_world(umin, vmin, w0),
            tilt_deg: f.tilt_deg,
            azimuth_deg: f.azimuth_deg,
            width_m: width,
            height_m: height,
            outline: Some(RoofOutlineSpec {
                lifeline: None,
                vertices_uv: uv,
                edge_kinds: kinds,
                obstacles: Vec::new(),
            }),
            support_grid: None,
            covering: None,
        });
    }
    if out_faces.is_empty() {
        return Err(SurveyError::NoBuilding);
    }
    // Faces named by compass, numbered when several share one.
    let names: Vec<String> = out_faces
        .iter()
        .map(|f| {
            let tilt = if f.tilt_deg < FLAT_DEG {
                0.0
            } else {
                f.tilt_deg
            };
            pv_roof::faces::compass_name(tilt, f.azimuth_deg)
        })
        .collect();
    for (i, f) in out_faces.iter_mut().enumerate() {
        let same = names.iter().filter(|n| **n == names[i]).count();
        let k = names[..i].iter().filter(|n| **n == names[i]).count();
        f.name = if same > 1 {
            format!("{} {}", names[i], k + 1)
        } else {
            names[i].clone()
        };
    }
    let sloped = out_faces.iter().filter(|f| f.tilt_deg >= FLAT_DEG).count();
    let roof_kind = match sloped {
        0 => RoofKind::Flat,
        1 => RoofKind::Monopitch,
        2 | 3 => RoofKind::Gable,
        _ => RoofKind::Hipped,
    };
    let eave = (low - ground).max(0.5);
    let building = Building {
        id: b_id,
        name: name.to_owned(),
        origin: [centre.u, centre.v, ground],
        footprint,
        size_m: {
            let (a, b) = (rect.half_u.max(rect.half_v), rect.half_u.min(rect.half_v));
            [(a * 2.0).max(0.1), (b * 2.0).max(0.1)]
        },
        eave_height_m: eave,
        ridge_height_m: (high - ground).max(eave),
        roof_kind,
        roof: None,
        site: None,
    };
    Ok((building, out_faces))
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIND: &str = include_str!("../tests/data/sonnendach_find.json");

    #[test]
    fn reads_the_faces_of_a_building() {
        let f = parse_faces(FIND);
        assert_eq!(f.len(), 4);
        assert!(f.iter().all(|x| x.building_id == 1_815_496));
        // South face 11° west of south, north face 8° east of north.
        assert!((f[0].azimuth_deg - 191.0).abs() < 1e-9 && (f[0].tilt_deg - 44.0).abs() < 1e-9);
        assert!((f[1].azimuth_deg - 8.0).abs() < 1e-9);
        assert_eq!(f[0].outline.len(), 5);
        assert_eq!(
            nearest_building(&f, [2_600_460.0, 1_199_680.0], 5.0),
            Some(1_815_496)
        );
        assert_eq!(
            nearest_building(&f, [2_600_470.0, 1_199_680.0], 5.0),
            Some(1_815_496)
        );
        assert_eq!(nearest_building(&f, [2_600_490.0, 1_199_680.0], 5.0), None);
    }

    /// A gable roof 12 × 10 m, ridge east–west at 30° on a 6 m eave, ground at 500 m.
    #[test]
    fn builds_the_faces_on_the_surface_model() {
        let loc = GeoLocation {
            label: "x".into(),
            lat_deg: 46.9,
            lon_deg: 7.4,
            east_m: 2_600_000.0,
            north_m: 1_200_000.0,
            altitude_m: 501.0,
        };
        let (e0, n0) = (2_600_000.0, 1_200_000.0);
        let face = |south: bool| SurveyFace {
            building_id: 1,
            outline: if south {
                vec![
                    [e0 - 6.0, n0 - 5.0],
                    [e0 + 6.0, n0 - 5.0],
                    [e0 + 6.0, n0],
                    [e0 - 6.0, n0],
                ]
            } else {
                vec![
                    [e0 - 6.0, n0],
                    [e0 + 6.0, n0],
                    [e0 + 6.0, n0 + 5.0],
                    [e0 - 6.0, n0 + 5.0],
                ]
            },
            tilt_deg: 30.0,
            azimuth_deg: if south { 180.0 } else { 0.0 },
            area_m2: 69.0,
        };
        let faces = vec![face(true), face(false)];
        let [w, s, e, n] = window(&faces).unwrap();
        let mut dsm = Grid::new(w, s, e, n, 0.5);
        let mut dtm = Grid::new(w, s, e, n, 0.5);
        let t = 30f64.to_radians().tan();
        for r in 0..dsm.rows {
            for c in 0..dsm.cols {
                let x = dsm.west + (c as f64 + 0.5) * 0.5 - e0;
                let y = dsm.north - (r as f64 + 0.5) * 0.5 - n0;
                let roof = x.abs() < 6.0 && y.abs() < 5.0;
                let z = if roof {
                    506.0 + t * (5.0 - y.abs())
                } else {
                    500.0
                };
                // A chimney on the south face.
                let z = if roof && (1.0..2.0).contains(&x) && (-3.0..-2.0).contains(&y) {
                    z + 1.5
                } else {
                    z
                };
                dsm.alt[r * dsm.cols + c] = z as f32;
                dtm.alt[r * dtm.cols + c] = 500.0;
            }
        }
        let (b, f) = building(&faces, &dsm, &dtm, &loc, "Maison").unwrap();
        assert_eq!(b.roof_kind, RoofKind::Gable);
        assert!((b.origin[2] + 1.0).abs() < 1e-6, "ground {}", b.origin[2]);
        assert!(
            (b.eave_height_m - 6.0).abs() < 0.2,
            "eave {}",
            b.eave_height_m
        );
        assert!((b.ridge_height_m - (6.0 + 5.0 * t)).abs() < 0.2);
        assert!((b.size_m[0] - 12.0).abs() < 1e-6 && (b.size_m[1] - 10.0).abs() < 1e-6);
        assert_eq!(f.len(), 2);
        let south = f
            .iter()
            .find(|x| (x.azimuth_deg - 180.0).abs() < 1e-9)
            .unwrap();
        assert!((south.width_m - 12.0).abs() < 1e-6);
        assert!((south.height_m - 5.0 / 30f64.to_radians().cos()).abs() < 1e-6);
        // Eave at the bottom of the face, 6 m above the ground.
        let eave = south.uv_to_world(6.0, 0.0);
        assert!(
            (eave[1] + 5.0).abs() < 1e-6 && (eave[2] - 5.0).abs() < 0.2,
            "{eave:?}"
        );
        assert_eq!(south.name, "South");
        let kinds = &south.outline.as_ref().unwrap().edge_kinds;
        assert!(kinds.contains(&RoofEdgeKind::Eave) && kinds.contains(&RoofEdgeKind::Ridge));
    }
}
