//! Diagnostic of the swisstopo survey on one PV*SOL project: levels, cut-out, heights.
//! `cargo run -p pv-survey --release --example survey_one -- <file.pvprj> <cache dir>`

use std::path::Path;
use std::process::Command;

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
    if !c.arg(url).status().ok()?.success() {
        return None;
    }
    std::fs::rename(&tmp, file).ok()?;
    std::fs::read(file).ok()
}

fn grid(collection: &str, window: [f64; 4], cache: &Path) -> pv_survey::Grid {
    let [w, s, e, n] = window;
    let tag = if collection.contains("alti") {
        "dtm"
    } else {
        "dsm"
    };
    let json = curl(
        &pv_survey::stac::query(collection, window),
        None,
        &cache.join(format!("stac_{tag}_{w:.0}_{s:.0}.json")),
    )
    .expect("stac");
    let tiles = pv_survey::stac::pick(&String::from_utf8_lossy(&json), window);
    let mut g = pv_survey::Grid::new(w, s, e, n, pv_survey::CELL_M);
    for t in &tiles {
        let head = curl(
            &t.href,
            Some((0, 65_536)),
            &cache.join(format!("{}.head", t.id)),
        )
        .unwrap();
        let cog = pv_survey::Cog::parse(&head).unwrap();
        for i in cog.tiles_in(w, s, e, n) {
            let b = curl(
                &t.href,
                Some(cog.tile_range(i)),
                &cache.join(format!("{}_{i}.bin", t.id)),
            )
            .unwrap();
            cog.paint(i, &cog.decode_tile(&b).unwrap(), &mut g);
        }
    }
    g
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let cache = Path::new(&a[2]);
    let file = pv_pvsol::read(&std::fs::read(&a[1]).unwrap()).unwrap();
    let p = pv_pvsol::import(&file, "x").unwrap().project;
    let loc = p.site.location.clone().unwrap();
    println!(
        "location {:.1} {:.1} alt {:.1}",
        loc.east_m, loc.north_m, loc.altitude_m
    );
    for b in &p.buildings {
        println!(
            "building {} origin {:?} eave {:.2}",
            b.name,
            b.origin.map(|x| (x * 100.0).round() / 100.0),
            b.eave_height_m
        );
    }
    let window = pv_survey::window(&p).unwrap();
    let dsm = grid(pv_survey::stac::SURFACE, window, cache);
    let dtm = grid(pv_survey::stac::TERRAIN, window, cache);
    let at = |g: &pv_survey::Grid, e: f64, n: f64| {
        let c = ((e + loc.east_m - g.west) / g.cell).floor() as usize;
        let r = ((g.north - n - loc.north_m) / g.cell).floor() as usize;
        f64::from(g.alt[r * g.cols + c])
    };
    let mut gaps = Vec::new();
    for m in p.modules.iter().step_by((p.modules.len() / 8).max(1)) {
        let (_, f) = p.module_context(m).unwrap();
        let w = f.uv_to_world(m.u, m.v);
        let (s, t) = (at(&dsm, w[0], w[1]), at(&dtm, w[0], w[1]));
        gaps.push(s - w[2]);
        println!(
            "module z {:6.2} tilt {:4.1}: dsm {:7.2} (−z {:6.2})  dtm {:7.2} (−z {:6.2})",
            w[2],
            f.tilt_deg,
            s,
            s - w[2],
            t,
            t - w[2]
        );
    }
    let ps = p.site.surroundings.as_ref().unwrap();
    let mut h: Vec<i32> = ps
        .heights_cm
        .iter()
        .copied()
        .filter(|&x| x != pv_model::Surroundings::CUT)
        .collect();
    h.sort_unstable();
    println!(
        "PV*SOL surroundings: cut {} cells, p10 {:.2} m, p50 {:.2} m",
        ps.heights_cm
            .iter()
            .filter(|&&x| x == pv_model::Surroundings::CUT)
            .count(),
        f64::from(h[h.len() / 10]) / 100.0,
        f64::from(h[h.len() / 2]) / 100.0
    );
    let s = pv_survey::surroundings(&dsm, &p, "x").unwrap();
    let mut h: Vec<i32> = s
        .heights_cm
        .iter()
        .copied()
        .filter(|&x| x != pv_model::Surroundings::CUT)
        .collect();
    h.sort_unstable();
    println!(
        "swisstopo surroundings: cut {} cells, p10 {:.2} m, p50 {:.2} m",
        s.heights_cm
            .iter()
            .filter(|&&x| x == pv_model::Surroundings::CUT)
            .count(),
        f64::from(h[h.len() / 10]) / 100.0,
        f64::from(h[h.len() / 2]) / 100.0
    );
    // Same cell, both maps: offset distribution.
    let mut d = Vec::new();
    for r in 0..s.rows as usize {
        for c in 0..s.cols as usize {
            let e = s.origin_east_m + (c as f64 + 0.5) * s.cell_m;
            let n = s.origin_north_m - (r as f64 + 0.5) * s.cell_m;
            if let (Some(a), Some(b)) = (s.height_at(e, n), ps.height_at(e, n)) {
                d.push(a - b);
            }
        }
    }
    d.sort_by(f64::total_cmp);
    if !d.is_empty() {
        println!(
            "swisstopo − PV*SOL per cell: p10 {:.2} p50 {:.2} p90 {:.2} ({} cells)",
            d[d.len() / 10],
            d[d.len() / 2],
            d[d.len() * 9 / 10],
            d.len()
        );
    }
    // Images: PV*SOL's heights and swisstopo's (widened by 150 m), as raw f32 for a viewer.
    if let Ok(dir) = std::env::var("DUMP") {
        let dir = Path::new(&dir);
        let mut b = Vec::new();
        for h in &ps.heights_cm {
            let v = if *h == pv_model::Surroundings::CUT {
                f32::NAN
            } else {
                *h as f32 / 100.0
            };
            b.extend_from_slice(&v.to_le_bytes());
        }
        std::fs::write(dir.join(format!("pvsol_{}x{}.f32", ps.cols, ps.rows)), b).unwrap();
        let [w, s0, e, n] = window;
        let m = 150.0;
        let wide = grid(
            pv_survey::stac::SURFACE,
            [w - m, s0 - m, e + m, n + m],
            cache,
        );
        let mut b = Vec::new();
        for v in &wide.alt {
            b.extend_from_slice(&v.to_le_bytes());
        }
        std::fs::write(
            dir.join(format!("swiss_{}x{}.f32", wide.cols, wide.rows)),
            b,
        )
        .unwrap();
        println!(
            "pvsol grid NW ({:.1}, {:.1}) cell {}; window {:?}",
            ps.origin_east_m + loc.east_m,
            ps.origin_north_m + loc.north_m,
            ps.cell_m,
            window
        );
    }
    // Registration: shift of PV*SOL's surface model against swisstopo's (max correlation).
    let pts: Vec<(f64, f64, f64)> = (0..ps.rows as usize)
        .step_by(4)
        .flat_map(|r| (0..ps.cols as usize).step_by(4).map(move |c| (r, c)))
        .filter_map(|(r, c)| {
            let h = ps.heights_cm[r * ps.cols as usize + c];
            (h != pv_model::Surroundings::CUT).then(|| {
                (
                    ps.origin_east_m + (c as f64 + 0.5) * ps.cell_m,
                    ps.origin_north_m - (r as f64 + 0.5) * ps.cell_m,
                    f64::from(h) / 100.0,
                )
            })
        })
        .collect();
    let big = {
        let [w, s0, e, n] = window;
        let m = 150.0;
        grid(
            pv_survey::stac::SURFACE,
            [w - m, s0 - m, e + m, n + m],
            cache,
        )
    };
    let corr = |dx: f64, dy: f64| {
        let mut v = Vec::new();
        for &(e, n, h) in &pts {
            let x = e + dx + loc.east_m;
            let y = n + dy + loc.north_m;
            let c = ((x - big.west) / big.cell).floor();
            let r = ((big.north - y) / big.cell).floor();
            if c < 0.0 || r < 0.0 || c as usize >= big.cols || r as usize >= big.rows {
                continue;
            }
            let a = f64::from(big.alt[r as usize * big.cols + c as usize]);
            if a.is_finite() {
                v.push((h, a));
            }
        }
        let k = v.len() as f64;
        if k < 100.0 {
            return -1.0;
        }
        let (mh, ma) = (
            v.iter().map(|x| x.0).sum::<f64>() / k,
            v.iter().map(|x| x.1).sum::<f64>() / k,
        );
        let (mut sab, mut saa, mut sbb) = (0.0, 0.0, 0.0);
        for (h, a) in &v {
            sab += (h - mh) * (a - ma);
            saa += (h - mh) * (h - mh);
            sbb += (a - ma) * (a - ma);
        }
        sab / (saa * sbb).sqrt()
    };
    if let Some(r) = pv_survey::register::register(ps, &big, &loc, 140.0) {
        println!("register(): {r:?}");
    } else {
        println!("register(): none");
    }
    let mut best = (corr(0.0, 0.0), 0.0, 0.0);
    println!("correlation at no shift: {:.3}", best.0);
    for dy in (-140..=140).step_by(2) {
        for dx in (-140..=140).step_by(2) {
            let c = corr(f64::from(dx), f64::from(dy));
            if c > best.0 {
                best = (c, f64::from(dx), f64::from(dy));
            }
        }
    }
    let (c0, x0, y0) = best;
    for dy in -4..=4 {
        for dx in -4..=4 {
            let (x, y) = (x0 + f64::from(dx) * 0.5, y0 + f64::from(dy) * 0.5);
            let c = corr(x, y);
            if c > best.0 {
                best = (c, x, y);
            }
        }
    }
    println!(
        "best shift east {:+.1} m, north {:+.1} m: correlation {:.3} (coarse {c0:.3})",
        best.1, best.2, best.0
    );
}
