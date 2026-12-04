//! Far horizon of a site from the terrain model (swissALTI3D, and the combined 10 m model of
//! the neighbouring countries), read along rays through geo.admin.ch's `profile.json`.
//!
//! Each compass direction is read in two parts: a near one (fine steps, for the hills
//! around the site) and a far one (coarser steps, for the mountains up to [`FAR_M`]). The
//! elevation of the horizon towards a direction is the highest angle under which the terrain
//! is seen from the modules, the terrain lowered by the earth's curvature less the
//! atmospheric refraction.

use pv_model::Horizon;

/// Step between the compass directions [°].
pub const AZIMUTH_STEP_DEG: f64 = 5.0;
/// The near part of a ray: from the site to [`NEAR_M`], in [`NEAR_POINTS`] steps (20 m).
pub const NEAR_M: f64 = 5_000.0;
pub const NEAR_POINTS: u32 = 250;
/// The far part: from [`NEAR_M`] to [`FAR_M`], in [`FAR_POINTS`] steps (150 m).
pub const FAR_M: f64 = 80_000.0;
pub const FAR_POINTS: u32 = 500;
/// Terrain closer than this is the site's own ground (the building stands on it) [m].
pub const MIN_DISTANCE_M: f64 = 50.0;

const EARTH_RADIUS_M: f64 = 6_371_000.0;
/// Refraction coefficient of the air (the light bends with the earth: lifts far terrain).
const REFRACTION: f64 = 0.13;

/// One profile to request: direction, and the part of the ray.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ray {
    pub azimuth_deg: f64,
    pub from_m: f64,
    pub to_m: f64,
    pub points: u32,
}

/// Every profile of a horizon, direction by direction (near part, then far part).
#[must_use]
pub fn rays() -> Vec<Ray> {
    let n = (360.0 / AZIMUTH_STEP_DEG).round() as u32;
    (0..n)
        .flat_map(|k| {
            let azimuth_deg = f64::from(k) * AZIMUTH_STEP_DEG;
            [
                Ray {
                    azimuth_deg,
                    from_m: 0.0,
                    to_m: NEAR_M,
                    points: NEAR_POINTS,
                },
                Ray {
                    azimuth_deg,
                    from_m: NEAR_M,
                    to_m: FAR_M,
                    points: FAR_POINTS,
                },
            ]
        })
        .collect()
}

impl Ray {
    /// LV95 point at `distance_m` from (`east`, `north`) along the ray.
    fn at(&self, east: f64, north: f64, distance_m: f64) -> (f64, f64) {
        let (s, c) = self.azimuth_deg.to_radians().sin_cos();
        (east + distance_m * s, north + distance_m * c)
    }

