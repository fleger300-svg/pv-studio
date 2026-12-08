//! Prototype: a drone reconstruction (OpenMVS dense point cloud, binary PLY, metres east /
//! north / up from the project location) rasterised into a fine surface model and a true
//! orthophoto, then compared with swissSURFACE3D (shift and level that fit best).
//!
//! `cargo run -p pv-survey --release --example drone_dsm -- <cloud.ply> <out dir> <cache dir>
//!  <location east LV95> <location north LV95> <location altitude> [half side m] [cell m]`

use std::path::{Path, PathBuf};

use std::process::Command;

fn crc32(data: &[u8]) -> u32 {
    let mut c = 0xffff_ffffu32;
    for &b in data {
        c ^= u32::from(b);
        for _ in 0..8 {
            c = if c & 1 == 1 {
                0xedb8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
        }
    }
    !c
}

/// An RGB PNG with stored (uncompressed) deflate blocks: no dependency.
fn write_png(path: &Path, w: usize, h: usize, rgb: &[u8]) {
    let mut raw = Vec::with_capacity((w * 3 + 1) * h);
    for r in 0..h {
        raw.push(0);
        raw.extend_from_slice(&rgb[r * w * 3..(r + 1) * w * 3]);
    }
    let mut z = vec![0x78, 0x01];
    let chunks: Vec<&[u8]> = raw.chunks(65535).collect();
    for (i, c) in chunks.iter().enumerate() {
        z.push(u8::from(i + 1 == chunks.len()));
        let n = c.len() as u16;
        z.extend_from_slice(&n.to_le_bytes());
        z.extend_from_slice(&(!n).to_le_bytes());
        z.extend_from_slice(c);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for &x in &raw {
        a = (a + u32::from(x)) % 65521;
        b = (b + a) % 65521;
    }
    z.extend_from_slice(&((b << 16) | a).to_be_bytes());
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    let mut chunk = |kind: &[u8], body: &[u8]| {
        out.extend_from_slice(&(body.len() as u32).to_be_bytes());
        let mut c = kind.to_vec();
        c.extend_from_slice(body);
        out.extend_from_slice(&c);
        out.extend_from_slice(&crc32(&c).to_be_bytes());
    };
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&(w as u32).to_be_bytes());
    ihdr.extend_from_slice(&(h as u32).to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
    chunk(b"IHDR", &ihdr);
    chunk(b"IDAT", &z);
    chunk(b"IEND", &[]);
    std::fs::write(path, out).expect("png");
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
    if !c.arg(url).status().ok()?.success() {
        return None;
    }
    std::fs::rename(&tmp, file).ok()?;
    std::fs::read(file).ok()
}

fn swisstopo(window: [f64; 4], cache: &Path) -> Option<pv_survey::Grid> {
    let [w, s, e, n] = window;
    let json = curl(
        &pv_survey::stac::query(pv_survey::stac::SURFACE, window),
        None,
        &cache.join(format!("stac_{w:.0}_{s:.0}_{e:.0}.json")),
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

fn median(mut v: Vec<f64>) -> f64 {
    if v.is_empty() {
        return f64::NAN;
    }
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let ply = PathBuf::from(&a[1]);
    let out = PathBuf::from(&a[2]);
    let cache = PathBuf::from(&a[3]);
    let (e0, n0, h0): (f64, f64, f64) = (
        a[4].parse().unwrap(),
        a[5].parse().unwrap(),
        a[6].parse().unwrap(),
    );
    let half: f64 = a.get(7).map_or(40.0, |x| x.parse().unwrap());
    let cell: f64 = a.get(8).map_or(0.05, |x| x.parse().unwrap());
    std::fs::create_dir_all(&out).unwrap();
    std::fs::create_dir_all(&cache).unwrap();

    let cloud = pv_survey::ply::read(&std::fs::read(&ply).expect("ply")).expect("cloud");
    println!("{} points", cloud.xyz.len());
    let side = (2.0 * half / cell).round() as usize;
    let mut top = vec![f32::NAN; side * side];
    let mut col = vec![[0u8; 3]; side * side];
    for (p, c) in cloud.xyz.iter().zip(&cloud.rgb) {
        let cx = ((f64::from(p[0]) + half) / cell).floor();
        let cy = ((half - f64::from(p[1])) / cell).floor();
        if cx < 0.0 || cy < 0.0 || cx >= side as f64 || cy >= side as f64 {
            continue;
        }
        let i = cy as usize * side + cx as usize;
        if top[i].is_nan() || p[2] > top[i] {
            top[i] = p[2];
            col[i] = *c;
        }
    }
    let filled = top.iter().filter(|z| !z.is_nan()).count();
    println!(
        "{side} × {side} cells of {cell} m, {:.0} % filled",
        100.0 * filled as f64 / (side * side) as f64
    );
    let rgb: Vec<u8> = col.iter().flatten().copied().collect();
    write_png(&out.join("ortho.png"), side, side, &rgb);
    let raw: Vec<u8> = top.iter().flat_map(|z| z.to_le_bytes()).collect();
    std::fs::write(out.join("dsm.f32"), raw).unwrap();

    // Against swissSURFACE3D: the drone model resampled to 0.5 m (median per cell), then the
    // shift (±4 m) and level that fit best.
    let reach: f64 = std::env::var("REACH")
        .ok()
        .and_then(|x| x.parse().ok())
        .unwrap_or(10.0);
    let window = [
        e0 - half - reach,
        n0 - half - reach,
        e0 + half + reach,
        n0 + half + reach,
    ];
    let Some(g) = swisstopo(window, &cache) else {
        println!("no swisstopo grid");
        return;
    };
    let t = std::time::Instant::now();
    let lib = pv_survey::drone::register(&cloud, &g, [e0, n0, h0], half, reach);
    println!(
        "library registration ({:.1} s): {lib:?}",
        t.elapsed().as_secs_f64()
    );
    let k = (pv_survey::CELL_M / cell).round() as usize;
    let coarse = side / k;
    let mut drone = vec![f64::NAN; coarse * coarse];
    for r in 0..coarse {
        for c in 0..coarse {
            let mut v = Vec::new();
            for rr in 0..k {
                for cc in 0..k {
                    let z = top[(r * k + rr) * side + c * k + cc];
                    if !z.is_nan() {
                        v.push(f64::from(z));
                    }
                }
            }
            if v.len() * 2 >= k * k {
                drone[r * coarse + c] = median(v);
            }
        }
    }
    let sample = |east: f64, north: f64| -> f64 {
        let c = ((east - g.west) / g.cell).floor();
        let r = ((g.north - north) / g.cell).floor();
        if c < 0.0 || r < 0.0 || c >= g.cols as f64 || r >= g.rows as f64 {
            return f64::NAN;
        }
        f64::from(g.alt[r as usize * g.cols + c as usize]) - h0
    };
    let gaps = |dx: f64, dy: f64| -> Vec<f64> {
        let mut v = Vec::new();
        for r in 0..coarse {
            for c in 0..coarse {
                let d = drone[r * coarse + c];
                if d.is_nan() {
                    continue;
                }
                let east = e0 - half + (c as f64 + 0.5) * pv_survey::CELL_M + dx;
                let north = n0 + half - (r as f64 + 0.5) * pv_survey::CELL_M + dy;
                let s = sample(east, north);
                if !s.is_nan() {
                    v.push(s - d);
                }
            }
        }
        v
    };
    let spread = |v: &[f64]| {
        let m = median(v.to_vec());
        median(v.iter().map(|x| (x - m).abs()).collect())
    };
    let mut best = (f64::INFINITY, 0.0, 0.0);
    let mut step = 1.0;
    let (mut cx, mut cy) = (0.0, 0.0);
    for span in [reach, 2.0, 0.5, 0.125] {
        let n = (span / step).round() as i32;
        let (bx, by) = (cx, cy);
        for i in -n..=n {
            for j in -n..=n {
                let (dx, dy) = (bx + f64::from(i) * step, by + f64::from(j) * step);
                let s = spread(&gaps(dx, dy));
                if s < best.0 {
                    best = (s, dx, dy);
                }
            }
        }
        cx = best.1;
        cy = best.2;
        step /= 4.0;
    }
    let v0 = gaps(0.0, 0.0);
    let v = gaps(best.1, best.2);
    println!(
        "as placed by the GPS: level gap {:+.2} m, spread {:.2} m ({} cells)",
        median(v0.clone()),
        spread(&v0),
        v0.len()
    );
    println!(
        "best fit: shift E {:+.2} m N {:+.2} m, level gap {:+.2} m, spread {:.2} m",
        best.1,
        best.2,
        median(v.clone()),
        best.0
    );
    // Leftover tilt: the level gap by quadrant (after the shift).
    let (dx, dy) = (best.1, best.2);
    let mut quad: [Vec<f64>; 4] = Default::default();
    for r in 0..coarse {
        for c in 0..coarse {
            let d = drone[r * coarse + c];
            let east = e0 - half + (c as f64 + 0.5) * pv_survey::CELL_M + dx;
            let north = n0 + half - (r as f64 + 0.5) * pv_survey::CELL_M + dy;
            let s = sample(east, north);
            if d.is_nan() || s.is_nan() {
                continue;
            }
            quad[usize::from(r >= coarse / 2) * 2 + usize::from(c >= coarse / 2)].push(s - d);
        }
    }
    for (name, q) in ["NW", "NE", "SW", "SE"].iter().zip(quad) {
        println!(
            "  {name}: level gap {:+.2} m ({} cells)",
            median(q.clone()),
            q.len()
        );
    }

    // Level as a plane (a + b·east + c·north): the GPS leaves a slight tilt.
    let mut rows: Vec<[f64; 4]> = Vec::new();
    for r in 0..coarse {
        for c in 0..coarse {
            let d = drone[r * coarse + c];
            let x = -half + (c as f64 + 0.5) * pv_survey::CELL_M;
            let y = half - (r as f64 + 0.5) * pv_survey::CELL_M;
            let s = sample(e0 + x + dx, n0 + y + dy);
            if !d.is_nan() && !s.is_nan() {
                rows.push([x, y, s - d, 1.0]);
            }
        }
    }
    let level = robust_plane(&mut rows, 0.15).expect("level plane");
    println!(
        "level plane: {:+.2} m at the origin, slope {:+.3} % east, {:+.3} % north",
        level[2],
        100.0 * level[0],
        100.0 * level[1]
    );
    // Drone point → LV95 offsets from the origin and swisstopo-level height.
    let to_site = |p: [f32; 3]| -> [f64; 3] {
        let (x, y, z) = (f64::from(p[0]), f64::from(p[1]), f64::from(p[2]));
        [x + dx, y + dy, z + level[0] * x + level[1] * y + level[2]]
    };

    // The solar cadastre's faces around: each one measured in the drone cloud.
    let url = format!(
        "https://api3.geo.admin.ch/rest/services/all/MapServer/identify?geometry={},{},{},{}&geometryType=esriGeometryEnvelope&layers=all:{}&tolerance=0&mapExtent={},{},{},{}&imageDisplay=100,100,96&sr=2056&returnGeometry=true&geometryFormat=geojson",
        e0 - 25.0,
        n0 - 25.0,
        e0 + 25.0,
        n0 + 25.0,
        pv_survey::roofs::LAYER,
        e0 - 50.0,
        n0 - 50.0,
        e0 + 50.0,
        n0 + 50.0
    );
    let json = curl(
        &url,
        None,
        &cache.join(format!("roofs_{e0:.0}_{n0:.0}.json")),
    )
    .expect("roofs");
    let faces = pv_survey::roofs::parse_faces(&String::from_utf8_lossy(&json));
    println!("{} cadastre faces", faces.len());
    let site: Vec<[f64; 3]> = cloud.xyz.iter().map(|&p| to_site(p)).collect();
    println!("face            area   cadastre tilt/az   drone tilt/az   rms   points");
    for f in faces.iter().filter(|f| f.area_m2 >= 8.0) {
        let poly: Vec<[f64; 2]> = f.outline.iter().map(|p| [p[0] - e0, p[1] - n0]).collect();
        let mut pts: Vec<[f64; 4]> = site
            .iter()
            .filter(|p| inside_by(&poly, [p[0], p[1]], 0.4))
            .map(|p| [p[0], p[1], p[2], 1.0])
            .collect();
        let n = pts.len();
        let Some(pl) = robust_plane(&mut pts, 0.03) else {
            continue;
        };
        let tilt = pl[0].hypot(pl[1]).atan().to_degrees();
        let az = (-pl[0]).atan2(-pl[1]).to_degrees().rem_euclid(360.0);
        let rms = (pts
            .iter()
            .map(|p| {
                let r = p[2] - (pl[0] * p[0] + pl[1] * p[1] + pl[2]);
                r * r
            })
            .sum::<f64>()
            / pts.len().max(1) as f64)
            .sqrt();
        println!(
            "{:>10} {:6.1} m²  {:5.1}° {:5.0}°    {:5.1}° {:5.0}°  {:4.1} cm {:6}/{n}",
            f.building_id,
            f.area_m2,
            f.tilt_deg,
            f.azimuth_deg,
            tilt,
            az,
            100.0 * rms,
            pts.len()
        );
    }
}

/// Point in polygon, at least `margin` inside every edge.
fn inside_by(poly: &[[f64; 2]], p: [f64; 2], margin: f64) -> bool {
    let n = poly.len();
    let mut c = false;
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + n - 1) % n]);
        if (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0]
        {
            c = !c;
        }
        let (ex, ey) = (b[0] - a[0], b[1] - a[1]);
        let l2 = ex * ex + ey * ey;
        let t = if l2 > 0.0 {
            (((p[0] - a[0]) * ex + (p[1] - a[1]) * ey) / l2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        if (p[0] - a[0] - t * ex).hypot(p[1] - a[1] - t * ey) < margin {
            return false;
        }
    }
    c
}

/// Least-squares plane z = a·x + b·y + c through `[x, y, z, _]`, outliers (beyond
/// 3 × the median deviation, at least `floor`) dropped over a few rounds; the inliers stay
/// in `pts`.
fn robust_plane(pts: &mut Vec<[f64; 4]>, floor: f64) -> Option<[f64; 3]> {
    let mut plane = None;
    for _ in 0..6 {
        if pts.len() < 20 {
            return None;
        }
        let (mx, my) = (
            pts.iter().map(|p| p[0]).sum::<f64>() / pts.len() as f64,
            pts.iter().map(|p| p[1]).sum::<f64>() / pts.len() as f64,
        );
        let mut m = [[0.0f64; 3]; 3];
        let mut v = [0.0f64; 3];
        for p in pts.iter() {
            let r = [p[0] - mx, p[1] - my, 1.0];
            for i in 0..3 {
                for j in 0..3 {
                    m[i][j] += r[i] * r[j];
                }
                v[i] += r[i] * p[2];
            }
        }
        let det = |m: &[[f64; 3]; 3]| {
            m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
                - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
                + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0])
        };
        let d = det(&m);
        if d.abs() < 1e-12 {
            return None;
        }
        let mut sol = [0.0; 3];
        for k in 0..3 {
            let mut mk = m;
            for i in 0..3 {
                mk[i][k] = v[i];
            }
            sol[k] = det(&mk) / d;
        }
        let p = [sol[0], sol[1], sol[2] - sol[0] * mx - sol[1] * my];
        let res: Vec<f64> = pts
            .iter()
            .map(|q| (q[2] - (p[0] * q[0] + p[1] * q[1] + p[2])).abs())
            .collect();
        let mad = median(res.clone());
        let cut = (3.0 * mad).max(floor);
        let before = pts.len();
        let mut i = 0;
        pts.retain(|_| {
            let keep = res[i] <= cut;
            i += 1;
            keep
        });
        plane = Some(p);
        if pts.len() == before {
            break;
        }
    }
    plane
}
