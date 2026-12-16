//! Economic study: yearly cash flows over the study period, payback, net present value and
//! levelised cost of the PV kWh. Every amount comes from the project's parameters.
//!
//! Year 1 uses the simulated flows; later years scale the PV-side energies with the
//! degradation (self-consumption and feed-in in the same proportion, a slight
//! simplification) and the purchase price with its escalation. The inverter is replaced in
//! its year; the battery at the end of each of its lives that ends inside the period.
//!
//! Energy savings are the bill difference, each hour at its own price (dynamic tariffs):
//! the consumption's cost minus the cost of everything bought (the battery's grid charging
//! included, so its losses count). In later years the self-consumed PV degrades, valued at
//! the consumption's mean price. Power savings: the power tariff on each month's highest
//! draw, without PV against with it, the same every year.

use pv_model::{Battery, Economics};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::flows::Flows;

/// One year of the study.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CashFlowYear {
    pub year: u32,
    /// Energy not bought [CHF].
    pub savings_chf: f64,
    /// Power tariff saved on the monthly peaks [CHF].
    #[serde(default)]
    pub power_savings_chf: f64,
    pub feed_in_chf: f64,
    /// Maintenance and replacements [CHF].
    pub costs_chf: f64,
    /// Cumulative net cash flow, investment included, not discounted [CHF].
    pub cumulative_chf: f64,
}

/// Result of the study.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct EconomicReport {
    /// Investment after the subsidy, battery included [CHF].
    pub net_investment_chf: f64,
    /// Year-1 electricity bill without PV, and with it (purchases and power tariff minus
    /// feed-in) [CHF].
    pub bill_without_pv_chf: f64,
    pub bill_with_pv_chf: f64,
    /// Payback time [years] (fractional), `None` beyond the study period.
    #[specta(optional)]
    pub payback_years: Option<f64>,
    pub npv_chf: f64,
    /// Levelised cost of the PV kWh [CHF/kWh].
    pub lcoe_chf_kwh: f64,
    pub years: Vec<CashFlowYear>,
}

