//! Validation of the swisstopo survey on the PV*SOL corpus: for each imported project with
//! PV*SOL's surface model and a location, the near shading of the modules with PV*SOL's
//! surroundings and with the swissSURFACE3D survey, against PV*SOL's own figure.
//!
//! `cargo run -p pv-survey --release --example survey_vs_pvsol -- <corpus dir> <cache dir>`
//! (`LIST=1` for every project). Tiles are fetched with `curl` (range requests, cached).

use std::path::{Path, PathBuf};
use std::process::Command;

/// PV*SOL, ours on PV*SOL's surface model, ours on swisstopo's, source, file.
type Row = (f64, f64, f64, String, String);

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

fn curl(url: &str, range: Option<(u64, u64)>, file: &Path) -> Option<Vec<u8>> {
    if let Ok(b) = std::fs::read(file) {
        return Some(b);
    }
    let tmp = file.with_extension("part");
    let mut c = Command::new("curl");
    c.args(["-s", "-f", "-o"]).arg(&tmp);
    if let Some((s, e)) = range {
        c.arg("-r").arg(format!("{s}-{}", e - 1));
    }
    let ok = c.arg(url).status().ok()?.success();
    if !ok {
        return None;
    }
    std::fs::rename(&tmp, file).ok()?;
    std::fs::read(file).ok()
}

/// Reach of the registration search [m].
const REACH_M: f64 = 150.0;

fn grid(window: [f64; 4], cache: &Path) -> Option<(pv_survey::Grid, String)> {
    let [w, s, e, n] = window;
    let key = format!("stac_{w:.0}_{s:.0}_{e:.0}.json");
    let json = curl(
        &pv_survey::stac::query(pv_survey::stac::SURFACE, window),
        None,
        &cache.join(key),
    )?;
    let tiles = pv_survey::stac::pick(&String::from_utf8_lossy(&json), window);
    let mut grid = pv_survey::Grid::new(w, s, e, n, pv_survey::CELL_M);
    for t in &tiles {
        let head = curl(
            &t.href,
            Some((0, 65_536)),
            &cache.join(format!("{}.head", t.id)),
        )?;
        let cog = pv_survey::Cog::parse(&head).ok()?;
        for i in cog.tiles_in(w, s, e, n) {
            let r = cog.tile_range(i);
            let b = curl(&t.href, Some(r), &cache.join(format!("{}_{i}.bin", t.id)))?;
            cog.paint(i, &cog.decode_tile(&b).ok()?, &mut grid);
        }
    }
    let years: Vec<String> = tiles.iter().map(|t| t.year.to_string()).collect();
    Some((grid, years.join(",")))
}

/// The project placed where PV*SOL's surface model lines up with swisstopo's, its
/// registration, and the swisstopo surroundings there.
fn survey(
    p: &pv_model::Project,
    cache: &Path,
) -> Option<(
    pv_survey::register::Registration,
    pv_model::Surroundings,
    String,
)> {
    let [w, s, e, n] = pv_survey::window(p).ok()?;
    let (big, _) = grid([w - REACH_M, s - REACH_M, e + REACH_M, n + REACH_M], cache)?;
    let loc = p.site.location.clone()?;
    let reg = pv_survey::register::register(p.site.surroundings.as_ref()?, &big, &loc, REACH_M)?;
    let mut q = p.clone();
    if let Some(l) = q.site.location.as_mut() {
        l.east_m += reg.east_m;
        l.north_m += reg.north_m;
    }
    let (g, years) = grid(pv_survey::window(&q).ok()?, cache)?;
    let s = pv_survey::surroundings_at(&g, &q, &years, Some(reg.zero_m)).ok()?;
    Some((reg, s, years))
}

fn near(file: &pv_pvsol::PvsolFile, p: &pv_model::Project) -> Option<(f64, f64)> {
    let c = pv_pvsol::compare(file, p)?;
    let r = c.rows.iter().find(|r| r.key == "nearShading")?;
    Some((r.pvsol, r.pvstudio))
}

fn main() {
    let dir = std::env::args().nth(1).expect("corpus directory");
    let cache = PathBuf::from(std::env::args().nth(2).expect("cache directory"));
    std::fs::create_dir_all(&cache).expect("cache");
    let mut files = Vec::new();
    walk(Path::new(&dir), &mut files);
    let rows: Vec<Row> = std::thread::scope(|s| {
        let chunk = files.len().div_ceil(4).max(1);
        let cache = &cache;
        let handles: Vec<_> = files
            .chunks(chunk)
            .map(|part| {
                s.spawn(move || {
                    part.iter()
                        .filter_map(|path| {
                            let file = pv_pvsol::read(&std::fs::read(path).ok()?).ok()?;
                            file.height_map.as_ref()?;
                            let mut p = pv_pvsol::import(&file, "x").ok()?.project;
                            if p.modules.len() != file.config.module_count() as usize
                                || p.site.surroundings.is_none()
                                || p.site.location.is_none()
                            {
                                return None;
                            }
                            let (pvsol, with_pvsol) = near(&file, &p)?;
                            let (reg, s, years) = survey(&p, cache)?;
                            let source = format!(
                                "{years} shift {:+.1} {:+.1} r {:.2}",
                                reg.east_m, reg.north_m, reg.score
                            );
                            p.site.surroundings = Some(s);
                            let (_, with_swisstopo) = near(&file, &p)?;
                            Some((
                                pvsol,
                                with_pvsol,
                                with_swisstopo,
                                source,
                                path.file_name()?.to_string_lossy().into_owned(),
                            ))
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().unwrap())
            .collect()
    });
    let n = rows.len();
    if n == 0 {
        println!("no project");
        return;
    }
    let stats = |gap: &dyn Fn(&Row) -> f64| {
        let mut g: Vec<f64> = rows.iter().map(gap).collect();
        g.sort_by(f64::total_cmp);
        let within = g.iter().filter(|x| x.abs() <= 2.0).count();
        format!(
            "median {:+.2} pt, p10 {:+.2}, p90 {:+.2}, within 2 pt {within}/{n}",
            g[n / 2],
            g[n / 10],
            g[n * 9 / 10]
        )
    };
    println!("{n} projects");
    println!("PV*SOL DSM  − PV*SOL: {}", stats(&|r| r.1 - r.0));
    println!("swisstopo   − PV*SOL: {}", stats(&|r| r.2 - r.0));
    println!("swisstopo   − PV*SOL DSM: {}", stats(&|r| r.2 - r.1));
    let mean = |k: usize| rows.iter().map(|r| [r.0, r.1, r.2][k]).sum::<f64>() / n as f64;
    println!(
        "mean near shading: PV*SOL {:.2} %, ours on PV*SOL DSM {:.2} %, ours on swisstopo {:.2} %",
        mean(0),
        mean(1),
        mean(2)
    );
    if std::env::var("LIST").is_ok() {
        for r in &rows {
            println!("  {:6.2} {:6.2} {:6.2}  [{}] {}", r.0, r.1, r.2, r.3, r.4);
        }
    }
}
