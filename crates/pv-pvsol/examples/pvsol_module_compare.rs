//! Shading module by module: PV Studio against PV*SOL's own 3-D shading analysis (decoded
//! from the archive and booked on PV Studio's irradiance, so that both are the same quantity:
//! the share of each module's plane-of-array irradiation lost to near shading). PV*SOL's
//! per-module files leave its far horizon out; its balance books it apart.
//!
//! Usage: `cargo run -p pv-pvsol --release --example pvsol_module_compare -- <dir | file>`.
//! A directory: one line per project and a summary. A file: the modules, most different
//! first (`TOP=n`, default 30).

use std::path::{Path, PathBuf};

use pv_solar::module_shading::{external_module_shading, module_shading, ShadingMap};

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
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

struct Row {
    name: String,
    modules: usize,
    /// PV*SOL's booked 3-D module shading (share of its energy balance) [%].
    booked: f64,
    /// PV*SOL's per-module shading on our irradiance, irradiance-weighted mean [%].
    theirs: f64,
    theirs_diffuse_pct: f64,
    ours: f64,
    /// Pearson correlation of the per-module totals.
    r: f64,
    /// Mean absolute per-module gap [pt].
    mae: f64,
    /// Share of the modules within 2 pt.
    within: f64,
}

struct Pair {
    file: pv_pvsol::PvsolFile,
    out: pv_pvsol::ImportOutcome,
}

fn load(path: &Path) -> Option<Pair> {
    let file = pv_pvsol::read(&std::fs::read(path).ok()?).ok()?;
    file.module_shading.as_ref()?;
    let mut out = pv_pvsol::import(&file, "x").ok()?;
    // Diagnosis: the surroundings moved by `DX`, `DY`, `DZ` metres (east, north, up).
    let env_m = |k: &str| {
        std::env::var(k)
            .ok()
            .and_then(|v| v.parse::<f64>().ok())
            .unwrap_or(0.0)
    };
    if let Some(s) = out.project.site.surroundings.as_mut() {
        s.origin_east_m += env_m("DX");
        s.origin_north_m += env_m("DY");
        let dz = (env_m("DZ") * 100.0).round() as i32;
        s.heights_cm
            .iter_mut()
            .filter(|c| **c != pv_model::Surroundings::CUT)
            .for_each(|c| *c += dz);
    }
    // Diagnosis: another reading of PV*SOL's boxes (`BOX` = centre | fx | fz | fxz): the
    // `Position` as the box's centre, or its sides going the other way along local x / z.
    if let Ok(mode) = std::env::var("BOX") {
        for ob in &mut out.project.site.objects {
            let o = &mut ob.outline;
            if o.len() != 4 || ((o[2][0] - o[0][0]).hypot(o[2][1] - o[0][1])) > 6.0 {
                continue;
            }
            let v1 = [o[1][0] - o[0][0], o[1][1] - o[0][1]];
            let v3 = [o[3][0] - o[0][0], o[3][1] - o[0][1]];
            let (a, b) = match mode.as_str() {
                "centre" => (0.5, 0.5),
                "fx" => (1.0, 0.0),
                "fz" => (0.0, 1.0),
                "fxz" => (1.0, 1.0),
                _ => (0.0, 0.0),
            };
            for q in o.iter_mut() {
                q[0] -= a * v1[0] + b * v3[0];
                q[1] -= a * v1[1] + b * v3[1];
            }
        }
    }
    if std::env::var("FILL_PITCH").is_ok() {
        // Diagnosis: the tilted row modules stretched across the slope until their footprint
        // fills the row pitch (rows touching), as PV*SOL's row shading seems to assume.
        for a in &mut out.project.arrays {
            let Some(pitch) = a.layout.row_pitch_m else {
                continue;
            };
            if a.tilt_on_roof_deg.abs() < 1e-6 || a.grid.rows < 2 {
                continue;
            }
            let c = a.tilt_on_roof_deg.to_radians().cos();
            let slant = match a.orientation {
                pv_model::Orientation::Landscape => &mut a.module_width_m,
                pv_model::Orientation::Portrait => &mut a.module_length_m,
            };
            if pitch / c > *slant && pitch / c < 2.0 * *slant {
                *slant = pitch / c;
            }
        }
    }
    if let Ok(name) = std::env::var("DUMP_OBJECT") {
        for ob in out
            .project
            .site
            .objects
            .iter()
            .filter(|o| o.name.contains(&name))
        {
            println!("object {ob:?}");
        }
    }
    if let Ok(name) = std::env::var("NO_OBJECT") {
        // Diagnosis: PV Studio without the shading objects whose name contains `NO_OBJECT`.
        out.project.site.objects.retain(|o| !o.name.contains(&name));
    }
    if std::env::var("NO_SURROUNDINGS").is_ok() {
        // Diagnosis: PV Studio without the height map's surroundings (keeps the flag that
        // the project had them).
        if let Some(s) = out.project.site.surroundings.as_mut() {
            s.heights_cm
                .iter_mut()
                .for_each(|c| *c = pv_model::Surroundings::CUT);
        }
    }
    Some(Pair { file, out })
}

