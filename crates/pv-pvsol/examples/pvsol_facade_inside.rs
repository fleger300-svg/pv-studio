//! Diagnostic: for one imported project, the facade modules (steep faces) whose centre lies
//! inside the footprint of an imported shading object, and how deep inside (distance to the
//! nearest outline edge). Usage:
//! `cargo run -p pv-pvsol --release --example pvsol_facade_inside -- <file.pvprj>`.

fn edge_distance(poly: &[[f64; 2]], p: [f64; 2]) -> f64 {
    let mut best = f64::INFINITY;
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let l2 = dx * dx + dy * dy;
        let t = if l2 > 0.0 {
            (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let (qx, qy) = (a[0] + t * dx - p[0], a[1] + t * dy - p[1]);
        best = best.min((qx * qx + qy * qy).sqrt());
    }
    best
}

fn inside(poly: &[[f64; 2]], p: [f64; 2]) -> bool {
    let mut c = false;
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
        if (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < a[0] + (p[1] - a[1]) * (b[0] - a[0]) / (b[1] - a[1])
        {
            c = !c;
        }
    }
    c
}

fn main() {
    let path = std::env::args().nth(1).expect("file");
    let file = pv_pvsol::read(&std::fs::read(path).unwrap()).unwrap();
    let p = pv_pvsol::import(&file, "x").unwrap().project;
    for o in &p.site.objects {
        let base = o.outline.iter().map(|q| q[2]).fold(f64::INFINITY, f64::min);
        println!(
            "object {:?} {} | base {:.2} height {:.2} | outline {:?}",
            o.kind,
            o.name,
            base,
            o.height_m,
            o.outline
                .iter()
                .map(|q| [
                    (q[0] * 100.0).round() / 100.0,
                    (q[1] * 100.0).round() / 100.0
                ])
                .collect::<Vec<_>>()
        );
    }
    // Beam shade per steep array for a few sun positions, with every object, then without
    // each object in turn.
    let suns = [(120.0, 20.0), (135.0, 35.0), (180.0, 45.0), (225.0, 30.0)];
    let report = |label: &str, q: &pv_model::Project| {
        let mut model = pv_solar::shade::ShadeModel::new(q);
        for (i, a) in q.arrays.iter().enumerate() {
            let Some(f) = q.roof_face(a.roof_face_id) else {
                continue;
            };
            if f.tilt_deg < 60.0 && i != 9 {
                continue;
            }
            let v: Vec<String> = suns
                .iter()
                .map(|&(az, el)| {
                    format!(
                        "{:.2}",
                        model.beam_shade(a.id, pv_solar::shade::bin_of(az, el), 6)
                    )
                })
                .collect();
            println!(
                "  {label:<14} array {i} (face az {:.0} tilt {:.0}): {v:?}",
                f.azimuth_deg, f.tilt_deg
            );
        }
    };
    report("all", &p);
    for k in 0..p.site.objects.len() {
        let mut q = p.clone();
        let o = q.site.objects.remove(k);
        report(&format!("no {}", o.name), &q);
    }
    {
        let mut q = p.clone();
        q.site.surroundings = None;
        report("no surroundings", &q);
        let mut q = p.clone();
        q.buildings.clear();
        report("no buildings", &q);
        for k in 0..p.buildings.len() {
            let b = &p.buildings[k];
            println!(
                "building {k} {} | origin {:?} eave {:.2} | footprint {:?}",
                b.name, b.origin, b.eave_height_m, b.footprint
            );
            let faces: Vec<_> = p
                .roof_faces
                .iter()
                .filter(|f| f.building_id == b.id)
                .map(|f| (f.azimuth_deg.round(), f.tilt_deg.round()))
                .collect();
            println!("    faces (az, tilt): {faces:?}");
            let mut q = p.clone();
            q.buildings.remove(k);
            report(&format!("no bldg {k}"), &q);
        }
    }
    for (k, m) in p.modules.iter().enumerate() {
        let Some((a, f)) = p.module_context(m) else {
            continue;
        };
        if f.tilt_deg < 60.0 {
            continue;
        }
        let w = f.uv_to_world(m.u, m.v);
        for o in &p.site.objects {
            let poly: Vec<[f64; 2]> = o.outline.iter().map(|q| [q[0], q[1]]).collect();
            if poly.len() < 3 || !inside(&poly, [w[0], w[1]]) {
                continue;
            }
            let base = o.outline.iter().map(|q| q[2]).fold(f64::INFINITY, f64::min);
            println!(
                "module {k} array {:?} tilt {:.0} | E {:.2} N {:.2} up {:.2} | inside {} by {:.3} m (top {:.2})",
                p.arrays.iter().position(|x| x.id == a.id),
                f.tilt_deg,
                w[0],
                w[1],
                w[2],
                o.name,
                edge_distance(&poly, [w[0], w[1]]),
                base + o.height_m
            );
        }
    }
}
