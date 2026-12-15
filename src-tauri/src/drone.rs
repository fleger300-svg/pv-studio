//! Drone photogrammetry: a folder of drone photos → a textured 3-D model of the site,
//! registered on swisstopo's surface model and kept with the project.
//!
//! The reconstruction runs external open-source tools as separate processes: COLMAP (BSD:
//! photo positions) then OpenMVS (AGPL: dense cloud, mesh, texture). They are looked up in
//! `PV_STUDIO_TOOLS` or `%LOCALAPPDATA%\pv-studio-tools` (`colmap\bin\colmap.exe`,
//! `openmvs\…\DensifyPointCloud.exe`). The photos are only read; everything is written in
//! the application's data folder (`drone/<id>`), and a stage whose result exists is not run
//! again (an interrupted import resumes).

use std::path::{Path, PathBuf};
use std::process::Command as Process;
use std::sync::atomic::{AtomicBool, Ordering};

use pv_model::command::keys;
use pv_model::{CommandError, DroneSurvey, ProjectSite};
use serde::Serialize;
use specta::Type;
use tauri::{AppHandle, Manager as _, State};
use tauri_specta::Event;

use crate::commands::ApplyResult;
use crate::site::{apply_site, client, fetch_grid, network};
use crate::state::AppState;

/// Photos are reduced to this size for the reconstruction [px] (speed; the roof stays sharp
/// at the usual 30–50 m flight height).
const MAX_IMAGE_PX: u32 = 2000;
/// Compared with swisstopo on this half side around the location [m], shift searched within
/// this reach [m] (a consumer drone's GPS is a few metres off).
const HALF_M: f64 = 40.0;
const REACH_M: f64 = 10.0;
const MIN_PHOTOS: usize = 20;

static RUNNING: AtomicBool = AtomicBool::new(false);
/// The running reconstruction's last progress (`None` when none runs).
static LAST: std::sync::Mutex<Option<DroneProgress>> = std::sync::Mutex::new(None);
/// Set to stop the running reconstruction (the tool at work is stopped).
static CANCEL: AtomicBool = AtomicBool::new(false);

/// Progress of a reconstruction: stage `step` of `steps` started; stage `done` when it is
/// over (finished, failed or stopped).
#[derive(Debug, Clone, Serialize, Type, Event)]
#[serde(rename_all = "camelCase")]
#[tauri_specta(event_name = "drone:progress")]
pub struct DroneProgress {
    /// Translatable stage key (`drone.stages.<stage>`).
    pub stage: String,
    pub step: u32,
    pub steps: u32,
}

/// Tells the front end (and [`drone_status`]) how the reconstruction is going.
fn announce(app: &AppHandle, p: DroneProgress) {
    if let Ok(mut last) = LAST.lock() {
        *last = (p.stage != "done").then(|| p.clone());
    }
    let _ = p.emit(app);
}

/// The running reconstruction's last progress, `None` when none runs (a panel opened
/// while one runs).
#[tauri::command]
#[specta::specta]
pub fn drone_status() -> Option<DroneProgress> {
    LAST.lock().ok().and_then(|l| l.clone())
}

fn tools_dir() -> PathBuf {
    std::env::var_os("PV_STUDIO_TOOLS").map_or_else(
        || {
            std::env::var_os("LOCALAPPDATA")
                .map_or_else(PathBuf::new, PathBuf::from)
                .join("pv-studio-tools")
        },
        PathBuf::from,
    )
}

struct Tools {
    colmap_bin: PathBuf,
    openmvs: PathBuf,
}

fn find_tools() -> Result<Tools, CommandError> {
    let dir = tools_dir();
    let colmap_bin = dir.join("colmap").join("bin");
    let openmvs = walk_for(&dir.join("openmvs"), "DensifyPointCloud.exe", 4)
        .and_then(|p| p.parent().map(Path::to_path_buf));
    match openmvs {
        Some(openmvs) if colmap_bin.join("colmap.exe").is_file() => Ok(Tools {
            colmap_bin,
            openmvs,
        }),
        _ => Err(CommandError::new(keys::DRONE_NO_TOOLS)
            .with_text("dir", dir.to_string_lossy().into_owned())),
    }
}

/// A tool's official release archive, pinned by its SHA-256.
struct Archive {
    /// Folder of the tools directory it unpacks into.
    dir: &'static str,
    url: &'static str,
    sha256: &'static str,
    bytes: u64,
}

