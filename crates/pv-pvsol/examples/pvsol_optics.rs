//! Checks the modules' own reflection and low-light settings (`compare::module_optics`):
//! for every project of the corpus whose modules switch them, the reflection and low-light
//! steps against PV*SOL's, with PV Studio's default models and with the project's settings.
//! Usage: `cargo run -p pv-pvsol --release --example pvsol_optics -- <dir>`.

use std::path::{Path, PathBuf};

use pv_pvsol::compare::{assumptions_like, compare_with, module_optics};
use pv_solar::SimulationAssumptions;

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

fn steps(c: &pv_pvsol::compare::Comparison) -> Option<(f64, f64, f64)> {
    let r = |k: &str| {
        let r = c.rows.iter().find(|r| r.key == k)?;
        Some(r.pvstudio - r.pvsol)
    };
    Some((r("reflection")?, r("lowLight")?, c.energy_gap()? * 100.0))
}

fn main() {
    let dir = std::env::args().nth(1).expect("directory");
    let mut files = Vec::new();
    walk(Path::new(&dir), &mut files);
    files.sort();
    let (mut seen, mut switched) = (0, 0);
    let mut before_within = 0;
    let mut after_within = 0;
    for path in files {
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        let Ok(file) = pv_pvsol::read(&bytes) else {
            continue;
        };
        if file.results.is_none() {
            continue;
        }
        seen += 1;
        let o = module_optics(&file);
        if !o.no_reflection && o.low_light_a.is_none() {
            continue;
        }
        switched += 1;
        let Ok(out) = pv_pvsol::import(&file, "x") else {
            continue;
        };
        let after = assumptions_like(&file);
        let defaults = SimulationAssumptions::default();
        let before = SimulationAssumptions {
            iam_b0: defaults.iam_b0,
            iam_diffuse: defaults.iam_diffuse,
            low_light_a: defaults.low_light_a,
            ..after
        };
        let (Some(b), Some(a)) = (
            compare_with(&file, &out.project, before)
                .as_ref()
                .and_then(steps),
            compare_with(&file, &out.project, after)
                .as_ref()
                .and_then(steps),
        ) else {
            continue;
        };
        before_within += usize::from(b.2.abs() <= 3.0);
        after_within += usize::from(a.2.abs() <= 3.0);
        println!(
            "{:<70} refl {:+.2} → {:+.2} pt | low light {:+.2} → {:+.2} pt | energy {:+.2} → {:+.2} % | {:?}",
            path.file_name().unwrap_or_default().to_string_lossy(),
            b.0,
            a.0,
            b.1,
            a.1,
            b.2,
            a.2,
            o
        );
    }
    println!(
        "{seen} simulated projects, {switched} with own settings; energy within 3 %: {before_within} → {after_within}"
    );
}
