//! Battery schedule that minimises the electricity bill on hourly prices (scenario 3:
//! dynamic tariffs).
//!
//! Dynamic programming over the year on the usable state of charge, cut into [`LEVELS`]
//! steps: each hour the battery may charge (from the PV surplus first, then from the grid)
//! or discharge into the site's deficit (never into the grid), within its power. The cost
//! of an hour is what is bought at that hour's price minus what is fed in at the feed-in
//! price. The prices and the PV are known in advance (perfect foresight): the result is the
//! most a real controller with forecasts could save, an upper bound.

use pv_model::Battery;

/// Steps of the usable capacity.
pub const LEVELS: usize = 100;
/// Cost of each kWh through the battery [CHF], so equal-cost schedules do not cycle for
/// nothing.
const THROUGHPUT_CHF_KWH: f64 = 1e-6;

/// State of charge [kWh] at the end of each hour.
#[must_use]
pub fn schedule(
    pv: &[f64],
    load: &[f64],
    b: &Battery,
    prices: &[f64],
    feed_in: &[f64],
) -> Vec<f64> {
    let hours = pv.len().min(load.len()).min(prices.len());
    let eta = b.round_trip_efficiency.sqrt();
    let floor = b.min_soc * b.capacity_kwh;
    let step = (b.capacity_kwh - floor) / LEVELS as f64;
    if hours == 0 || step <= 0.0 {
        return vec![floor; hours];
    }
    let soc = |i: usize| floor + i as f64 * step;
    // Charge steps within the power: Δ = e_in · η.
    let up = ((b.power_kw * eta) / step).floor() as usize;
    let mut value = vec![0.0f64; LEVELS + 1];
    let mut next = vec![0.0f64; LEVELS + 1];
    let mut choice = vec![0u8; hours * (LEVELS + 1)];
    for h in (0..hours).rev() {
        let (p, l, c) = (pv[h].max(0.0), load[h].max(0.0), prices[h]);
        let sell = feed_in.get(h).copied().unwrap_or(0.0);
        let direct = p.min(l);
        let (surplus, deficit) = (p - direct, l - direct);
        // Discharge steps within the power and the deficit: e_out = Δ · η.
        let down = ((b.power_kw.min(deficit) / eta) / step).floor() as usize;
        for i in 0..=LEVELS {
            let lo = i.saturating_sub(down);
            let hi = (i + up).min(LEVELS);
            let mut best = (f64::INFINITY, i);
            for (j, &later) in value.iter().enumerate().take(hi + 1).skip(lo) {
                let delta = soc(j) - soc(i);
                let (e_in, e_out) = if delta >= 0.0 {
                    (delta / eta, 0.0)
                } else {
                    (0.0, -delta * eta)
                };
                let from_pv = e_in.min(surplus);
                let bought = deficit - e_out + (e_in - from_pv);
                let fed = surplus - from_pv;
                let cost = bought * c - fed * sell + (e_in + e_out) * THROUGHPUT_CHF_KWH + later;
                if cost < best.0 {
                    best = (cost, j);
                }
            }
            next[i] = best.0;
            choice[h * (LEVELS + 1) + i] = best.1 as u8;
        }
        std::mem::swap(&mut value, &mut next);
    }
    // Forward from an empty battery (no free energy).
    let mut i = 0usize;
    (0..hours)
        .map(|h| {
            i = choice[h * (LEVELS + 1) + i] as usize;
            soc(i)
        })
        .collect()
}
