//! Project location and weather from the federal open services: address search, terrain
//! height and terrain profiles for the far horizon (geo.admin.ch), MeteoSwiss Open Data
//! station measurements → typical year. Network
//! calls only here; parsing and computations are in `pv-weather` (tested offline).
//!
//! Privacy: only the address typed by the user and the project's coordinates are sent, to
//! the federal services, when the user asks for them.

use std::time::{Duration, Instant};

use pv_model::command::keys;
use pv_model::{
    wgs84_to_lv95, Building, Command, CommandError, GeoLocation, ProjectSite, RoofFace,
};
use pv_store::Author;
use pv_weather::{horizon, nearest_stations, parse_height, parse_hourly, parse_search, Place};
use tauri::{AppHandle, State};

use crate::commands::{finish, ApplyResult};
use crate::state::AppState;

const GEO_ADMIN: &str = "https://api3.geo.admin.ch/rest/services";
const METEOSWISS: &str = "https://data.geo.admin.ch/ch.meteoschweiz.ogd-smn";

pub(crate) fn network(e: impl std::fmt::Display) -> CommandError {
    CommandError::new(keys::SITE_NETWORK).with_text("detail", e.to_string())
}

pub(crate) fn client() -> Result<reqwest::Client, CommandError> {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(120))
        .user_agent("PV Studio")
        .build()
        .map_err(network)
}

/// Percent-encoding of a query value (RFC 3986 unreserved characters kept).
pub(crate) fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                char::from(b).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

async fn get_text(client: &reqwest::Client, url: &str) -> Result<Option<String>, CommandError> {
    let r = client.get(url).send().await.map_err(network)?;
    if r.status().as_u16() == 404 {
        return Ok(None);
    }
    if !r.status().is_success() {
        return Err(network(format!("HTTP {}", r.status().as_u16())));
    }
    // MeteoSwiss files are Windows-1252.
    let bytes = r.bytes().await.map_err(network)?;
    Ok(Some(match std::str::from_utf8(&bytes) {
        Ok(s) => s.to_owned(),
        Err(_) => pv_weather::decode_cp1252(&bytes),
    }))
}

/// Swiss addresses and places matching `text` (geo.admin.ch search).
#[tauri::command]
#[specta::specta]
pub async fn site_search(text: String) -> Result<Vec<Place>, CommandError> {
    if text.trim().len() < 3 {
        return Ok(Vec::new());
    }
    let url = format!(
        "{GEO_ADMIN}/api/SearchServer?type=locations&sr=4326&limit=8&searchText={}",
        encode(text.trim())
    );
    let json = get_text(&client()?, &url).await?.unwrap_or_default();
    Ok(parse_search(&json))
}

/// Replaces the project site by `make(old)`. `relocated`: the location changed, so its
/// altitude is also copied into the buildings' SIA site data (same undo step).
pub(crate) fn apply_site(
    app: &AppHandle,
    state: &AppState,
    relocated: bool,
    make: impl FnOnce(&ProjectSite) -> ProjectSite,
) -> Result<ApplyResult, CommandError> {
    state.with(|store| {
        let started = Instant::now();
        let site = make(&store.project().site);
        let command = if relocated {
            pv_model::command::site::locate(store.project(), site)
        } else {
            Command::SetSite {
                site: Box::new(site),
            }
        };
        let changes = store
            .apply(&command, Author::User)
            .map_err(CommandError::from)?;
        finish(app, state, store, changes, started)
    })
}

