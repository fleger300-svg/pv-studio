//! Import of a survey provider's roof model (Airteam and others: OBJ, its material and
//! photo texture, side by side or in a `.zip`): placed on swisstopo's surface model around
//! the project's address, it becomes the building there, with the model's exact faces and
//! the obstacles seen on its texture (`pv_survey::mesh`).

use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::time::Instant;

use pv_model::command::keys;
use pv_model::{Building, BuildingId, Command, CommandError, RoofFace};
use pv_store::Author;
use pv_survey::mesh::{self, Model, Placement, Texture};
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::{AppHandle, Manager as _, State};

use crate::commands::{finish, ApplyResult};
use crate::site::{client, fetch_grid, network};
use crate::state::AppState;

/// Half side of the surface model searched around the address [m].
const HALF_M: f64 = 40.0;
/// Farthest the model's origin may stand from the address [m].
const REACH_M: f64 = 15.0;
/// Margin of the model's fine surface around it [m].
const MARGIN_M: f64 = 2.0;

/// The imported model: the building added and how well the model lines up with swisstopo.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RoofModelImport {
    pub result: ApplyResult,
    /// Turn applied to the model (counter-clockwise) [°].
    pub turn_deg: f64,
    /// Mean gap between the model's roof and swisstopo's [m].
    pub spread_m: f64,
    pub faces: u32,
    pub obstacles: u32,
}

fn unreadable(detail: impl std::fmt::Display) -> CommandError {
    CommandError::new(keys::SITE_MODEL_UNREADABLE).with_text("detail", detail.to_string())
}

/// The last part of a path in a file or archive (`/` or `\`), lower case.
fn base(name: &str) -> String {
    name.rsplit(['/', '\\'])
        .next()
        .unwrap_or(name)
        .to_lowercase()
}

/// The entry of a zip archive whose file name is `name` (any folder, any case), or with
/// `name` empty the first one ending in `suffix`.
fn from_zip(bytes: &[u8], name: &str, suffix: &str) -> Option<Vec<u8>> {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).ok()?;
    let want = base(name);
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).ok()?;
        let n = base(&String::from_utf8_lossy(entry.name_raw()));
        let hit = if want.is_empty() {
            n.ends_with(suffix)
        } else {
            n == want
        };
        if hit && entry.is_file() {
            let mut out = Vec::new();
            entry.read_to_end(&mut out).ok()?;
            return Some(out);
        }
    }
    None
}

/// The folder of the textured survey models shown in the 3-D view, one `<building>.glb`
/// each.
fn models_dir(app: &AppHandle) -> Result<PathBuf, CommandError> {
    Ok(app
        .path()
        .app_data_dir()
        .map_err(network)?
        .join("roof_models"))
}

/// The textured model of building `id` (`roof_models/<id>.glb`) for the `drone:` protocol
/// (`drone://localhost/roof-<id>/model.glb`).
pub fn model_file(app: &AppHandle, id: &str) -> Option<PathBuf> {
    let id = uuid::Uuid::parse_str(id).ok()?;
    Some(models_dir(app).ok()?.join(format!("{id}.glb")))
}