fn maps(pair: &Pair) -> Option<(ShadingMap, ShadingMap, f64)> {
    let p = &pair.out.project;
    let att = pv_pvsol::shading::attach(&pair.file, &pair.out)?;
    if att.matched() != p.modules.len() || p.site.surroundings.is_none() {
        return None;
    }
    let albedo = pv_solar::SimulationAssumptions::default().albedo;
    let ours = module_shading(p, albedo).ok()?;
    let theirs = external_module_shading(p, albedo, &att).ok()?;
    let diffuse = pair.file.module_shading.as_ref()?;
    let mean_diffuse = diffuse
        .diffuse_pct
        .iter()
        .map(|&x| f64::from(x))
        .sum::<f64>()
        / diffuse.modules as f64;
    Some((ours, theirs, mean_diffuse))
}

fn booked(file: &pv_pvsol::PvsolFile) -> Option<f64> {
    let r = file.results.as_ref()?;
    Some(-100.0 * r.pv.module_shading / r.pv.nominal.max(1e-9))
}

/// Near shading [%]: PV*SOL's per-module files leave its far horizon out (booked apart).
fn total(m: &pv_solar::module_shading::ModuleShading) -> f64 {
    m.near * 100.0
}

fn row(path: &Path) -> Option<Row> {
    let pair = load(path)?;
    let (ours, theirs, theirs_diffuse_pct) = maps(&pair)?;
    let xs: Vec<f64> = ours.modules.iter().map(total).collect();
    let ys: Vec<f64> = theirs.modules.iter().map(total).collect();
    let n = xs.len() as f64;
    let (mx, my) = (xs.iter().sum::<f64>() / n, ys.iter().sum::<f64>() / n);
    let cov: f64 = xs.iter().zip(&ys).map(|(x, y)| (x - mx) * (y - my)).sum();
    let vx: f64 = xs.iter().map(|x| (x - mx).powi(2)).sum();
    let vy: f64 = ys.iter().map(|y| (y - my).powi(2)).sum();
    let gaps: Vec<f64> = xs.iter().zip(&ys).map(|(x, y)| (x - y).abs()).collect();
    Some(Row {
        name: path.file_name()?.to_string_lossy().into_owned(),
        modules: xs.len(),
        booked: booked(&pair.file).unwrap_or(f64::NAN),
        theirs: theirs.near * 100.0,
        theirs_diffuse_pct,
        ours: ours.near * 100.0,
        r: if vx > 1e-12 && vy > 1e-12 {
            cov / (vx * vy).sqrt()
        } else {
            f64::NAN
        },
        mae: gaps.iter().sum::<f64>() / n,
        within: gaps.iter().filter(|g| **g <= 2.0).count() as f64 / n,
    })
}