/// Sets the project location to `place` with its terrain altitude (swissALTI3D), copied into
/// the buildings' SIA site data. Keeps the weather. One undo step.
#[tauri::command]
#[specta::specta]
pub async fn site_locate(
    app: AppHandle,
    state: State<'_, AppState>,
    place: Place,
) -> Result<ApplyResult, CommandError> {
    let (east, north) = wgs84_to_lv95(place.lat_deg, place.lon_deg);
    let url = format!("{GEO_ADMIN}/height?easting={east:.1}&northing={north:.1}&sr=2056");
    let altitude = get_text(&client()?, &url)
        .await?
        .and_then(|j| parse_height(&j))
        .ok_or_else(|| network("height"))?;
    apply_site(&app, &state, true, |old| ProjectSite {
        location: Some(GeoLocation {
            label: place.label.clone(),
            lat_deg: place.lat_deg,
            lon_deg: place.lon_deg,
            east_m: east,
            north_m: north,
            altitude_m: altitude,
        }),
        weather: old.weather.clone(),
        // The surroundings belong to the previous location.
        surroundings: None,
        horizon: None,
        objects: Vec::new(),
        drone: old.drone.clone(),
    })
}

/// Mean height of the project's active modules above their building's ground [m] (0 without
/// modules): the horizon is seen from there.
fn module_height_m(p: &pv_model::Project) -> f64 {
    let heights: Vec<f64> = p
        .modules
        .iter()
        .filter(|m| m.state == pv_model::ModuleState::Active)
        .filter_map(|m| {
            let (_, f) = p.module_context(m)?;
            let ground = p
                .buildings
                .iter()
                .find(|b| b.id == f.building_id)
                .map_or(0.0, |b| b.origin[2]);
            Some(f.uv_to_world(m.u, m.v)[2] - ground)
        })
        .filter(|h| h.is_finite())
        .collect();
    if heights.is_empty() {
        0.0
    } else {
        (heights.iter().sum::<f64>() / heights.len() as f64).max(0.0)
    }
}

/// One terrain profile, retried with a growing pause when the service asks to slow down
/// (HTTP 429); stops on a refusal (HTTP 403).
async fn profile(
    client: reqwest::Client,
    ray: horizon::Ray,
    east: f64,
    north: f64,
) -> Result<Vec<(f64, f64)>, CommandError> {
    let url = format!(
        "{GEO_ADMIN}/profile.json?sr=2056&nb_points={}&geom={}",
        ray.points,
        encode(&ray.geometry(east, north))
    );
    let mut pause = Duration::from_secs(1);
    for _ in 0..5 {
        let r = client.get(&url).send().await.map_err(network)?;
        match r.status().as_u16() {
            429 => {
                let d = pause;
                tauri::async_runtime::spawn_blocking(move || std::thread::sleep(d))
                    .await
                    .map_err(network)?;
                pause *= 2;
            }
            s if (200..300).contains(&s) => {
                return Ok(horizon::parse_profile(&r.text().await.map_err(network)?));
            }
            s => return Err(network(format!("HTTP {s}"))),
        }
    }
    Err(network("HTTP 429"))
}

