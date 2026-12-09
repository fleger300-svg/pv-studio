//! Standard load profiles: hourly shapes for a year, scaled to the annual consumption.
//!
//! The shapes are synthetic (no licensed data): a daily curve per day type (working day,
//! Saturday, Sunday) times a seasonal factor. With the weather year's temperatures, the heat
//! pump share follows the heating degree hours; without them, a cosine over the year. The
//! year starts on a Monday (the weather year has no calendar); public holidays are ignored.

use pv_model::{LoadProfile, LoadProfileKind, HOURS_PER_YEAR};

/// Day type of day `d` (0 = Monday).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Day {
    Work,
    Saturday,
    Sunday,
}

fn day_type(d: usize) -> Day {
    match d % 7 {
        5 => Day::Saturday,
        6 => Day::Sunday,
        _ => Day::Work,
    }
}

/// Seasonal cosine: `1 + a` mid-January, `1 − a` mid-July.
fn season(d: usize, a: f64) -> f64 {
    1.0 + a * (2.0 * std::f64::consts::PI * (d as f64 - 15.0) / 365.0).cos()
}

const HOUSEHOLD_WORK: [f64; 24] = [
    0.45, 0.38, 0.35, 0.34, 0.35, 0.42, 0.70, 0.95, 0.85, 0.75, 0.72, 0.80, //
    0.95, 0.85, 0.75, 0.72, 0.80, 1.05, 1.35, 1.50, 1.45, 1.25, 0.95, 0.65,
];
const HOUSEHOLD_WEEKEND: [f64; 24] = [
    0.50, 0.42, 0.37, 0.35, 0.35, 0.37, 0.45, 0.62, 0.90, 1.05, 1.10, 1.20, //
    1.30, 1.10, 0.95, 0.90, 0.95, 1.10, 1.35, 1.45, 1.40, 1.20, 0.95, 0.70,
];
const COMMERCE_OPEN: [f64; 24] = [
    0.30, 0.30, 0.30, 0.30, 0.30, 0.32, 0.45, 0.80, 1.00, 1.00, 1.00, 1.00, //
    1.00, 1.00, 1.00, 1.00, 1.00, 1.00, 0.95, 0.60, 0.35, 0.30, 0.30, 0.30,
];
const OFFICE_WORK: [f64; 24] = [
    0.25, 0.25, 0.25, 0.25, 0.25, 0.28, 0.45, 0.80, 1.00, 1.00, 1.00, 0.95, //
    0.80, 0.95, 1.00, 1.00, 0.95, 0.75, 0.45, 0.32, 0.28, 0.25, 0.25, 0.25,
];
const INDUSTRY_WORK: [f64; 24] = [
    0.35, 0.35, 0.35, 0.35, 0.35, 0.50, 0.95, 1.00, 1.00, 1.00, 1.00, 0.95, //
    0.95, 1.00, 1.00, 1.00, 1.00, 1.00, 1.00, 1.00, 1.00, 0.95, 0.60, 0.38,
];
/// Heat pump over the day: night-time tariff and morning boost (hot water).
const HEAT_PUMP_DAY: [f64; 24] = [
    1.10, 1.10, 1.10, 1.05, 1.05, 1.15, 1.25, 1.20, 1.00, 0.90, 0.85, 0.80, //
    0.80, 0.80, 0.80, 0.85, 0.90, 1.00, 1.05, 1.05, 1.05, 1.05, 1.10, 1.10,
];

/// Relative hourly shape of one kind (any scale).
fn shape(kind: LoadProfileKind, temps: Option<&[f32]>) -> Vec<f64> {
    let mut v = vec![0.0; HOURS_PER_YEAR];
    for (h, x) in v.iter_mut().enumerate() {
        let (d, hour) = (h / 24, h % 24);
        let day = day_type(d);
        *x = match kind {
            LoadProfileKind::Household | LoadProfileKind::HouseholdHeatPump => {
                let curve = if day == Day::Work {
                    HOUSEHOLD_WORK
                } else {
                    HOUSEHOLD_WEEKEND
                };
                curve[hour] * season(d, 0.18)
            }
            LoadProfileKind::Commerce => {
                let open = if day == Day::Sunday {
                    COMMERCE_OPEN[0]
                } else {
                    COMMERCE_OPEN[hour]
                };
                open * season(d, 0.05)
            }
            LoadProfileKind::Office => {
                let o = if day == Day::Work {
                    OFFICE_WORK[hour]
                } else {
                    OFFICE_WORK[0]
                };
                o * season(d, 0.10)
            }
            LoadProfileKind::Industry => match day {
                Day::Work => INDUSTRY_WORK[hour],
                Day::Saturday => 0.45,
                Day::Sunday => 0.35,
            },
        };
    }
    if kind == LoadProfileKind::HouseholdHeatPump {
        // Household 40 %, heat pump 60 % of the year (space heating and hot water).
        let base: f64 = v.iter().sum();
        let heat = heat_pump(temps);
        let heat_sum: f64 = heat.iter().sum();
        for (x, q) in v.iter_mut().zip(&heat) {
            *x = 0.4 * *x / base + 0.6 * q / heat_sum;
        }
    }
    v
}

