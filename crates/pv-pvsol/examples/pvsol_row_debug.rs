//! Diagnostic: the row formations of one project, raw (corner, azimuth, rows in the face
//! frame, modules per half) beside the imported module centres, and the small boxes.
//! Usage: `cargo run -p pv-pvsol --release --example pvsol_row_debug -- <file.pvprj> [formation]`.

fn main() {
    let path = std::env::args().nth(1).expect("file");
    let only: Option<usize> = std::env::args().nth(2).and_then(|a| a.parse().ok());
    let file = pv_pvsol::read(&std::fs::read(path).unwrap()).unwrap();
    let scene = file.scene.as_ref().expect("scene");
    for m in &file.mounting_systems {
        println!("rack {m:?}");
    }
    for (k, rf) in scene.row_formations.iter().enumerate() {
        if only.is_some_and(|o| o != k) {
            continue;
        }
        for h in rf.rows.iter().flat_map(|r| &r.halves).take(2) {
            if let Some(a) = file
                .form_areas
                .get(&h.id)
                .and_then(|id| file.config.areas.iter().find(|a| &a.id == id))
            {
                println!(
                    "  half area '{}' azimuth {:.1} tilt {:.1}",
                    a.name, a.azimuth_deg, a.tilt_deg
                );
            }
        }
        println!(
            "formation {k} '{}' corner {:.2?} pos_uv {:.2?} az {:.1} rack {} face {:?}",
            rf.name, rf.corner, rf.pos_uv, rf.azimuth_deg, rf.mounting, rf.face
        );
        for (r, row) in rf.rows.iter().enumerate() {
            let halves: Vec<String> = row
                .halves
                .iter()
                .map(|h| {
                    let cols: Vec<String> = h
                        .modules
                        .iter()
                        .map(|m| format!("{}:{}", m.row, m.col))
                        .collect();
                    format!("[{}]", cols.join(" "))
                })
                .collect();
            println!(
                "  row {r} uv {:.2?} halves {}",
                row.corner_uv,
                halves.join(" ")
            );
        }
    }
    let out = pv_pvsol::import(&file, "x").unwrap();
    let p = &out.project;
    for (k, a) in p.arrays.iter().enumerate() {
        let f = p
            .roof_faces
            .iter()
            .find(|f| f.id == a.roof_face_id)
            .unwrap();
        if f.tilt_deg != 0.0 {
            continue;
        }
        let pts: Vec<String> = p
            .modules
            .iter()
            .filter(|m| m.array_id == a.id)
            .map(|m| {
                let w = f.uv_to_world(m.u, m.v);
                format!("r{}c{} ({:.2}, {:.2})", m.row, m.col, w[0], w[1])
            })
            .collect();
        println!(
            "array {k}: face az {:.1} tilt {:.1} az offset {:.0} | {}",
            f.azimuth_deg,
            a.tilt_on_roof_deg,
            a.azimuth_offset_deg,
            pts.join(" ")
        );
    }
    for ob in &p.site.objects {
        if ob.outline.len() == 4 {
            let c: Vec<String> = ob
                .outline
                .iter()
                .map(|q| format!("({:.2}, {:.2})", q[0], q[1]))
                .collect();
            println!("box {} {:?} {}", ob.name, ob.kind, c.join(" "));
        }
    }
}
