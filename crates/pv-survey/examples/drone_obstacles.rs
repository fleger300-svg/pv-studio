//! Obstacle detection on a drone survey, offline: the faces and location written by the
//! e2e `m9-drone.mjs` (`m9-drone-faces.json`) and the workspace's `surface.bin` /
//! `colour.bin`. Prints what is found and draws it on the drone's orthophoto (BMP: faces
//! in yellow, raised obstacles in cyan, roof windows in magenta).
//!
//! `cargo run -p pv-survey --release --example drone_obstacles -- <faces.json> <workspace>
//!  <out.bmp>`

use pv_model::{GeoLocation, RoofFace};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&args[1]).expect("faces")).expect("json");
    let loc: GeoLocation = serde_json::from_value(json["location"].clone()).expect("location");
    let faces: Vec<RoofFace> = serde_json::from_value(json["faces"].clone()).expect("faces");
    let ws = std::path::Path::new(&args[2]);
    let grid =
        pv_survey::Grid::from_bytes(&std::fs::read(ws.join("surface.bin")).expect("surface"))
            .expect("grid");
    let rgb = std::fs::read(ws.join("colour.bin")).expect("colour");
    let surface = pv_survey::drone::Surface {
        rgb: rgb.as_chunks::<3>().0.to_vec(),
        grid,
    };
    let g = &surface.grid;
    let mut img = surface.rgb.clone();
    // `tint` as 4th argument: draws the redness (r - b) / (r + g + b) instead of the photo.
    if args.get(4).is_some_and(|a| a == "tint") {
        for px in &mut img {
            let [r, g, b] = px.map(f64::from);
            let t = ((r - b) / (r + g + b + 1.0) * 2.0 * 255.0).clamp(0.0, 255.0) as u8;
            *px = [t, t, t];
        }
    }
    let mut line = |a: [f64; 3], b: [f64; 3], col: [u8; 3]| {
        let n = ((a[0] - b[0]).hypot(a[1] - b[1]) / (g.cell / 3.0))
            .ceil()
            .max(1.0) as usize;
        for k in 0..=n {
            let t = k as f64 / n as f64;
            let (x, y) = (
                loc.east_m + a[0] + t * (b[0] - a[0]),
                loc.north_m + a[1] + t * (b[1] - a[1]),
            );
            let (c, r) = ((x - g.west) / g.cell, (g.north - y) / g.cell);
            if c >= 0.0 && r >= 0.0 && (c as usize) < g.cols && (r as usize) < g.rows {
                img[r as usize * g.cols + c as usize] = col;
            }
        }
    };
    for f in &faces {
        let found = pv_survey::obstacles::detect(f, &surface, &loc);
        println!("{}: {} obstacles", f.name, found.len());
        let frame = f.frame();
        let mut poly = |pts: &[[f64; 2]], col: [u8; 3]| {
            for i in 0..pts.len() {
                let (p, q) = (pts[i], pts[(i + 1) % pts.len()]);
                line(
                    frame.to_world(p[0], p[1], 0.0),
                    frame.to_world(q[0], q[1], 0.0),
                    col,
                );
            }
        };
        if let Some(o) = &f.outline {
            poly(&o.vertices_uv, [255, 230, 0]);
        }
        for o in &found {
            println!("  {} {:?} h {:.2}", o.name, o.kind, o.height_m);
            let col = if o.kind == pv_model::ObstacleKind::Skylight {
                [255, 0, 255]
            } else {
                [0, 255, 255]
            };
            poly(&o.footprint_uv, col);
        }
    }
    // Bottom-up BMP, 24 bits.
    let row = (g.cols * 3).div_ceil(4) * 4;
    let mut bmp = b"BM".to_vec();
    let size = (54 + row * g.rows) as u32;
    bmp.extend_from_slice(&size.to_le_bytes());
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
    std::fs::write(&args[3], bmp).expect("write");
}