/// COLMAP 4.2.1 without CUDA (BSD licence) and OpenMVS 2.4.0 (AGPL, run as separate
/// programs), Windows x64, from their GitHub release pages.
const ARCHIVES: [Archive; 2] = [
    Archive {
        dir: "colmap",
        url:
            "https://github.com/colmap/colmap/releases/download/4.2.1/colmap-x64-windows-nocuda.zip",
        sha256: "c493d88cb4a43f21afba42cb55bf786e5434a0420e73db0ba1454c5d8b3686ae",
        bytes: 127_731_595,
    },
    Archive {
        dir: "openmvs",
        url:
            "https://github.com/cdcseacave/openMVS/releases/download/v2.4.0/OpenMVS_Windows_x64.zip",
        sha256: "0c31660c15c9ebc4c106873cf67564d9570d404aef7a6403451da1b6178b2167",
        bytes: 22_363_227,
    },
];

/// Whether the photogrammetry tools are installed.
#[tauri::command]
#[specta::specta]
pub fn drone_tools_ready() -> bool {
    find_tools().is_ok()
}

/// Downloads and unpacks the photogrammetry tools (about 150 MB) into the user's local
/// application data, from the tools' official release pages; each archive is checked
/// against its known SHA-256 before it is unpacked. Progress as `drone:progress` events
/// (stage `download`, megabytes); stopped by [`drone_cancel`]. Windows only.
#[tauri::command]
#[specta::specta]
pub async fn drone_install_tools(app: AppHandle) -> Result<(), CommandError> {
    if !cfg!(windows) {
        return Err(CommandError::new(keys::DRONE_NO_TOOLS)
            .with_text("dir", tools_dir().to_string_lossy().into_owned()));
    }
    if RUNNING.swap(true, Ordering::SeqCst) {
        return Err(CommandError::new(keys::DRONE_BUSY));
    }
    CANCEL.store(false, Ordering::SeqCst);
    let result = install(&app).await;
    RUNNING.store(false, Ordering::SeqCst);
    announce(
        &app,
        DroneProgress {
            stage: "done".into(),
            step: 0,
            steps: 0,
        },
    );
    result
}

fn download_error(detail: impl std::fmt::Display) -> CommandError {
    CommandError::new(keys::DRONE_DOWNLOAD).with_text("detail", detail.to_string())
}

async fn install(app: &AppHandle) -> Result<(), CommandError> {
    use sha2::Digest as _;
    use std::io::Write as _;
    let dir = tools_dir();
    std::fs::create_dir_all(&dir).map_err(download_error)?;
    // No overall time limit: a slow line takes long; a stalled one fails.
    let client = reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(30))
        .read_timeout(std::time::Duration::from_secs(60))
        .user_agent("PV Studio")
        .build()
        .map_err(download_error)?;
    let total: u64 = ARCHIVES.iter().map(|a| a.bytes).sum();
    let mb = |b: u64| (b / 1_000_000) as u32;
    let mut done = 0u64;
    let mut last = u32::MAX;
    for a in &ARCHIVES {
        let mut r = client.get(a.url).send().await.map_err(download_error)?;
        if !r.status().is_success() {
            return Err(download_error(format!("HTTP {}", r.status().as_u16())));
        }
        let zip_path = dir.join(format!("{}.zip.part", a.dir));
        let mut file = std::fs::File::create(&zip_path).map_err(download_error)?;
        let mut hash = sha2::Sha256::new();
        while let Some(chunk) = r.chunk().await.map_err(download_error)? {
            if CANCEL.load(Ordering::SeqCst) {
                drop(file);
                let _ = std::fs::remove_file(&zip_path);
                return Err(CommandError::new(keys::DRONE_CANCELLED));
            }
            hash.update(&chunk);
            file.write_all(&chunk).map_err(download_error)?;
            done += chunk.len() as u64;
            if mb(done) != last {
                last = mb(done);
                announce(
                    app,
                    DroneProgress {
                        stage: "download".into(),
                        step: last,
                        steps: mb(total),
                    },
                );
            }
        }
        drop(file);
        let got: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
        if got != a.sha256 {
            let _ = std::fs::remove_file(&zip_path);
            return Err(download_error(format!("{}: SHA-256 {got}", a.url)));
        }
        let (zip_path, target) = (zip_path.clone(), dir.join(a.dir));
        tauri::async_runtime::spawn_blocking(move || unpack(&zip_path, &target))
            .await
            .map_err(download_error)??;
        let _ = std::fs::remove_file(dir.join(format!("{}.zip.part", a.dir)));
    }
    find_tools().map(|_| ())
}

