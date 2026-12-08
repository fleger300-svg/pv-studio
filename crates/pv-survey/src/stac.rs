//! Finding the swissSURFACE3D Raster tiles of a square: swisstopo's STAC catalogue lists one
//! item per 1 km tile and survey year; the most recent of each tile is kept.

/// The STAC items of swissSURFACE3D Raster (surface model: roofs, trees).
pub const SURFACE: &str =
    "https://data.geo.admin.ch/api/stac/v1/collections/ch.swisstopo.swisssurface3d-raster/items";
/// The STAC items of swissALTI3D (terrain model).
pub const TERRAIN: &str =
    "https://data.geo.admin.ch/api/stac/v1/collections/ch.swisstopo.swissalti3d/items";

/// One tile to read.
#[derive(Debug, Clone, PartialEq)]
pub struct Tile {
    /// Item id (`swisssurface3d-raster_2025_2537-1152`), also the cache name.
    pub id: String,
    pub year: u32,
    /// The 0.5 m cloud-optimised GeoTIFF.
    pub href: String,
}

/// Approximate WGS84 `(lat, lon)` [°] of LV95 `(east, north)` (swisstopo's formulas, ~1 m).
#[must_use]
pub fn lv95_to_wgs84(east: f64, north: f64) -> (f64, f64) {
    let y = (east - 2_600_000.0) / 1e6;
    let x = (north - 1_200_000.0) / 1e6;
    let lon =
        2.677_909_4 + 4.728_982 * y + 0.791_484 * y * x + 0.130_6 * y * x * x - 0.043_6 * y * y * y;
    let lat = 16.902_389_2 + 3.238_272 * x
        - 0.270_978 * y * y
        - 0.002_528 * x * x
        - 0.044_7 * y * y * x
        - 0.014_0 * x * x * x;
    (lat * 100.0 / 36.0, lon * 100.0 / 36.0)
}

/// The catalogue query for the LV95 square `[west, south, east, north]` (a little wider in
/// WGS84, the tiles are then filtered by their own coordinates).
#[must_use]
pub fn query(collection: &str, window: [f64; 4]) -> String {
    let [w, s, e, n] = window;
    let (lat0, lon0) = lv95_to_wgs84(w - 50.0, s - 50.0);
    let (lat1, lon1) = lv95_to_wgs84(e + 50.0, n + 50.0);
    format!(
        "{collection}?bbox={:.5},{:.5},{:.5},{:.5}&limit=100",
        lon0.min(lon1),
        lat0.min(lat1),
        lon0.max(lon1),
        lat0.max(lat1)
    )
}

/// The tiles of the catalogue's answer that touch the LV95 `window`, the most recent survey
/// of each.
#[must_use]
pub fn pick(json: &str, window: [f64; 4]) -> Vec<Tile> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(json) else {
        return Vec::new();
    };
    let [w, s, e, n] = window;
    let mut best: std::collections::BTreeMap<(i64, i64), Tile> = std::collections::BTreeMap::new();
    for f in v["features"].as_array().into_iter().flatten() {
        let Some(id) = f["id"].as_str() else { continue };
        let parts: Vec<&str> = id.split('_').collect();
        let (Some(year), Some(km)) = (
            parts.get(1).and_then(|y| y.parse::<u32>().ok()),
            parts.get(2).and_then(|k| {
                let (a, b) = k.split_once('-')?;
                Some((a.parse::<i64>().ok()?, b.parse::<i64>().ok()?))
            }),
        ) else {
            continue;
        };
        let (west, south) = (km.0 as f64 * 1000.0, km.1 as f64 * 1000.0);
        if west >= e || west + 1000.0 <= w || south >= n || south + 1000.0 <= s {
            continue;
        }
        let href = f["assets"].as_object().and_then(|a| {
            a.iter()
                .find(|(k, _)| k.contains("_0.5_") && k.ends_with(".tif"))
                .and_then(|(_, x)| x["href"].as_str())
        });
        let Some(href) = href else { continue };
        let tile = Tile {
            id: id.to_owned(),
            year,
            href: href.to_owned(),
        };
        match best.get(&km) {
            Some(t) if t.year >= year => {}
            _ => {
                best.insert(km, tile);
            }
        }
    }
    best.into_values().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_lv95_back_to_wgs84() {
        let (e, n) = pv_model::wgs84_to_lv95(46.52, 6.63);
        let (lat, lon) = lv95_to_wgs84(e, n);
        assert!((lat - 46.52).abs() < 2e-5 && (lon - 6.63).abs() < 2e-5);
    }

    #[test]
    fn keeps_the_latest_survey_of_the_tiles_in_the_window() {
        let item = |year: u32, km: &str| {
            let id = format!("swisssurface3d-raster_{year}_{km}");
            format!(
                r#"{{"id":"{id}","assets":{{"{id}_0.5_2056_5728.tif":{{"href":"https://x/{id}.tif"}},"{id}_0.5_2056_5728.xyz.zip":{{"href":"z"}}}}}}"#
            )
        };
        let json = format!(
            r#"{{"features":[{},{},{},{}]}}"#,
            item(2019, "2537-1152"),
            item(2025, "2537-1152"),
            item(2025, "2538-1152"),
            item(2025, "2540-1152")
        );
        let t = pick(&json, [2_537_900.0, 1_152_400.0, 2_538_100.0, 1_152_600.0]);
        assert_eq!(t.len(), 2);
        assert_eq!(t[0].year, 2025);
        assert!(t[0]
            .href
            .ends_with("swisssurface3d-raster_2025_2537-1152.tif"));
        assert!(t[1].id.ends_with("2538-1152"));
    }
}
