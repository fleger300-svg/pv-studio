//! Project assistant: the agent loop (Messages API with tools) and the tools it runs on the
//! open project. Reads come from the engines' results; writes go through the same commands
//! as the interface (journalled with the author `copilot`). The changes of an answer are a
//! proposal: shown, then accepted (one undo step) or refused (reverted).
//!
//! Data sent to the API: the user's questions and the tool results (geometry, results,
//! article numbers). Never prices, client names or the project file path.

use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use pv_copilot::assistant::{
    build_turn_for, parse_turn_for, tool_results, user_message, Engine, Usage, MAX_TOOL_ROUNDS,
};
use pv_library::SearchQuery;
use pv_model::command::keys;
use pv_model::component::{ComponentFamily, ComponentSpec};
use pv_model::{
    ArrayId, Building, BuildingId, Command, CommandError, ComponentId, InverterId, InverterUnit,
    ModuleState, Orientation, Project, ProjectId, RoofKind,
};
use pv_store::Author;
use serde::Serialize;
use serde_json::{json, Value};
use specta::Type;
use tauri::{AppHandle, State};

use crate::state::AppState;

/// The conversation of the session (cleared by `assistant_reset` or a new project).
fn conversation() -> &'static Mutex<Vec<Value>> {
    static C: OnceLock<Mutex<Vec<Value>>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(Vec::new()))
}

/// The project's key figures, before and after a proposal of the assistant.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ProposalFigures {
    pub modules: u32,
    pub kwp: f64,
    pub fields: u32,
    pub inverters: u32,
    pub strings: u32,
    /// Annual AC energy [kWh]; `None` without a weather year.
    #[specta(optional)]
    pub yield_kwh: Option<f64>,
    /// Ballast blocks of the ballasted fields from the statics; `None`: no ballasted field
    /// (or statics not computable).
    #[specta(optional)]
    pub ballast_blocks: Option<u32>,
}

impl ProposalFigures {
    fn of(p: &Project) -> Self {
        let mut kwp = 0.0;
        let mut modules = 0u32;
        for a in &p.arrays {
            let n = p
                .modules
                .iter()
                .filter(|m| m.array_id == a.id && m.state == ModuleState::Active)
                .count();
            modules += n as u32;
            let wp = a
                .module
                .and_then(|id| p.component(id))
                .and_then(|s| match &s.component.spec {
                    ComponentSpec::Module(m) => m.electrical.map(|e| e.pmax_w),
                    _ => None,
                })
                .unwrap_or(0.0);
            kwp += wp * n as f64 / 1000.0;
        }
        let yield_kwh = pv_solar::simulate(p, &pv_solar::SimulationAssumptions::of(p))
            .ok()
            .map(|r| r.ac_energy_kwh.round());
        Self {
            modules,
            kwp: (kwp * 100.0).round() / 100.0,
            fields: p.arrays.len() as u32,
            inverters: p.wiring.inverters.len() as u32,
            strings: p.wiring.strings.len() as u32,
            yield_kwh,
            ballast_blocks: pv_pipeline::nodes::ballast::total_blocks(p),
        }
    }
}

/// Changes of the assistant waiting for the user's decision: shown in the 3-D view (new
/// fields as ghosts) with the figures before and after; accepted, they become one undo
/// step; refused, they are reverted.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Proposal {
    pub before: ProposalFigures,
    pub after: ProposalFigures,
    /// Fields the proposal adds.
    pub new_arrays: Vec<ArrayId>,
    /// Commands it is made of.
    pub commands: u32,
}

/// The pending proposal: the journal entry it starts after, the project it belongs to,
/// what the project was before.
///
/// Lock order: never take the project (`AppState::with`) while holding this lock: the
/// user's commands take this one inside the project's (`settle`).
#[derive(Clone)]
struct Pending {
    checkpoint: i64,
    project: ProjectId,
    before: ProposalFigures,
    arrays_before: Vec<ArrayId>,
}

fn pending() -> &'static Mutex<Option<Pending>> {
    static P: OnceLock<Mutex<Option<Pending>>> = OnceLock::new();
    P.get_or_init(|| Mutex::new(None))
}

