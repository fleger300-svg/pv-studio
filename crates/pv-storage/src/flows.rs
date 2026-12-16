//! Energy flows between the PV system, the site's consumption, an AC-coupled battery and
//! the grid, hour by hour or quarter-hour by quarter-hour (a measured load curve keeps its
//! 15-minute steps: a short peak is not averaged out over the hour).
//!
//! - **Self-consumption** (scenario 1): the PV feeds the consumption first; the surplus
//!   charges the battery (power and capacity limits), the rest is fed in; a deficit is
//!   covered by the battery down to its reserve, then by the grid. Never charged from the
//!   grid.
//! - **Peak shaving** (scenario 2, the battery has a `peak_limit_kw`): the battery
//!   discharges only to hold the grid draw under the limit; it charges on the PV surplus and
//!   from the grid as long as the draw stays under the limit, so it is full for the next
//!   peak.
//! - **Optimised on the bill** (scenario 3, `price_optimised`): the schedule of
//!   [`crate::bill::schedule`], which minimises energy purchases, lost feed-in and the power
//!   tariff together, charging from the PV or the grid when it pays.
//!
//! Every step's purchases are priced at that step's price (dynamic tariffs).
//!
//! The round-trip efficiency is split evenly between charge and discharge. The year is run
//! twice so the state of charge on 1 January is the one of 31 December (no free energy from
//! an initially full or empty battery).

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
    /// Grid to the consumption.
    pub grid_kwh: f64,
    /// Grid to the battery (peak shaving only).
    #[serde(default)]
    pub grid_charge_kwh: f64,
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
        self.grid_charge_kwh += o.grid_charge_kwh;
    }

    /// PV used on site (directly or through the battery) [kWh]. With grid charging, part of
    /// the battery output is grid energy: counted pro rata of the battery inputs.
    #[must_use]
    pub fn self_consumed_kwh(&self) -> f64 {
        let stored = self.charge_kwh + self.grid_charge_kwh;
        let pv_share = if stored > 0.0 {
            self.charge_kwh / stored
        } else {
            1.0
        };
        self.direct_kwh + self.discharge_kwh * pv_share
    }

    /// Everything bought from the grid [kWh].
    #[must_use]
    pub fn purchased_kwh(&self) -> f64 {
        self.grid_kwh + self.grid_charge_kwh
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
    /// Highest grid draw of the year (mean power over a step) [kW].
    pub peak_grid_kw: f64,
    /// Highest grid draw of each month, battery charging included [kW].
    pub monthly_peak_kw: Vec<f64>,
    /// Highest consumption of each month (the draw without PV nor battery) [kW].
    pub monthly_load_peak_kw: Vec<f64>,
    /// Everything bought, at each hour's price [CHF].
    pub purchase_cost_chf: f64,
    /// The whole consumption at each hour's price: the energy bill without PV [CHF].
    pub load_cost_chf: f64,
    /// Everything fed in, at each hour's feed-in remuneration [CHF].
    #[serde(default)]
    pub feed_in_revenue_chf: f64,
    /// Standby consumption of the battery over the year, counted in the load [kWh].
    #[serde(default)]
    pub battery_standby_kwh: f64,
    /// Length of a step [min] (60, or 15 with a measured quarter-hour load curve).
    #[serde(default = "default_step")]
    pub step_min: u32,
}

fn default_step() -> u32 {
    60
}

/// Steps per hour of a year-long series (1 hourly, 4 quarter-hourly).
#[must_use]
pub fn steps_per_hour(len: usize) -> usize {
    (len / HOURS_PER_YEAR).max(1)
}

/// An hourly series spread over `k` steps per hour: energies split evenly (`split`), prices
/// repeated.
#[must_use]
pub fn to_steps(hourly: &[f64], k: usize, split: bool) -> Vec<f64> {
    let f = if split { 1.0 / k as f64 } else { 1.0 };
    hourly
        .iter()
        .flat_map(|&x| std::iter::repeat_n(x * f, k))
        .collect()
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
    peaks: Vec<f64>,
    load_peaks: Vec<f64>,
    end_soc: f64,
    purchase_cost: f64,
    load_cost: f64,
    feed_in_revenue: f64,
}

