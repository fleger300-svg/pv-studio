//! Measured load curves from CSV (utility portals, smart-meter exports): one timestamp and
//! one value per line, every 15 minutes or every hour, in kWh per interval or in kW.
//!
//! The values are summed into the hours of a 365-day year (29 February is dropped). Hours
//! the file does not cover are filled with the mean of the same hour on days of the same
//! type (working day, Saturday, Sunday) in the same month, else the same hour of the month,
//! and counted: the reports say how much was reconstructed.

use pv_model::HOURS_PER_YEAR;
use serde::{Deserialize, Serialize};
use specta::Type;

pub(crate) const MONTH_DAYS: [u32; 12] = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];

/// Why a load curve cannot be read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum ImportError {
    /// No line with a date and a number.
    NoData,
    /// Fewer than a week of values.
    TooShort,
}

impl ImportError {
    /// i18n key.
    #[must_use]
    pub fn key(&self) -> &'static str {
        match self {
            ImportError::NoData => "errors.consumption.noData",
            ImportError::TooShort => "errors.consumption.tooShort",
        }
    }
}

/// A load curve as 8760 hourly values.
#[derive(Debug, Clone, PartialEq)]
pub struct HourlyLoad {
    pub hourly_kwh: Vec<f32>,
    pub filled_hours: u32,
    /// Interval of the file [min].
    pub step_min: u32,
    /// The file gave powers (kW), converted to energy.
    pub was_power: bool,
}

/// A calendar timestamp.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Stamp {
    year: i32,
    month: u32,
    day: u32,
    minute_of_day: u32,
}

impl Stamp {
    /// Minutes since 1 January of year 0 (proleptic Gregorian), for intervals.
    fn minutes(&self) -> i64 {
        i64::from(days_from_civil(self.year, self.month, self.day)) * 1440
            + i64::from(self.minute_of_day)
    }
}

/// Days since 1970-01-01.
pub(crate) fn days_from_civil(y: i32, m: u32, d: u32) -> i32 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = m as i32;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d as i32 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn num(s: &str) -> Option<u32> {
    s.trim().parse().ok()
}

/// `YYYY-MM-DD[ T]HH:MM[:SS]`, `DD.MM.YYYY HH:MM[:SS]` or `DD/MM/YYYY HH:MM`.
fn parse_stamp(s: &str) -> Option<Stamp> {
    let s = s.trim().trim_matches('"');
    let (date, time) = s
        .split_once(['T', ' '])
        .map_or((s, "00:00"), |(d, t)| (d, t.trim()));
    let parts: Vec<&str> = date.split(['-', '.', '/']).collect();
    if parts.len() != 3 {
        return None;
    }
    let (year, month, day) = if parts[0].len() == 4 {
        (num(parts[0])?, num(parts[1])?, num(parts[2])?)
    } else {
        (num(parts[2])?, num(parts[1])?, num(parts[0])?)
    };
    let mut t = time.split([':', '+', 'Z']);
    let hour = num(t.next()?)?;
    let minute = t.next().and_then(num).unwrap_or(0);
    let ok = (1..=12).contains(&month) && (1..=31).contains(&day) && hour <= 24 && minute < 60;
    ok.then_some(Stamp {
        year: i32::try_from(year).ok()?,
        month,
        day,
        minute_of_day: hour * 60 + minute,
    })
}

pub(crate) fn parse_value(s: &str) -> Option<f64> {
    let s = s.trim().trim_matches('"').replace('\'', "");
    // Decimal comma when there is no decimal point.
    let s = if s.contains('.') {
        s.replace(',', "")
    } else {
        s.replace(',', ".")
    };
    s.parse::<f64>().ok().filter(|v| v.is_finite())
}

/// Hour of the 365-day year of a timestamp (end-of-interval stamps of midnight belong to
/// the previous day's last hour); `None` on 29 February.
fn hour_of_year(month: u32, day: u32, minute_of_day: u32) -> Option<usize> {
    if month == 2 && day == 29 {
        return None;
    }
    let doy: u32 = MONTH_DAYS[..month as usize - 1].iter().sum::<u32>() + day - 1;
    Some(doy as usize * 24 + (minute_of_day / 60).min(23) as usize)
}

