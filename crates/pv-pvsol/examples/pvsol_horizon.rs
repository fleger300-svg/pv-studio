//! The far horizon computed from swissALTI3D against PV*SOL's, on the corpus.
//!
//! - `list <dir>`: one line per project with a location: index, LV95 east and north, mean
//!   module height above the building's ground, and PV*SOL's horizon (points, highest
//!   elevation, its share of the irradiation).
//! - `compare <dir> <cache>`: for every project whose profiles are in
//!   `<cache>/<east>_<north>/` (LV95, whole metres)
//!   (`<azimuth>-n.json` and `<azimuth>-f.json`, `profile.json` answers along
//!   `pv_weather::horizon::rays`), the two horizons over the sun's side (60°–300°) and the
//!   horizon loss simulated with each.
//!
//! `ROW=shading` compares the whole shading loss (horizon and near) instead of the horizon
//! loss alone.
//!
//! Usage: `cargo run -p pv-pvsol --release --example pvsol_horizon -- list <dir>`.

use std::path::{Path, PathBuf};

use pv_model::{Horizon, Project};
use pv_weather::horizon::{horizon, parse_profile, rays};

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            walk(&p, out);
        } else if p
            .extension()
            .is_some_and(|x| x.eq_ignore_ascii_case("pvprj"))
        {
            out.push(p);
        }
    }
}

/// Mean height of the active modules above their building's ground [m] (as the app does).
fn module_height_m(p: &Project) -> f64 {
    let heights: Vec<f64> = p
        .modules
        .iter()
        .filter(|m| m.state == pv_model::ModuleState::Active)
        .filter_map(|m| {
            let (_, f) = p.module_context(m)?;
            let ground = p
                .buildings
                .iter()
                .find(|b| b.id == f.building_id)
                .map_or(0.0, |b| b.origin[2]);
            Some(f.uv_to_world(m.u, m.v)[2] - ground)
        })
        .filter(|h| h.is_finite())
        .collect();
    if heights.is_empty() {
        0.0
    } else {
        (heights.iter().sum::<f64>() / heights.len() as f64).max(0.0)
    }
}

fn horizon_row(file: &pv_pvsol::PvsolFile, project: &Project) -> Option<(f64, f64)> {
    let c = pv_pvsol::compare(file, project)?;
    c.rows
        .iter()
        .find(|r| r.key == std::env::var("ROW").as_deref().unwrap_or("horizonShading"))
        .map(|r| (r.pvsol, r.pvstudio))
}

/// Elevations every 5° over the sun's side.
fn sun_side(h: &Horizon) -> Vec<f64> {
    (12..=60).map(|k| h.elevation(f64::from(k) * 5.0)).collect()
}

fn main() {
    let mut args = std::env::args().skip(1);
    let mode = args.next().expect("list | compare");
    let dir = args.next().expect("directory");
    let cache = args.next();
    let mut files = Vec::new();
    walk(Path::new(&dir), &mut files);
    files.sort();
    let mut sum = (0usize, 0.0, 0.0, 0.0);
    for (i, f) in files.iter().enumerate() {
        let Ok(file) = pv_pvsol::read(&std::fs::read(f).expect("read")) else {
            continue;
        };
        let Ok(out) = pv_pvsol::import(&file, "x") else {
            continue;
        };
        let mut project = out.project;
        let Some(loc) = project.site.location.clone() else {
            continue;
        };
        let theirs = project.site.horizon.clone();
        let height = module_height_m(&project);
        if mode == "list" {
            let (n, max) = theirs.as_ref().map_or((0, 0.0), |h| {
                (
                    h.points.len(),
                    h.points.iter().map(|p| p[1]).fold(0.0, f64::max),
                )
            });
            let booked = horizon_row(&file, &project).map_or(f64::NAN, |r| r.0);
            println!(
                "{i}\t{:.1}\t{:.1}\t{height:.1}\t{n}\t{max:.1}\t{booked:.2}",
                loc.east_m, loc.north_m
            );
            continue;
        }
        let key = format!("{:.0}_{:.0}", loc.east_m, loc.north_m);
        let dir = Path::new(cache.as_deref().expect("cache")).join(key);
        if !dir.is_dir() {
            continue;
        }
        let mut profiles = Vec::new();
        for ray in rays() {
            let part = if ray.from_m == 0.0 { "n" } else { "f" };
            let name = format!("{}-{part}.json", ray.azimuth_deg);
            let json = std::fs::read_to_string(dir.join(name)).unwrap_or_default();
            profiles.push((ray, parse_profile(&json)));
        }
        let Some(ground) = profiles.first().and_then(|(_, p)| p.first()).map(|p| p.1) else {
            println!("{i:3} no profile");
            continue;
        };
        let Some(ours) = horizon(ground + height, &profiles) else {
            continue;
        };
        let (booked, with_theirs) = horizon_row(&file, &project).unwrap_or((f64::NAN, f64::NAN));
        project.site.horizon = Some(ours.clone());
        let with_ours = horizon_row(&file, &project).map_or(f64::NAN, |r| r.1);
        let a = sun_side(&ours);
        let b = theirs.as_ref().map_or(vec![0.0; a.len()], sun_side);
        let n = a.len() as f64;
        let bias = a.iter().zip(&b).map(|(x, y)| x - y).sum::<f64>() / n;
        let mad = a.iter().zip(&b).map(|(x, y)| (x - y).abs()).sum::<f64>() / n;
        let max = |v: &[f64]| v.iter().copied().fold(0.0, f64::max);
        println!(
            "{i:3} ground {ground:6.0} m + {height:4.1} m | sun side max PV*SOL {:4.1}° ours {:4.1}° | mean |diff| {mad:4.1}° bias {bias:+4.1}° | horizon loss PV*SOL {booked:5.2} % | PV Studio with theirs {with_theirs:5.2} % with ours {with_ours:5.2} %",
            max(&b),
            max(&a)
        );
        if std::env::var("DETAIL").is_ok() {
            // Azimuth: PV*SOL / ours, every 15°.
            let row: Vec<String> = (8..=20)
                .map(|k| {
                    let az = f64::from(k) * 15.0;
                    let t = theirs.as_ref().map_or(0.0, |h| h.elevation(az));
                    format!("{az:.0}:{t:.0}/{:.0}", ours.elevation(az))
                })
                .collect();
            println!("      {}", row.join(" "));
        }
        // (Projects without PV*SOL's results or horizon are left out of the means.)
        if booked.is_finite() && theirs.is_some() {
            sum.0 += 1;
            sum.1 += mad;
            sum.2 += with_ours - booked;
            sum.3 += with_theirs - booked;
        }
    }
    if sum.0 > 0 {
        let n = sum.0 as f64;
        println!(
            "{} projects | mean |diff| {:.2}° | horizon loss minus PV*SOL's: with ours {:+.2} pt, with theirs {:+.2} pt",
            sum.0,
            sum.1 / n,
            sum.2 / n,
            sum.3 / n
        );
    }
}
