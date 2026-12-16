//! Battery schedule that minimises the electricity bill (scenario 3), as a linear program —
//! the behind-the-meter formulation of Sandia's QuESt, as in the colleague's
//! PV_Energy_Analyzer (`bess_lp.py`).
//!
//! For each month, knowing its consumption, PV and prices in advance (perfect foresight: the
//! most a real controller with forecasts can reach), the battery's charge and discharge at
//! every step minimise
//!
//! ```text
//!   Σ purchases × price(t) − Σ feed-in × feed-in price + month's highest draw × power tariff
//! ```
//!
//! subject to the power balance, the state of charge (efficiency split evenly between charge
//! and discharge, as in [`crate::flows`]), the reserve, the power limit and the month ending
//! where it started (half the usable capacity). Self-consumption, peak shaving and price
//! arbitrage are therefore not three strategies to choose from: the optimiser mixes them as
//! the tariff rewards them.
//!
//! The battery may charge from the PV or the grid, and discharges into the site's
//! consumption only (never into the grid). A kWh fed in is never valued above one bought at
//! the same step, so buying to resell never pays.
//!
//! Each month is solved on its own (the power tariff is monthly), with Clarabel (interior
//! point, pure Rust); the months run in parallel.

use clarabel::algebra::CscMatrix;
use clarabel::solver::{
    DefaultSettingsBuilder, DefaultSolver, IPSolver, SolverStatus, SupportedConeT,
};
use pv_model::Battery;

/// Cost of each kWh through the battery [CHF], so equal-cost schedules do not cycle for
/// nothing.
const THROUGHPUT_CHF_KWH: f64 = 1e-5;
/// Reward of each kWh held for a step [CHF]: when storing now or later costs the same (a
/// flat feed-in price), the surplus is stored as soon as there is one, like a real battery.
const HOLD_CHF_KWH: f64 = 2e-7;

const MONTH_DAYS: [usize; 12] = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];

/// What the schedule is optimised on; every series has one value per step.
pub struct BillInputs<'a> {
    /// PV production [kWh per step].
    pub pv: &'a [f64],
    /// Consumption [kWh per step].
    pub load: &'a [f64],
    /// Purchase price [CHF/kWh].
    pub prices: &'a [f64],
    /// Feed-in remuneration [CHF/kWh].
    pub feed_in: &'a [f64],
    /// Power tariff on each month's highest draw [CHF/kW/month] (0: none).
    pub power_chf_kw_month: f64,
    /// Steps per hour (1 or 4).
    pub steps_per_hour: usize,
}

/// State of charge [kWh] at the end of each step; `None` if a month could not be solved.
#[must_use]
pub fn schedule(inputs: &BillInputs, b: &Battery) -> Option<Vec<f64>> {
    let k = inputs.steps_per_hour.max(1);
    let n = inputs.pv.len().min(inputs.load.len());
    let mut bounds = Vec::with_capacity(12);
    let mut start = 0;
    for days in MONTH_DAYS {
        let end = (start + days * 24 * k).min(n);
        if end > start {
            bounds.push((start, end));
        }
        start = end;
    }
    let months: Vec<Option<Vec<f64>>> = std::thread::scope(|scope| {
        let handles: Vec<_> = bounds
            .iter()
            .map(|&(s, e)| scope.spawn(move || month(inputs, b, s, e)))
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().ok().flatten())
            .collect()
    });
    let mut out = Vec::with_capacity(n);
    for m in months {
        out.extend(m?);
    }
    Some(out)
}

/// Variable blocks of one month.
struct Layout {
    t: usize,
}

impl Layout {
    fn ch(&self, i: usize) -> usize {
        i
    }
    fn dis(&self, i: usize) -> usize {
        self.t + i
    }
    fn soc(&self, i: usize) -> usize {
        2 * self.t + i
    }
    fn imp(&self, i: usize) -> usize {
        3 * self.t + i
    }
    fn exp(&self, i: usize) -> usize {
        4 * self.t + i
    }
    fn peak(&self) -> usize {
        5 * self.t
    }
    fn vars(&self) -> usize {
        5 * self.t + 1
    }
}

