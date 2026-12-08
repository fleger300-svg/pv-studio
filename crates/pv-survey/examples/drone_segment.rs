//! A building's faces from the drone alone (no roof survey), offline: the location and the
//! survey-based faces written by the e2e `m9-drone.mjs` (`m9-drone-faces.json`), the
//! workspace's `surface.bin` / `colour.bin`, swissALTI3D for the terrain (fetched with curl,
//! cached). Prints both sets of faces and draws the drone-only outlines on the orthophoto.
//!
//! `cargo run -p pv-survey --release --example drone_segment -- <faces.json> <workspace>
//!  <cache dir> <out.bmp>`

use std::path::Path;
use std::process::Command;

use pv_model::{GeoLocation, RoofFace};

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

fn terrain(window: [f64; 4], cache: &Path) -> Option<pv_survey::Grid> {
    let [w, s, e, n] = window;
    let json = curl(
        &pv_survey::stac::query(pv_survey::stac::TERRAIN, window),
        None,
        &cache.join(format!("stac_t_{w:.0}_{s:.0}_{e:.0}.json")),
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
            let b = curl(
                &t.href,
                Some(cog.tile_range(i)),
                &cache.join(format!("{}_{i}.bin", t.id)),
            )?;
            cog.paint(i, &cog.decode_tile(&b).ok()?, &mut grid);
        }
    }
    Some(grid)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&args[1]).expect("faces")).expect("json");
    let loc: GeoLocation = serde_json::from_value(json["location"].clone()).expect("location");
    let survey: Vec<RoofFace> = serde_json::from_value(json["faces"].clone()).expect("faces");
    let ws = Path::new(&args[2]);
    let grid =
        pv_survey::Grid::from_bytes(&std::fs::read(ws.join("surface.bin")).expect("surface"))
            .expect("grid");
    let rgb = std::fs::read(ws.join("colour.bin")).expect("colour");
    let rgb: Vec<[u8; 3]> = rgb.as_chunks::<3>().0.to_vec();
    let g = &grid;
    let snap = |x: f64| (x / 0.5).round() * 0.5;
    let window = [
        snap(g.west),
        snap(g.north - g.rows as f64 * g.cell),
        snap(g.west + g.cols as f64 * g.cell),
        snap(g.north),
    ];
    let dtm = terrain(window, Path::new(&args[3])).expect("terrain");
    let t0 = std::time::Instant::now();
    let found = pv_survey::segment::faces_at(g, &dtm, [loc.east_m, loc.north_m]);
    let refined = pv_survey::refine::refine(&found, g);
    println!(
        "{} faces from the drone alone in {:.2} s",
        found.len(),
        t0.elapsed().as_secs_f64()
    );
    for r in &refined {
        println!(
            "  tilt {:5.1}°  azimuth {:5.1}°  area {:6.1} m²  measured {}  rms {:.1} cm  {} corners",
            r.face.tilt_deg,
            r.face.azimuth_deg,
            r.face.area_m2,
            r.measured,
            r.rms_m * 100.0,
            r.face.outline.len()
        );
    }
    println!("survey-based faces:");
    for f in &survey {
        println!(
            "  {:12} tilt {:5.1}°  azimuth {:5.1}°",
            f.name, f.tilt_deg, f.azimuth_deg
        );
    }
    // Drawn on the orthophoto: drone-only faces in yellow.
    let mut img = rgb;
    for r in &refined {
        let o = &r.face.outline;
        for i in 0..o.len() {
            let (a, b) = (o[i], o[(i + 1) % o.len()]);
            let n = ((a[0] - b[0]).hypot(a[1] - b[1]) / 0.03).ceil().max(1.0) as usize;
            for k in 0..=n {
                let t = k as f64 / n as f64;
                let (x, y) = (a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1]));
                let (c, rr) = ((x - g.west) / g.cell, (g.north - y) / g.cell);
                if c >= 0.0 && rr >= 0.0 && (c as usize) < g.cols && (rr as usize) < g.rows {
                    img[rr as usize * g.cols + c as usize] = [255, 230, 0];
                }
            }
        }
    }
    let row = (g.cols * 3).div_ceil(4) * 4;
    let mut bmp = b"BM".to_vec();
    bmp.extend_from_slice(&((54 + row * g.rows) as u32).to_le_bytes());
    bmp.extend_from_slice(&[0, 0, 0, 0, 54, 0, 0, 0, 40, 0, 0, 0]);
    bmp.extend_from_slice(&(g.cols as i32).to_le_bytes());
    bmp.extend_from_slice(&(g.rows as i32).to_le_bytes());
    bmp.extend_from_slice(&[1, 0, 24, 0, 0, 0, 0, 0]);
    bmp.extend_from_slice(&((row * g.rows) as u32).to_le_bytes());
    bmp.extend_from_slice(&[0; 16]);
    for r in (0..g.rows).rev() {
        for c in 0..g.cols {
            let [red, green, blue] = img[r * g.cols + c];
            bmp.extend_from_slice(&[blue, green, red]);
        }
        bmp.resize(bmp.len() + row - g.cols * 3, 0);
    }
    std::fs::write(&args[4], bmp).expect("write");
}
