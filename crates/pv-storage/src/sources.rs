//! Tariffs from the free Swiss open services (the network calls are in the app; parsing
//! here, tested offline):
//!
//! - **ElCom** (LINDAS, SPARQL without a key): the regulated tariffs of each municipality,
//!   per year, consumer category (H1–H8, C1–C7) and product (standard, cheapest), in
//!   Rp./kWh without VAT: energy, grid use, municipal charges and the federal grid
//!   surcharge.
//! - **geo.admin.ch**: the municipality (BFS number) at the project's coordinates.
//! - **Groupe E** and **EKZ** dynamic tariffs (15-minute prices, about a year of history),
//!   turned into an hourly curve of the 365-day year of the simulation.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use specta::Type;

use pv_model::HOURS_PER_YEAR;

/// ElCom's linked-data cube of the electricity tariffs.
pub const ELCOM_ENDPOINT: &str = "https://lindas.admin.ch/query";

/// A municipality of Switzerland.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Municipality {
    /// BFS number.
    pub bfs: u32,
    pub name: String,
    pub canton: String,
}

/// The current municipality in a geo.admin.ch `identify` answer on the layer
/// `ch.swisstopo.swissboundaries3d-gemeinde-flaeche.fill` (the layer also holds the
/// historical ones).
#[must_use]
pub fn parse_municipality(json: &str) -> Option<Municipality> {
    let v: Value = serde_json::from_str(json).ok()?;
    let results = v.get("results")?.as_array()?;
    let attrs = |r: &Value| r.get("attributes").cloned();
    let pick = results
        .iter()
        .filter_map(attrs)
        .filter(|a| a.get("objektart_lookup").and_then(Value::as_str) != Some("see"))
        .max_by_key(|a| {
            (
                a.get("is_current_jahr").and_then(Value::as_bool) == Some(true),
                a.get("jahr").and_then(Value::as_u64).unwrap_or(0),
            )
        })?;
    Some(Municipality {
        bfs: u32::try_from(pick.get("gde_nr")?.as_u64()?).ok()?,
        name: pick.get("gemname")?.as_str()?.to_owned(),
        canton: pick
            .get("kanton")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
    })
}

/// One regulated tariff of a municipality [Rp./kWh, without VAT]. The total is the mean
/// price of the category's typical customer, fixed costs (metering, basic fees, power price)
/// spread over its consumption; `variable_rp` is what each kWh not bought saves.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ElcomTariff {
    pub year: u32,
    /// Grid operator.
    pub operator: String,
    /// Consumer category: H1–H8 (households), C1–C7 (businesses).
    pub category: String,
    /// `standard` or `cheapest`.
    pub product: String,
    pub total_rp: f64,
    /// Energy and grid use per kWh (working prices, without their fixed parts).
    pub energy_rp: f64,
    pub grid_rp: f64,
    /// Municipal charges.
    pub charges_rp: f64,
    /// Federal grid surcharge.
    pub aid_fee_rp: f64,
    /// Metering, spread over the consumption.
    pub metering_rp: f64,
    /// Price per kWh: energy and grid working prices, charges and surcharge.
    pub variable_rp: f64,
}