/// Unpacks `zip` into `target` (emptied first); entries leaving it are refused.
fn unpack(zip: &Path, target: &Path) -> Result<(), CommandError> {
    let file = std::fs::File::open(zip).map_err(download_error)?;
    let mut archive = zip::ZipArchive::new(file).map_err(download_error)?;
    if target.exists() {
        std::fs::remove_dir_all(target).map_err(download_error)?;
    }
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(download_error)?;
        let Some(name) = entry.enclosed_name() else {
            return Err(download_error(format!("unsafe path {:?}", entry.name())));
        };
        let out = target.join(name);
        if entry.is_dir() {
            std::fs::create_dir_all(&out).map_err(download_error)?;
            continue;
        }
        if let Some(parent) = out.parent() {
            std::fs::create_dir_all(parent).map_err(download_error)?;
        }
        let mut f = std::fs::File::create(&out).map_err(download_error)?;
        std::io::copy(&mut entry, &mut f).map_err(download_error)?;
    }
    Ok(())
}

fn walk_for(dir: &Path, name: &str, depth: u32) -> Option<PathBuf> {
    let entries = std::fs::read_dir(dir).ok()?;
    let mut subdirs = Vec::new();
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            subdirs.push(p);
        } else if p.file_name().is_some_and(|f| f.eq_ignore_ascii_case(name)) {
            return Some(p);
        }
    }
    if depth == 0 {
        return None;
    }
    subdirs.iter().find_map(|d| walk_for(d, name, depth - 1))
}

/// A stable folder name for a photo folder (re-importing the same folder resumes).
fn workspace_id(folder: &Path, photos: usize) -> String {
    let text = format!("{}|{photos}", folder.to_string_lossy().to_lowercase());
    // FNV-1a, 64 bits.
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in text.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

fn read_head(path: &Path) -> Option<Vec<u8>> {
    use std::io::Read as _;
    let mut f = std::fs::File::open(path).ok()?;
    let mut head = vec![0u8; 131_072];
    let n = f.read(&mut head).ok()?;
    head.truncate(n);
    Some(head)
}

/// Runs one tool, its output in `log`; a failure names the stage.
fn run(mut p: Process, log: &Path, stage: &str) -> Result<(), CommandError> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        // CREATE_NO_WINDOW: no console flashing up.
        p.creation_flags(0x0800_0000);
    }
    let out = std::fs::File::create(log).map_err(network)?;
    let err = out.try_clone().map_err(network)?;
    let mut child = p
        .stdout(out)
        .stderr(err)
        .spawn()
        .map_err(|_| failed(stage, log))?;
    loop {
        if CANCEL.load(Ordering::SeqCst) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(CommandError::new(keys::DRONE_CANCELLED));
        }
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return Ok(()),
            Ok(Some(_)) | Err(_) => return Err(failed(stage, log)),
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(200)),
        }
    }
}

fn failed(stage: &str, log: &Path) -> CommandError {
    CommandError::new(keys::DRONE_FAILED)
        .with_text("stage", stage)
        .with_text("log", log.to_string_lossy().into_owned())
}

