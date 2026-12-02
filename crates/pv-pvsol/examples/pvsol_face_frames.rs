//! Diagnostic: PV*SOL's frame of each reference face, fitted on the objects placed on it.
//! Every object on a face carries its world `Position` and its `PosAufBezugsFL` (u, v) on
//! the face: a rigid fit gives the direction of the face's u axis. Prints, per face, the
//! fitted u axis (compass), the residuals of a rotation and of a mirror fit, the referenced
//! building's azimuth and the formations' azimuths.
//! Usage: `cargo run -p pv-pvsol --release --example pvsol_face_frames -- <dir or .pvprj>`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    if dir.is_file() {
        out.push(dir.to_path_buf());
        return;
    }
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

struct Pt {
    kind: f64,
    az: f64,
    uv: [f64; 2],
    en: [f64; 2],
}

/// Fit en = o + rot(uv) (or the mirror of uv): returns (u axis compass [°], rms [m]).
fn fit(pts: &[Pt], mirror: bool) -> (f64, f64) {
    let n = pts.len() as f64;
    let z = |p: &Pt| {
        if mirror {
            [p.uv[0], -p.uv[1]]
        } else {
            p.uv
        }
    };
    let (mut cz, mut cw) = ([0.0; 2], [0.0; 2]);
    for p in pts {
        let q = z(p);
        for k in 0..2 {
            cz[k] += q[k] / n;
            cw[k] += p.en[k] / n;
        }
    }
    // Complex: w = U z, U = a + i b; least squares U ∝ Σ w conj(z).
    let (mut a, mut b) = (0.0, 0.0);
    for p in pts {
        let q = z(p);
        let (zr, zi) = (q[0] - cz[0], q[1] - cz[1]);
        let (wr, wi) = (p.en[0] - cw[0], p.en[1] - cw[1]);
        a += wr * zr + wi * zi;
        b += wi * zr - wr * zi;
    }
    let m = a.hypot(b);
    let (a, b) = (a / m, b / m);
    let mut ss = 0.0;
    for p in pts {
        let q = z(p);
        let (zr, zi) = (q[0] - cz[0], q[1] - cz[1]);
        let pr = cw[0] + a * zr - b * zi;
        let pi = cw[1] + b * zr + a * zi;
        ss += (pr - p.en[0]).powi(2) + (pi - p.en[1]).powi(2);
    }
    // u axis = U (east a, north b): compass atan2(east, north).
    (a.atan2(b).to_degrees().rem_euclid(360.0), (ss / n).sqrt())
}

fn main() {
    let dir = std::env::args().nth(1).expect("dir");
    let mut files = Vec::new();
    walk(Path::new(&dir), &mut files);
    let mut deltas: BTreeMap<i64, usize> = BTreeMap::new();
    for f in &files {
        let Ok(a) = pv_pvsol::Archive::from_bytes(&std::fs::read(f).unwrap_or_default()) else {
            continue;
        };
        let name = "Visu3D/GeometrischeDaten.xml";
        let Some(Ok(doc)) = a.get(name).map(|b| pv_pvsol::xml::parse(name, b)) else {
            continue;
        };
        let Some(szene) = doc.child("Szene") else {
            continue;
        };
        let objects: Vec<_> = szene.children("ZeichenObjekt").collect();
        // Reference objects in scene order (their index is `Index_BezugsObj`).
        let refs: Vec<f64> = objects
            .iter()
            .filter(|o| {
                o.f64_at("StandardDaten/IstBezugsObj")
                    .is_some_and(|x| x != 0.0)
            })
            .map(|o| {
                o.f64_at("StandardDaten/Rotation/AzimutWinkel")
                    .unwrap_or(f64::NAN)
            })
            .collect();
        let mut faces: BTreeMap<(i64, i64, i64), Vec<Pt>> = BTreeMap::new();
        for o in &objects {
            let sd = |k: &str| o.f64_at(&format!("StandardDaten/{k}"));
            let zi = |k: &str| {
                o.f64_at(&format!("Zuordn_XML/{k}"))
                    .map(|x| x.round() as i64)
            };
            let (Some(obj), Some(sub), Some(face)) = (
                zi("Index_BezugsObj"),
                zi("Index_BezugsUnterObj"),
                zi("Index_BezugsFlaeche"),
            ) else {
                continue;
            };
            let (Some(x), Some(zc), Some(u), Some(v)) = (
                sd("Position/X"),
                sd("Position/Z"),
                sd("PosAufBezugsFL/X"),
                sd("PosAufBezugsFL/Y"),
            ) else {
                continue;
            };
            if obj <= 0 {
                continue;
            }
            faces.entry((obj, sub, face)).or_default().push(Pt {
                kind: sd("AnwObjTyp").unwrap_or(-1.0),
                az: sd("Rotation/AzimutWinkel").unwrap_or(f64::NAN),
                uv: [u, v],
                en: [-x, -zc],
            });
        }
        for (key, pts) in &faces {
            let spread = pts
                .iter()
                .map(|p| (p.uv[0] - pts[0].uv[0]).hypot(p.uv[1] - pts[0].uv[1]))
                .fold(0.0, f64::max);
            if pts.len() < 2 || spread < 1.0 {
                continue;
            }
            let (u_az, rms) = fit(pts, false);
            let (_, rms_m) = fit(pts, true);
            let b_az = usize::try_from(key.0 - 1)
                .ok()
                .and_then(|i| refs.get(i))
                .copied()
                .unwrap_or(f64::NAN);
            let d = ((u_az - b_az).rem_euclid(360.0) / 90.0).round() as i64 * 90;
            if rms < 0.05 {
                *deltas.entry(d % 360).or_default() += 1;
            }
            let mut fa: Vec<String> = pts
                .iter()
                .filter(|p| p.kind == 38.0 || p.kind == 37.0)
                .map(|p| format!("{:.0}/{:.0}", p.kind, p.az))
                .collect();
            fa.dedup();
            println!(
                "{} | face {key:?} n {} | u {u_az:.1} rms {rms:.3} mirror {rms_m:.3} | building {b_az:.1} (u - b = {:.1}) | {}",
                f.file_name().unwrap_or_default().to_string_lossy(),
                pts.len(),
                (u_az - b_az).rem_euclid(360.0),
                fa.join(" ")
            );
        }
    }
    println!("u - building (rounded to 90°, faces with rms < 5 cm): {deltas:?}");
}