/// SPARQL query of the tariffs of municipality `bfs` from `from_year` on.
#[must_use]
pub fn elcom_query(bfs: u32, from_year: u32) -> String {
    format!(
        r#"PREFIX schema: <http://schema.org/>
PREFIX cube: <https://cube.link/>
PREFIX elcom: <https://energy.ld.admin.ch/elcom/electricityprice/dimension/>
SELECT ?period ?category ?product ?opname ?total ?energy ?gridusage ?charge ?aidfee
       ?metering ?energywork ?gridwork WHERE {{
  <https://energy.ld.admin.ch/elcom/electricityprice> cube:observationSet/cube:observation ?obs .
  ?obs elcom:municipality <https://ld.admin.ch/municipality/{bfs}> ;
       elcom:period ?period ; elcom:category ?category ; elcom:operator ?operator ;
       elcom:total ?total ; elcom:energy ?energy ; elcom:gridusage ?gridusage ;
       elcom:charge ?charge ; elcom:aidfee ?aidfee .
  OPTIONAL {{ ?obs elcom:product ?product }}
  OPTIONAL {{ ?obs elcom:meteringrate ?metering }}
  OPTIONAL {{ ?obs elcom:energyworkingprice ?energywork }}
  OPTIONAL {{ ?obs elcom:gridworkingprice ?gridwork }}
  OPTIONAL {{ ?operator schema:name ?opname }}
  FILTER(?period >= "{from_year}"^^<http://www.w3.org/2001/XMLSchema#gYear>)
}}"#
    )
}

/// The tariffs of a SPARQL JSON answer to [`elcom_query`], sorted by year (latest first),
/// category and product.
#[must_use]
pub fn parse_elcom(json: &str) -> Vec<ElcomTariff> {
    let Ok(v) = serde_json::from_str::<Value>(json) else {
        return Vec::new();
    };
    let Some(rows) = v
        .get("results")
        .and_then(|r| r.get("bindings"))
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };
    let text = |r: &Value, k: &str| -> Option<String> {
        Some(r.get(k)?.get("value")?.as_str()?.to_owned())
    };
    let last = |s: String| s.rsplit('/').next().unwrap_or_default().to_owned();
    let num = |r: &Value, k: &str| text(r, k).and_then(|s| s.parse::<f64>().ok());
    let mut out: Vec<ElcomTariff> = rows
        .iter()
        .filter_map(|r| {
            let energy = num(r, "energy").unwrap_or(0.0);
            let grid = num(r, "gridusage").unwrap_or(0.0);
            let charges = num(r, "charge").unwrap_or(0.0);
            let aid_fee = num(r, "aidfee").unwrap_or(0.0);
            // Working prices when given (0 is "not split"), else the energy and grid parts.
            let work = |k: &str, whole: f64| num(r, k).filter(|v| *v > 0.0).unwrap_or(whole);
            let (energy, grid) = (work("energywork", energy), work("gridwork", grid));
            Some(ElcomTariff {
                year: text(r, "period")?.get(..4)?.parse().ok()?,
                operator: text(r, "opname").unwrap_or_default(),
                category: last(text(r, "category")?),
                product: text(r, "product").map_or_else(|| "standard".to_owned(), last),
                total_rp: num(r, "total")?,
                energy_rp: energy,
                grid_rp: grid,
                charges_rp: charges,
                aid_fee_rp: aid_fee,
                metering_rp: num(r, "metering").unwrap_or(0.0),
                variable_rp: energy + grid + charges + aid_fee,
            })
        })
        .filter(|t| t.total_rp.is_finite() && t.total_rp >= 0.0)
        .collect();
    let cat_key = |c: &str| {
        let (kind, n) = c.split_at(1.min(c.len()));
        (kind != "H", n.parse::<u32>().unwrap_or(99))
    };
    out.sort_by(|a, b| {
        b.year
            .cmp(&a.year)
            .then_with(|| cat_key(&a.category).cmp(&cat_key(&b.category)))
            .then_with(|| a.operator.cmp(&b.operator))
            .then_with(|| b.product.cmp(&a.product))
    });
    out.dedup();
    out
}

/// A dynamic tariff with a free web service.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum DynamicProvider {
    /// Groupe E « Vario »: energy and grid use (field `integrated`).
    GroupeE,
    /// EKZ « Energie Dynamisch » 400D: energy and grid use (`integrated_400D`).
    Ekz,
}