/// Computes the far horizon of the project location from the terrain model (swissALTI3D,
/// neighbouring countries' 10 m model beyond the border), seen from the modules' height, and
/// stores it in the project in place of any other far horizon. One undo step.
#[tauri::command]
#[specta::specta]
pub async fn site_fetch_horizon(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<ApplyResult, CommandError> {
    let (location, above_ground) = state.with(|store| {
        let p = store.project();
        Ok((p.site.location.clone(), module_height_m(p)))
    })?;
    let location = location.ok_or_else(|| CommandError::new(keys::SITE_NO_LOCATION))?;
    let client = client()?;
    let rays = horizon::rays();
    let mut profiles = Vec::with_capacity(rays.len());
    // A few requests at a time (fair use of the federal service).
    for batch in rays.chunks(8) {
        let handles: Vec<_> = batch
            .iter()
            .map(|&ray| {
                tauri::async_runtime::spawn(profile(
                    client.clone(),
                    ray,
                    location.east_m,
                    location.north_m,
                ))
            })
            .collect();
        for (ray, h) in batch.iter().zip(handles) {
            profiles.push((*ray, h.await.map_err(network)??));
        }
    }
    let horizon = horizon::horizon(location.altitude_m + above_ground, &profiles)
        .ok_or_else(|| network("profile"))?;
    apply_site(&app, &state, false, |old| ProjectSite {
        horizon: Some(horizon),
        ..old.clone()
    })
}

/// Builds the typical weather year of the project location from the nearest MeteoSwiss
/// station with enough hourly radiation and temperature data (2010 onwards), and stores it
/// in the project. One undo step.
#[tauri::command]
#[specta::specta]
pub async fn site_fetch_weather(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<ApplyResult, CommandError> {
    let location = state
        .with(|store| Ok(store.project().site.location.clone()))?
        .ok_or_else(|| CommandError::new(keys::SITE_NO_LOCATION))?;
    let client = client()?;
    let stations = get_text(&client, &format!("{METEOSWISS}/ogd-smn_meta_stations.csv"))
        .await?
        .map(|t| pv_weather::parse_stations(&t))
        .unwrap_or_default();
    let candidates = nearest_stations(
        &stations,
        location.lat_deg,
        location.lon_deg,
        location.altitude_m,
    );
    let mut weather = None;
    for s in candidates.iter().take(6) {
        let mut records = Vec::new();
        for file in [
            "h_historical_2010-2019",
            "h_historical_2020-2029",
            "h_recent",
        ] {
            let url = format!("{METEOSWISS}/{0}/ogd-smn_{0}_{file}.csv", s.abbr);
            if let Some(text) = get_text(&client, &url).await? {
                records.extend(parse_hourly(&text));
            }
        }
        let label = format!("station {} {}", s.abbr.to_uppercase(), s.name);
        if let Some(w) =
            pv_weather::typical::typical_year(&records, &label, s.lat_deg, s.lon_deg, s.altitude_m)
        {
            weather = Some(w);
            break;
        }
    }
    let weather = weather.ok_or_else(|| CommandError::new(keys::SITE_NO_WEATHER))?;
    apply_site(&app, &state, false, |old| ProjectSite {
        location: old.location.clone(),
        weather: Some(weather),
        surroundings: old.surroundings.clone(),
        horizon: old.horizon.clone(),
        objects: old.objects.clone(),
        drone: old.drone.clone(),
    })
}

/// Side of the aerial image around the project location [m].
const ORTHO_SIDE_M: f64 = 256.0;
/// Its size in pixels: 12.5 cm a pixel (SWISSIMAGE is 10 cm).
const ORTHO_PX: u32 = 2048;

/// Aerial photo (swisstopo SWISSIMAGE) around the project location, for the plan.
#[derive(Debug, Clone, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Ortho {
    /// `data:image/jpeg;base64,…`
    pub data_url: String,
    /// South-west corner in the project frame (east, north) [m]; the location is the origin.
    pub min_east_m: f64,
    pub min_north_m: f64,
    /// Side of the square image [m].
    pub side_m: f64,
    /// Credit to show with the image.
    pub attribution: String,
}

/// The aerial photo centred on the project location, `None` without a location. Fetched
/// once from the swisstopo WMS, then read from the app's cache (works offline). Only the
/// coordinates of the location are sent.
#[tauri::command]
#[specta::specta]
pub async fn site_ortho(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Option<Ortho>, CommandError> {
    use base64::Engine as _;
    use tauri::Manager as _;
    let location = state.with(|store| Ok(store.project().site.location.clone()))?;
    let Some(l) = location else {
        return Ok(None);
    };
    let (e, n) = (l.east_m.round(), l.north_m.round());
    let half = ORTHO_SIDE_M / 2.0;
    let dir = app
        .path()
        .app_cache_dir()
        .map_err(network)?
        .join("swissimage");
    let file = dir.join(format!("{e:.0}_{n:.0}_{ORTHO_PX}.jpg"));
    let bytes = if let Ok(b) = std::fs::read(&file) {
        b
    } else {
        let url = format!(
            "https://wms.geo.admin.ch/?SERVICE=WMS&VERSION=1.3.0&REQUEST=GetMap\
             &LAYERS=ch.swisstopo.swissimage&STYLES=&CRS=EPSG:2056\
             &BBOX={},{},{},{}&WIDTH={ORTHO_PX}&HEIGHT={ORTHO_PX}&FORMAT=image/jpeg",
            e - half,
            n - half,
            e + half,
            n + half
        );
        let r = client()?.get(&url).send().await.map_err(network)?;
        let ok = r.status().is_success()
            && r.headers()
                .get(reqwest::header::CONTENT_TYPE)
                .is_some_and(|v| v.as_bytes().starts_with(b"image/"));
        if !ok {
            return Err(network(format!("WMS HTTP {}", r.status().as_u16())));
        }
        let b = r.bytes().await.map_err(network)?.to_vec();
        // A failed cache write only costs a new download next time.
        if std::fs::create_dir_all(&dir).is_ok() {
            let _ = std::fs::write(&file, &b);
        }
        b
    };
    Ok(Some(Ortho {
        data_url: format!(
            "data:image/jpeg;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(bytes)
        ),
        // The image is centred on the rounded coordinates.
        min_east_m: e - l.east_m - half,
        min_north_m: n - l.north_m - half,
        side_m: ORTHO_SIDE_M,
        attribution: "© swisstopo (SWISSIMAGE)".to_owned(),
    }))
}

/// Suggested SIA 261 site values for the project location (see `pv_statics::suggest`).
#[derive(Debug, Clone, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SiaSuggestion {
    pub qp0_kn_m2: f64,
    pub snow_altitude_correction_m: f64,
    /// Terrain altitude of the location [m].
    pub altitude_m: f64,
    /// Commune the values come from, and its distance from the location [m].
    pub commune: String,
    pub distance_m: f64,
    /// K2 reports read there, and how many chose other values.
    pub reports: u32,
    pub disagreeing: u32,
    pub source: String,
}

/// SIA 261 values used by K2 reports near the project location, to be confirmed by the
/// user; `None` without a location or without a known commune within reach. Offline.
#[tauri::command]
#[specta::specta]
pub fn site_sia_suggestion(
    state: State<'_, AppState>,
) -> Result<Option<SiaSuggestion>, CommandError> {
    let location = state.with(|store| Ok(store.project().site.location.clone()))?;
    Ok(location.and_then(|l| {
        pv_statics::suggest::suggest(l.east_m, l.north_m).map(|s| SiaSuggestion {
            qp0_kn_m2: s.qp0_kn_m2,
            snow_altitude_correction_m: s.snow_altitude_correction_m,
            altitude_m: l.altitude_m,
            commune: s.commune,
            distance_m: s.distance_m,
            reports: s.reports,
            disagreeing: s.disagreeing,
            source: s.source,
        })
    }))
}

/// Bytes of a file, `range` `[start, end)` or whole, cached in `file` (read from there next
/// time: works offline).
async fn fetch_cached(
    client: &reqwest::Client,
    url: &str,
    range: Option<(u64, u64)>,
    file: &std::path::Path,
) -> Result<Vec<u8>, CommandError> {
    if let Ok(b) = std::fs::read(file) {
        return Ok(b);
    }
    let mut req = client.get(url);
    if let Some((s, e)) = range {
        req = req.header(reqwest::header::RANGE, format!("bytes={s}-{}", e - 1));
    }
    let r = req.send().await.map_err(network)?;
    if !r.status().is_success() {
        return Err(network(format!("HTTP {}", r.status().as_u16())));
    }
    let b = r.bytes().await.map_err(network)?.to_vec();
    if let Some((s, e)) = range {
        // A server ignoring the range sends the whole file.
        if b.len() as u64 != e - s {
            return Err(network("range"));
        }
    }
    if let Some(dir) = file.parent() {
        if std::fs::create_dir_all(dir).is_ok() {
            let _ = std::fs::write(file, &b);
        }
    }
    Ok(b)
}

fn survey_error(e: pv_survey::SurveyError) -> CommandError {
    match e {
        pv_survey::SurveyError::NoBuilding => CommandError::new(keys::SITE_NO_BUILDING),
        pv_survey::SurveyError::NoData => CommandError::new(keys::SITE_NO_SURVEY),
        other => network(other),
    }
}

/// The grid of `collection` (swissSURFACE3D or swissALTI3D) over the LV95 `window`, the
/// most recent survey of each tile; only the needed blocks of the tiles are downloaded, and
/// cached in the app's cache dir. Returns the grid and the survey years.
pub(crate) async fn fetch_grid(
    app: &AppHandle,
    client: &reqwest::Client,
    collection: &str,
    window: [f64; 4],
) -> Result<(pv_survey::Grid, Vec<u32>), CommandError> {
    use tauri::Manager as _;
    let json = get_text(client, &pv_survey::stac::query(collection, window))
        .await?
        .ok_or_else(|| network("STAC"))?;
    let tiles = pv_survey::stac::pick(&json, window);
    if tiles.is_empty() {
        return Err(CommandError::new(keys::SITE_NO_SURVEY));
    }
    let dir = app
        .path()
        .app_cache_dir()
        .map_err(network)?
        .join("swisstopo-3d");
    let [w, s, e, n] = window;
    let mut grid = pv_survey::Grid::new(w, s, e, n, pv_survey::CELL_M);
    for t in &tiles {
        let mut size = 65_536u64;
        let cog = loop {
            let head = fetch_cached(
                client,
                &t.href,
                Some((0, size)),
                &dir.join(format!("{}_{size}.head", t.id)),
            )
            .await?;
            match pv_survey::Cog::parse(&head) {
                Ok(c) => break c,
                Err(pv_survey::SurveyError::Truncated(need)) if size < 4 << 20 => {
                    size = (need as u64).next_power_of_two().max(size * 2);
                }
                Err(other) => return Err(network(other)),
            }
        };
        for i in cog.tiles_in(w, s, e, n) {
            let range = cog.tile_range(i);
            if range.1 <= range.0 {
                continue;
            }
            let bytes = fetch_cached(
                client,
                &t.href,
                Some(range),
                &dir.join(format!("{}_{i}.bin", t.id)),
            )
            .await?;
            let values = cog.decode_tile(&bytes).map_err(network)?;
            cog.paint(i, &values, &mut grid);
        }
    }
    let mut years: Vec<u32> = tiles.iter().map(|t| t.year).collect();
    years.sort_unstable();
    years.dedup();
    Ok((grid, years))
}

fn years_text(years: &[u32]) -> String {
    years
        .iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(", ")
}

/// Surveys the surroundings of the project's buildings (neighbouring buildings, trees,
/// terrain; 200 m square) from swisstopo's surface model swissSURFACE3D Raster, the most
/// recent survey of each tile, and stores them in the project in place of any other: the
/// project's own buildings are cut out. One undo step.
#[tauri::command]
#[specta::specta]
pub async fn site_fetch_surroundings(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<ApplyResult, CommandError> {
    let project = state.with(|store| Ok(store.project().clone()))?;
    if project.site.location.is_none() {
        return Err(CommandError::new(keys::SITE_NO_LOCATION));
    }
    let mut project = project;
    let client = client()?;
    // A PV*SOL scene stands around its map section, not exactly at the location: placed
    // first where its surface model lines up with swisstopo's (the location follows).
    let imported = project
        .site
        .surroundings
        .as_ref()
        .filter(|s| s.source.starts_with("PV*SOL"))
        .cloned();
    let mut zero = None;
    if let Some(reference) = imported {
        const REACH_M: f64 = 150.0;
        let [w, s, e, n] = pv_survey::window(&project).map_err(survey_error)?;
        let wide = [w - REACH_M, s - REACH_M, e + REACH_M, n + REACH_M];
        let (grid, _) = fetch_grid(&app, &client, pv_survey::stac::SURFACE, wide).await?;
        let loc = project
            .site
            .location
            .clone()
            .ok_or_else(|| CommandError::new(keys::SITE_NO_LOCATION))?;
        let reg = pv_survey::register::register(&reference, &grid, &loc, REACH_M)
            .ok_or_else(|| CommandError::new(keys::SITE_NOT_REGISTERED))?;
        if let Some(l) = project.site.location.as_mut() {
            l.east_m += reg.east_m;
            l.north_m += reg.north_m;
            let (lat, lon) = pv_survey::stac::lv95_to_wgs84(l.east_m, l.north_m);
            l.lat_deg = lat;
            l.lon_deg = lon;
        }
        zero = Some(reg.zero_m);
    }
    let window = pv_survey::window(&project).map_err(survey_error)?;
    let (grid, years) = fetch_grid(&app, &client, pv_survey::stac::SURFACE, window).await?;
    let source = format!("swisstopo swissSURFACE3D Raster ({})", years_text(&years));
    let surroundings =
        pv_survey::surroundings_at(&grid, &project, &source, zero).map_err(survey_error)?;
    let location = project.site.location.clone();
    apply_site(&app, &state, false, |old| ProjectSite {
        location,
        surroundings: Some(surroundings),
        ..old.clone()
    })
}

/// Distance from the project location within which a building of the roof survey is taken
/// as the project's [m] (an address point often lies on the street side of the house).
const ADDRESS_REACH_M: f64 = 15.0;

/// Adds the building at the project location (or at the project-frame point `at`) with its
/// roof faces from swisstopo's open data: the faces of the federal roof survey (Sonnendach:
/// outline, tilt, orientation), their height from the surface model, the foot of the walls
/// from the terrain model. With a drone survey, the faces are measured on the drone's model
/// (and found on it alone for a building the roof survey does not know), with their
/// obstacles. `drone_only`: from the drone alone even when the roof survey knows the
/// building (outdated outlines). One undo step.
#[tauri::command]
#[specta::specta]
pub async fn site_add_surveyed_building(
    app: AppHandle,
    state: State<'_, AppState>,
    at: Option<[f64; 2]>,
    drone_only: Option<bool>,
) -> Result<ApplyResult, CommandError> {
    let (location, drone) = state.with(|store| {
        let site = &store.project().site;
        Ok((site.location.clone(), site.drone.clone()))
    })?;
    let loc = location.ok_or_else(|| CommandError::new(keys::SITE_NO_LOCATION))?;
    let [de, dn] = at.unwrap_or([0.0, 0.0]);
    let (e, n) = (loc.east_m + de, loc.north_m + dn);
    let client = client()?;
    let reach = ADDRESS_REACH_M;
    let identify = format!(
        "{GEO_ADMIN}/all/MapServer/identify?geometry={e:.2},{n:.2}&geometryType=esriGeometryPoint\
         &layers=all:{layer}&tolerance={reach:.0}&mapExtent={},{},{},{}&imageDisplay=100,100,96\
         &sr=2056&returnGeometry=true&geometryFormat=geojson",
        e - 50.0,
        n - 50.0,
        e + 50.0,
        n + 50.0,
        layer = pv_survey::roofs::LAYER,
    );
    let near = get_text(&client, &identify)
        .await?
        .map(|j| pv_survey::roofs::parse_faces(&j))
        .unwrap_or_default();
    let name = loc.label.split(',').next().unwrap_or("").trim().to_owned();
    let known = pv_survey::roofs::nearest_building(&near, [e, n], reach)
        .filter(|_| !(drone_only.unwrap_or(false) && drone.is_some()));
    let Some(id) = known else {
        // Not in the roof survey (a new building): from the drone alone, if there is one.
        let survey = drone.ok_or_else(|| CommandError::new(keys::SITE_NO_ROOF))?;
        let snap = |x: f64| (x / pv_survey::CELL_M).round() * pv_survey::CELL_M;
        let r = DRONE_BUILDING_HALF_M;
        let window = [snap(e - r), snap(n - r), snap(e + r), snap(n + r)];
        let (dtm, _) = fetch_grid(&app, &client, pv_survey::stac::TERRAIN, window).await?;
        let made = tauri::async_runtime::spawn_blocking({
            let app = app.clone();
            let loc = loc.clone();
            move || drone_building(&app, &survey, None, &dtm, &loc, &name, [e, n])
        })
        .await
        .map_err(network)?
        .ok_or_else(|| CommandError::new(keys::SITE_NO_ROOF))?;
        return add_building(&app, &state, made);
    };
    let find = format!(
        "{GEO_ADMIN}/all/MapServer/find?layer={layer}&searchText={id}&searchField=building_id\
         &contains=false&returnGeometry=true&geometryFormat=geojson&sr=2056",
        layer = pv_survey::roofs::LAYER,
    );
    let faces: Vec<_> = get_text(&client, &find)
        .await?
        .map(|j| pv_survey::roofs::parse_faces(&j))
        .unwrap_or_default()
        .into_iter()
        .filter(|f| f.building_id == id)
        .collect();
    let window =
        pv_survey::roofs::window(&faces).ok_or_else(|| CommandError::new(keys::SITE_NO_ROOF))?;
    let (dsm, _) = fetch_grid(&app, &client, pv_survey::stac::SURFACE, window).await?;
    let (dtm, _) = fetch_grid(&app, &client, pv_survey::stac::TERRAIN, window).await?;
    // With a drone survey, the faces are measured on its fine surface model: exact planes,
    // ridges and hips where the planes meet, eaves and verges where the roof ends.
    let measured = match drone {
        Some(survey) => {
            let app = app.clone();
            let (faces, dtm, loc, name) = (faces.clone(), dtm.clone(), loc.clone(), name.clone());
            tauri::async_runtime::spawn_blocking(move || {
                drone_building(&app, &survey, Some(faces), &dtm, &loc, &name, [e, n])
            })
            .await
            .map_err(network)?
        }
        None => None,
    };
    let made = match measured {
        Some(b) => Ok(b),
        None => pv_survey::roofs::building(&faces, &dsm, &dtm, &loc, &name),
    }
    .map_err(|e| match e {
        pv_survey::SurveyError::NoBuilding => CommandError::new(keys::SITE_NO_ROOF),
        other => survey_error(other),
    })?;
    add_building(&app, &state, made)
}

/// Half side of the terrain window around a building found on the drone alone [m].
const DRONE_BUILDING_HALF_M: f64 = 40.0;

/// A building on the drone's fine surface model: the roof survey's `faces` measured on it,
/// or without them the faces found on it at LV95 `at`; with their obstacles. `None` when
/// the drone's model does not show it.
fn drone_building(
    app: &AppHandle,
    survey: &pv_model::DroneSurvey,
    faces: Option<Vec<pv_survey::roofs::SurveyFace>>,
    dtm: &pv_survey::Grid,
    loc: &GeoLocation,
    name: &str,
    at: [f64; 2],
) -> Option<(Building, Vec<RoofFace>)> {
    let surface = crate::drone::fine_surface(app, survey)?;
    let fine = &surface.grid;
    let faces = faces.unwrap_or_else(|| pv_survey::segment::faces_at(fine, dtm, at));
    let refined = pv_survey::refine::refine(&faces, fine);
    if !refined.iter().any(|r| r.measured) {
        return None;
    }
    let faces: Vec<_> = refined.into_iter().map(|r| r.face).collect();
    let (building, mut roof_faces) =
        pv_survey::roofs::building(&faces, fine, dtm, loc, name).ok()?;
    // Chimneys, vents, dormers and roof windows seen by the drone.
    for f in &mut roof_faces {
        let found = pv_survey::obstacles::detect(f, &surface, loc);
        if let Some(o) = f.outline.as_mut() {
            o.obstacles = found;
        }
    }
    Some((building, roof_faces))
}

/// Adds a surveyed building and its faces: one undo step.
fn add_building(
    app: &AppHandle,
    state: &State<'_, AppState>,
    (building, roof_faces): (Building, Vec<RoofFace>),
) -> Result<ApplyResult, CommandError> {
    let mut commands = vec![Command::UpsertBuilding {
        building: Box::new(building),
        at: None,
    }];
    commands.extend(roof_faces.into_iter().map(|f| Command::UpsertRoofFace {
        face: Box::new(f),
        at: None,
    }));
    state.with(|store| {
        let started = Instant::now();
        let changes = store
            .apply(&Command::Batch { commands }, Author::User)
            .map_err(CommandError::from)?;
        finish(app, state, store, changes, started)
    })
}