/// Heat pump demand: hot water all year (a fifth), heating on the degree hours below 15 °C.
fn heat_pump(temps: Option<&[f32]>) -> Vec<f64> {
    let heating: Vec<f64> = (0..HOURS_PER_YEAR)
        .map(|h| match temps.filter(|t| t.len() == HOURS_PER_YEAR) {
            Some(t) => (15.0 - f64::from(t[h])).max(0.0),
            None => (season(h / 24, 1.0) - 0.7).max(0.0),
        })
        .collect();
    let total: f64 = heating.iter().sum::<f64>().max(1e-9);
    heating
        .iter()
        .enumerate()
        .map(|(h, q)| {
            let day = HEAT_PUMP_DAY[h % 24];
            (0.2 / HOURS_PER_YEAR as f64 + 0.8 * q / total) * day
        })
        .collect()
}

/// Hourly consumption of a standard profile [kWh], summing to `annual_kwh`.
#[must_use]
pub fn standard(kind: LoadProfileKind, annual_kwh: f64, temps: Option<&[f32]>) -> Vec<f64> {
    let s = shape(kind, temps);
    let total: f64 = s.iter().sum();
    if total <= 0.0 {
        return vec![0.0; HOURS_PER_YEAR];
    }
    s.into_iter().map(|x| x * annual_kwh / total).collect()
}

/// Hourly consumption of the project's profile [kWh].
#[must_use]
pub fn hourly(profile: &LoadProfile, temps: Option<&[f32]>) -> Vec<f64> {
    match profile {
        LoadProfile::Standard { kind, annual_kwh } => standard(*kind, *annual_kwh, temps),
        LoadProfile::Measured { hourly_kwh, .. } => {
            hourly_kwh.iter().map(|&x| f64::from(x)).collect()
        }
    }
}

/// Consumption of the project's profile at its finest step [kWh per step]: quarter hours
/// for a measured curve that has them, else hours.
#[must_use]
pub fn steps(profile: &LoadProfile, temps: Option<&[f32]>) -> Vec<f64> {
    match profile {
        LoadProfile::Measured { quarter_kwh, .. } if !quarter_kwh.is_empty() => {
            quarter_kwh.iter().map(|&x| f64::from(x)).collect()
        }
        _ => hourly(profile, temps),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standard_profiles_sum_to_the_annual_consumption() {
        for kind in [
            LoadProfileKind::Household,
            LoadProfileKind::HouseholdHeatPump,
            LoadProfileKind::Commerce,
            LoadProfileKind::Office,
            LoadProfileKind::Industry,
        ] {
            let v = standard(kind, 4500.0, None);
            assert_eq!(v.len(), HOURS_PER_YEAR);
            assert!((v.iter().sum::<f64>() - 4500.0).abs() < 1e-6);
            assert!(v.iter().all(|x| *x >= 0.0));
        }
    }

    #[test]
    fn heat_pump_follows_the_cold() {
        // Cold January, mild July.
        let temps: Vec<f32> = (0..HOURS_PER_YEAR)
            .map(|h| if h < 31 * 24 { -5.0 } else { 20.0 })
            .collect();
        let v = standard(LoadProfileKind::HouseholdHeatPump, 10_000.0, Some(&temps));
        let jan: f64 = v[..31 * 24].iter().sum();
        let jul: f64 = v[181 * 24..212 * 24].iter().sum();
        assert!(jan > 5.0 * jul, "{jan} vs {jul}");
    }

    #[test]
    fn office_is_quiet_at_weekends() {
        let v = standard(LoadProfileKind::Office, 50_000.0, None);
        // Monday 10:00 against Sunday 10:00 of the first week.
        assert!(v[10] > 3.0 * v[6 * 24 + 10]);
    }
}
