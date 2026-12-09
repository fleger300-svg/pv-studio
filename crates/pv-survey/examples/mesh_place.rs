//! A provider's roof model (OBJ) placed on swisstopo's surface model, its faces, building
//! and obstacles.
//! `cargo run -p pv-survey --release --example mesh_place -- <model.obj> <texture.png> <cache dir> <east> <north> <out dir>`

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
    let obj = std::fs::read_to_string(&a[1]).expect("obj");
    let tex = std::fs::read(&a[2])
        .ok()
        .map(|b| pv_survey::mesh::Texture::png(&b).expect("png"));
    let cache = Path::new(&a[3]);
    let (e0, n0): (f64, f64) = (a[4].parse().unwrap(), a[5].parse().unwrap());
    let out = Path::new(&a[6]);
    std::fs::create_dir_all(cache).unwrap();
    std::fs::create_dir_all(out).unwrap();
    let m = pv_survey::mesh::read_obj(&obj).expect("model");
    println!("{} points, {} triangles", m.points.len(), m.triangles.len());
    let snap = |x: f64| (x / 0.5).round() * 0.5;
    let r = 40.0;
    let window = [snap(e0 - r), snap(n0 - r), snap(e0 + r), snap(n0 + r)];
    let dsm = grid(pv_survey::stac::SURFACE, window, cache);
    let dtm = grid(pv_survey::stac::TERRAIN, window, cache);
    let t = std::time::Instant::now();
    let pl = pv_survey::mesh::register(&m, &dsm, [e0, n0], 15.0).expect("placement");
    println!(
        "placed in {:.1} s: turn {:.1}°, origin {:.2} {:.2} ({:+.2} / {:+.2} m from the address), base {:.2} m, {:.0} % on swissSURFACE3D, mean gap {:.0} cm",
        t.elapsed().as_secs_f64(),
        pl.turn_deg,
        pl.east_m,
        pl.north_m,
        pl.east_m - e0,
        pl.north_m - n0,
        pl.base_m,
        100.0 * pl.score,
        100.0 * pl.spread_m
    );
    let w = pv_survey::mesh::extent(&m, &pl);
    let surface = pv_survey::mesh::raster(
        &m,
        &pl,
        tex.as_ref(),
        [
            snap(w[0]) - 2.0,
            snap(w[1]) - 2.0,
            snap(w[2]) + 2.0,
            snap(w[3]) + 2.0,
        ],
        pv_survey::drone::FINE_CELL_M,
    );
    std::fs::write(out.join("mesh_ortho.png"), surface.ortho_png()).unwrap();
    let faces = pv_survey::mesh::faces(&m, &pl, &surface.grid);
    for f in &faces {
        println!(
            "face tilt {:5.1}° azimuth {:5.1}° area {:6.1} m² ({} corners)",
            f.tilt_deg,
            f.azimuth_deg,
            f.area_m2,
            f.outline.len()
        );
    }
    let ground = dtm.at(e0, n0).unwrap();
    let loc = pv_model::GeoLocation {
        label: "x".into(),
        lat_deg: 46.5,
        lon_deg: 6.5,
        east_m: e0,
        north_m: n0,
        altitude_m: ground,
    };
    let (b, roof) =
        pv_survey::roofs::building(&faces, &surface.grid, &dtm, &loc, "x").expect("building");
    println!(
        "building eave {:.2} m, ridge {:.2} m, {} footprint corners",
        b.eave_height_m,
        b.ridge_height_m,
        b.footprint.len()
    );
    for mut f in roof {
        let found = pv_survey::obstacles::detect(&f, &surface, &loc);
        println!(
            "  {} tilt {:.1}° az {:.1}°: {} obstacles {:?}",
            f.name,
            f.tilt_deg,
            f.azimuth_deg,
            found.len(),
            found
                .iter()
                .map(|o| (
                    format!("{:?}", o.kind),
                    (o.height_m * 100.0).round() / 100.0
                ))
                .collect::<Vec<_>>()
        );
        if let Some(o) = f.outline.as_mut() {
            o.obstacles = found;
        }
    }
}