/// An hourly price curve as 8760 values.
#[derive(Debug, Clone, PartialEq)]
pub struct HourlyPrices {
    /// [CHF/kWh].
    pub chf_kwh: Vec<f32>,
    pub filled_hours: u32,
}

/// Reads a load curve.
///
/// # Errors
/// [`ImportError`].
pub fn parse_csv(text: &str) -> Result<HourlyLoad, ImportError> {
    let s = series(text, false)?;
    Ok(HourlyLoad {
        hourly_kwh: s.values.into_iter().map(|x| x as f32).collect(),
        filled_hours: s.filled,
        step_min: s.step,
        was_power: s.power,
    })
}

/// Reads a price curve (spot or dynamic tariff, 15 min or hourly; the hour takes the mean,
/// negative prices kept). Unit from the header: CHF/MWh (or EUR/MWh, taken as CHF), Rp. or
/// ct./kWh, else CHF/kWh; without a unit, a mean above 50 is per MWh, above 2 in Rp./kWh.
///
/// # Errors
/// [`ImportError`].
pub fn parse_prices(text: &str) -> Result<HourlyPrices, ImportError> {
    let s = series(text, true)?;
    let mean = s.values.iter().sum::<f64>() / s.values.len().max(1) as f64;
    let h = &s.header;
    let scale = if h.contains("mwh") {
        0.001
    } else if h.contains("rp") || h.contains("ct") {
        0.01
    } else if h.contains("chf") || h.contains("kwh") {
        1.0
    } else if mean.abs() > 50.0 {
        0.001
    } else if mean.abs() > 2.0 {
        0.01
    } else {
        1.0
    };
    Ok(HourlyPrices {
        chf_kwh: s.values.into_iter().map(|x| (x * scale) as f32).collect(),
        filled_hours: s.filled,
    })
}

/// A time series resampled to the hours of the year.
struct Series {
    values: Vec<f64>,
    filled: u32,
    step: u32,
    /// The header gave powers (kW).
    power: bool,
    /// Header lines, lower case.
    header: String,
}