fn run(
    pv: &[f64],
    load: &[f64],
    battery: Option<&Battery>,
    prices: &[f64],
    feed_in: &[f64],
    plan: Option<&[f64]>,
    start_soc: f64,
) -> Run {
    let k = steps_per_hour(pv.len().min(load.len()));
    let kf = k as f64;
    let mut purchase_cost = 0.0;
    let mut load_cost = 0.0;
    let mut feed_in_revenue = 0.0;
    let mut monthly = vec![Totals::default(); 12];
    let mut peaks = vec![0.0f64; 12];
    let mut load_peaks = vec![0.0f64; 12];
    let mut soc = start_soc;
    let (cap, power, eta, floor) = battery.map_or((0.0, 0.0, 1.0, 0.0), |b| {
        (
            b.capacity_kwh,
            b.power_kw / kf,
            b.round_trip_efficiency.sqrt(),
            b.min_soc * b.capacity_kwh,
        )
    });
    // Peak limit as energy per step.
    let limit = battery.and_then(|b| b.peak_limit_kw).map(|p| p / kf);
    for h in 0..pv.len().min(load.len()) {
        let (p, l) = (pv[h].max(0.0), load[h].max(0.0));
        let direct = p.min(l);
        let (surplus, deficit) = (p - direct, l - direct);
        let (charge, discharge, grid_charge) = if let Some(plan) = plan {
            // The optimised schedule: reach this hour's state of charge.
            let target = plan.get(h).copied().unwrap_or(soc);
            let delta = target - soc;
            soc = target;
            if delta >= 0.0 {
                let e_in = delta / eta;
                let from_pv = e_in.min(surplus);
                (from_pv, 0.0, e_in - from_pv)
            } else {
                (0.0, (-delta * eta).min(deficit), 0.0)
            }
        } else {
            let charge = surplus.min(power).min(((cap - soc) / eta).max(0.0));
            soc += charge * eta;
            let wanted = match limit {
                Some(lim) => (deficit - lim).max(0.0),
                None => deficit,
            };
            let discharge = wanted.min(power).min(((soc - floor) * eta).max(0.0));
            soc -= discharge / eta;
            // Peak shaving: refill from the grid within the headroom under the limit (an
            // hour that discharged has no headroom).
            let grid_charge = match limit {
                Some(lim) if discharge <= 0.0 => (lim - (deficit - discharge))
                    .max(0.0)
                    .min((power - charge).max(0.0))
                    .min(((cap - soc) / eta).max(0.0)),
                _ => 0.0,
            };
            soc += grid_charge * eta;
            (charge, discharge, grid_charge)
        };
        let grid = deficit - discharge;
        let price = prices.get(h).copied().unwrap_or(0.0);
        purchase_cost += (grid + grid_charge) * price;
        load_cost += l * price;
        feed_in_revenue += (surplus - charge) * feed_in.get(h).copied().unwrap_or(0.0);
        let t = Totals {
            pv_kwh: p,
            load_kwh: l,
            direct_kwh: direct,
            charge_kwh: charge,
            discharge_kwh: discharge,
            feed_in_kwh: surplus - charge,
            grid_kwh: grid,
            grid_charge_kwh: grid_charge,
        };
        let m = month_of(h / k);
        peaks[m] = peaks[m].max((grid + grid_charge) * kf);
        load_peaks[m] = load_peaks[m].max(l * kf);
        monthly[m].add(&t);
    }
    Run {
        totals: monthly,
        peaks,
        load_peaks,
        end_soc: soc,
        purchase_cost,
        load_cost,
        feed_in_revenue,
    }
}

