//! Placement of PV*SOL's module rows checked on a corpus: PV*SOL keeps modules apart and off
//! its objects, so with the right placement no two row modules overlap and no row module
//! overlaps a small box (chimney, vent, party wall). Counts, per project and in all, the
//! overlapping pairs of row-module footprints (shrunk by `SHRINK_M` on each side) and the
//! row modules overlapping a box.
//! Usage: `cargo run -p pv-pvsol --release --example pvsol_row_overlap -- <dir>` (`LIST=1`
//! prints every project with an overlap).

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

const SHRINK_M: f64 = 0.05;

type Quad = [[f64; 2]; 4];

/// Separating-axis test of two convex quads.
fn overlap(a: &Quad, b: &Quad) -> bool {
    for q in [a, b] {
        for i in 0..4 {
            let (p, r) = (q[i], q[(i + 1) % 4]);
            let n = [r[1] - p[1], p[0] - r[0]];
            let proj = |s: &Quad| {
                s.iter()
                    .map(|c| c[0] * n[0] + c[1] * n[1])
                    .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), x| {
                        (lo.min(x), hi.max(x))
                    })
            };
            let (a0, a1) = proj(a);
            let (b0, b1) = proj(b);
            if a1 <= b0 || b1 <= a0 {
                return false;
            }
        }
    }
    true
}

fn counts(path: &Path) -> Option<(usize, usize, usize)> {
    let file = pv_pvsol::read(&std::fs::read(path).ok()?).ok()?;
    let p = pv_pvsol::import(&file, "x").ok()?.project;
    let mut quads: Vec<(pv_model::ArrayId, Quad)> = Vec::new();
    for m in &p.modules {
        let Some((a, f)) = p.module_context(m) else {
            continue;
        };
        if f.tilt_deg != 0.0 {
            continue;
        }
        let landscape = matches!(a.orientation, pv_model::Orientation::Landscape);
        let (along, slant) = if landscape {
            (a.module_length_m, a.module_width_m)
        } else {
            (a.module_width_m, a.module_length_m)
        };
        let d = slant * a.tilt_on_roof_deg.to_radians().cos();
        let (hu, hv) = (along / 2.0 - SHRINK_M, d / 2.0 - SHRINK_M);
        let q = [(-hu, -hv), (hu, -hv), (hu, hv), (-hu, hv)].map(|(du, dv)| {
            let w = f.uv_to_world(m.u + du, m.v + dv);
            [w[0], w[1]]
        });
        quads.push((m.array_id, q));
    }
    let mut pairs = 0;
    for i in 0..quads.len() {
        for j in i + 1..quads.len() {
            if overlap(&quads[i].1, &quads[j].1) {
                pairs += 1;
                if std::env::var("PAIRS").is_ok() {
                    let at = |id: pv_model::ArrayId| {
                        let k = p
                            .arrays
                            .iter()
                            .position(|a| a.id == id)
                            .unwrap_or(usize::MAX);
                        let face = p
                            .arrays
                            .get(k)
                            .and_then(|a| p.roof_faces.iter().find(|f| f.id == a.roof_face_id))
                            .map_or(String::new(), |f| f.name.clone());
                        format!("array {k} ({face})")
                    };
                    println!("  pair {} / {}", at(quads[i].0), at(quads[j].0));
                }
            }
        }
    }
    let boxes: Vec<Quad> = p
        .site
        .objects
        .iter()
        .filter(|o| {
            o.outline.len() == 4
                && (o.outline[2][0] - o.outline[0][0]).hypot(o.outline[2][1] - o.outline[0][1])
                    <= 6.0
                && matches!(
                    o.kind,
                    pv_model::ShadingObjectKind::RoofFixture | pv_model::ShadingObjectKind::Wall
                )
        })
        .map(|o| std::array::from_fn(|k| [o.outline[k][0], o.outline[k][1]]))
        .collect();
    let on_box = quads
        .iter()
        .filter(|(_, q)| boxes.iter().any(|b| overlap(q, b)))
        .count();
    Some((quads.len(), pairs, on_box))
}

fn main() {
    let dir = std::env::args().nth(1).expect("dir");
    let mut files = Vec::new();
    walk(Path::new(&dir), &mut files);
    let list = std::env::var("LIST").is_ok();
    let (mut projects, mut modules, mut pairs, mut on_box, mut bad) = (0, 0, 0, 0, 0);
    for f in &files {
        let Some((n, pr, b)) = counts(f) else {
            continue;
        };
        if n == 0 {
            continue;
        }
        projects += 1;
        modules += n;
        pairs += pr;
        on_box += b;
        if pr + b > 0 {
            bad += 1;
            if list {
                println!(
                    "{:>5} row modules | {pr:>4} overlapping pairs | {b:>4} on a box | {}",
                    n,
                    f.file_name().unwrap_or_default().to_string_lossy()
                );
            }
        }
    }
    println!(
        "{projects} projects with row modules, {modules} modules: {pairs} overlapping pairs, \
         {on_box} modules on a box; {bad} projects with an overlap"
    );
}