    /// The `geom` parameter (GeoJSON line, LV95) of the ray's profile from the site at
    /// (`east`, `north`).
    #[must_use]
    pub fn geometry(&self, east: f64, north: f64) -> String {
        let (e0, n0) = self.at(east, north, self.from_m);
        let (e1, n1) = self.at(east, north, self.to_m);
        format!(r#"{{"type":"LineString","coordinates":[[{e0:.1},{n0:.1}],[{e1:.1},{n1:.1}]]}}"#)
    }
}

/// `(distance along the line [m], altitude [m])` of a `profile.json` answer: the combined
/// model (`COMB`), else `DTM25`, else `DTM2`; points without a height are left out.
#[must_use]
pub fn parse_profile(json: &str) -> Vec<(f64, f64)> {
    let Ok(serde_json::Value::Array(points)) = serde_json::from_str::<serde_json::Value>(json)
    else {
        return Vec::new();
    };
    points
        .iter()
        .filter_map(|p| {
            let dist = p.get("dist")?.as_f64()?;
            let alts = p.get("alts")?;
            let alt = ["COMB", "DTM25", "DTM2"]
                .iter()
                .find_map(|k| alts.get(*k).and_then(serde_json::Value::as_f64))?;
            Some((dist, alt))
        })
        .collect()
}

/// Angle [°] under which a point `distance_m` away at `altitude_m` is seen from
/// `observer_m` (curvature and refraction included).
#[must_use]
pub fn elevation_deg(observer_m: f64, distance_m: f64, altitude_m: f64) -> f64 {
    let drop = distance_m * distance_m / (2.0 * EARTH_RADIUS_M) * (1.0 - REFRACTION);
    (altitude_m - drop - observer_m)
        .atan2(distance_m)
        .to_degrees()
}

/// The horizon seen from `observer_m` [m a.s.l.] given, per ray, its profile from
/// [`parse_profile`] (distances along the ray's part). Directions without any terrain
/// height are left out; `None` when none has one.
#[must_use]
pub fn horizon(observer_m: f64, profiles: &[(Ray, Vec<(f64, f64)>)]) -> Option<Horizon> {
    let mut by_azimuth: Vec<(f64, f64)> = Vec::new();
    for (ray, points) in profiles {
        let best = points
            .iter()
            .map(|&(d, alt)| (ray.from_m + d, alt))
            .filter(|&(d, _)| d >= MIN_DISTANCE_M)
            .map(|(d, alt)| elevation_deg(observer_m, d, alt))
            .fold(f64::NEG_INFINITY, f64::max);
        if !best.is_finite() {
            continue;
        }
        match by_azimuth
            .iter_mut()
            .find(|(a, _)| (*a - ray.azimuth_deg).abs() < 1e-9)
        {
            Some(entry) => entry.1 = entry.1.max(best),
            None => by_azimuth.push((ray.azimuth_deg, best)),
        }
    }
    if by_azimuth.is_empty() {
        return None;
    }
    by_azimuth.sort_by(|a, b| a.0.total_cmp(&b.0));
    Some(Horizon {
        source: "swissALTI3D (geo.admin.ch)".to_owned(),
        // (A horizon below the site's level does not hide the sun.)
        points: by_azimuth
            .into_iter()
            .map(|(a, e)| [a, (e.max(0.0) * 10.0).round() / 10.0])
            .collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rays_cover_the_compass_twice() {
        let r = rays();
        assert_eq!(r.len(), 144);
        assert_eq!((r[0].azimuth_deg, r[0].to_m), (0.0, NEAR_M));
        assert_eq!((r[1].from_m, r[1].to_m), (NEAR_M, FAR_M));
        assert_eq!(r[143].azimuth_deg, 355.0);
        // East: the line runs towards increasing eastings.
        let g = Ray {
            azimuth_deg: 90.0,
            from_m: 0.0,
            to_m: 1000.0,
            points: 10,
        }
        .geometry(2_600_000.0, 1_200_000.0);
        assert_eq!(
            g,
            r#"{"type":"LineString","coordinates":[[2600000.0,1200000.0],[2601000.0,1200000.0]]}"#
        );
    }

    #[test]
    fn reads_the_combined_model_first() {
        let json = r#"[
            {"alts":{"COMB":1121.9,"DTM2":1120.0,"DTM25":1121.0},"dist":0,"easting":1,"northing":2},
            {"alts":{"DTM25":1143.5},"dist":64.7,"easting":1,"northing":2},
            {"alts":{"COMB":null},"dist":129.3,"easting":1,"northing":2}
        ]"#;
        assert_eq!(parse_profile(json), vec![(0.0, 1121.9), (64.7, 1143.5)]);
        assert!(parse_profile("{}").is_empty());
    }

    #[test]
    fn curvature_lowers_far_mountains() {
        // A peak 1000 m higher at 10 km: atan(0.1) less the curvature (~6.8 m).
        let e = elevation_deg(500.0, 10_000.0, 1500.0);
        assert!(
            (e - (993.2f64 / 10_000.0).atan().to_degrees()).abs() < 0.01,
            "{e}"
        );
        // Level ground 80 km away sinks below the horizontal.
        assert!(elevation_deg(500.0, 80_000.0, 500.0) < -0.2);
    }

    #[test]
    fn highest_angle_per_direction() {
        let near = |az: f64| Ray {
            azimuth_deg: az,
            from_m: 0.0,
            to_m: NEAR_M,
            points: NEAR_POINTS,
        };
        let far = |az: f64| Ray {
            from_m: NEAR_M,
            to_m: FAR_M,
            points: FAR_POINTS,
            ..near(az)
        };
        let profiles = vec![
            // South: a hill 100 m high 1 km away, then nothing higher.
            (
                near(180.0),
                vec![(0.0, 500.0), (20.0, 900.0), (1000.0, 600.0)],
            ),
            (far(180.0), vec![(0.0, 550.0)]),
            // North: flat near, a 3000 m range 40 km away (35 km into the far part).
            (near(0.0), vec![(1000.0, 500.0)]),
            (far(0.0), vec![(35_000.0, 3000.0)]),
            // West: no data.
            (near(270.0), Vec::new()),
        ];
        let h = horizon(500.0, &profiles).unwrap();
        assert_eq!(h.points.len(), 2);
        let north = h.points[0];
        let south = h.points[1];
        assert_eq!(north[0], 0.0);
        // (The 900 m point 20 m away is the site's own ground: left out.)
        assert!((south[1] - 5.7).abs() < 0.05, "{south:?}");
        // 2500 m over 40 km less ~109 m of curvature: atan(2391 / 40000).
        assert!((north[1] - 3.4).abs() < 0.05, "{north:?}");
        assert!(h.elevation(90.0) > 3.4 && h.elevation(90.0) < 5.7);
    }
}
