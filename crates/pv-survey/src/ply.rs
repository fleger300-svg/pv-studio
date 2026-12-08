//! Point clouds in binary little-endian PLY (OpenMVS's dense clouds): positions and colours;
//! other properties, list properties included, are skipped.

use crate::SurveyError;

/// Points and their colours (white without colours).
#[derive(Debug, Clone, Default)]
pub struct Cloud {
    pub xyz: Vec<[f32; 3]>,
    pub rgb: Vec<[u8; 3]>,
}

fn size(ty: &str) -> Result<usize, SurveyError> {
    Ok(match ty {
        "float" | "float32" | "int" | "uint" | "int32" | "uint32" => 4,
        "double" | "float64" => 8,
        "uchar" | "uint8" | "char" | "int8" => 1,
        "short" | "ushort" | "int16" | "uint16" => 2,
        _ => return Err(SurveyError::Format("PLY property type")),
    })
}

/// The vertices of a binary little-endian PLY (positions as `float`).
pub fn read(data: &[u8]) -> Result<Cloud, SurveyError> {
    let end = data
        .windows(11)
        .position(|w| {
            w == b"end_header
"
        })
        .ok_or(SurveyError::Format("PLY header"))?
        + 11;
    let header = String::from_utf8_lossy(&data[..end]);
    if !header.contains("binary_little_endian") {
        return Err(SurveyError::Format("PLY must be binary little-endian"));
    }
    let mut count = 0usize;
    // (name, size, list item size): a list holds a count (u8) then that many items.
    let mut props: Vec<(String, usize, usize)> = Vec::new();
    let mut in_vertex = false;
    for line in header.lines() {
        let w: Vec<&str> = line.split_whitespace().collect();
        match w.as_slice() {
            ["element", "vertex", n] => {
                count = n
                    .parse()
                    .map_err(|_| SurveyError::Format("PLY vertex count"))?;
                in_vertex = true;
            }
            ["element", ..] => in_vertex = false,
            ["property", "list", c, item, name] if in_vertex => {
                if size(c)? != 1 {
                    return Err(SurveyError::Format("PLY list count must be u8"));
                }
                props.push(((*name).to_string(), 0, size(item)?));
            }
            ["property", ty, name] if in_vertex => props.push(((*name).to_string(), size(ty)?, 0)),
            _ => {}
        }
    }
    for axis in ["x", "y", "z"] {
        if !props.iter().any(|p| p.0 == axis && p.1 == 4) {
            return Err(SurveyError::Format("PLY positions must be float"));
        }
    }
    let f = |o: usize| f32::from_le_bytes([data[o], data[o + 1], data[o + 2], data[o + 3]]);
    let mut cloud = Cloud {
        xyz: Vec::with_capacity(count),
        rgb: Vec::with_capacity(count),
    };
    let mut at = end;
    for _ in 0..count {
        let (mut p, mut c) = ([0f32; 3], [255u8; 3]);
        for (name, sz, item) in &props {
            let len = if *item > 0 {
                1 + usize::from(*data.get(at).ok_or(SurveyError::Truncated(at))?) * item
            } else {
                *sz
            };
            if at + len > data.len() {
                return Err(SurveyError::Truncated(at));
            }
            match name.as_str() {
                "x" => p[0] = f(at),
                "y" => p[1] = f(at),
                "z" => p[2] = f(at),
                "red" => c[0] = data[at],
                "green" => c[1] = data[at],
                "blue" => c[2] = data[at],
                _ => {}
            }
            at += len;
        }
        cloud.xyz.push(p);
        cloud.rgb.push(c);
    }
    Ok(cloud)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_positions_and_colours_past_lists() {
        let mut d = b"ply
format binary_little_endian 1.0
element vertex 2
property float x
property float y
property float z
property uchar red
property uchar green
property uchar blue
property list uint8 uint32 view_indices
end_header
"
        .to_vec();
        for (i, views) in [(0u8, 2u8), (1, 0)] {
            for v in [1.0f32 + f32::from(i), 2.0, 3.0] {
                d.extend_from_slice(&v.to_le_bytes());
            }
            d.extend_from_slice(&[10, 20, 30, views]);
            for k in 0..u32::from(views) {
                d.extend_from_slice(&k.to_le_bytes());
            }
        }
        let c = read(&d).unwrap();
        assert_eq!(c.xyz, vec![[1.0, 2.0, 3.0], [2.0, 2.0, 3.0]]);
        assert_eq!(c.rgb[1], [10, 20, 30]);
        assert!(read(&d[..d.len() - 3]).is_err());
    }
}
