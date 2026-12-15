//! Tariffs from the free Swiss open services (A9): the regulated tariffs of the project's
//! municipality (ElCom) and the dynamic tariffs of Groupe E and EKZ as an hourly purchase
//! curve. Network calls only here; parsing in `pv_storage::sources` (tested offline).
//!
//! Privacy: only the project's coordinates (to geo.admin.ch, for the municipality) and the
//! municipality number (to ElCom) are sent, when the user asks for the tariffs.

use std::time::{SystemTime, UNIX_EPOCH};

use pv_model::command::keys;
use pv_model::{CommandError, PriceCurve};
use pv_storage::sources::{self, DynamicProvider, ElcomTariff, Municipality};
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::State;

use crate::site::{client, encode, network};
use crate::state::AppState;

const GEO_ADMIN: &str = "https://api3.geo.admin.ch/rest/services";

/// The regulated tariffs of the project's municipality.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ElcomReport {
    pub municipality: Municipality,
    /// Last year's and later tariffs, latest year first.
    pub tariffs: Vec<ElcomTariff>,
}

fn now_s() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0))
}

async fn get(url: &str) -> Result<String, CommandError> {
    let r = client()?.get(url).send().await.map_err(network)?;
    if !r.status().is_success() {
        return Err(network(format!("HTTP {}", r.status().as_u16())));
    }
    r.text().await.map_err(network)
}

/// The ElCom tariffs (last year on) of the municipality at the project's location.
#[tauri::command]
#[specta::specta]
pub async fn tariff_elcom(state: State<'_, AppState>) -> Result<ElcomReport, CommandError> {
    let location = state
        .with(|store| Ok(store.project().site.location.clone()))?
        .ok_or_else(|| CommandError::new(keys::SITE_NO_LOCATION))?;
    let url = format!(
        "{GEO_ADMIN}/api/MapServer/identify?geometry={:.1},{:.1}&geometryType=esriGeometryPoint\
         &layers=all:ch.swisstopo.swissboundaries3d-gemeinde-flaeche.fill&sr=2056&tolerance=0\
         &returnGeometry=false",
        location.east_m, location.north_m
    );
    let municipality = sources::parse_municipality(&get(&url).await?)
        .ok_or_else(|| CommandError::new(keys::TARIFF_NONE))?;
    let year: u32 = sources::date_text(now_s())
        .get(..4)
        .and_then(|y| y.parse().ok())
        .unwrap_or(2026);
    let query = sources::elcom_query(municipality.bfs, year - 1);
    let r = client()?
        .post(sources::ELCOM_ENDPOINT)
        .header("Accept", "application/sparql-results+json")
        .header("Content-Type", "application/x-www-form-urlencoded")
        .body(format!("query={}", encode(&query)))
        .send()
        .await
        .map_err(network)?;
    if !r.status().is_success() {
        return Err(network(format!("HTTP {}", r.status().as_u16())));
    }
    let tariffs = sources::parse_elcom(&r.text().await.map_err(network)?);
    if tariffs.is_empty() {
        return Err(CommandError::new(keys::TARIFF_NONE).with_text("detail", municipality.name));
    }
    Ok(ElcomReport {
        municipality,
        tariffs,
    })
}

/// The last 365 days of a dynamic tariff as an hourly purchase curve (same calendar hour of
/// the simulation year; missing hours filled from the nearest week), to set with
/// `SetPriceCurve`.
#[tauri::command]
#[specta::specta]
pub async fn tariff_dynamic(provider: DynamicProvider) -> Result<PriceCurve, CommandError> {
    let today = sources::date_text(now_s());
    let start = sources::date_text(now_s() - 365 * 86_400);
    let url = provider.url(
        &format!("{start}T00:00:00+01:00"),
        &format!("{today}T00:00:00+01:00"),
    );
    let points = sources::parse_dynamic(&get(&url).await?);
    let curve = sources::year_curve(&points)
        .ok_or_else(|| CommandError::new(keys::TARIFF_NONE).with_text("detail", provider.name()))?;
    Ok(PriceCurve {
        source: format!("{} {start} – {today}", provider.name()),
        chf_kwh: curve.chf_kwh,
        filled_hours: curve.filled_hours,
    })
}