impl DynamicProvider {
    /// Display name.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::GroupeE => "Groupe E Vario",
            Self::Ekz => "EKZ Dynamisch 400D",
        }
    }

    /// URL of the prices from `start` to `end` (ISO 8601 with offset, e.g.
    /// `2025-12-01T00:00:00+01:00`).
    #[must_use]
    pub fn url(self, start: &str, end: &str) -> String {
        let enc = |s: &str| s.replace('+', "%2B").replace(':', "%3A");
        match self {
            Self::GroupeE => format!(
                "https://api.tariffs.groupe-e.ch/v2/tariffs?start_timestamp={}&end_timestamp={}",
                enc(start),
                enc(end)
            ),
            Self::Ekz => format!(
                "https://api.tariffs.ekz.ch/v1/tariffs?tariff_name=integrated_400D&start_timestamp={}&end_timestamp={}",
                enc(start),
                enc(end)
            ),
        }
    }
}

/// The 15-minute prices of a Groupe E or EKZ answer: (start in seconds since 1970 UTC,
/// CHF/kWh).
#[must_use]
pub fn parse_dynamic(json: &str) -> Vec<(i64, f64)> {
    let Ok(v) = serde_json::from_str::<Value>(json) else {
        return Vec::new();
    };
    let Some(prices) = v.get("prices").and_then(Value::as_array) else {
        return Vec::new();
    };
    prices
        .iter()
        .filter_map(|p| {
            let t = parse_time(p.get("start_timestamp")?.as_str()?)?;
            let parts = p.get("integrated")?.as_array()?;
            let value = parts
                .iter()
                .find(|x| x.get("unit").and_then(Value::as_str) == Some("CHF_kWh"))?
                .get("value")?
                .as_f64()?;
            value.is_finite().then_some((t, value))
        })
        .collect()
}

/// Days since 1970-01-01 of a civil date.
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// `YYYY-MM-DDTHH:MM:SS±HH:MM` (or `Z`) in seconds since 1970 UTC.
#[must_use]
pub fn parse_time(s: &str) -> Option<i64> {
    let n = |a: usize, b: usize| s.get(a..b)?.parse::<i64>().ok();
    let (y, mo, d, h, mi) = (n(0, 4)?, n(5, 7)?, n(8, 10)?, n(11, 13)?, n(14, 16)?);
    let sec = n(17, 19).unwrap_or(0);
    let tz = s.get(19..).unwrap_or("");
    let offset = match tz.chars().next() {
        Some(sign @ ('+' | '-')) => {
            let oh = tz.get(1..3)?.parse::<i64>().ok()?;
            let om = tz
                .get(4..6)
                .and_then(|x| x.parse::<i64>().ok())
                .unwrap_or(0);
            let o = oh * 3600 + om * 60;
            if sign == '-' {
                -o
            } else {
                o
            }
        }
        _ => 0,
    };
    Some(days_from_civil(y, mo, d) * 86_400 + h * 3600 + mi * 60 + sec - offset)
}

/// Civil date (year, month, day) of a day count since 1970-01-01.
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (
        if m <= 2 {
            yoe + era * 400 + 1
        } else {
            yoe + era * 400
        },
        m,
        d,
    )
}

/// The date of an instant in Swiss winter time (UTC+1), `YYYY-MM-DD`.
#[must_use]
pub fn date_text(t: i64) -> String {
    let (y, m, d) = civil_from_days((t + 3600).div_euclid(86_400));
    format!("{y:04}-{m:02}-{d:02}")
}

/// Hour of the 365-day year (0..8760) of an instant, in Swiss winter time (UTC+1, as the
/// weather); `None` on 29 February.
fn hour_of_year(t: i64) -> Option<usize> {
    let local = t + 3600;
    let hour = local.rem_euclid(86_400) / 3600;
    let (_, m, d) = civil_from_days(local.div_euclid(86_400));
    if m == 2 && d == 29 {
        return None;
    }
    const CUM: [i64; 12] = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];
    let day = CUM[usize::try_from(m - 1).ok()?] + d - 1;
    usize::try_from(day * 24 + hour).ok()
}