/// Energies are summed into the hour (powers converted), prices averaged.
fn series(text: &str, price: bool) -> Result<Series, ImportError> {
    let sep = [';', '\t', ',']
        .into_iter()
        .max_by_key(|c| text.lines().take(20).filter(|l| l.contains(*c)).count())
        .unwrap_or(';');
    let mut header_power = false;
    let mut header = String::new();
    let mut rows: Vec<(Stamp, f64)> = Vec::new();
    for line in text.lines() {
        let cols: Vec<&str> = line.split(sep).collect();
        // Date and time may be two columns.
        let (stamp, rest) = if cols.len() > 2 && cols[1].contains(':') && !cols[0].contains(':') {
            (parse_stamp(&format!("{} {}", cols[0], cols[1])), &cols[2..])
        } else {
            (
                cols.first().and_then(|c| parse_stamp(c)),
                cols.get(1..).unwrap_or(&[]),
            )
        };
        let value = rest.iter().find_map(|c| parse_value(c));
        match (stamp, value) {
            (Some(s), Some(v)) => rows.push((s, if price { v } else { v.max(0.0) })),
            _ if rows.is_empty() => {
                let l = line.to_lowercase();
                header.push_str(&l);
                header.push('\n');
                if l.contains("kw") && !l.contains("kwh") {
                    header_power = true;
                }
            }
            _ => {}
        }
    }
    if rows.is_empty() {
        return Err(ImportError::NoData);
    }
    rows.sort_by_key(|r| r.0);
    // Interval: the most frequent gap between consecutive stamps.
    let mut gaps: Vec<i64> = rows
        .windows(2)
        .map(|w| w[1].0.minutes() - w[0].0.minutes())
        .filter(|g| *g > 0)
        .collect();
    gaps.sort_unstable();
    let step = gaps.get(gaps.len() / 2).copied().unwrap_or(60).clamp(1, 60);
    if rows.len() as i64 * step < 7 * 1440 {
        return Err(ImportError::TooShort);
    }
    let to_energy = if header_power && !price {
        step as f64 / 60.0
    } else {
        1.0
    };
    let mut sum = vec![0f64; HOURS_PER_YEAR];
    let mut seen = vec![0u32; HOURS_PER_YEAR];
    // Weekday of each hour of the year, from the file's own dates (0 = Monday).
    let mut weekday = vec![None; 365];
    for (s, v) in &rows {
        // A stamp marks the end of its interval when the file starts at 00:15 / 01:00.
        let start = s.minutes()
            - if rows[0].0.minute_of_day == step as u32 {
                step
            } else {
                0
            };
        let days = start.div_euclid(1440);
        let minute = start.rem_euclid(1440) as u32;
        let (_, m, d) = civil_from_days(days as i32);
        if let Some(h) = hour_of_year(m, d, minute) {
            sum[h] += v * to_energy;
            seen[h] += 1;
            weekday[h / 24] = Some(((days + 3).rem_euclid(7)) as u8);
        }
    }
    // Hours with fewer intervals than expected are scaled up (a missing quarter).
    let per_hour = (60 / step).max(1) as u32;
    let mut have = vec![false; HOURS_PER_YEAR];
    for h in 0..HOURS_PER_YEAR {
        if seen[h] > 0 {
            sum[h] *= if price {
                1.0 / f64::from(seen[h])
            } else {
                f64::from(per_hour) / f64::from(seen[h].min(per_hour))
            };
            have[h] = true;
        }
    }
    // Day types of days the file does not cover: continue the weekly cycle.
    let anchor = weekday
        .iter()
        .enumerate()
        .find_map(|(d, w)| w.map(|w| (d, w)));
    let day_type = |d: usize| -> u8 {
        let w =
            weekday[d].or_else(|| anchor.map(|(a, w)| ((w as usize + d + 7 * 53 - a) % 7) as u8));
        match w {
            Some(5) => 1,
            Some(6) => 2,
            _ => 0,
        }
    };
    let month_of = |d: usize| -> usize {
        let mut acc = 0;
        for (m, n) in MONTH_DAYS.iter().enumerate() {
            acc += *n as usize;
            if d < acc {
                return m;
            }
        }
        11
    };
    // Means per (month, day type, hour) and per (month, hour).
    let mut by_type = vec![(0.0, 0u32); 12 * 3 * 24];
    let mut by_month = vec![(0.0, 0u32); 12 * 24];
    for h in (0..HOURS_PER_YEAR).filter(|h| have[*h]) {
        let (d, hr) = (h / 24, h % 24);
        let (m, t) = (month_of(d), day_type(d) as usize);
        let e = &mut by_type[(m * 3 + t) * 24 + hr];
        e.0 += sum[h];
        e.1 += 1;
        let e = &mut by_month[m * 24 + hr];
        e.0 += sum[h];
        e.1 += 1;
    }
    // Any month at all: the same hour over the whole file.
    let mut by_hour = vec![(0.0, 0u32); 24];
    for h in (0..HOURS_PER_YEAR).filter(|h| have[*h]) {
        by_hour[h % 24].0 += sum[h];
        by_hour[h % 24].1 += 1;
    }
    let mean = |e: (f64, u32)| (e.1 > 0).then(|| e.0 / f64::from(e.1));
    let mut filled = 0u32;
    for h in (0..HOURS_PER_YEAR).filter(|h| !have[*h]) {
        let (d, hr) = (h / 24, h % 24);
        let (m, t) = (month_of(d), day_type(d) as usize);
        sum[h] = mean(by_type[(m * 3 + t) * 24 + hr])
            .or_else(|| mean(by_month[m * 24 + hr]))
            .or_else(|| mean(by_hour[hr]))
            .unwrap_or(0.0);
        filled += 1;
    }
    Ok(Series {
        values: sum,
        filled,
        step: step as u32,
        power: header_power,
        header,
    })
}

