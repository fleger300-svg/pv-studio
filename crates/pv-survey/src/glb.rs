//! A placed survey model as a binary glTF (`.glb`) for the 3-D view: one mesh, its photo
//! texture embedded (PNG), unlit like the drone's reconstruction.
//!
//! Positions are in the project's frame convention, `z` up (east, north, height above
//! `origin`), as the drone model: the view places them with a plain shift. Texture `v`
//! is turned to glTF's (rows from the top).

use crate::mesh::{Model, Placement};

const GLTF_MAGIC: u32 = 0x4654_6C67;
const CHUNK_JSON: u32 = 0x4E4F_534A;
const CHUNK_BIN: u32 = 0x004E_4942;
const FLOAT: u32 = 5126;

fn pad(buf: &mut Vec<u8>, with: u8) {
    while !buf.len().is_multiple_of(4) {
        buf.push(with);
    }
}

/// The model placed by `pl`, relative to `origin` (LV95 east, north, altitude), with the
/// texture `png` (when given) as a `.glb`.
#[must_use]
pub fn write(model: &Model, pl: &Placement, origin: [f64; 3], png: Option<&[u8]>) -> Vec<u8> {
    let mut positions: Vec<f32> = Vec::with_capacity(model.triangles.len() * 9);
    let mut uvs: Vec<f32> = Vec::with_capacity(model.triangles.len() * 6);
    let mut lo = [f32::INFINITY; 3];
    let mut hi = [f32::NEG_INFINITY; 3];
    for t in &model.triangles {
        for k in 0..3 {
            let p = pl.place(model.points[t.corners[k]]);
            let q = [
                (p[0] - origin[0]) as f32,
                (p[1] - origin[1]) as f32,
                (p[2] - origin[2]) as f32,
            ];
            for i in 0..3 {
                lo[i] = lo[i].min(q[i]);
                hi[i] = hi[i].max(q[i]);
            }
            positions.extend(q);
            let uv = t.uv[k]
                .and_then(|i| model.uvs.get(i))
                .copied()
                .unwrap_or([0.0, 0.0]);
            uvs.extend([uv[0] as f32, (1.0 - uv[1]) as f32]);
        }
    }
    let count = positions.len() / 3;
    let mut bin: Vec<u8> = Vec::new();
    for x in &positions {
        bin.extend(x.to_le_bytes());
    }
    let uv_at = bin.len();
    for x in &uvs {
        bin.extend(x.to_le_bytes());
    }
    let image = png.map(|png| {
        let at = bin.len();
        bin.extend_from_slice(png);
        (at, png.len())
    });
    pad(&mut bin, 0);

    let mut views = vec![
        serde_json::json!({ "buffer": 0, "byteOffset": 0, "byteLength": uv_at }),
        serde_json::json!({ "buffer": 0, "byteOffset": uv_at, "byteLength": uvs.len() * 4 }),
    ];
    let mut material = serde_json::json!({
        "doubleSided": true,
        "extensions": { "KHR_materials_unlit": {} },
        "pbrMetallicRoughness": { "metallicFactor": 0.0, "roughnessFactor": 1.0,
            "baseColorFactor": [0.75, 0.75, 0.75, 1.0] },
    });
    let mut doc = serde_json::json!({
        "asset": { "version": "2.0", "generator": "PV Studio" },
        "extensionsUsed": ["KHR_materials_unlit"],
        "scene": 0,
        "scenes": [{ "nodes": [0] }],
        "nodes": [{ "mesh": 0, "name": "survey model" }],
        "meshes": [{ "primitives": [{
            "attributes": { "POSITION": 0, "TEXCOORD_0": 1 },
            "material": 0,
        }] }],
        "accessors": [
            { "bufferView": 0, "componentType": FLOAT, "count": count, "type": "VEC3",
              "min": lo, "max": hi },
            { "bufferView": 1, "componentType": FLOAT, "count": count, "type": "VEC2" },
        ],
        "buffers": [{ "byteLength": bin.len() }],
    });
    if let Some((at, len)) = image {
        views.push(serde_json::json!({ "buffer": 0, "byteOffset": at, "byteLength": len }));
        doc["images"] = serde_json::json!([{ "bufferView": 2, "mimeType": "image/png" }]);
        doc["samplers"] = serde_json::json!([{ "magFilter": 9729, "minFilter": 9987 }]);
        doc["textures"] = serde_json::json!([{ "source": 0, "sampler": 0 }]);
        material["pbrMetallicRoughness"]["baseColorTexture"] = serde_json::json!({ "index": 0 });
        material["pbrMetallicRoughness"]["baseColorFactor"] =
            serde_json::json!([1.0, 1.0, 1.0, 1.0]);
    }
    doc["bufferViews"] = serde_json::Value::Array(views);
    doc["materials"] = serde_json::json!([material]);

    let mut json = serde_json::to_vec(&doc).unwrap_or_default();
    pad(&mut json, b' ');
    let total = 12 + 8 + json.len() + 8 + bin.len();
    let mut out = Vec::with_capacity(total);
    out.extend(GLTF_MAGIC.to_le_bytes());
    out.extend(2u32.to_le_bytes());
    out.extend((total as u32).to_le_bytes());
    out.extend((json.len() as u32).to_le_bytes());
    out.extend(CHUNK_JSON.to_le_bytes());
    out.extend(json);
    out.extend((bin.len() as u32).to_le_bytes());
    out.extend(CHUNK_BIN.to_le_bytes());
    out.extend(bin);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::Triangle;

    #[test]
    fn writes_a_valid_glb_with_its_texture() {
        let model = Model {
            points: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 2.0]],
            uvs: vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]],
            triangles: vec![Triangle {
                corners: [0, 1, 2],
                uv: [Some(0), Some(1), Some(2)],
            }],
            libraries: Vec::new(),
        };
        let pl = Placement {
            turn_deg: 90.0,
            east_m: 100.0,
            north_m: 200.0,
            base_m: 400.0,
            score: 1.0,
            spread_m: 0.0,
        };
        let glb = write(&model, &pl, [100.0, 200.0, 395.0], Some(b"\x89PNG...."));
        let u32_at = |i: usize| u32::from_le_bytes(glb[i..i + 4].try_into().unwrap());
        assert_eq!(u32_at(0), GLTF_MAGIC);
        assert_eq!(u32_at(8) as usize, glb.len());
        let json_len = u32_at(12) as usize;
        assert_eq!(u32_at(16), CHUNK_JSON);
        let doc: serde_json::Value = serde_json::from_slice(&glb[20..20 + json_len]).unwrap();
        assert_eq!(doc["accessors"][0]["count"], 3);
        assert_eq!(doc["images"][0]["mimeType"], "image/png");
        let bin_at = 20 + json_len;
        assert_eq!(u32_at(bin_at + 4), CHUNK_BIN);
        let f = |i: usize| {
            f32::from_le_bytes(
                glb[bin_at + 8 + 4 * i..bin_at + 12 + 4 * i]
                    .try_into()
                    .unwrap(),
            )
        };
        // Second corner (1, 0, 0) turned 90°: (0, 1), 5 m above the origin.
        assert!(f(3).abs() < 1e-5 && (f(4) - 1.0).abs() < 1e-5 && (f(5) - 5.0).abs() < 1e-5);
        // Texture v turned: the third corner's v = 1 becomes 0.
        assert!(f(9 + 5).abs() < 1e-6);
    }
}