/// The reconstruction of `photos` (file names in `folder`) in `ws`: COLMAP then OpenMVS.
/// Returns the dense cloud and the textured model.
fn reconstruct(
    app: &AppHandle,
    tools: &Tools,
    folder: &Path,
    ws: &Path,
    steps: u32,
) -> Result<(), CommandError> {
    let colmap = tools.colmap_bin.join("colmap.exe");
    let path = format!(
        "{};{}",
        tools.colmap_bin.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let c = |args: &[&str]| {
        let mut p = Process::new(&colmap);
        p.env("PATH", &path).current_dir(ws).args(args);
        p
    };
    let m = |exe: &str, args: &[&str], cwd: &Path| {
        let mut p = Process::new(tools.openmvs.join(exe));
        p.current_dir(cwd).args(args);
        p
    };
    let folder = folder.to_string_lossy().into_owned();
    let max = MAX_IMAGE_PX.to_string();
    let dense = ws.join("dense");
    let progress = |step: u32, stage: &str| {
        announce(
            app,
            DroneProgress {
                stage: stage.into(),
                step,
                steps,
            },
        );
    };
    let done = |p: &str| ws.join(p).exists();

    if !done("features.done") {
        progress(1, "features");
        let _ = std::fs::remove_file(ws.join("db.db"));
        run(
            c(&[
                "feature_extractor",
                "--database_path",
                "db.db",
                "--image_path",
                &folder,
                "--image_list_path",
                "list.txt",
                "--ImageReader.camera_model",
                "OPENCV",
                "--ImageReader.single_camera",
                "1",
                "--FeatureExtraction.use_gpu",
                "0",
                "--FeatureExtraction.max_image_size",
                &max,
            ]),
            &ws.join("features.log"),
            "features",
        )?;
        progress(2, "matching");
        run(
            c(&[
                "spatial_matcher",
                "--database_path",
                "db.db",
                "--FeatureMatching.use_gpu",
                "0",
                "--SpatialMatching.max_num_neighbors",
                "30",
            ]),
            &ws.join("matching.log"),
            "matching",
        )?;
        std::fs::write(ws.join("features.done"), "").map_err(network)?;
    }
    if !done("geo/cameras.bin") {
        progress(3, "cameras");
        let _ = std::fs::remove_dir_all(ws.join("sparse"));
        std::fs::create_dir_all(ws.join("sparse")).map_err(network)?;
        run(
            c(&[
                "mapper",
                "--database_path",
                "db.db",
                "--image_path",
                &folder,
                "--output_path",
                "sparse",
            ]),
            &ws.join("mapper.log"),
            "cameras",
        )?;
        std::fs::create_dir_all(ws.join("geo")).map_err(network)?;
        run(
            c(&[
                "model_aligner",
                "--input_path",
                "sparse/0",
                "--output_path",
                "geo",
                "--ref_images_path",
                "ref.txt",
                "--ref_is_gps",
                "0",
                "--alignment_type",
                "custom",
                "--alignment_max_error",
                "3",
            ]),
            &ws.join("align.log"),
            "cameras",
        )?;
    }
    if !done("dense/scene.mvs") {
        progress(4, "undistort");
        run(
            c(&[
                "image_undistorter",
                "--image_path",
                &folder,
                "--input_path",
                "geo",
                "--output_path",
                "dense",
                "--max_image_size",
                &max,
            ]),
            &ws.join("undistort.log"),
            "undistort",
        )?;
        run(
            m(
                "InterfaceCOLMAP.exe",
                &["-i", ".", "-o", "scene.mvs", "--image-folder", "images/"],
                &dense,
            ),
            &ws.join("interface.log"),
            "undistort",
        )?;
    }
    if !done("dense/scene_dense.ply") {
        progress(5, "densify");
        run(
            m(
                "DensifyPointCloud.exe",
                &["scene.mvs", "--resolution-level", "1"],
                &dense,
            ),
            &ws.join("densify.log"),
            "densify",
        )?;
    }
    if !done("dense/scene_dense_mesh.ply") {
        progress(6, "mesh");
        run(
            m(
                "ReconstructMesh.exe",
                &["scene_dense.mvs", "-p", "scene_dense.ply"],
                &dense,
            ),
            &ws.join("mesh.log"),
            "mesh",
        )?;
    }
    if !done("dense/scene_textured.glb") {
        progress(7, "texture");
        run(
            m(
                "TextureMesh.exe",
                &[
                    "scene_dense.mvs",
                    "-m",
                    "scene_dense_mesh.ply",
                    "--decimate",
                    "0.1",
                    // Seam levelling blackens most patches (OpenMVS 2.4).
                    "--global-seam-leveling",
                    "0",
                    "--local-seam-leveling",
                    "0",
                    "--max-texture-size",
                    "4096",
                    "--export-type",
                    "glb",
                    "-o",
                    "scene_textured.mvs",
                ],
                &dense,
            ),
            &ws.join("texture.log"),
            "texture",
        )?;
    }
    // The depth maps (most of the workspace: 1.4 GB for 130 photos) only feed the dense
    // cloud: dropped once the model is textured.
    if let Ok(entries) = std::fs::read_dir(&dense) {
        for e in entries.flatten() {
            if e.path().extension().is_some_and(|x| x == "dmap") {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    Ok(())
}

/// The drone's fine surface model in a workspace ([`pv_survey::Grid::to_bytes`]) and its
/// colours (RGB, cell by cell).
const FINE_FILE: &str = "surface.bin";
const COLOUR_FILE: &str = "colour.bin";
/// The orthophoto made from them (PNG), kept once made.
const ORTHO_FILE: &str = "ortho.png";

fn write_surface(ws: &Path, s: &pv_survey::drone::Surface) {
    let _ = std::fs::write(ws.join(FINE_FILE), s.grid.to_bytes());
    let _ = std::fs::write(ws.join(COLOUR_FILE), s.rgb.concat());
    let _ = std::fs::remove_file(ws.join(ORTHO_FILE));
}

/// The fine surface model of the project's drone survey (LV95, altitudes) and its colours,
/// written at the import; made again from the dense cloud for an import that predates it.
pub(crate) fn fine_surface(
    app: &AppHandle,
    survey: &DroneSurvey,
) -> Option<pv_survey::drone::Surface> {
    let ws = workspace(app, &survey.id).ok()?;
    let grid = std::fs::read(ws.join(FINE_FILE))
        .ok()
        .and_then(|b| pv_survey::Grid::from_bytes(&b).ok());
    let rgb = std::fs::read(ws.join(COLOUR_FILE)).ok();
    if let (Some(grid), Some(rgb)) = (grid, rgb) {
        if rgb.len() == grid.alt.len() * 3 {
            let rgb = rgb.as_chunks::<3>().0.to_vec();
            return Some(pv_survey::drone::Surface { grid, rgb });
        }
    }
    let cloud =
        pv_survey::ply::read(&std::fs::read(ws.join("dense").join("scene_dense.ply")).ok()?)
            .ok()?;
    let reg = pv_survey::drone::Registration {
        shift_east_m: survey.shift_east_m,
        shift_north_m: survey.shift_north_m,
        level: survey.level,
        spread_m: survey.spread_m,
        cells: 0,
    };
    let origin = [
        survey.origin_east_m,
        survey.origin_north_m,
        survey.origin_altitude_m,
    ];
    let s = pv_survey::drone::surface(&cloud, origin, &reg, HALF_M, pv_survey::drone::FINE_CELL_M);
    write_surface(&ws, &s);
    Some(s)
}

fn workspace(app: &AppHandle, id: &str) -> Result<PathBuf, CommandError> {
    Ok(app
        .path()
        .app_data_dir()
        .map_err(network)?
        .join("drone")
        .join(id))
}

/// Stops the running reconstruction (the next import of the same folder resumes where it
/// stopped). Nothing happens when none runs.
#[tauri::command]
#[specta::specta]
pub fn drone_cancel() {
    if RUNNING.load(Ordering::SeqCst) {
        CANCEL.store(true, Ordering::SeqCst);
    }
}

/// The orthophoto of the project's drone survey (true orthophoto: every point seen from
/// straight above, 10 cm a pixel, transparent where the drone saw nothing), for the plan;
/// `None` without a drone survey or a location.
#[tauri::command]
#[specta::specta]
pub async fn drone_ortho(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Option<crate::site::Ortho>, CommandError> {
    use base64::Engine as _;
    let (survey, location) = state.with(|store| {
        let site = &store.project().site;
        Ok((site.drone.clone(), site.location.clone()))
    })?;
    let (Some(survey), Some(loc)) = (survey, location) else {
        return Ok(None);
    };
    let made = tauri::async_runtime::spawn_blocking(move || {
        let s = fine_surface(&app, &survey)?;
        let path = workspace(&app, &survey.id).ok()?.join(ORTHO_FILE);
        let png = std::fs::read(&path).ok().unwrap_or_else(|| {
            let png = s.ortho_png();
            let _ = std::fs::write(&path, &png);
            png
        });
        let g = &s.grid;
        Some((
            png,
            g.west,
            g.north - g.rows as f64 * g.cell,
            g.cols as f64 * g.cell,
            survey.flight_date,
        ))
    })
    .await
    .map_err(network)?;
    Ok(
        made.map(|(png, west, south, side, date)| crate::site::Ortho {
            data_url: format!(
                "data:image/png;base64,{}",
                base64::engine::general_purpose::STANDARD.encode(png)
            ),
            min_east_m: west - loc.east_m,
            min_north_m: south - loc.north_m,
            side_m: side,
            attribution: match date {
                Some(d) => format!("Drone {d}"),
                None => "Drone".to_owned(),
            },
        }),
    )
}

/// Builds a textured 3-D model of the site from the drone photos of `folder` (chosen in a
/// dialog when `None`; only read), registers it on swisstopo's surface model and keeps it
/// with the project. Long (about 25 minutes for 130 photos on a laptop without graphics
/// card); progress as
/// `drone:progress` events. `None` when the dialog is cancelled. One undo step.
#[tauri::command]
#[specta::specta]
pub async fn drone_import(
    app: AppHandle,
    state: State<'_, AppState>,
    folder: Option<String>,
) -> Result<Option<ApplyResult>, CommandError> {
    use tauri_plugin_dialog::DialogExt as _;
    let folder = match folder {
        Some(f) => PathBuf::from(f),
        None => {
            let picker = app.clone();
            let picked = tauri::async_runtime::spawn_blocking(move || {
                picker.dialog().file().blocking_pick_folder()
            })
            .await
            .map_err(network)?;
            match picked {
                Some(f) => f.into_path().map_err(network)?,
                None => return Ok(None),
            }
        }
    };
    if RUNNING.swap(true, Ordering::SeqCst) {
        return Err(CommandError::new(keys::DRONE_BUSY));
    }
    CANCEL.store(false, Ordering::SeqCst);
    let result = import(&app, &state, folder).await;
    // Over, whatever the outcome.
    announce(
        &app,
        DroneProgress {
            stage: "done".into(),
            step: 0,
            steps: 0,
        },
    );
    RUNNING.store(false, Ordering::SeqCst);
    result.map(Some)
}

async fn import(
    app: &AppHandle,
    state: &AppState,
    folder: PathBuf,
) -> Result<ApplyResult, CommandError> {
    let location = state
        .with(|store| Ok(store.project().site.location.clone()))?
        .ok_or_else(|| CommandError::new(keys::SITE_NO_LOCATION))?;
    let tools = find_tools()?;
    let steps = 8;

    // The photos with a position.
    let mut shots = Vec::new();
    let mut photos = 0u32;
    let mut names: Vec<PathBuf> = std::fs::read_dir(&folder)
        .map_err(network)?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("jpg") || x.eq_ignore_ascii_case("jpeg"))
        })
        .collect();
    names.sort();
    for p in &names {
        photos += 1;
        if let Some(s) = read_head(p).as_deref().and_then(pv_survey::drone::shot) {
            if let Some(name) = p.file_name() {
                shots.push((name.to_string_lossy().into_owned(), s));
            }
        }
    }
    // One flight: the photos of the most common day (a folder may mix flights or edited
    // copies).
    let mut days: std::collections::HashMap<Option<String>, usize> =
        std::collections::HashMap::new();
    for (_, s) in &shots {
        *days.entry(s.date.clone()).or_default() += 1;
    }
    if let Some(day) = days.into_iter().max_by_key(|(_, n)| *n).map(|(d, _)| d) {
        shots.retain(|(_, s)| s.date == day);
    }
    if shots.len() < MIN_PHOTOS {
        return Err(
            CommandError::new(keys::DRONE_NO_PHOTOS).with_number("count", shots.len() as f64)
        );
    }
    let id = workspace_id(&folder, shots.len());
    let ws = workspace(app, &id)?;
    std::fs::create_dir_all(&ws).map_err(network)?;
    // A resumed reconstruction keeps the origin its georeferenced model was aligned to.
    let origin = std::fs::read_to_string(ws.join("origin.txt"))
        .ok()
        .filter(|_| ws.join("geo").join("cameras.bin").exists())
        .and_then(|t| {
            let v: Vec<f64> = t
                .split_whitespace()
                .filter_map(|x| x.parse().ok())
                .collect();
            (v.len() == 3 && v.iter().all(|x| x.is_finite())).then(|| [v[0], v[1], v[2]])
        })
        .unwrap_or([location.east_m, location.north_m, location.altitude_m]);
    let list: String = shots.iter().map(|(n, _)| format!("{n}\n")).collect();
    std::fs::write(ws.join("list.txt"), list).map_err(network)?;
    std::fs::write(
        ws.join("ref.txt"),
        pv_survey::drone::reference(&shots, origin),
    )
    .map_err(network)?;
    // The reference stays tied to the origin it was written for.
    std::fs::write(
        ws.join("origin.txt"),
        format!("{} {} {}", origin[0], origin[1], origin[2]),
    )
    .map_err(network)?;

    {
        let (app, ws, folder) = (app.clone(), ws.clone(), folder.clone());
        tauri::async_runtime::spawn_blocking(move || {
            reconstruct(&app, &tools, &folder, &ws, steps)
        })
        .await
        .map_err(network)??;
    }

    // Registration on swisstopo.
    announce(
        app,
        DroneProgress {
            stage: "register".into(),
            step: 8,
            steps,
        },
    );
    let cloud = {
        let path = ws.join("dense").join("scene_dense.ply");
        tauri::async_runtime::spawn_blocking(move || {
            std::fs::read(&path)
                .map_err(network)
                .and_then(|b| pv_survey::ply::read(&b).map_err(network))
        })
        .await
        .map_err(network)??
    };
    let r = HALF_M + REACH_M;
    let window = [origin[0] - r, origin[1] - r, origin[0] + r, origin[1] + r];
    let (grid, _) = fetch_grid(app, &client()?, pv_survey::stac::SURFACE, window).await?;
    let fine_ws = ws.clone();
    let reg = tauri::async_runtime::spawn_blocking(move || {
        let reg = pv_survey::drone::register(&cloud, &grid, origin, HALF_M, REACH_M)?;
        // The fine surface model the roof faces are measured on.
        let surface =
            pv_survey::drone::surface(&cloud, origin, &reg, HALF_M, pv_survey::drone::FINE_CELL_M);
        write_surface(&fine_ws, &surface);
        Some(reg)
    })
    .await
    .map_err(network)?
    .ok_or_else(|| CommandError::new(keys::DRONE_NOT_REGISTERED))?;
    let flight_date = shots.iter().find_map(|(_, s)| s.date.clone());
    let survey = DroneSurvey {
        id,
        photos_used: shots.len() as u32,
        photos,
        flight_date,
        origin_east_m: origin[0],
        origin_north_m: origin[1],
        origin_altitude_m: origin[2],
        shift_east_m: reg.shift_east_m,
        shift_north_m: reg.shift_north_m,
        level: reg.level,
        spread_m: reg.spread_m,
    };
    apply_site(app, state, false, |old| ProjectSite {
        drone: Some(survey),
        ..old.clone()
    })
}

/// The `drone:` protocol: `drone://localhost/<id>/<file>` serves a reconstruction's
/// textured model (`model.glb`) and its textures to the 3-D view (the model refers to its
/// textures by relative names). Nothing else of the data folder is reachable.
pub fn protocol(app: &AppHandle, path: &str) -> tauri::http::Response<Vec<u8>> {
    let reply = |status: u16, kind: &str, body: Vec<u8>| {
        tauri::http::Response::builder()
            .status(status)
            .header("Content-Type", kind)
            .header("Access-Control-Allow-Origin", "*")
            .body(body)
            .unwrap_or_default()
    };
    let mut parts = path.trim_start_matches('/').splitn(2, '/');
    let (Some(id), Some(name)) = (parts.next(), parts.next()) else {
        return reply(404, "text/plain", Vec::new());
    };
    // A survey provider's textured roof model (`roof-<building>/model.glb`).
    if let Some(building) = id.strip_prefix("roof-") {
        return match crate::roof_model::model_file(app, building)
            .filter(|_| name == "model.glb")
            .and_then(|f| std::fs::read(f).ok())
        {
            Some(bytes) => reply(200, "model/gltf-binary", bytes),
            None => reply(404, "text/plain", Vec::new()),
        };
    }
    let id_ok = id.len() == 16 && id.chars().all(|c| c.is_ascii_hexdigit());
    let (file, kind) = match name {
        "model.glb" => ("scene_textured.glb".to_string(), "model/gltf-binary"),
        n if n.starts_with("scene_textured_")
            && n.ends_with(".png")
            && n.len() > 19
            && n[15..n.len() - 4].chars().all(|c| c.is_ascii_digit()) =>
        {
            (n.to_string(), "image/png")
        }
        _ => return reply(404, "text/plain", Vec::new()),
    };
    if !id_ok {
        return reply(404, "text/plain", Vec::new());
    }
    match workspace(app, id)
        .and_then(|ws| std::fs::read(ws.join("dense").join(file)).map_err(network))
    {
        Ok(bytes) => reply(200, kind, bytes),
        Err(_) => reply(404, "text/plain", Vec::new()),
    }
}
