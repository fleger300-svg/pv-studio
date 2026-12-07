//! Hourly energy flows between the PV system, the site's consumption, an AC-coupled
//! battery and the grid (scenario 1 of the architecture: self-consumption).
//!
//! Rule: the PV feeds the consumption first; the surplus charges the battery (power and
//! capacity limits), the rest is fed in; a deficit is covered by the battery down to its
//! reserve, then by the grid. The round-trip efficiency is split evenly between charge and
//! discharge. The year is run twice so the state of charge on 1 January is the one of
//! 31 December (no free energy from an initially full or empty battery).

use pv_model::{Battery, HOURS_PER_YEAR};
use serde::{Deserialize, Serialize};
use specta::Type;

const MONTH_DAYS: [usize; 12] = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];

/// Energy totals of a period [kWh].
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Totals {
    pub pv_kwh: f64,
    pub load_kwh: f64,
    /// PV consumed directly.
    pub direct_kwh: f64,
    /// PV stored (battery input).
    pub charge_kwh: f64,
    /// Battery output to the consumption.
    pub discharge_kwh: f64,
    pub feed_in_kwh: f64,
    pub grid_kwh: f64,
}

impl Totals {
    fn add(&mut self, o: &Totals) {
        self.pv_kwh += o.pv_kwh;
        self.load_kwh += o.load_kwh;
        self.direct_kwh += o.direct_kwh;
        self.charge_kwh += o.charge_kwh;
        self.discharge_kwh += o.discharge_kwh;
        self.feed_in_kwh += o.feed_in_kwh;
        self.grid_kwh += o.grid_kwh;
    }

    /// PV used on site (directly or through the battery) [kWh].
    #[must_use]
    pub fn self_consumed_kwh(&self) -> f64 {
        self.direct_kwh + self.discharge_kwh
    }
}

/// The year's flows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Flows {
    pub year: Totals,
    pub monthly: Vec<Totals>,
    /// Share of the PV energy used on site [-].
    pub self_consumption_rate: f64,
    /// Share of the consumption covered by the PV [-].
    pub autarky_rate: f64,
    /// Battery losses (round trip) [kWh].
    pub battery_loss_kwh: f64,
    /// Full equivalent cycles over the year (output over usable capacity).
    pub battery_cycles: f64,
    /// Highest hourly grid draw [kW].
    pub peak_grid_kw: f64,
}

fn month_of(h: usize) -> usize {
    let mut day = h / 24;
    for (m, n) in MONTH_DAYS.iter().enumerate() {
        if day < *n {
            return m;
        }
        day -= n;
    }
    11
}

struct Run {
    totals: Vec<Totals>,
    peak: f64,
    end_soc: f64,
}

fn run(pv: &[f64], load: &[f64], battery: Option<&Battery>, start_soc: f64) -> Run {
    let mut monthly = vec![Totals::default(); 12];
    let mut soc = start_soc;
    let mut peak: f64 = 0.0;
    let (cap, power, eta, floor) = battery.map_or((0.0, 0.0, 1.0, 0.0), |b| {
        (
            b.capacity_kwh,
            b.power_kw,
            b.round_trip_efficiency.sqrt(),
            b.min_soc * b.capacity_kwh,
        )
    });
    for h in 0..HOURS_PER_YEAR.min(pv.len()).min(load.len()) {
        let (p, l) = (pv[h].max(0.0), load[h].max(0.0));
        let direct = p.min(l);
        let (surplus, deficit) = (p - direct, l - direct);
        let charge = surplus.min(power).min(((cap - soc) / eta).max(0.0));
        soc += charge * eta;
        let discharge = deficit.min(power).min(((soc - floor) * eta).max(0.0));
        soc -= discharge / eta;
        let t = Totals {
            pv_kwh: p,
            load_kwh: l,
            direct_kwh: direct,
            charge_kwh: charge,
            discharge_kwh: discharge,
            feed_in_kwh: surplus - charge,
            grid_kwh: deficit - discharge,
        };
        peak = peak.max(t.grid_kwh);
        monthly[month_of(h)].add(&t);
    }
    Run {
        totals: monthly,
        peak,
        end_soc: soc,
    }
}

/// Flows of a year of hourly PV production and consumption [kWh].
#[must_use]
pub fn simulate(pv: &[f64], load: &[f64], battery: Option<&Battery>) -> Flows {
    let floor = battery.map_or(0.0, |b| b.min_soc * b.capacity_kwh);
    let warm = run(pv, load, battery, floor);
    let start = warm.end_soc;
    let r = run(pv, load, battery, start);
    let mut year = Totals::default();
    for m in &r.totals {
        year.add(m);
    }
    let ratio = |a: f64, b: f64| if b > 0.0 { a / b } else { 0.0 };
    Flows {
        year,
        self_consumption_rate: ratio(year.self_consumed_kwh(), year.pv_kwh),
        autarky_rate: ratio(year.self_consumed_kwh(), year.load_kwh),
        // Stored minus delivered, corrected by the (small) change of state of charge.
        battery_loss_kwh: battery.map_or(0.0, |b| {
            let eta = b.round_trip_efficiency.sqrt();
            year.charge_kwh - year.discharge_kwh - (r.end_soc - start) / eta
        }),
        battery_cycles: battery.map_or(0.0, |b| {
            ratio(year.discharge_kwh, b.capacity_kwh * (1.0 - b.min_soc))
        }),
        peak_grid_kw: r.peak,
        monthly: r.totals,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn battery(kwh: f64) -> Battery {
        Battery {
            component: None,
            modules: None,
            capacity_kwh: kwh,
            power_kw: 5.0,
            round_trip_efficiency: 0.9,
            min_soc: 0.1,
            price_chf: 0.0,
            life_years: 15,
        }
    }

    /// 2 kWh of PV each hour from 10:00 to 15:00, 0.5 kWh of load every hour.
    fn days() -> (Vec<f64>, Vec<f64>) {
        let pv = (0..HOURS_PER_YEAR)
            .map(|h| {
                if (10..15).contains(&(h % 24)) {
                    2.0
                } else {
                    0.0
                }
            })
            .collect();
        (pv, vec![0.5; HOURS_PER_YEAR])
    }

    #[test]
    fn energy_balances_close() {
        let (pv, load) = days();
        for b in [None, Some(battery(10.0))] {
            let f = simulate(&pv, &load, b.as_ref());
            let y = f.year;
            assert!((y.direct_kwh + y.charge_kwh + y.feed_in_kwh - y.pv_kwh).abs() < 1e-6);
            assert!((y.direct_kwh + y.discharge_kwh + y.grid_kwh - y.load_kwh).abs() < 1e-6);
            assert!(f.battery_loss_kwh >= -1e-6);
        }
    }

    #[test]
    fn a_battery_raises_self_consumption() {
        let (pv, load) = days();
        let without = simulate(&pv, &load, None);
        // Direct: 0.5 of 2 kWh during the 5 sunny hours.
        assert!((without.self_consumption_rate - 0.25).abs() < 1e-9);
        let with = simulate(&pv, &load, Some(&battery(10.0)));
        assert!(
            with.self_consumption_rate > 0.6,
            "{}",
            with.self_consumption_rate
        );
        assert!(with.autarky_rate > without.autarky_rate);
        // Most of a cycle every day (7.5 kWh of surplus for 9 kWh usable).
        assert!(with.battery_cycles > 250.0 && with.battery_cycles < 366.0);
        // 10 % round-trip loss on what went through.
        let loss = with.battery_loss_kwh / with.year.charge_kwh;
        assert!((loss - 0.1).abs() < 0.01, "{loss}");
    }
}