/// A year curve of prices.
#[derive(Debug, Clone, PartialEq)]
pub struct YearCurve {
    /// [CHF/kWh] for each hour of the 365-day year.
    pub chf_kwh: Vec<f32>,
    /// Hours without a price, filled from the same hour of the nearest week.
    pub filled_hours: u32,
}

/// Mean price of each hour of the year from timestamped prices (several years of the same
/// calendar hour are averaged). Hours without a price take the same hour one week before
/// or after (repeated), then the mean. `None` without any price.
#[must_use]
pub fn year_curve(points: &[(i64, f64)]) -> Option<YearCurve> {
    let mut sum = vec![0.0f64; HOURS_PER_YEAR];
    let mut count = vec![0u32; HOURS_PER_YEAR];
    for &(t, v) in points {
        if let Some(h) = hour_of_year(t) {
            sum[h] += v;
            count[h] += 1;
        }
    }
    let known = count.iter().filter(|&&c| c > 0).count();
    if known == 0 {
        return None;
    }
    let mut value: Vec<Option<f64>> = sum
        .iter()
        .zip(&count)
        .map(|(s, &c)| (c > 0).then(|| s / f64::from(c)))
        .collect();
    let mean = sum.iter().sum::<f64>() / f64::from(count.iter().sum::<u32>());
    let filled = (HOURS_PER_YEAR - known) as u32;
    const WEEK: usize = 7 * 24;
    for _ in 0..60 {
        let mut changed = false;
        let snapshot = value.clone();
        for h in 0..HOURS_PER_YEAR {
            if snapshot[h].is_none() {
                let before = (h + HOURS_PER_YEAR - WEEK) % HOURS_PER_YEAR;
                let after = (h + WEEK) % HOURS_PER_YEAR;
                if let Some(v) = snapshot[before].or(snapshot[after]) {
                    value[h] = Some(v);
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
    }
    Some(YearCurve {
        chf_kwh: value.iter().map(|v| v.unwrap_or(mean) as f32).collect(),
        filled_hours: filled,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_with_offsets() {
        assert_eq!(parse_time("1970-01-01T01:00:00+01:00"), Some(0));
        assert_eq!(
            parse_time("2026-12-01T00:15:00Z"),
            Some(1_796_083_200 + 900)
        );
        // Summer time: 02:00+02:00 is midnight UTC, 01:00 winter time, hour 1 of 1 July.
        let t = parse_time("2026-07-01T02:00:00+02:00").unwrap();
        assert_eq!(hour_of_year(t), Some(181 * 24 + 1));
        assert_eq!(
            hour_of_year(parse_time("2024-02-29T12:00:00+01:00").unwrap()),
            None
        );
        assert_eq!(
            hour_of_year(parse_time("2025-12-31T23:30:00+01:00").unwrap()),
            Some(HOURS_PER_YEAR - 1)
        );
        assert_eq!(
            date_text(parse_time("2024-02-29T23:30:00+01:00").unwrap()),
            "2024-02-29"
        );
        assert_eq!(
            date_text(parse_time("2026-01-01T00:00:00+01:00").unwrap()),
            "2026-01-01"
        );
    }

    #[test]
    fn quarters_become_hours_and_gaps_are_filled() {
        // Every quarter of the year at the hour of the day / 100, except the first week.
        let start = parse_time("2025-01-08T00:00:00+01:00").unwrap();
        let points: Vec<(i64, f64)> = (0..(358 * 96))
            .map(|q| {
                let t = start + q * 900;
                (t, f64::from(((q / 4) % 24) as u32) / 100.0)
            })
            .collect();
        let c = year_curve(&points).unwrap();
        assert_eq!(c.chf_kwh.len(), HOURS_PER_YEAR);
        assert_eq!(c.filled_hours, 7 * 24);
        // Filled from the next week: same hour of the day.
        assert!((c.chf_kwh[13] - 0.13).abs() < 1e-6);
        assert!((c.chf_kwh[200 * 24 + 5] - 0.05).abs() < 1e-6);
        assert_eq!(year_curve(&[]), None);
    }

    #[test]
    fn groupe_e_and_ekz_answers() {
        let ge = r#"{"publication_timestamp": "x", "prices": [{"start_timestamp": "2026-12-01T00:00:00+01:00", "end_timestamp": "2026-12-01T00:15:00+01:00", "grid": [{"unit": "CHF_kWh", "value": 0.0829}], "integrated": [{"unit": "CHF_kWh", "value": 0.2024}]}]}"#;
        let ekz = r#"{"prices":[{"start_timestamp":"2026-12-01T00:15:00+01:00","end_timestamp":"x","integrated":[{"unit":"CHF_m","value":3.0},{"unit":"CHF_kWh","value":0.21169}]}]}"#;
        let a = parse_dynamic(ge);
        assert_eq!(a.len(), 1);
        assert!((a[0].1 - 0.2024).abs() < 1e-12);
        let b = parse_dynamic(ekz);
        assert!((b[0].1 - 0.21169).abs() < 1e-12);
        assert_eq!(b[0].0 - a[0].0, 900);
        assert!(parse_dynamic("{}").is_empty());
        assert!(DynamicProvider::Ekz
            .url("2025-12-01T00:00:00+01:00", "x")
            .contains("2025-12-01T00%3A00%3A00%2B01%3A00"));
    }

    #[test]
    fn municipality_is_the_current_one() {
        let json = r#"{"results":[
          {"attributes":{"gemname":"Bern","gde_nr":7700,"jahr":1850,"kanton":"BE","is_current_jahr":false}},
          {"attributes":{"gemname":"Bern","gde_nr":351,"jahr":2025,"kanton":"BE","is_current_jahr":true}}]}"#;
        let m = parse_municipality(json).unwrap();
        assert_eq!(m.bfs, 351);
        assert_eq!(m.canton, "BE");
        assert_eq!(parse_municipality(r#"{"results":[]}"#), None);
    }

    #[test]
    fn elcom_rows() {
        let row = |year: &str, cat: &str, product: &str, total: &str| {
            format!(
                r#"{{"period":{{"value":"{year}"}},"category":{{"value":"https://e/category/{cat}"}},"product":{{"value":"https://e/product/{product}"}},"opname":{{"value":"EWB"}},"total":{{"value":"{total}"}},"energy":{{"value":"9.1"}},"gridusage":{{"value":"12.1"}},"charge":{{"value":"4.9"}},"aidfee":{{"value":"2.3"}},"metering":{{"value":"1.8"}},"gridwork":{{"value":"11.5"}},"energywork":{{"value":"0.0"}}}}"#
            )
        };
        let json = format!(
            r#"{{"results":{{"bindings":[{},{},{},{}]}}}}"#,
            row("2026", "C3", "standard", "30.9"),
            row("2027", "H4", "cheapest", "30.9"),
            row("2027", "H4", "standard", "31.1"),
            row("2027", "H10", "standard", "28.0"),
        );
        let t = parse_elcom(&json);
        assert_eq!(t.len(), 4);
        assert_eq!(
            (t[0].year, t[0].category.as_str(), t[0].product.as_str()),
            (2027, "H4", "standard")
        );
        assert_eq!(t[1].product, "cheapest");
        assert_eq!(t[2].category, "H10");
        assert_eq!((t[3].year, t[3].category.as_str()), (2026, "C3"));
        assert!((t[0].grid_rp - 11.5).abs() < 1e-12);
        // Energy 9.1 (no working price) + grid working price 11.5 + 4.9 + 2.3.
        assert!((t[0].variable_rp - 27.8).abs() < 1e-9);
        assert!((t[0].metering_rp - 1.8).abs() < 1e-12);
        assert!(elcom_query(5586, 2026).contains("municipality/5586"));
    }
}
