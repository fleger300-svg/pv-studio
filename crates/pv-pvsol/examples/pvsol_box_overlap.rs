//! Reading of PV*SOL's boxes (chimneys, vent pipes, party walls) checked on a corpus: PV*SOL
//! keeps modules off its objects, so with the right reading no module centre falls inside a
//! box. Counts the module centres inside the small boxes (diagonal ≤ 6 m) of their own
//! building for several readings of the box's `Position`: the corner (current), the centre,
//! or the corner with the sides going the other way along local x, z or both.
//! Usage: `cargo run -p pv-pvsol --release --example pvsol_box_overlap -- <dir>`.

use std::path::{Path, PathBuf};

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

const READINGS: [(&str, f64, f64); 5] = [
    ("corner", 0.0, 0.0),
    ("centre", 0.5, 0.5),
    ("-x", 1.0, 0.0),
    ("-z", 0.0, 1.0),
    ("-x-z", 1.0, 1.0),
];

fn inside(p: [f64; 2], o: [f64; 2], v1: [f64; 2], v3: [f64; 2]) -> bool {
    // p = o + s v1 + t v3 with s, t in (0, 1), a little inside the edges.
    let det = v1[0] * v3[1] - v1[1] * v3[0];
    if det.abs() < 1e-9 {
        return false;
    }
    let d = [p[0] - o[0], p[1] - o[1]];
    let s = (d[0] * v3[1] - d[1] * v3[0]) / det;
    let t = (v1[0] * d[1] - v1[1] * d[0]) / det;
    let m = 0.02;
    s > m && s < 1.0 - m && t > m && t < 1.0 - m
}

fn counts(path: &Path) -> Option<[usize; 5]> {
    let file = pv_pvsol::read(&std::fs::read(path).ok()?).ok()?;
    let p = pv_pvsol::import(&file, "x").ok()?.project;
    let centres: Vec<[f64; 2]> = p
        .modules
        .iter()
        .filter_map(|m| {
            let (_, f) = p.module_context(m)?;
            let w = f.uv_to_world(m.u, m.v);
            Some([w[0], w[1]])
        })
        .collect();
    let mut out = [0usize; 5];
    for ob in &p.site.objects {
        let o = &ob.outline;
        if o.len() != 4
            || (o[2][0] - o[0][0]).hypot(o[2][1] - o[0][1]) > 6.0
            || !matches!(
                ob.kind,
                pv_model::ShadingObjectKind::RoofFixture | pv_model::ShadingObjectKind::Wall
            )
        {
            continue;
        }
        let v1 = [o[1][0] - o[0][0], o[1][1] - o[0][1]];
        let v3 = [o[3][0] - o[0][0], o[3][1] - o[0][1]];
        for (k, (_, a, b)) in READINGS.iter().enumerate() {
            let corner = [
                o[0][0] - a * v1[0] - b * v3[0],
                o[0][1] - a * v1[1] - b * v3[1],
            ];
            out[k] += centres
                .iter()
                .filter(|c| inside(**c, corner, v1, v3))
                .count();
        }
    }
    Some(out)
}

fn main() {
    let dir = std::env::args().nth(1).expect("directory");
    let mut files = Vec::new();
    walk(Path::new(&dir), &mut files);
    let rows: Vec<([usize; 5], String)> = std::thread::scope(|s| {
        let chunk = files.len().div_ceil(16).max(1);
        let handles: Vec<_> = files
            .chunks(chunk)
            .map(|part| {
                s.spawn(move || {
                    part.iter()
                        .filter_map(|f| {
                            Some((counts(f)?, f.file_name()?.to_string_lossy().into_owned()))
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
    let mut total = [0usize; 5];
    let mut projects = [0usize; 5];
    for (c, name) in &rows {
        for k in 0..5 {
            total[k] += c[k];
            projects[k] += usize::from(c[k] > 0);
        }
        if c.iter().any(|&x| x > 0) {
            println!("  {c:?}  {name}");
        }
    }
    println!("{} projects", rows.len());
    for (k, (name, _, _)) in READINGS.iter().enumerate() {
        println!(
            "{name:>7}: {:5} module centres inside a box, in {:3} projects",
            total[k], projects[k]
        );
    }
}
