//! Suggested SIA 261 site values (reference gust pressure q_p0, snow altitude correction Δh)
//! for a location, from the values K2 Base reports used in nearby communes.
//!
//! The SIA 261 maps are not open data: `data/sia_zones_k2.json` (built by
//! `tools/k2-sia-zones.mjs` from the K2 reports we own) holds, per commune, the values those
//! reports chose. They are **suggestions** for the user to confirm, never applied silently:
//! K2 users sometimes chose differently within the same commune.

use serde::Deserialize;

/// Farthest K2 commune whose values are still suggested [m].
pub const MAX_DISTANCE_M: f64 = 10_000.0;

/// One commune of the table.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KnownCommune {
    /// Federal commune number (BFS).
    pub commune_id: u32,
    pub commune: String,
    pub postcodes: Vec<String>,
    /// LV95 point of the commune's locality [m].
    pub east_m: f64,
    pub north_m: f64,
    pub qp0_kn_m2: f64,
    pub snow_altitude_correction_m: f64,
    /// Reports read for the commune, and how many of them chose other values.
    pub reports: u32,
    pub disagreeing: u32,
}

#[derive(Deserialize)]
struct Table {
    source: String,
    communes: Vec<KnownCommune>,
}

/// A suggestion for a location.
#[derive(Debug, Clone, PartialEq)]
pub struct Suggestion {
    pub qp0_kn_m2: f64,
    pub snow_altitude_correction_m: f64,
    /// The commune the values come from.
    pub commune: String,
    /// From the location to that commune's locality [m].
    pub distance_m: f64,
    pub reports: u32,
    pub disagreeing: u32,
    /// Where the values come from, for the UI.
    pub source: String,
}

fn table() -> &'static Table {
    static TABLE: std::sync::OnceLock<Table> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| {
        serde_json::from_str(include_str!("../data/sia_zones_k2.json")).unwrap_or(Table {
            source: String::new(),
            communes: Vec::new(),
        })
    })
}

/// The values of the nearest K2 commune within [`MAX_DISTANCE_M`] of the LV95 point, if any.
#[must_use]
pub fn suggest(east_m: f64, north_m: f64) -> Option<Suggestion> {
    let t = table();
    t.communes
        .iter()
        .map(|c| ((c.east_m - east_m).hypot(c.north_m - north_m), c))
        .filter(|(d, _)| *d <= MAX_DISTANCE_M)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(d, c)| Suggestion {
            qp0_kn_m2: c.qp0_kn_m2,
            snow_altitude_correction_m: c.snow_altitude_correction_m,
            commune: c.commune.clone(),
            distance_m: d,
            reports: c.reports,
            disagreeing: c.disagreeing,
            source: t.source.clone(),
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_loads_and_values_are_sia_steps() {
        let t = table();
        assert!(t.communes.len() >= 40, "{}", t.communes.len());
        for c in &t.communes {
            assert!((0.9..=3.3).contains(&c.qp0_kn_m2), "{}", c.commune);
            assert!(
                [-200.0, 0.0, 200.0, 400.0, 500.0].contains(&c.snow_altitude_correction_m),
                "{} {}",
                c.commune,
                c.snow_altitude_correction_m
            );
            // LV95 bounds of Switzerland.
            assert!((2_480_000.0..2_840_000.0).contains(&c.east_m));
            assert!((1_070_000.0..1_300_000.0).contains(&c.north_m));
        }
    }

    #[test]
    fn nearest_commune_within_reach() {
        let any = &table().communes[0];
        let s = suggest(any.east_m + 300.0, any.north_m).expect("near");
        assert!(s.distance_m <= 300.0 + 1e-9);
        // Far out of every known commune (Lake Constance east end, far from the corpus).
        assert!(suggest(2_760_000.0, 1_290_000.0).is_none());
    }
}