/// The buildings of the project with a textured survey model to show in the 3-D view.
#[tauri::command]
#[specta::specta]
pub fn roof_models(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Vec<BuildingId>, CommandError> {
    let ids = state.with(|store| {
        Ok(store
            .project()
            .buildings
            .iter()
            .map(|b| b.id)
            .collect::<Vec<_>>())
    })?;
    Ok(ids
        .into_iter()
        .filter(|id| model_file(&app, &id.to_string()).is_some_and(|f| f.is_file()))
        .collect())
}

/// The model and its texture (if any, PNG, decoded and as read) from an OBJ file with its material library and
/// texture beside it (or, failing that, in a PV*SOL project of the folder, which carries
/// the provider's texture), or from a zip archive holding them.
#[allow(clippy::type_complexity)]
fn read_model(path: &Path) -> Result<(Model, Option<(Texture, Vec<u8>)>), CommandError> {
    let bytes = std::fs::read(path).map_err(unreadable)?;
    let zipped = bytes.starts_with(b"PK");
    let text = if zipped {
        from_zip(&bytes, "", ".obj").ok_or_else(|| unreadable("no .obj in the archive"))?
    } else {
        bytes.clone()
    };
    let model = mesh::read_obj(&String::from_utf8_lossy(&text)).map_err(unreadable)?;
    let dir = path.parent().map_or_else(PathBuf::new, Path::to_path_buf);
    let sibling = |name: &str| -> Option<Vec<u8>> {
        if zipped {
            from_zip(&bytes, name, "")
        } else {
            std::fs::read(dir.join(name)).ok()
        }
    };
    let texture_name = model
        .libraries
        .iter()
        .find_map(|lib| sibling(lib))
        .and_then(|mtl| mesh::texture_name(&String::from_utf8_lossy(&mtl)));
    let texture = texture_name.and_then(|name| {
        let png = sibling(&name).or_else(|| {
            // A PV*SOL project of the folder carries the texture under the same name.
            std::fs::read_dir(&dir)
                .ok()?
                .flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.extension()
                        .is_some_and(|x| x.eq_ignore_ascii_case("pvprj"))
                })
                .find_map(|p| from_zip(&std::fs::read(p).ok()?, &name, ""))
        })?;
        Some((Texture::png(&png).ok()?, png))
    });
    Ok((model, texture))
}

/// Places the model and makes its building and faces in the project frame, with the
/// obstacles seen on it.
fn make_building(
    model: &Model,
    texture: Option<&Texture>,
    dsm: &pv_survey::Grid,
    dtm: &pv_survey::Grid,
    loc: &pv_model::GeoLocation,
    name: &str,
) -> Result<(Placement, Building, Vec<RoofFace>, [f64; 4]), CommandError> {
    let pl = mesh::register(model, dsm, [loc.east_m, loc.north_m], REACH_M)
        .ok_or_else(|| CommandError::new(keys::SITE_MODEL_NOT_PLACED))?;
    let ext = mesh::extent(model, &pl);
    let snap = |x: f64| (x / pv_survey::drone::FINE_CELL_M).round() * pv_survey::drone::FINE_CELL_M;
    let window = [
        snap(ext[0] - MARGIN_M),
        snap(ext[1] - MARGIN_M),
        snap(ext[2] + MARGIN_M),
        snap(ext[3] + MARGIN_M),
    ];
    let surface = mesh::raster(model, &pl, texture, window, pv_survey::drone::FINE_CELL_M);
    let faces = mesh::faces(model, &pl, &surface.grid);
    let (building, mut roof_faces) =
        pv_survey::roofs::building(&faces, &surface.grid, dtm, loc, name).map_err(|e| match e {
            pv_survey::SurveyError::NoBuilding => CommandError::new(keys::SITE_NO_ROOF),
            other => unreadable(other),
        })?;
    for f in &mut roof_faces {
        let found = pv_survey::obstacles::detect(f, &surface, loc);
        if let Some(o) = f.outline.as_mut() {
            o.obstacles = found;
        }
    }
    Ok((pl, building, roof_faces, ext))
}

