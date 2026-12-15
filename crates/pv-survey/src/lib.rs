//! 3-D survey of a Swiss site (M9): the surroundings of the project (neighbouring buildings,
//! trees, terrain) from swisstopo's digital surface model **swissSURFACE3D Raster** (0.5 m
//! cells, open data), as the project's [`Surroundings`] for the shading of the modules.
//!
//! The network is the caller's business: [`cog`] says which byte ranges of which tile to
//! fetch, this crate turns them into the project's surroundings, with the project's own
//! buildings cut out (the project's geometry replaces them), as for a PV*SOL import
//! ([`pv_pvsol::heightmap`]).

pub mod cog;
pub mod drone;
pub mod glb;
pub mod mesh;
pub mod obstacles;
pub mod outline;
pub mod ply;
pub mod refine;
pub mod register;
pub mod roofs;
pub mod segment;
pub mod stac;

pub use cog::{Cog, Grid};

use pv_model::{ModuleState, Project, Surroundings};
use pv_pvsol::geometry::MapSection;
use pv_pvsol::heightmap::{self, HeightMap, Level};

/// Half the side of the surveyed square around the project [m] (PV*SOL's map section is
/// 200 m wide too; the far horizon covers the rest).
pub const HALF_SIDE_M: f64 = 100.0;
/// Cell size of the survey [m] (swissSURFACE3D Raster's own).
pub const CELL_M: f64 = 0.5;
/// Margin cut out around the project's own buildings [m] (PV*SOL's default `AddDist`).
pub const CUT_MARGIN_M: f64 = 1.0;
/// Least share of the square the survey must cover.
const MIN_COVERAGE: f64 = 0.5;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum SurveyError {
    /// The file is shorter than this many bytes.
    #[error("truncated: {0} bytes needed")]
    Truncated(usize),
    #[error("unsupported raster: {0}")]
    Format(&'static str),
    /// Nothing to place the survey around: no building and no module.
    #[error("no building")]
    NoBuilding,
    /// The survey does not cover the site (outside Switzerland).
    #[error("no data")]
    NoData,
}

/// What the survey is cut and levelled around.
#[derive(Debug, Clone, PartialEq)]
struct Anchor {
    /// Module centres `[east, north, up]` and their face's tilt, or the buildings' centres
    /// at eave height without modules.
    seeds: Vec<[f64; 4]>,
    footprints: Vec<Vec<[f64; 2]>>,
    /// Foot of the buildings in the project frame [m].
    ground_m: f64,
}

fn anchor(p: &Project) -> Option<Anchor> {
    let footprints: Vec<Vec<[f64; 2]>> = p
        .buildings
        .iter()
        .map(|b| {
            b.footprint
                .iter()
                .map(|q| [b.origin[0] + q[0], b.origin[1] + q[1]])
                .collect()
        })
        .collect();
    let mut seeds: Vec<[f64; 4]> = p
        .modules
        .iter()
        .filter(|m| m.state == ModuleState::Active)
        .filter_map(|m| {
            let (_, f) = p.module_context(m)?;
            let w = f.uv_to_world(m.u, m.v);
            Some([w[0], w[1], w[2], f.tilt_deg])
        })
        .collect();
    if seeds.is_empty() {
        seeds = p
            .buildings
            .iter()
            .zip(&footprints)
            .filter(|(_, f)| !f.is_empty())
            .map(|(b, f)| {
                let n = f.len() as f64;
                let e = f.iter().map(|q| q[0]).sum::<f64>() / n;
                let no = f.iter().map(|q| q[1]).sum::<f64>() / n;
                [e, no, b.origin[2] + b.eave_height_m, 0.0]
            })
            .collect();
    }
    if seeds.is_empty() {
        return None;
    }
    let ground_m = p
        .buildings
        .iter()
        .map(|b| b.origin[2])
        .fold(f64::INFINITY, f64::min);
    Some(Anchor {
        seeds,
        footprints,
        ground_m: if ground_m.is_finite() { ground_m } else { 0.0 },
    })
}

/// The square to survey, in LV95 `[west, south, east, north]` [m]: [`HALF_SIDE_M`] around
/// the centre of the modules (or of the buildings), on the 0.5 m grid.
///
/// # Errors
/// [`SurveyError::NoBuilding`] without a location, a building or a module.
pub fn window(p: &Project) -> Result<[f64; 4], SurveyError> {
    let loc = p.site.location.as_ref().ok_or(SurveyError::NoBuilding)?;
    let a = anchor(p).ok_or(SurveyError::NoBuilding)?;
    let n = a.seeds.len() as f64;
    let e = loc.east_m + a.seeds.iter().map(|s| s[0]).sum::<f64>() / n;
    let no = loc.north_m + a.seeds.iter().map(|s| s[1]).sum::<f64>() / n;
    let snap = |x: f64| (x / CELL_M).round() * CELL_M;
    Ok([
        snap(e - HALF_SIDE_M),
        snap(no - HALF_SIDE_M),
        snap(e + HALF_SIDE_M),
        snap(no + HALF_SIDE_M),
    ])
}

/// The surveyed `grid` (absolute altitudes, LV95) as the project's surroundings: the
/// project's buildings cut out, the ground around them at their foot.
///
/// # Errors
/// [`SurveyError::NoBuilding`] as [`window`]; [`SurveyError::NoData`] when the grid covers
/// less than half the square or not the buildings.
pub fn surroundings(grid: &Grid, p: &Project, source: &str) -> Result<Surroundings, SurveyError> {
    surroundings_at(grid, p, source, None)
}

/// [`surroundings`] with the project's `z = 0` at altitude `zero_m` when given (a PV*SOL
/// scene, levelled on its own surface model by [`register::register`]), on the ground
/// around the buildings otherwise.
///
/// # Errors
/// As [`surroundings`].
pub fn surroundings_at(
    grid: &Grid,
    p: &Project,
    source: &str,
    zero_m: Option<f64>,
) -> Result<Surroundings, SurveyError> {
    let loc = p.site.location.as_ref().ok_or(SurveyError::NoBuilding)?;
    let a = anchor(p).ok_or(SurveyError::NoBuilding)?;
    if grid.coverage() < MIN_COVERAGE {
        return Err(SurveyError::NoData);
    }
    let known = grid.alt.iter().copied().filter(|v| v.is_finite());
    let base = known.clone().fold(f32::INFINITY, f32::min);
    let top = known.fold(f32::NEG_INFINITY, f32::max);
    if !base.is_finite() {
        return Err(SurveyError::NoData);
    }
    let base = f64::from(base).floor();
    if f64::from(top) - base > 650.0 {
        return Err(SurveyError::Format("height range"));
    }
    // No data (rare inside Switzerland): the lowest ground of the square, casts no shadow.
    let cm = grid
        .alt
        .iter()
        .map(|&v| {
            if v.is_finite() {
                ((f64::from(v) - base) * 100.0).round().clamp(0.0, 65_535.0) as u16
            } else {
                0
            }
        })
        .collect();
    let h = HeightMap {
        cols: grid.cols,
        rows: grid.rows,
        base_m: base,
        cm,
    };
    let depth = grid.rows as f64 * grid.cell;
    let map = MapSection {
        corner: [grid.west - loc.east_m, grid.north - depth - loc.north_m],
        width_m: grid.cols as f64 * grid.cell,
        depth_m: depth,
        rotation_deg: 180.0,
    };
    heightmap::surroundings_with(
        &h,
        &map,
        &a.seeds,
        &a.footprints,
        a.ground_m,
        CUT_MARGIN_M,
        zero_m.map_or(Level::Ring, Level::Altitude),
        source,
    )
    .ok_or(SurveyError::NoData)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pv_model::GeoLocation;

    fn located() -> Project {
        let mut p = pv_model::Project::empty("t");
        p.site.location = Some(GeoLocation {
            label: "x".into(),
            lat_deg: 46.5,
            lon_deg: 6.6,
            east_m: 2_600_000.0,
            north_m: 1_200_000.0,
            altitude_m: 500.0,
        });
        p
    }

    #[test]
    fn needs_a_building() {
        assert_eq!(window(&located()), Err(SurveyError::NoBuilding));
    }

    /// A 10 × 10 m house (8 m) at the origin on a slope, and a 20 m tower 30 m east.
    #[test]
    fn cuts_out_the_house_and_levels_on_its_foot() {
        let mut p = located();
        p.buildings.push(pv_model::Building {
            id: pv_model::BuildingId::new(),
            name: "house".into(),
            origin: [0.0, 0.0, 0.0],
            footprint: pv_model::rectangle_footprint([10.0, 10.0]),
            size_m: [10.0, 10.0],
            eave_height_m: 8.0,
            ridge_height_m: 8.0,
            roof_kind: pv_model::RoofKind::Flat,
            roof: None,
            site: None,
        });
        let [w, s, e, n] = window(&p).unwrap();
        assert!((e - w - 200.0).abs() < 1e-9 && (n - s - 200.0).abs() < 1e-9);
        let mut g = Grid::new(w, s, e, n, CELL_M);
        for r in 0..g.rows {
            for c in 0..g.cols {
                let x = g.west + (c as f64 + 0.5) * CELL_M - 2_600_000.0;
                let y = g.north - (r as f64 + 0.5) * CELL_M - 1_200_000.0;
                // Ground at 498 m rising 2 % northwards.
                let mut z = 498.0 + 0.02 * y;
                if x.abs() < 5.0 && y.abs() < 5.0 {
                    z += 8.0;
                }
                if (28.0..36.0).contains(&x) && y.abs() < 4.0 {
                    z += 20.0;
                }
                g.alt[r * g.cols + c] = z as f32;
            }
        }
        let s = surroundings(&g, &p, "swisstopo").unwrap();
        assert_eq!(s.source, "swisstopo");
        // The house is cut out, the tower stands 20 m above the foot, the ground ~0.
        assert_eq!(s.height_at(0.0, 0.0), None);
        let tower = s.height_at(32.0, 0.0).unwrap();
        assert!((tower - 20.0).abs() < 0.6, "tower {tower}");
        let ground = s.height_at(-50.0, 0.0).unwrap();
        assert!(ground.abs() < 0.6, "ground {ground}");
    }

    #[test]
    fn refuses_a_grid_without_data() {
        let mut p = located();
        p.buildings.push(pv_model::Building {
            id: pv_model::BuildingId::new(),
            name: "house".into(),
            origin: [0.0, 0.0, 0.0],
            footprint: pv_model::rectangle_footprint([10.0, 10.0]),
            size_m: [10.0, 10.0],
            eave_height_m: 8.0,
            ridge_height_m: 8.0,
            roof_kind: pv_model::RoofKind::Flat,
            roof: None,
            site: None,
        });
        let [w, s, e, n] = window(&p).unwrap();
        let g = Grid::new(w, s, e, n, CELL_M);
        assert_eq!(surroundings(&g, &p, "x"), Err(SurveyError::NoData));
    }
}