fn one(path: &Path) {
    let pair = load(path).expect("no PV*SOL shading in the file");
    let (ours, theirs, diffuse) = maps(&pair).expect("modules not matched");
    println!(
        "{} modules | PV*SOL booked {:.2} % | PV*SOL per module {:.2} % (horizon {:.2}, mean diffuse masked {diffuse:.1} %) | PV Studio {:.2} % (horizon {:.2})",
        ours.modules.len(),
        booked(&pair.file).unwrap_or(f64::NAN),
        (theirs.horizon + theirs.near) * 100.0,
        theirs.horizon * 100.0,
        (ours.horizon + ours.near) * 100.0,
        ours.horizon * 100.0
    );
    if let Some(r) = pair.file.results.as_ref() {
        let i = &r.irradiance;
        let poa = i.global_horizontal + i.tilt_gain + i.ground_reflection;
        println!(
            "PV*SOL balance: horizon {:.2} % of the irradiation, 3-D module shading {:.2} % of the energy",
            -i.horizon_shading / poa * 100.0,
            -r.pv.module_shading / r.pv.nominal * 100.0
        );
    }
    let p = &pair.out.project;
    let att = pv_pvsol::shading::attach(&pair.file, &pair.out).unwrap();
    let data = pair.file.module_shading.as_ref().unwrap();
    // Per array: mean near shading, both sides, and the module-level correlation inside.
    for (k, arr) in p.arrays.iter().enumerate() {
        let pairs: Vec<(f64, f64)> = ours
            .modules
            .iter()
            .zip(&theirs.modules)
            .filter(|(o, _)| p.modules[o.module_id.0 as usize].array_id == arr.id)
            .map(|(o, t)| (total(o), total(t)))
            .collect();
        if pairs.is_empty() {
            continue;
        }
        let n = pairs.len() as f64;
        let (mx, my) = pairs
            .iter()
            .fold((0.0, 0.0), |s, q| (s.0 + q.0 / n, s.1 + q.1 / n));
        let cov: f64 = pairs.iter().map(|q| (q.0 - mx) * (q.1 - my)).sum();
        let vx: f64 = pairs.iter().map(|q| (q.0 - mx).powi(2)).sum();
        let vy: f64 = pairs.iter().map(|q| (q.1 - my).powi(2)).sum();
        println!(
            "  array {k:2}: {:4} modules | PV Studio {mx:5.1} | PV*SOL {my:5.1} | r {:5.2}",
            pairs.len(),
            cov / (vx * vy).sqrt()
        );
    }
    // One module (`MODULE=id`, else the least shaded for PV Studio): the beam shading of both
    // by sun elevation and side.
    let chosen: Option<u32> = std::env::var("MODULE").ok().and_then(|m| m.parse().ok());
    let pick = ours
        .modules
        .iter()
        .find(|m| Some(m.module_id.0) == chosen)
        .or_else(|| {
            ours.modules
                .iter()
                .min_by(|a, b| total(a).total_cmp(&total(b)))
        });
    if let Some(o) = pick {
        let k = att.index_of(o.module_id).unwrap();
        let pm = &p.modules[o.module_id.0 as usize];
        let mut shade = pv_solar::shade::ShadeModel::new(p);
        let mi = shade
            .module_index(pv_model::ModuleRef {
                array: pm.array_id,
                row: pm.row,
                col: pm.col,
            })
            .unwrap();
        let w = p.site.weather.as_ref().unwrap();
        let (lat, lon) = p
            .site
            .location
            .as_ref()
            .map_or((w.lat_deg, w.lon_deg), |l| (l.lat_deg, l.lon_deg));
        // [elevation band][east, south, west, north]: (hours, PV*SOL shaded %, ours %).
        let mut bands = [[(0u32, 0.0f64, 0.0f64); 4]; 4];
        // Skyline per 10° of azimuth: the highest sun elevation still mostly shaded (≥ 50 %)
        // and the lowest mostly lit, for PV*SOL and for PV Studio.
        let mut sky = [[f64::NAN; 4]; 36];
        let fmax = |a: f64, b: f64| if a.is_nan() { b } else { a.max(b) };
        let fmin = |a: f64, b: f64| if a.is_nan() { b } else { a.min(b) };
        // `DAY=n` (1–365): that day hour by hour, PV*SOL's three substrings beside ours.
        let day_shown: Option<usize> = std::env::var("DAY").ok().and_then(|d| d.parse().ok());
        for h in 0..8759usize {
            let thirds = data.direct(h + 1, k);
            if day_shown == Some(h / 24 + 1) {
                let sun =
                    pv_solar::sun::position(lat, lon, (h / 24) as u32 + 1, (h % 24) as f64 + 0.5);
                let el = 90.0 - sun.zenith_deg;
                let ours = if el > 0.0 {
                    let month = [31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334, 365]
                        .iter()
                        .position(|&end| h / 24 < end)
                        .unwrap_or(11);
                    let bin = pv_solar::shade::bin_of(sun.azimuth_deg, el);
                    100.0 * shade.module_beam_shade(pm.array_id, bin, month, mi)
                } else {
                    f64::NAN
                };
                println!(
                    "    {:02}h az {:5.1} el {:5.1} | PV*SOL {:?} | PV Studio {ours:5.1}",
                    h % 24,
                    sun.azimuth_deg,
                    el,
                    thirds
                );
            }
            if thirds.iter().any(|&x| x > 100) || w.ghi_w_m2[h] <= 0.0 {
                continue;
            }
            let sun = pv_solar::sun::position(lat, lon, (h / 24) as u32 + 1, (h % 24) as f64 + 0.5);
            let el = 90.0 - sun.zenith_deg;
            let b = match el {
                e if e < 5.0 => 0,
                e if e < 10.0 => 1,
                e if e < 20.0 => 2,
                _ => 3,
            };
            let side = (((sun.azimuth_deg - 45.0).rem_euclid(360.0)) / 90.0) as usize % 4;
            let s = &mut bands[b][side];
            s.0 += 1;
            s.1 += thirds.iter().map(|&x| f64::from(x)).sum::<f64>() / 3.0;
            if el > 0.0 {
                let bin = pv_solar::shade::bin_of(sun.azimuth_deg, el);
                let day = h / 24;
                let month = [31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334, 365]
                    .iter()
                    .position(|&end| day < end)
                    .unwrap_or(11);
                let us = shade.module_beam_shade(pm.array_id, bin, month, mi);
                s.2 += 100.0 * us;
                let them = thirds.iter().map(|&x| f64::from(x)).sum::<f64>() / 300.0;
                let a = ((sun.azimuth_deg.rem_euclid(360.0)) / 10.0) as usize % 36;
                let row = &mut sky[a];
                if them >= 0.5 {
                    row[0] = fmax(row[0], el);
                } else {
                    row[1] = fmin(row[1], el);
                }
                if us >= 0.5 {
                    row[2] = fmax(row[2], el);
                } else {
                    row[3] = fmin(row[3], el);
                }
            }
        }
        println!("    skyline (azimuth: PV*SOL shaded up to / lit from | PV Studio shaded up to / lit from) [°]");
        for (a, row) in sky.iter().enumerate() {
            if row.iter().all(|x| x.is_nan()) {
                continue;
            }
            println!(
                "      {:3}: {:5.1} / {:5.1} | {:5.1} / {:5.1}",
                a * 10,
                row[0],
                row[1],
                row[2],
                row[3]
            );
        }
        println!(
            "module {} (PV Studio {:.1} %, PV*SOL {:.1} %): beam shaded PV*SOL/PV Studio, mean % (hours) by sun elevation, E/S/W/N",
            o.module_id.0,
            total(o),
            theirs
                .modules
                .iter()
                .find(|t| t.module_id == o.module_id)
                .map_or(f64::NAN, total)
        );
        let m = &p.modules[o.module_id.0 as usize];
        if let Some((_, frame)) = p.module_context(m) {
            let c = frame.uv_to_world(m.u, m.v);
            println!(
                "    array {:?} | centre E {:.1} N {:.1} up {:.2}",
                p.arrays.iter().position(|a| a.id == m.array_id),
                c[0],
                c[1],
                c[2]
            );
        }
        for (b, name) in bands.iter().zip(["0–5°", "5–10°", "10–20°", ">20°"]) {
            println!(
                "    {name:>6}: {}",
                b.iter()
                    .map(|(n, s, us)| {
                        let n = f64::from((*n).max(1));
                        format!("{:5.1}/{:5.1} ({:4})", s / n, us / n, n)
                    })
                    .collect::<Vec<_>>()
                    .join("  ")
            );
        }
    }
    let mut both: Vec<_> = ours.modules.iter().zip(&theirs.modules).collect();
    both.sort_by(|a, b| {
        (total(b.0) - total(b.1))
            .abs()
            .total_cmp(&(total(a.0) - total(a.1)).abs())
    });
    let top = std::env::var("TOP")
        .ok()
        .and_then(|t| t.parse().ok())
        .unwrap_or(30);
    for (o, t) in both.into_iter().take(top) {
        let m = &p.modules[o.module_id.0 as usize];
        let k = att.index_of(o.module_id).unwrap();
        let face = p
            .arrays
            .iter()
            .position(|a| a.id == m.array_id)
            .unwrap_or(usize::MAX);
        println!(
            "  module {:4} array {face:2} row {:2} col {:2} | PV Studio {:5.1} (near {:5.1}) | PV*SOL {:5.1} (diffuse masked {:3} %) | gap {:+5.1}",
            o.module_id.0,
            m.row,
            m.col,
            total(o),
            o.near * 100.0,
            total(t),
            data.diffuse_pct[k],
            total(o) - total(t)
        );
        // Where it is, and the shading objects within 6 m.
        let Some((_, frame)) = p.module_context(m) else {
            continue;
        };
        let c = frame.uv_to_world(m.u, m.v);
        let mut near: Vec<(f64, String)> = p
            .site
            .objects
            .iter()
            .filter_map(|ob| {
                let n = ob.outline.len().max(1) as f64;
                let (x, y) = ob
                    .outline
                    .iter()
                    .fold((0.0, 0.0), |s, q| (s.0 + q[0] / n, s.1 + q[1] / n));
                let d = (x - c[0]).hypot(y - c[1]);
                let top = ob.outline.iter().map(|q| q[2]).fold(f64::MIN, f64::max) + ob.height_m;
                (d <= 6.0).then(|| {
                    (
                        d,
                        {
                            let ext = |k: usize, f: fn(f64, f64) -> f64, s: f64| {
                                ob.outline.iter().map(|q| q[k]).fold(s, f)
                            };
                            format!(
                                "{} at {d:.1} m {:.0}°, top {:+.2} m [E {:.1}..{:.1} N {:.1}..{:.1} base {:.2}]",
                                ob.name,
                                (x - c[0]).atan2(y - c[1]).to_degrees().rem_euclid(360.0),
                                top - c[2],
                                ext(0, f64::min, f64::MAX),
                                ext(0, f64::max, f64::MIN),
                                ext(1, f64::min, f64::MAX),
                                ext(1, f64::max, f64::MIN),
                                ext(2, f64::min, f64::MAX),
                            )
                        },
                    )
                })
            })
            .collect();
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        // The closest other module (overlapping row modules show here).
        if let Some((d, other, oc)) = p
            .modules
            .iter()
            .filter(|x| x.id != m.id)
            .filter_map(|x| {
                let (_, f) = p.module_context(x)?;
                let w = f.uv_to_world(x.u, x.v);
                Some(((w[0] - c[0]).hypot(w[1] - c[1]), x, w))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
        {
            near.insert(
                0,
                (
                    d,
                    format!(
                        "closest module {} (array {:?}) at {d:.2} m, {:+.2} m up",
                        other.id.0,
                        p.arrays.iter().position(|a| a.id == other.array_id),
                        oc[2] - c[2]
                    ),
                ),
            );
        }
        println!(
            "      centre E {:.1} N {:.1} up {:.2} | {}",
            c[0],
            c[1],
            c[2],
            near.into_iter().map(|x| x.1).collect::<Vec<_>>().join("; ")
        );
    }
}

fn main() {
    let arg = std::env::args().nth(1).expect("directory or file");
    let path = Path::new(&arg);
    if path.is_file() {
        one(path);
        return;
    }
    let mut files = Vec::new();
    walk(path, &mut files);
    let mut rows: Vec<Row> = std::thread::scope(|s| {
        let chunk = files.len().div_ceil(16).max(1);
        let handles: Vec<_> = files
            .chunks(chunk)
            .map(|part| s.spawn(move || part.iter().filter_map(|f| row(f)).collect::<Vec<_>>()))
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().unwrap())
            .collect()
    });
    rows.sort_by(|a, b| {
        (b.ours - b.theirs)
            .abs()
            .total_cmp(&(a.ours - a.theirs).abs())
    });
    println!(
        "{:>5} {:>7} {:>7} {:>7} {:>6} {:>6} {:>5} {:>5}  project",
        "mods", "booked", "PV*SOL", "ours", "diff%", "r", "MAE", "≤2pt"
    );
    for r in &rows {
        println!(
            "{:5} {:7.2} {:7.2} {:7.2} {:6.1} {:6.2} {:5.2} {:4.0}%  {}",
            r.modules,
            r.booked,
            r.theirs,
            r.ours,
            r.theirs_diffuse_pct,
            r.r,
            r.mae,
            r.within * 100.0,
            r.name
        );
    }
    let n = rows.len();
    if n == 0 {
        println!("no project with PV*SOL module shading");
        return;
    }
    let median = |mut v: Vec<f64>| {
        v.retain(|x| x.is_finite());
        v.sort_by(f64::total_cmp);
        v.get(v.len() / 2).copied().unwrap_or(f64::NAN)
    };
    let modules: usize = rows.iter().map(|r| r.modules).sum();
    let within: f64 = rows
        .iter()
        .map(|r| r.within * r.modules as f64)
        .sum::<f64>();
    println!(
        "\n{n} projects, {modules} modules | median gap (ours − PV*SOL) {:+.2} pt | median MAE {:.2} pt | median r {:.2} | modules within 2 pt {:.0} %",
        median(rows.iter().map(|r| r.ours - r.theirs).collect()),
        median(rows.iter().map(|r| r.mae).collect()),
        median(rows.iter().map(|r| r.r).collect()),
        within / modules as f64 * 100.0
    );
    println!(
        "PV*SOL per module − PV*SOL booked (irradiance vs energy share): median {:+.2} pt",
        median(rows.iter().map(|r| r.theirs - r.booked).collect())
    );
}