/// Imports a survey provider's roof model (OBJ or a `.zip` holding it; a file dialog when
/// `path` is `None`, `None` back when it is cancelled): placed on swisstopo's surface model
/// within 15 m of the address, it replaces the project's buildings standing there by its
/// own. One undo step.
#[tauri::command]
#[specta::specta]
pub async fn site_import_roof_model(
    app: AppHandle,
    state: State<'_, AppState>,
    path: Option<String>,
) -> Result<Option<RoofModelImport>, CommandError> {
    use tauri_plugin_dialog::DialogExt as _;
    let loc = state.with(|store| Ok(store.project().site.location.clone()))?;
    let loc = loc.ok_or_else(|| CommandError::new(keys::SITE_NO_LOCATION))?;
    let path = match path {
        Some(p) => PathBuf::from(p),
        None => {
            let picker = app.clone();
            let picked = tauri::async_runtime::spawn_blocking(move || {
                picker
                    .dialog()
                    .file()
                    .add_filter("OBJ", &["obj", "zip"])
                    .blocking_pick_file()
            })
            .await
            .map_err(network)?;
            match picked {
                Some(f) => f.into_path().map_err(network)?,
                None => return Ok(None),
            }
        }
    };
    let (model, texture) = tauri::async_runtime::spawn_blocking(move || read_model(&path))
        .await
        .map_err(network)??;
    let snap = |x: f64| (x / pv_survey::CELL_M).round() * pv_survey::CELL_M;
    let window = [
        snap(loc.east_m - HALF_M),
        snap(loc.north_m - HALF_M),
        snap(loc.east_m + HALF_M),
        snap(loc.north_m + HALF_M),
    ];
    let client = client()?;
    let (dsm, _) = fetch_grid(&app, &client, pv_survey::stac::SURFACE, window).await?;
    let (dtm, _) = fetch_grid(&app, &client, pv_survey::stac::TERRAIN, window).await?;
    let name = loc.label.split(',').next().unwrap_or("").trim().to_owned();
    let dir = models_dir(&app)?;
    let (pl, building, roof_faces, ext) = tauri::async_runtime::spawn_blocking({
        let loc = loc.clone();
        move || {
            let made = make_building(
                &model,
                texture.as_ref().map(|t| &t.0),
                &dsm,
                &dtm,
                &loc,
                &name,
            )?;
            // The model itself, textured, for the 3-D view: relative to the building's
            // origin, so that it follows the building. A failure only loses the picture.
            let o = made.1.origin;
            let glb = pv_survey::glb::write(
                &model,
                &made.0,
                [loc.east_m + o[0], loc.north_m + o[1], loc.altitude_m + o[2]],
                texture.as_ref().map(|t| t.1.as_slice()),
            );
            let _ = std::fs::create_dir_all(&dir)
                .and_then(|()| std::fs::write(dir.join(format!("{}.glb", made.1.id)), glb));
            Ok::<_, CommandError>(made)
        }
    })
    .await
    .map_err(network)??;
    let faces = roof_faces.len() as u32;
    let obstacles = roof_faces
        .iter()
        .filter_map(|f| f.outline.as_ref())
        .map(|o| o.obstacles.len() as u32)
        .sum();
    state.with(|store| {
        // The buildings standing where the model stands are the same house.
        let p = store.project();
        let mut commands: Vec<Command> = p
            .buildings
            .iter()
            .filter(|b| {
                let (e, n) = (b.origin[0] + loc.east_m, b.origin[1] + loc.north_m);
                e >= ext[0] && e <= ext[2] && n >= ext[1] && n <= ext[3]
            })
            .map(|b| Command::RemoveBuilding { id: b.id })
            .collect();
        commands.push(Command::UpsertBuilding {
            building: Box::new(building),
            at: None,
        });
        commands.extend(roof_faces.into_iter().map(|f| Command::UpsertRoofFace {
            face: Box::new(f),
            at: None,
        }));
        let started = Instant::now();
        let changes = store
            .apply(&Command::Batch { commands }, Author::User)
            .map_err(CommandError::from)?;
        let result = finish(&app, &state, store, changes, started)?;
        Ok(Some(RoofModelImport {
            result,
            turn_deg: pl.turn_deg,
            spread_m: pl.spread_m,
            faces,
            obstacles,
        }))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_files_in_an_archive_by_name() {
        let mut buf = std::io::Cursor::new(Vec::new());
        {
            let mut w = zip::ZipWriter::new(&mut buf);
            let opts = zip::write::SimpleFileOptions::default();
            w.start_file("export/114707.obj", opts).unwrap();
            std::io::Write::write_all(&mut w, b"v 0 0 0\n").unwrap();
            w.start_file("export/Tex.PNG", opts).unwrap();
            std::io::Write::write_all(&mut w, b"png").unwrap();
            w.finish().unwrap();
        }
        let b = buf.into_inner();
        assert_eq!(from_zip(&b, "", ".obj").as_deref(), Some(&b"v 0 0 0\n"[..]));
        assert_eq!(from_zip(&b, "tex.png", "").as_deref(), Some(&b"png"[..]));
        assert_eq!(from_zip(&b, "other.png", ""), None);
    }
}
