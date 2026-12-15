//! Hourly purchase prices of the project's tariff (scenario 3: dynamic tariffs).

use pv_model::{Consumption, FeedInTariff, PurchaseTariff, HOURS_PER_YEAR};

/// Purchase price of each hour of the year [CHF/kWh].
///
/// - `Flat`: `purchase_chf_kwh` everywhere.
/// - `TimeOfUse`: `purchase_chf_kwh` on working days (Monday to Friday; the year starts on
///   a Monday, as the standard load profiles) from `high_start_h` to `high_end_h`, the low
///   price otherwise.
/// - `Hourly`: the imported curve, `purchase_chf_kwh` while none is imported.
#[must_use]
pub fn hourly_prices(c: &Consumption) -> Vec<f64> {
    let e = &c.economics;
    let high = e.purchase_chf_kwh;
    match &e.tariff {
        PurchaseTariff::Flat => vec![high; HOURS_PER_YEAR],
        PurchaseTariff::TimeOfUse {
            low_chf_kwh,
            high_start_h,
            high_end_h,
        } => (0..HOURS_PER_YEAR)
            .map(|h| {
                let working_day = (h / 24) % 7 < 5;
                let hour = (h % 24) as u8;
                if working_day && (*high_start_h..*high_end_h).contains(&hour) {
                    high
                } else {
                    *low_chf_kwh
                }
            })
            .collect(),
        PurchaseTariff::Hourly => match &c.price_curve {
            Some(curve) if curve.chf_kwh.len() == HOURS_PER_YEAR => {
                curve.chf_kwh.iter().map(|&x| f64::from(x)).collect()
            }
            _ => vec![high; HOURS_PER_YEAR],
        },
    }
}

/// Feed-in remuneration of each hour of the year [CHF/kWh]: `feed_in_chf_kwh`, or the
/// imported feed-in curve with the `Hourly` feed-in tariff (`feed_in_chf_kwh` while none is
/// imported).
#[must_use]
pub fn hourly_feed_in(c: &Consumption) -> Vec<f64> {
    let flat = c.economics.feed_in_chf_kwh;
    match (&c.economics.feed_in_tariff, &c.feed_in_curve) {
        (FeedInTariff::Hourly, Some(curve)) if curve.chf_kwh.len() == HOURS_PER_YEAR => {
            curve.chf_kwh.iter().map(|&x| f64::from(x)).collect()
        }
        _ => vec![flat; HOURS_PER_YEAR],
    }
}

/// Whether the prices vary over the year.
#[must_use]
pub fn varies(prices: &[f64]) -> bool {
    prices.windows(2).any(|w| (w[0] - w[1]).abs() > 1e-12)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pv_model::{Economics, FeedInTariff, PriceCurve};

    #[test]
    fn time_of_use_is_high_on_working_days_only() {
        let c = Consumption {
            economics: Economics {
                purchase_chf_kwh: 0.30,
                tariff: PurchaseTariff::TimeOfUse {
                    low_chf_kwh: 0.20,
                    high_start_h: 7,
                    high_end_h: 20,
                },
                ..Economics::default()
            },
            ..Consumption::default()
        };
        let p = hourly_prices(&c);
        assert_eq!(p.len(), HOURS_PER_YEAR);
        // Monday 06:00 low, 07:00 high, 20:00 low; Saturday noon low.
        assert!((p[6] - 0.20).abs() < 1e-12);
        assert!((p[7] - 0.30).abs() < 1e-12);
        assert!((p[20] - 0.20).abs() < 1e-12);
        assert!((p[5 * 24 + 12] - 0.20).abs() < 1e-12);
        // 5 days × 13 h high a week.
        let high = p.iter().filter(|x| (**x - 0.30).abs() < 1e-12).count();
        assert_eq!(high, 52 * 5 * 13 + 13);
        assert!(varies(&p));
    }

    #[test]
    fn hourly_without_a_curve_is_flat() {
        let mut c = Consumption {
            economics: Economics {
                purchase_chf_kwh: 0.25,
                tariff: PurchaseTariff::Hourly,
                ..Economics::default()
            },
            ..Consumption::default()
        };
        assert!(!varies(&hourly_prices(&c)));
        c.price_curve = Some(PriceCurve {
            source: "spot.csv".into(),
            chf_kwh: (0..HOURS_PER_YEAR)
                .map(|h| (h % 24) as f32 / 100.0)
                .collect(),
            filled_hours: 0,
        });
        let p = hourly_prices(&c);
        assert!((p[23] - 0.23).abs() < 1e-6);
    }

    #[test]
    fn an_hourly_feed_in_curve_prices_each_hour_of_feed_in() {
        let mut c = Consumption {
            economics: Economics {
                purchase_chf_kwh: 0.30,
                feed_in_chf_kwh: 0.10,
                ..Economics::default()
            },
            ..Consumption::default()
        };
        // Midday feed-in pays 0.02, the rest 0.10; the curve counts only with the tariff.
        c.feed_in_curve = Some(PriceCurve {
            source: "reprise.csv".into(),
            chf_kwh: (0..HOURS_PER_YEAR)
                .map(|h| {
                    if (10..16).contains(&(h % 24)) {
                        0.02
                    } else {
                        0.10
                    }
                })
                .collect(),
            filled_hours: 0,
        });
        assert!(!varies(&hourly_feed_in(&c)));
        c.economics.feed_in_tariff = FeedInTariff::Hourly;
        let f = hourly_feed_in(&c);
        assert!((f[12] - 0.02).abs() < 1e-6 && (f[8] - 0.10).abs() < 1e-6);
        // 2 kWh surplus at noon, none at night.
        let pv: Vec<f64> = (0..HOURS_PER_YEAR)
            .map(|h| if h % 24 == 12 { 3.0 } else { 0.0 })
            .collect();
        let load = vec![1.0; HOURS_PER_YEAR];
        let r = crate::report(&c, &pv, &load, 0);
        let expected = 365.0 * 2.0 * 0.02;
        assert!((r.flows.feed_in_revenue_chf - expected).abs() < 1e-3);
        assert!((r.economics.years[0].feed_in_chf - expected).abs() < 1e-3);
    }
}