/// (year, month, day) of days since 1970-01-01.
pub(crate) fn civil_from_days(z: i32) -> (i32, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quarter_hours(days: usize, kwh: f64) -> String {
        let mut s = String::from("Zeitstempel;Verbrauch [kWh]\n");
        let start = days_from_civil(2025, 1, 1);
        for q in 1..=days * 96 {
            let minutes = q * 15;
            let (y, m, d) = civil_from_days(start + (minutes / 1440) as i32);
            let md = minutes % 1440;
            s.push_str(&format!(
                "{d:02}.{m:02}.{y} {:02}:{:02};{}\n",
                md / 60,
                md % 60,
                format!("{kwh}").replace('.', ",")
            ));
        }
        s
    }

    #[test]
    fn calendar_round_trip() {
        for days in [-1000, 0, 59, 365, 20_000] {
            let (y, m, d) = civil_from_days(days);
            assert_eq!(days_from_civil(y, m, d), days);
        }
        // 1 January 2025 was a Wednesday.
        assert_eq!((days_from_civil(2025, 1, 1) + 3).rem_euclid(7), 2);
    }

    #[test]
    fn a_full_year_of_quarter_hours_sums_up() {
        let load = parse_csv(&quarter_hours(365, 0.25)).unwrap();
        assert_eq!(load.step_min, 15);
        assert!(!load.was_power);
        assert_eq!(load.filled_hours, 0);
        let total: f64 = load.hourly_kwh.iter().map(|&x| f64::from(x)).sum();
        assert!((total - 365.0 * 24.0).abs() < 1e-3, "{total}");
        assert!((load.hourly_kwh[100] - 1.0).abs() < 1e-6);
    }

    #[test]
    fn a_partial_year_is_completed_and_counted() {
        let load = parse_csv(&quarter_hours(60, 0.5)).unwrap();
        assert_eq!(load.filled_hours as usize, HOURS_PER_YEAR - 60 * 24);
        // Filled from the same hour of the covered months: 2 kWh everywhere.
        assert!(load.hourly_kwh.iter().all(|x| (x - 2.0).abs() < 1e-6));
    }

    #[test]
    fn hourly_powers_in_kw() {
        let mut s = String::from("time,power kW\n");
        for h in 0..(14 * 24) {
            s.push_str(&format!(
                "2025-03-{:02}T{:02}:00,{}\n",
                1 + h / 24,
                h % 24,
                3.0
            ));
        }
        let load = parse_csv(&s).unwrap();
        assert!(load.was_power);
        assert_eq!(load.step_min, 60);
        let march1 = 59 * 24;
        assert!((load.hourly_kwh[march1 + 5] - 3.0).abs() < 1e-6);
    }

    #[test]
    fn rejects_files_without_data() {
        assert_eq!(parse_csv("a;b\nc;d\n"), Err(ImportError::NoData));
        assert_eq!(
            parse_csv("2025-01-01 00:00;1\n2025-01-01 01:00;1\n"),
            Err(ImportError::TooShort)
        );
    }

    #[test]
    fn a_price_curve_is_averaged_and_scaled() {
        // Quarter hours in EUR/MWh: 80 then 120 each hour (mean 100), one negative day.
        let mut s = String::from("Zeit;Preis [EUR/MWh]\n");
        for d in 0..14 {
            for q in 0..96 {
                let v = if d == 3 {
                    -20.0
                } else if q % 2 == 0 {
                    80.0
                } else {
                    120.0
                };
                s.push_str(&format!(
                    "2025-03-{:02} {:02}:{:02};{v}\n",
                    d + 1,
                    q / 4,
                    (q % 4) * 15
                ));
            }
        }
        let p = parse_prices(&s).expect("prices");
        assert_eq!(p.chf_kwh.len(), HOURS_PER_YEAR);
        let h = 59 * 24 + 10; // 1 March, 10:00
        assert!((p.chf_kwh[h] - 0.1).abs() < 1e-6, "{}", p.chf_kwh[h]);
        // 4 March: negative.
        assert!((p.chf_kwh[h + 3 * 24] + 0.02).abs() < 1e-6);
        assert!(p.filled_hours > 8000);
    }
}