/// A copy of the pending proposal (the lock is released at once).
fn pending_copy() -> Option<Pending> {
    pending()
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

/// The pending proposal as the interface shows it (`None`: none for the open project).
fn current_proposal(state: &AppState) -> Result<Option<Proposal>, CommandError> {
    let Some(p) = pending_copy() else {
        return Ok(None);
    };
    let (project, commands) = state.with(|s| {
        Ok((
            s.project().clone(),
            s.entries_since_count(p.checkpoint)
                .map_err(CommandError::from)?,
        ))
    })?;
    Ok((project.id == p.project && commands > 0).then(|| proposal_of(&p, &project, commands)))
}

/// Settles a pending proposal before another change: the user went on with it, so it is
/// accepted (one undo step). Called by the user's commands, undo and redo.
pub(crate) fn settle(store: &mut pv_store::ProjectStore) {
    let taken = pending()
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take();
    if let Some(p) = taken {
        if p.project == store.project().id {
            let _ = store.squash_since(p.checkpoint);
        }
    }
}

/// The proposal waiting for a decision, if any (the panel shows it again when reopened).
#[tauri::command]
#[specta::specta]
pub async fn assistant_proposal(
    state: State<'_, AppState>,
) -> Result<Option<Proposal>, CommandError> {
    current_proposal(&state)
}

fn proposal_of(p: &Pending, project: &Project, commands: usize) -> Proposal {
    Proposal {
        before: p.before.clone(),
        after: ProposalFigures::of(project),
        new_arrays: project
            .arrays
            .iter()
            .map(|a| a.id)
            .filter(|id| !p.arrays_before.contains(id))
            .collect(),
        commands: commands as u32,
    }
}

/// Accepts the pending proposal: its changes stay, as one undo step.
#[tauri::command]
#[specta::specta]
pub async fn assistant_accept(state: State<'_, AppState>) -> Result<(), CommandError> {
    state.with(|s| {
        settle(s);
        Ok(())
    })
}

/// Refuses the pending proposal: its changes are reverted and forgotten.
#[tauri::command]
#[specta::specta]
pub async fn assistant_reject(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<(), CommandError> {
    let taken = pending()
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take();
    let Some(p) = taken else {
        return Ok(());
    };
    state.with(|store| {
        if p.project != store.project().id {
            return Ok(());
        }
        let started = Instant::now();
        let changes = store
            .discard_since(p.checkpoint)
            .map_err(CommandError::from)?;
        crate::commands::finish(&app, &state, store, changes, started).map(|_| ())
    })
}

/// One answer of the assistant.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AssistantReply {
    pub text: String,
    /// Tools run for this answer, in order (`create_building`, …).
    pub actions: Vec<String>,
    /// Whether the project was changed (the interface reloads it).
    pub changed: bool,
    pub usage: Usage,
    pub cost_usd: f64,
    /// The changes waiting for the user's decision (this answer's and any earlier ones not
    /// yet decided); `None` when nothing changed.
    #[specta(optional)]
    pub proposal: Option<Proposal>,
}

fn network(e: impl std::fmt::Display) -> CommandError {
    CommandError::new(keys::COPILOT_NETWORK).with_text("detail", e.to_string())
}

/// Asks the assistant. Runs tools until it answers (at most `MAX_TOOL_ROUNDS` rounds).
#[tauri::command]
#[specta::specta]
pub async fn assistant_ask(
    app: AppHandle,
    state: State<'_, AppState>,
    question: String,
    language: String,
    engine: Engine,
) -> Result<AssistantReply, CommandError> {
    // Claude needs the Anthropic key, Ollama Cloud the user's Ollama key; a local model runs
    // on this computer, free.
    let key = match engine {
        Engine::Anthropic => Some(crate::settings::current_key()?),
        Engine::OllamaCloud { .. } => Some(crate::settings::current_ollama_key()?),
        Engine::Local { .. } => None,
    };
    let base = match engine {
        Engine::Anthropic => crate::settings::api_base(),
        Engine::Local { .. } => crate::settings::ollama_base(),
        Engine::OllamaCloud { .. } => crate::settings::ollama_cloud_base(),
    };
    let client = reqwest::Client::builder()
        // A local model without a graphics card may take minutes per answer.
        .timeout(Duration::from_secs(
            if matches!(engine, Engine::Local { .. }) {
                900
            } else {
                300
            },
        ))
        .build()
        .map_err(network)?;
    // Changes start a proposal (or extend the one still waiting): its checkpoint is the
    // journal as it is now.
    let held = pending_copy().map(|p| p.project);
    let start = state.with(|s| {
        Ok(if held == Some(s.project().id) {
            None
        } else {
            Some((
                s.journal_head().map_err(CommandError::from)?,
                s.project().clone(),
            ))
        })
    })?;
    let mut messages = conversation()
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    messages.push(user_message(&question, &language));
    let mut usage = Usage::default();
    let mut actions = Vec::new();
    let mut changed = false;
    let mut text = String::new();
    for _ in 0..=MAX_TOOL_ROUNDS {
        let call = build_turn_for(&messages, &engine);
        let mut request = client
            .post(format!("{base}{}", engine.path()))
            .header("content-type", "application/json");
        if let Some(key) = &key {
            request = match engine {
                Engine::Anthropic => request.header("x-api-key", key.expose()),
                _ => request.bearer_auth(key.expose()),
            };
        }
        for (name, value) in call.headers {
            request = request.header(name, value);
        }
        let response = request
            .body(call.body.to_string())
            .send()
            .await
            .map_err(network)?;
        let status = response.status().as_u16();
        let body = response.text().await.map_err(network)?;
        let turn = parse_turn_for(&engine, status, &body)?;
        usage.add(&turn.usage);
        messages.push(turn.message.clone());
        if !turn.text.is_empty() {
            text = turn.text.clone();
        }
        if turn.stop_reason != "tool_use" || turn.tool_calls.is_empty() {
            break;
        }
        let mut results = Vec::with_capacity(turn.tool_calls.len());
        for t in &turn.tool_calls {
            actions.push(t.name.clone());
            let (out, is_error) = match run_tool(&app, &state, &t.name, &t.input) {
                Ok((v, wrote)) => {
                    changed |= wrote;
                    (v, false)
                }
                Err(e) => (json!({ "error": e.key, "params": e.params }), true),
            };
            results.push((t.id.clone(), out, is_error));
        }
        messages.push(tool_results(&results));
    }
    *conversation()
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = messages;
    if changed {
        if let Some((checkpoint, before)) = start {
            *pending().lock().unwrap_or_else(PoisonError::into_inner) = Some(Pending {
                checkpoint,
                project: before.id,
                arrays_before: before.arrays.iter().map(|a| a.id).collect(),
                before: ProposalFigures::of(&before),
            });
        }
    }
    let proposal = current_proposal(&state)?;
    Ok(AssistantReply {
        proposal,
        text,
        actions,
        changed,
        cost_usd: if engine.is_billed() {
            usage.cost_usd()
        } else {
            0.0
        },
        usage,
    })
}

/// A model installed in the local Ollama.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LocalModel {
    pub name: String,
    /// As Ollama reports it, e.g. "8.2B" (empty when unknown).
    pub parameters: String,
    /// Download size [GB].
    pub size_gb: f64,
}