/// The economic study of the year-1 `flows`.
#[must_use]
pub fn study(flows: &Flows, battery: Option<&Battery>, e: &Economics) -> EconomicReport {
    let y1 = &flows.year;
    let energy_savings = flows.load_cost_chf - flows.purchase_cost_chf;
    let mean_price = if y1.load_kwh > 0.0 {
        flows.load_cost_chf / y1.load_kwh
    } else {
        e.purchase_chf_kwh
    };
    let power_cost = |peaks: &[f64]| peaks.iter().sum::<f64>() * e.power_chf_kw_month;
    let power_without = power_cost(&flows.monthly_load_peak_kw);
    let power_with = power_cost(&flows.monthly_peak_kw);
    let power_savings = power_without - power_with;
    let battery_price = battery.map_or(0.0, |b| b.price_chf);
    let net_investment = e.investment_chf + battery_price - e.subsidy_chf;
    let mut cumulative = -net_investment;
    let mut npv = -net_investment;
    let mut cost_pv = net_investment;
    let mut energy_pv = 0.0;
    let mut payback = None;
    let mut years = Vec::with_capacity(e.lifetime_years as usize);
    for y in 1..=e.lifetime_years {
        let k = f64::from(y - 1);
        let output = (1.0 - e.degradation).powf(k);
        let escalation = (1.0 + e.price_escalation).powf(k);
        let savings =
            (energy_savings - y1.self_consumed_kwh() * (1.0 - output) * mean_price) * escalation;
        let feed_in = flows.feed_in_revenue_chf * output;
        let mut costs = e.maintenance_chf_year;
        if y == e.inverter_replacement_year {
            costs += e.inverter_replacement_chf;
        }
        if let Some(b) = battery {
            if y % b.life_years == 0 && y < e.lifetime_years {
                costs += b.price_chf;
            }
        }
        let net = savings + power_savings + feed_in - costs;
        let before = cumulative;
        cumulative += net;
        if payback.is_none() && before < 0.0 && cumulative >= 0.0 && net > 0.0 {
            payback = Some(k + (-before / net));
        }
        let discount = (1.0 + e.discount_rate).powf(f64::from(y));
        npv += net / discount;
        cost_pv += costs / discount;
        energy_pv += y1.pv_kwh * output / discount;
        years.push(CashFlowYear {
            year: y,
            savings_chf: savings,
            power_savings_chf: power_savings,
            feed_in_chf: feed_in,
            costs_chf: costs,
            cumulative_chf: cumulative,
        });
    }
    if net_investment <= 0.0 {
        payback = Some(0.0);
    }
    EconomicReport {
        net_investment_chf: net_investment,
        bill_without_pv_chf: flows.load_cost_chf + power_without,
        bill_with_pv_chf: flows.purchase_cost_chf + power_with - flows.feed_in_revenue_chf,
        payback_years: payback,
        npv_chf: npv,
        lcoe_chf_kwh: if energy_pv > 0.0 {
            cost_pv / energy_pv
        } else {
            0.0
        },
        years,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flows::Totals;

    fn flows() -> Flows {
        let year = Totals {
            pv_kwh: 10_000.0,
            load_kwh: 5_000.0,
            direct_kwh: 3_000.0,
            charge_kwh: 0.0,
            discharge_kwh: 0.0,
            feed_in_kwh: 7_000.0,
            grid_kwh: 2_000.0,
            grid_charge_kwh: 0.0,
        };
        Flows {
            year,
            monthly: vec![],
            self_consumption_rate: 0.3,
            autarky_rate: 0.6,
            battery_loss_kwh: 0.0,
            battery_cycles: 0.0,
            peak_grid_kw: 3.0,
            monthly_peak_kw: vec![3.0; 12],
            monthly_load_peak_kw: vec![4.0; 12],
            // At 0.30 CHF/kWh.
            purchase_cost_chf: 600.0,
            load_cost_chf: 1500.0,
            battery_standby_kwh: 0.0,
            // 7000 kWh at 0.10 CHF/kWh.
            feed_in_revenue_chf: 700.0,
            step_min: 60,
        }
    }

    fn economics() -> Economics {
        Economics {
            investment_chf: 20_000.0,
            subsidy_chf: 3_000.0,
            purchase_chf_kwh: 0.30,
            feed_in_chf_kwh: 0.10,
            maintenance_chf_year: 0.0,
            inverter_replacement_chf: 0.0,
            inverter_replacement_year: 15,
            lifetime_years: 25,
            discount_rate: 0.0,
            degradation: 0.0,
            price_escalation: 0.0,
            power_chf_kw_month: 0.0,
            ..Economics::default()
        }
    }

    #[test]
    fn flat_case_by_hand() {
        let r = study(&flows(), None, &economics());
        // 3000 × 0.30 + 7000 × 0.10 = 1600 CHF a year on 17 000 CHF.
        assert!((r.years[0].savings_chf - 900.0).abs() < 1e-9);
        assert!((r.years[0].feed_in_chf - 700.0).abs() < 1e-9);
        assert!((r.payback_years.unwrap() - 17_000.0 / 1600.0).abs() < 1e-9);
        assert!((r.npv_chf - (25.0 * 1600.0 - 17_000.0)).abs() < 1e-6);
        assert!((r.lcoe_chf_kwh - 17_000.0 / 250_000.0).abs() < 1e-12);
        assert!((r.bill_without_pv_chf - 1500.0).abs() < 1e-9);
        assert!((r.bill_with_pv_chf - (600.0 - 700.0)).abs() < 1e-9);
    }

    #[test]
    fn discounting_and_replacements_lower_the_value() {
        let base = study(&flows(), None, &economics());
        let e = Economics {
            discount_rate: 0.03,
            inverter_replacement_chf: 3_000.0,
            ..economics()
        };
        let r = study(&flows(), None, &e);
        assert!(r.npv_chf < base.npv_chf);
        assert!(r.years[14].costs_chf > 2_999.0);
        let battery = Battery {
            component: None,
            modules: None,
            capacity_kwh: 10.0,
            power_kw: 5.0,
            round_trip_efficiency: 0.9,
            min_soc: 0.1,
            price_chf: 8_000.0,
            life_years: 12,
            peak_limit_kw: None,
            price_optimised: false,
            standby_kw: 0.0,
        };
        let b = study(&flows(), Some(&battery), &economics());
        // Bought, then replaced in years 12 and 24.
        assert!((b.net_investment_chf - 25_000.0).abs() < 1e-9);
        assert!(b.years[11].costs_chf > 7_999.0 && b.years[23].costs_chf > 7_999.0);
    }

    #[test]
    fn never_paid_back() {
        let e = Economics {
            purchase_chf_kwh: 0.01,
            feed_in_chf_kwh: 0.0,
            ..economics()
        };
        // The flows priced at 0.01 CHF/kWh.
        let f = Flows {
            purchase_cost_chf: 20.0,
            load_cost_chf: 50.0,
            feed_in_revenue_chf: 0.0,
            ..flows()
        };
        assert_eq!(study(&f, None, &e).payback_years, None);
    }

    #[test]
    fn the_power_tariff_counts_the_monthly_peaks() {
        let e = Economics {
            power_chf_kw_month: 10.0,
            ..economics()
        };
        let base = study(&flows(), None, &economics());
        let r = study(&flows(), None, &e);
        // 12 months × (4 − 3) kW × 10 CHF.
        assert!((r.years[0].power_savings_chf - 120.0).abs() < 1e-9);
        assert!((r.bill_without_pv_chf - (1500.0 + 480.0)).abs() < 1e-9);
        assert!((r.bill_with_pv_chf - (600.0 + 360.0 - 700.0)).abs() < 1e-9);
        assert!((r.npv_chf - base.npv_chf - 25.0 * 120.0).abs() < 1e-6);
    }
}