/// Flows of a year of PV production and consumption [kWh per step: 8760 hours or 35 040
/// quarter hours], purchases priced at `prices` and feed-in at `feed_in` [CHF/kWh per
/// step]; they and the power tariff [CHF/kW/month] steer the optimised schedule.
#[must_use]
pub fn simulate(
    pv: &[f64],
    load: &[f64],
    battery: Option<&Battery>,
    prices: &[f64],
    feed_in: &[f64],
    power_chf_kw_month: f64,
) -> Flows {
    let k = steps_per_hour(pv.len().min(load.len()));
    // The battery's standby draw is one more load, at every step.
    let standby = battery.map_or(0.0, |b| b.standby_kw / k as f64);
    let with_standby: Vec<f64>;
    let load = if standby > 0.0 {
        with_standby = load.iter().map(|l| l + standby).collect();
        &with_standby[..]
    } else {
        load
    };
    let floor = battery.map_or(0.0, |b| b.min_soc * b.capacity_kwh);
    let plan = battery.filter(|b| b.price_optimised).map(|b| {
        let inputs = crate::bill::BillInputs {
            pv,
            load,
            prices,
            feed_in,
            power_chf_kw_month,
            steps_per_hour: k,
        };
        crate::bill::schedule(&inputs, b).unwrap_or_else(|| {
            // The solver failed (it should not): the dynamic programme on prices only.
            let per_step = Battery {
                power_kw: b.power_kw / k as f64,
                ..b.clone()
            };
            crate::optimise::schedule(pv, load, &per_step, prices, feed_in)
        })
    });
    // The optimised schedule starts half full (each month ends where it started); the
    // others run the year twice.
    let start = if plan.is_some() {
        battery.map_or(0.0, |b| 0.5 * (floor + b.capacity_kwh))
    } else {
        run(pv, load, battery, prices, feed_in, None, floor).end_soc
    };
    let r = run(pv, load, battery, prices, feed_in, plan.as_deref(), start);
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
            year.charge_kwh + year.grid_charge_kwh - year.discharge_kwh - (r.end_soc - start) / eta
        }),
        battery_cycles: battery.map_or(0.0, |b| {
            ratio(year.discharge_kwh, b.capacity_kwh * (1.0 - b.min_soc))
        }),
        peak_grid_kw: r.peaks.iter().copied().fold(0.0, f64::max),
        monthly_peak_kw: r.peaks,
        monthly_load_peak_kw: r.load_peaks,
        purchase_cost_chf: r.purchase_cost,
        load_cost_chf: r.load_cost,
        feed_in_revenue_chf: r.feed_in_revenue,
        battery_standby_kwh: standby * pv.len().min(load.len()) as f64,
        monthly: r.totals,
        step_min: (60 / k) as u32,
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    /// Flat 0.30 CHF/kWh purchase, 0.10 feed-in.
    fn sim(pv: &[f64], load: &[f64], b: Option<&Battery>) -> Flows {
        simulate(
            pv,
            load,
            b,
            &vec![0.30; HOURS_PER_YEAR],
            &vec![0.10; HOURS_PER_YEAR],
            0.0,
        )
    }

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
            peak_limit_kw: None,
            price_optimised: false,
            standby_kw: 0.0,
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
            let f = sim(&pv, &load, b.as_ref());
            let y = f.year;
            assert!((y.direct_kwh + y.charge_kwh + y.feed_in_kwh - y.pv_kwh).abs() < 1e-6);
            assert!((y.direct_kwh + y.discharge_kwh + y.grid_kwh - y.load_kwh).abs() < 1e-6);
            assert!(y.grid_charge_kwh.abs() < 1e-12);
            assert!(f.battery_loss_kwh >= -1e-6);
        }
    }

    #[test]
    fn the_battery_standby_is_one_more_load() {
        let (pv, load) = days();
        let plain = sim(&pv, &load, Some(&battery(10.0)));
        let b = Battery {
            standby_kw: 0.15,
            ..battery(10.0)
        };
        let idle = sim(&pv, &load, Some(&b));
        // 150 W all year round.
        assert!((idle.battery_standby_kwh - 0.15 * 8760.0).abs() < 1e-6);
        assert!((idle.year.load_kwh - plain.year.load_kwh - 0.15 * 8760.0).abs() < 1e-6);
        assert!(idle.purchase_cost_chf > plain.purchase_cost_chf);
        assert_eq!(plain.battery_standby_kwh, 0.0);
    }

    #[test]
    fn a_battery_raises_self_consumption() {
        let (pv, load) = days();
        let without = sim(&pv, &load, None);
        // Direct: 0.5 of 2 kWh during the 5 sunny hours.
        assert!((without.self_consumption_rate - 0.25).abs() < 1e-9);
        let with = sim(&pv, &load, Some(&battery(10.0)));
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

    #[test]
    fn peak_shaving_holds_the_draw_under_the_limit() {
        // 1 kW all day, 6 kW from 18:00 to 20:00, no PV: peaks of 6 kW.
        let load: Vec<f64> = (0..HOURS_PER_YEAR)
            .map(|h| {
                if (18..20).contains(&(h % 24)) {
                    6.0
                } else {
                    1.0
                }
            })
            .collect();
        let pv = vec![0.0; HOURS_PER_YEAR];
        let without = sim(&pv, &load, None);
        assert!((without.peak_grid_kw - 6.0).abs() < 1e-9);
        assert!(without
            .monthly_load_peak_kw
            .iter()
            .all(|p| (p - 6.0).abs() < 1e-9));
        let b = Battery {
            peak_limit_kw: Some(3.0),
            ..battery(10.0)
        };
        let f = sim(&pv, &load, Some(&b));
        // 2 × 3 kWh to cut each evening, refilled from the grid under 3 kW in the night.
        assert!(f.peak_grid_kw <= 3.0 + 1e-9, "{}", f.peak_grid_kw);
        assert!(f.monthly_peak_kw.iter().all(|p| *p <= 3.0 + 1e-9));
        let y = f.year;
        assert!((y.direct_kwh + y.discharge_kwh + y.grid_kwh - y.load_kwh).abs() < 1e-6);
        assert!(y.grid_charge_kwh > 0.0);
        // No PV, no self-consumption, whatever went through the battery.
        assert!(f.self_consumption_rate.abs() < 1e-12 && f.autarky_rate.abs() < 1e-12);
        // Losses: what was bought beyond the load.
        assert!((y.purchased_kwh() - y.load_kwh - f.battery_loss_kwh).abs() < 1e-3);
        // Too small to shave: the peak is only lowered.
        let small = Battery {
            peak_limit_kw: Some(3.0),
            power_kw: 2.0,
            ..battery(10.0)
        };
        let s = sim(&pv, &load, Some(&small));
        assert!((s.peak_grid_kw - 4.0).abs() < 1e-9, "{}", s.peak_grid_kw);
    }

    #[test]
    fn the_optimised_battery_buys_cheap_and_spares_the_expensive_hours() {
        // No PV, 1 kWh every hour; 0.10 CHF/kWh at night (0–6 h), 0.40 otherwise.
        let pv = vec![0.0; HOURS_PER_YEAR];
        let load = vec![1.0; HOURS_PER_YEAR];
        let prices: Vec<f64> = (0..HOURS_PER_YEAR)
            .map(|h| if h % 24 < 6 { 0.10 } else { 0.40 })
            .collect();
        let without = simulate(&pv, &load, None, &prices, &vec![0.0; pv.len()], 0.0);
        let b = Battery {
            price_optimised: true,
            standby_kw: 0.0,
            ..battery(10.0)
        };
        let f = simulate(&pv, &load, Some(&b), &prices, &vec![0.0; pv.len()], 0.0);
        let y = f.year;
        assert!((y.direct_kwh + y.discharge_kwh + y.grid_kwh - y.load_kwh).abs() < 1e-6);
        assert!(y.grid_charge_kwh > 2000.0, "{}", y.grid_charge_kwh);
        // About 9 kWh shifted a day at 0.40 − 0.10/0.9: some 2.6 CHF a day.
        let saved = without.purchase_cost_chf - f.purchase_cost_chf;
        assert!(saved > 800.0 && saved < 1100.0, "{saved}");
        // A flat price: nothing to gain, the battery stays put.
        let flat = simulate(
            &pv,
            &load,
            Some(&b),
            &vec![0.30; HOURS_PER_YEAR],
            &vec![0.0; pv.len()],
            0.0,
        );
        assert!(
            flat.year.grid_charge_kwh < 0.5 && flat.year.discharge_kwh < 0.5,
            "{:?}",
            flat.year
        );
    }

    #[test]
    fn the_optimised_battery_does_self_consumption_on_a_flat_price() {
        let (pv, load) = days();
        let rule = sim(&pv, &load, Some(&battery(10.0)));
        let b = Battery {
            price_optimised: true,
            standby_kw: 0.0,
            ..battery(10.0)
        };
        let opt = sim(&pv, &load, Some(&b));
        // Stores the PV surplus for the evening as the rule does (to the level step).
        assert!(
            (opt.self_consumption_rate - rule.self_consumption_rate).abs() < 0.02,
            "{} vs {}",
            opt.self_consumption_rate,
            rule.self_consumption_rate
        );
        assert!(opt.purchase_cost_chf <= rule.purchase_cost_chf + 5.0);
    }
}