/// Models installed in the local Ollama, largest first (empty when Ollama does not run).
#[tauri::command]
#[specta::specta]
pub async fn assistant_local_models() -> Result<Vec<LocalModel>, CommandError> {
    list_models(&crate::settings::ollama_base(), None).await
}

/// Models of the user's Ollama Cloud plan, largest first (empty without a key or a network).
#[tauri::command]
#[specta::specta]
pub async fn assistant_cloud_models() -> Result<Vec<LocalModel>, CommandError> {
    let Ok(key) = crate::settings::current_ollama_key() else {
        return Ok(Vec::new());
    };
    list_models(&crate::settings::ollama_cloud_base(), Some(key.expose())).await
}

async fn list_models(base: &str, key: Option<&str>) -> Result<Vec<LocalModel>, CommandError> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(if key.is_some() { 15 } else { 5 }))
        .build()
        .map_err(network)?;
    let mut request = client.get(format!("{base}/api/tags"));
    if let Some(key) = key {
        request = request.bearer_auth(key);
    }
    let Ok(r) = request.send().await else {
        return Ok(Vec::new());
    };
    if !r.status().is_success() {
        return Ok(Vec::new());
    }
    let v: Value = serde_json::from_str(&r.text().await.unwrap_or_default()).unwrap_or(Value::Null);
    let mut models: Vec<LocalModel> = v["models"]
        .as_array()
        .map(|m| {
            m.iter()
                .filter_map(|x| {
                    Some(LocalModel {
                        name: x["name"].as_str()?.to_owned(),
                        parameters: x["details"]["parameter_size"]
                            .as_str()
                            .unwrap_or_default()
                            .to_owned(),
                        #[allow(clippy::cast_precision_loss)]
                        size_gb: x["size"].as_u64().unwrap_or(0) as f64 / 1e9,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    models.sort_by(|a, b| b.size_gb.total_cmp(&a.size_gb));
    Ok(models)
}

/// Starts a new conversation.
#[tauri::command]
#[specta::specta]
pub async fn assistant_reset() -> Result<(), CommandError> {
    conversation()
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clear();
    Ok(())
}

/// Removes prices (never sent to the API) and long id lists from a tool result.
fn scrub(v: &mut Value) {
    match v {
        Value::Object(map) => {
            map.retain(|k, _| {
                let k = k.to_lowercase();
                !(k.contains("price")
                    || k.contains("discount")
                    || k.contains("amount")
                    || k.contains("currency")
                    || k == "moduleids"
                    || k == "module_ids")
            });
            map.values_mut().for_each(scrub);
        }
        Value::Array(a) => a.iter_mut().for_each(scrub),
        _ => {}
    }
}

fn to_value<T: Serialize>(t: &T) -> Value {
    let mut v = serde_json::to_value(t).unwrap_or(Value::Null);
    scrub(&mut v);
    v
}

fn invalid(field: &str) -> CommandError {
    CommandError::new(keys::ENTITY_INVALID).with_text("field", field)
}

fn str_arg<'a>(input: &'a Value, name: &str) -> Result<&'a str, CommandError> {
    input[name].as_str().ok_or_else(|| invalid(name))
}

fn num_arg(input: &Value, name: &str) -> Result<f64, CommandError> {
    input[name]
        .as_f64()
        .filter(|x| x.is_finite())
        .ok_or_else(|| invalid(name))
}

/// Applies `cmd` as the copilot and notifies the interface.
fn apply(
    app: &AppHandle,
    state: &AppState,
    cmd: impl FnOnce(&Project) -> Result<Command, CommandError>,
) -> Result<(), CommandError> {
    state.with(|store| {
        let started = Instant::now();
        let cmd = cmd(store.project())?;
        let changes = store
            .apply(&cmd, Author::Copilot)
            .map_err(CommandError::from)?;
        crate::commands::finish(app, state, store, changes, started).map(|_| ())
    })
}

fn project_facts(p: &Project) -> Value {
    let label = |id: Option<ComponentId>| {
        id.and_then(|id| p.component(id))
            .map(|s| s.component.label.clone())
    };
    let building_name = |id| {
        p.buildings
            .iter()
            .find(|b| b.id == id)
            .map_or("", |b| b.name.as_str())
    };
    let face_name = |id| {
        p.roof_faces
            .iter()
            .find(|f| f.id == id)
            .map(|f| format!("{}{FACE_SEP}{}", building_name(f.building_id), f.name))
    };
    json!({
        "location": p.site.location.as_ref().map(|l| json!({
            "address": l.label, "altitudeM": l.altitude_m, "latDeg": l.lat_deg, "lonDeg": l.lon_deg
        })),
        "weather": p.site.weather.as_ref().map(|w| json!({
            "source": w.source, "annualGhiKwhM2": w.annual_ghi_kwh_m2()
        })),
        "buildings": p.buildings.iter().map(|b| json!({
            "name": b.name, "sizeM": b.size_m, "eaveHeightM": b.eave_height_m,
            "ridgeHeightM": b.ridge_height_m, "roofKind": b.roof_kind,
            "siaSiteDataSet": b.site.is_some(),
        })).collect::<Vec<_>>(),
        "roofFaces": p.roof_faces.iter().map(|f| json!({
            "name": format!("{}{FACE_SEP}{}", building_name(f.building_id), f.name),
            "tiltDeg": f.tilt_deg, "azimuthDeg": f.azimuth_deg,
            "widthM": f.width_m, "heightM": f.height_m,
            "supportGrid": f.support_grid.map(|g| json!({"kind": g.kind, "spacingM": g.spacing_m})),
            "covering": f.covering,
        })).collect::<Vec<_>>(),
        "fields": p.arrays.iter().map(|a| {
            let n = p.modules.iter().filter(|m| m.array_id == a.id && m.state == ModuleState::Active).count();
            let wp = a.module.and_then(|id| p.component(id)).and_then(|s| match &s.component.spec {
                ComponentSpec::Module(m) => m.electrical.map(|e| e.pmax_w), _ => None });
            json!({
                "face": face_name(a.roof_face_id), "module": label(a.module), "mountingSystem": label(a.mounting),
                "orientation": a.orientation, "modules": n,
                "kWp": wp.map(|w| w * n as f64 / 1000.0),
            })
        }).collect::<Vec<_>>(),
        "inverters": p.wiring.inverters.iter().map(|i| json!({"name": i.name, "model": label(Some(i.component))})).collect::<Vec<_>>(),
        "strings": p.wiring.strings.len(),
    })
}

/// Between a building's name and its face's in the names the tools give (faces are named
/// per building: every house has its « South »).
const FACE_SEP: &str = " · ";

/// The roof face named `name`: « Building · Face » as the tools give it, or a face name
/// alone (exact, else the first containing it; case ignored).
fn find_face(state: &AppState, name: &str) -> Result<pv_model::RoofFaceId, CommandError> {
    let name = name.trim().to_lowercase();
    state.with(|s| {
        let p = s.project();
        let faces = &p.roof_faces;
        let building_of = |f: &pv_model::RoofFace| {
            p.buildings
                .iter()
                .find(|b| b.id == f.building_id)
                .map(|b| b.name.to_lowercase())
                .unwrap_or_default()
        };
        let qualified = name
            .split_once(FACE_SEP.trim())
            .map(|(b, f)| (b.trim(), f.trim()));
        qualified
            .and_then(|(b, f)| {
                faces
                    .iter()
                    .find(|x| building_of(x) == b && x.name.to_lowercase() == f)
            })
            .or_else(|| faces.iter().find(|f| f.name.to_lowercase() == name))
            .or_else(|| faces.iter().find(|f| f.name.to_lowercase().contains(&name)))
            .map(|f| f.id)
            .ok_or_else(|| CommandError::new(keys::ENTITY_UNKNOWN).with_text("kind", "roofFace"))
    })
}

/// Active modules of the face's arrays, per array.
fn face_module_counts(
    state: &AppState,
    face_id: pv_model::RoofFaceId,
) -> Result<Vec<usize>, CommandError> {
    state.with(|s| {
        let p = s.project();
        Ok(p.arrays
            .iter()
            .filter(|a| a.roof_face_id == face_id)
            .map(|a| {
                p.modules
                    .iter()
                    .filter(|m| m.array_id == a.id && m.state == ModuleState::Active)
                    .count()
            })
            .collect())
    })
}

/// Runs one tool; returns its result and whether it changed the project.
fn run_tool(
    app: &AppHandle,
    state: &AppState,
    name: &str,
    input: &Value,
) -> Result<(Value, bool), CommandError> {
    match name {
        "get_project" => state.with(|s| Ok((project_facts(s.project()), false))),
        "get_statics" => {
            let c = state.results.read().unwrap_or_else(PoisonError::into_inner);
            Ok((to_value(&c.fields.values().collect::<Vec<_>>()), false))
        }
        "get_bill_of_materials" => {
            let c = state.results.read().unwrap_or_else(PoisonError::into_inner);
            Ok((to_value(&c.bom), false))
        }
        "check_wiring" => state.with(|s| Ok((to_value(&pv_electrical::check(s.project())), false))),
        "get_project_health" => {
            let fields: Vec<_> = {
                let c = state.results.read().unwrap_or_else(PoisonError::into_inner);
                c.fields.values().cloned().collect()
            };
            state.with(|s| Ok((to_value(&pv_pipeline::health(s.project(), &fields)), false)))
        }
        "simulate_yield" => state.with(|s| {
            let r = pv_solar::simulate(
                s.project(),
                &pv_solar::SimulationAssumptions::of(s.project()),
            );
            Ok((
                match r {
                    Ok(r) => to_value(&r),
                    Err(e) => json!({ "notSimulated": e }),
                },
                false,
            ))
        }),
        "search_library" => {
            let family = match str_arg(input, "family")? {
                "module" => ComponentFamily::Module,
                "inverter" => ComponentFamily::Inverter,
                "optimizer" => ComponentFamily::Optimizer,
                "battery" => ComponentFamily::Battery,
                "mountingSystem" => ComponentFamily::MountingSystem,
                "mountingPart" => ComponentFamily::MountingPart,
                _ => ComponentFamily::Equipment,
            };
            let text = str_arg(input, "text")?.to_owned();
            let rows = state.with_library(|lib| {
                lib.search(&SearchQuery {
                    text: (!text.trim().is_empty()).then_some(text),
                    family: Some(family),
                    limit: Some(15),
                    ..SearchQuery::default()
                })
                .map_err(CommandError::from)
            })?;
            Ok((
                json!(rows
                    .iter()
                    .map(|r| json!({"id": r.id, "label": r.label, "verified": r.verified, "pmaxW": r.pmax_w}))
                    .collect::<Vec<_>>()),
                false,
            ))
        }
        "create_building" => {
            let (len, wid) = (num_arg(input, "length_m")?, num_arg(input, "width_m")?);
            let eave = num_arg(input, "eave_height_m")?;
            let pitch = num_arg(input, "pitch_deg")?;
            let az = num_arg(input, "long_side_azimuth_deg")?.to_radians();
            let (x, y) = (num_arg(input, "x_m")?, num_arg(input, "y_m")?);
            if !(1.0..=500.0).contains(&len)
                || !(1.0..=500.0).contains(&wid)
                || !(1.0..=100.0).contains(&eave)
                || !(0.0..=70.0).contains(&pitch)
            {
                return Err(invalid("dimensions"));
            }
            let name = str_arg(input, "name")?.to_owned();
            // Rectangle centred on the origin, long side along the azimuth (from north).
            let (dx, dy) = (az.sin(), az.cos());
            let (nx, ny) = (dy, -dx);
            let corner = |a: f64, b: f64| {
                [
                    a * len / 2.0 * dx + b * wid / 2.0 * nx,
                    a * len / 2.0 * dy + b * wid / 2.0 * ny,
                ]
            };
            let mut footprint = vec![
                corner(-1.0, -1.0),
                corner(1.0, -1.0),
                corner(1.0, 1.0),
                corner(-1.0, 1.0),
            ];
            // Counter-clockwise.
            let area: f64 = (0..4)
                .map(|i| {
                    let (p, q) = (footprint[i], footprint[(i + 1) % 4]);
                    p[0] * q[1] - q[0] * p[1]
                })
                .sum();
            if area < 0.0 {
                footprint.reverse();
            }
            let (kind, roof) = match str_arg(input, "roof")? {
                "gable" => (
                    RoofKind::Gable,
                    pv_roof::presets::gable(&footprint, pitch, 0.0),
                ),
                "hipped" => (
                    RoofKind::Hipped,
                    pv_roof::presets::hipped(&footprint, pitch, pitch, 0.0),
                ),
                "monopitch" => (
                    RoofKind::Monopitch,
                    pv_roof::presets::monopitch(&footprint, 0, pitch, 0.0),
                ),
                _ => (RoofKind::Flat, pv_roof::presets::flat(&footprint, 0.0)),
            };
            let building = Building {
                id: BuildingId::new(),
                name: name.clone(),
                origin: [x, y, 0.0],
                footprint,
                size_m: [len, wid],
                eave_height_m: eave,
                ridge_height_m: eave,
                roof_kind: kind,
                roof: Some(roof),
                site: None,
            };
            apply(app, state, |p| {
                pv_roof::plan_roof(p, &building).map_err(Into::into)
            })?;
            let faces: Vec<String> = state.with(|s| {
                Ok(s.project()
                    .roof_faces
                    .iter()
                    .filter(|f| f.building_id == building.id)
                    .map(|f| format!("{name}{FACE_SEP}{}", f.name))
                    .collect())
            })?;
            Ok((json!({ "building": name, "roofFaces": faces }), true))
        }
        "lay_out_face" => {
            let orientation = if str_arg(input, "orientation")? == "landscape" {
                Orientation::Landscape
            } else {
                Orientation::Portrait
            };
            let face_id = find_face(state, str_arg(input, "face_name")?)?;
            apply(app, state, |p| {
                let mut array = p
                    .arrays
                    .iter()
                    .find(|a| a.roof_face_id == face_id)
                    .cloned()
                    .map_or_else(|| crate::layout::default_array_for(state, p, face_id), Ok)?;
                array.orientation = orientation;
                crate::layout::layout_command(state, p, &array)
            })?;
            let n = state.with(|s| {
                let p = s.project();
                Ok(p.modules
                    .iter()
                    .filter(|m| {
                        m.state == ModuleState::Active
                            && p.arrays
                                .iter()
                                .any(|a| a.id == m.array_id && a.roof_face_id == face_id)
                    })
                    .count())
            })?;
            Ok((json!({ "modules": n }), true))
        }
        "lay_out_east_west" => {
            let face_id = find_face(state, str_arg(input, "face_name")?)?;
            let mounting: ComponentId = serde_json::from_value(input["mounting_id"].clone())
                .map_err(|_| invalid("mounting_id"))?;
            apply(app, state, |p| {
                crate::layout::east_west_command(state, p, face_id, mounting)
            })?;
            let counts = face_module_counts(state, face_id)?;
            Ok((
                json!({ "pairs": counts.first().copied().unwrap_or(0), "modules": counts.iter().sum::<usize>() }),
                true,
            ))
        }
        "get_component" => {
            let id: ComponentId =
                serde_json::from_value(input["id"].clone()).map_err(|_| invalid("id"))?;
            // As frozen in the project (what the project uses), else as the library holds it.
            let frozen =
                state.with(|s| Ok(s.project().component(id).map(|c| c.component.clone())))?;
            let component = match frozen {
                Some(c) => Some(c),
                None => state.with_library(|lib| {
                    Ok(lib
                        .get(id)
                        .map_err(CommandError::from)?
                        .map(|e| e.component))
                })?,
            };
            let c = component.ok_or_else(|| {
                CommandError::new(keys::ENTITY_UNKNOWN).with_text("kind", "component")
            })?;
            Ok((to_value(&c), false))
        }
        "set_mounting_system" => {
            let raw_name = str_arg(input, "face_name")?;
            let face_name = raw_name.to_lowercase();
            // « Building · Face » names one face; a bare name every face containing it.
            let exact = if raw_name.contains(FACE_SEP.trim()) {
                Some(find_face(state, raw_name)?)
            } else {
                None
            };
            let mounting: ComponentId = serde_json::from_value(input["mounting_id"].clone())
                .map_err(|_| invalid("mounting_id"))?;
            let arrays: Vec<(pv_model::ArrayId, Option<ComponentId>)> = state.with(|s| {
                let p = s.project();
                Ok(p.arrays
                    .iter()
                    .filter(|a| {
                        p.roof_faces.iter().any(|f| {
                            f.id == a.roof_face_id
                                && exact.map_or_else(
                                    || f.name.to_lowercase().contains(&face_name),
                                    |id| f.id == id,
                                )
                        })
                    })
                    .map(|a| (a.id, a.module))
                    .collect())
            })?;
            if arrays.is_empty() {
                return Err(CommandError::new(keys::ENTITY_UNKNOWN).with_text("kind", "array"));
            }
            for (array_id, module) in arrays {
                apply(app, state, |p| {
                    let cmd = state.complete_command(
                        p,
                        Command::SetArrayComponents {
                            array_id,
                            module,
                            mounting: Some(mounting),
                        },
                    )?;
                    crate::library::with_relayout(p, cmd)
                })?;
            }
            Ok((json!({ "ok": true }), true))
        }
        "add_inverter" => {
            let id: ComponentId = serde_json::from_value(input["inverter_id"].clone())
                .map_err(|_| invalid("inverter_id"))?;
            let count = input["count"]
                .as_u64()
                .filter(|c| (1..=20).contains(c))
                .ok_or_else(|| invalid("count"))?;
            apply(app, state, |p| {
                let mut w = p.wiring.clone();
                for _ in 0..count {
                    let n = w.inverters.len() + 1;
                    w.inverters.push(InverterUnit {
                        id: InverterId::new(),
                        name: format!("WR{n}"),
                        component: id,
                        position: None,
                        ac_length_m: None,
                    });
                }
                state.complete_command(
                    p,
                    Command::SetWiring {
                        wiring: Box::new(w),
                    },
                )
            })?;
            Ok((json!({ "added": count }), true))
        }
        "auto_string" => {
            apply(app, state, |p| {
                Ok(Command::SetWiring {
                    wiring: Box::new(pv_electrical::auto::auto_string(p)),
                })
            })?;
            state.with(|s| Ok((to_value(&pv_electrical::check(s.project())), true)))
        }
        _ => Err(CommandError::new(keys::COPILOT_INVALID)
            .with_text("detail", format!("unknown tool {name}"))),
    }
}