/// Rows of `A x (=|≤) b`.
#[derive(Default)]
struct Rows {
    i: Vec<usize>,
    j: Vec<usize>,
    v: Vec<f64>,
    b: Vec<f64>,
}

impl Rows {
    fn push(&mut self, terms: &[(usize, f64)], rhs: f64) {
        let row = self.b.len();
        for &(j, v) in terms {
            self.i.push(row);
            self.j.push(j);
            self.v.push(v);
        }
        self.b.push(rhs);
    }
}

#[allow(clippy::many_single_char_names)]
fn month(inp: &BillInputs, b: &Battery, start: usize, end: usize) -> Option<Vec<f64>> {
    let t = end - start;
    let k = inp.steps_per_hour.max(1) as f64;
    let l = Layout { t };
    let eta = b.round_trip_efficiency.sqrt();
    let floor = b.min_soc * b.capacity_kwh;
    let top = b.capacity_kwh;
    let s0 = 0.5 * (floor + top);
    let p_step = b.power_kw / k;
    let price = |i: usize| inp.prices.get(start + i).copied().unwrap_or(0.0);

    let mut q = vec![0.0; l.vars()];
    let mut eq = Rows::default();
    let mut le = Rows::default();
    for i in 0..t {
        let pv = inp.pv[start + i].max(0.0);
        let load = inp.load[start + i].max(0.0);
        let net = load - pv;
        let (surplus, deficit) = ((-net).max(0.0), net.max(0.0));
        let buy = price(i);
        let sell = inp.feed_in.get(start + i).copied().unwrap_or(0.0).min(buy);
        q[l.ch(i)] = THROUGHPUT_CHF_KWH;
        q[l.dis(i)] = THROUGHPUT_CHF_KWH;
        q[l.soc(i)] = -HOLD_CHF_KWH;
        q[l.imp(i)] = buy;
        q[l.exp(i)] = -sell;
        // Balance: imp − exp − ch + dis = load − pv.
        eq.push(
            &[
                (l.imp(i), 1.0),
                (l.exp(i), -1.0),
                (l.ch(i), -1.0),
                (l.dis(i), 1.0),
            ],
            net,
        );
        // State of charge: s[i] − s[i−1] − η ch + dis / η = 0.
        let mut terms = vec![(l.soc(i), 1.0), (l.ch(i), -eta), (l.dis(i), 1.0 / eta)];
        let rhs = if i == 0 {
            s0
        } else {
            terms.push((l.soc(i - 1), -1.0));
            0.0
        };
        eq.push(&terms, rhs);
        // Bounds.
        le.push(&[(l.ch(i), -1.0)], 0.0);
        le.push(&[(l.ch(i), 1.0)], p_step);
        le.push(&[(l.dis(i), -1.0)], 0.0);
        le.push(&[(l.dis(i), 1.0)], p_step.min(deficit));
        le.push(&[(l.soc(i), -1.0)], -floor);
        le.push(&[(l.soc(i), 1.0)], top);
        le.push(&[(l.imp(i), -1.0)], 0.0);
        le.push(&[(l.exp(i), -1.0)], 0.0);
        // Only the PV surplus is fed in.
        le.push(&[(l.exp(i), 1.0)], surplus);
        if inp.power_chf_kw_month > 0.0 {
            // Draw [kW] under the month's peak.
            le.push(&[(l.imp(i), k), (l.peak(), -1.0)], 0.0);
        }
    }
    // The month ends where it started.
    eq.push(&[(l.soc(t - 1), 1.0)], s0);
    q[l.peak()] = inp.power_chf_kw_month;
    le.push(&[(l.peak(), -1.0)], 0.0);

    let (n_eq, n_le) = (eq.b.len(), le.b.len());
    let shift = |v: &[usize]| v.iter().map(|r| r + n_eq).collect::<Vec<_>>();
    let rows: Vec<usize> = eq.i.iter().copied().chain(shift(&le.i)).collect();
    let cols: Vec<usize> = eq.j.iter().copied().chain(le.j.iter().copied()).collect();
    let vals: Vec<f64> = eq.v.iter().copied().chain(le.v.iter().copied()).collect();
    let a = CscMatrix::new_from_triplets(n_eq + n_le, l.vars(), rows, cols, vals);
    let rhs: Vec<f64> = eq.b.iter().chain(le.b.iter()).copied().collect();
    let p = CscMatrix::zeros((l.vars(), l.vars()));
    let cones = [
        SupportedConeT::ZeroConeT(n_eq),
        SupportedConeT::NonnegativeConeT(n_le),
    ];
    let settings = DefaultSettingsBuilder::default()
        .verbose(false)
        .max_iter(200)
        .build()
        .ok()?;
    let mut solver = DefaultSolver::new(&p, &q, &a, &rhs, &cones, settings).ok()?;
    solver.solve();
    if !matches!(
        solver.solution.status,
        SolverStatus::Solved | SolverStatus::AlmostSolved
    ) {
        return None;
    }
    // Interior-point noise: moves under 0.1 Wh (or a millionth of the capacity) are none.
    let tol = (1e-4f64).max(1e-6 * top);
    let x = &solver.solution.x;
    let mut prev = s0;
    Some(
        (0..t)
            .map(|i| {
                let s = x[l.soc(i)].clamp(floor, top);
                if (s - prev).abs() >= tol {
                    prev = s;
                }
                prev
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flows::{simulate, to_steps};
    use pv_model::HOURS_PER_YEAR;

    fn battery(kwh: f64, kw: f64) -> Battery {
        Battery {
            component: None,
            modules: None,
            capacity_kwh: kwh,
            power_kw: kw,
            round_trip_efficiency: 0.9,
            min_soc: 0.1,
            price_chf: 0.0,
            life_years: 15,
            peak_limit_kw: None,
            price_optimised: true,
            standby_kw: 0.0,
        }
    }

    /// Quarter hours: 2 kW base, 20 kW for 30 min at 07:00 on working days (a peak the hour
    /// averages away), PV 10 kW 10:00–15:00.
    fn site() -> (Vec<f64>, Vec<f64>) {
        let n = HOURS_PER_YEAR * 4;
        let mut load = vec![0.5; n];
        let mut pv = vec![0.0; n];
        for q in 0..n {
            let (day, qd) = (q / 96, q % 96);
            if day % 7 < 5 && (28..30).contains(&qd) {
                load[q] = 5.0;
            }
            if (40..60).contains(&qd) {
                pv[q] = 2.5;
            }
        }
        (pv, load)
    }

    #[test]
    fn the_bill_optimum_shaves_quarter_hour_peaks_and_stores_the_surplus() {
        let (pv, load) = site();
        let prices = vec![0.25; pv.len()];
        let started = std::time::Instant::now();
        let base = simulate(&pv, &load, None, &prices, &vec![0.08; pv.len()], 20.0);
        assert_eq!(base.step_min, 15);
        // 20 kW peak seen at the quarter hour (an hourly step would show 11 kW).
        assert!(
            (base.peak_grid_kw - 20.0).abs() < 1e-9,
            "{}",
            base.peak_grid_kw
        );
        let b = battery(20.0, 10.0);
        let f = simulate(&pv, &load, Some(&b), &prices, &vec![0.08; pv.len()], 20.0);
        let elapsed = started.elapsed();
        // Peak down to the base load plus what 10 kW cannot cover.
        assert!(f.peak_grid_kw <= 10.5, "{}", f.peak_grid_kw);
        // And the PV surplus is stored for the evening.
        assert!(f.self_consumption_rate > base.self_consumption_rate + 0.2);
        let y = f.year;
        assert!((y.direct_kwh + y.discharge_kwh + y.grid_kwh - y.load_kwh).abs() < 1e-3);
        assert!((y.direct_kwh + y.charge_kwh + y.feed_in_kwh - y.pv_kwh).abs() < 1e-3);
        eprintln!("year at 15 min solved in {elapsed:?}");
    }

    #[test]
    fn hourly_series_spread_over_quarters_keep_their_energy() {
        let h = vec![4.0, 8.0];
        assert_eq!(
            to_steps(&h, 4, true),
            vec![1.0, 1.0, 1.0, 1.0, 2.0, 2.0, 2.0, 2.0]
        );
        assert_eq!(to_steps(&h, 2, false), vec![4.0, 4.0, 8.0, 8.0]);
    }
}
