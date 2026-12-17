//! PV Studio desktop shell. Only this crate depends on Tauri; business logic lives in
//! `crates/pv-model`, `crates/pv-store` and `crates/pv-pipeline` (statics compute thread).

mod assistant;
mod bench;
mod commands;
mod compute;
mod consumption;
mod drone;
mod export;
mod layout;
mod library;
mod nibt;
mod note;
mod optimizers;
mod pdf;
mod production;
mod pvsol;
mod quote;
mod roof;
mod roof_model;
mod settings;
mod site;
mod state;
mod tariffs;
mod variants;
mod wiring;

use std::sync::Arc;

use specta_typescript::{semantic, Typescript};
use tauri::Manager;
use tauri_specta::{collect_commands, collect_events, Builder};

use crate::state::AppState;

/// Where the generated TypeScript bindings are written (never edit that file by hand).
pub const BINDINGS_PATH: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../apps/desktop/src/bindings/index.ts"
);

/// Registry of every command and event exposed to the front-end.
///
/// Floats are exported as `number` (not `number | null`): Rust never emits non-finite
/// values, commands reject them, and a `NaN` sent from JS fails deserialisation at the IPC
/// boundary instead of reaching the model.
#[must_use]
pub fn specta_builder() -> Builder<tauri::Wry> {
    Builder::<tauri::Wry>::new()
        .commands(collect_commands![
            commands::stress_project_path,
            commands::create_stress_project,
            commands::open_project,
            commands::new_project,
            commands::open_project_dialog,
            commands::get_project_summary,
            commands::plan_roof,
            roof::preview_roof,
            roof::roof_preset,
            roof::roof_form,
            roof::roof_from_form,
            layout::default_array,
            layout::plan_layout,
            layout::apply_layout,
            layout::apply_east_west,
            layout::east_west_systems,
            library::library_search,
            library::library_component,
            library::library_new_component,
            library::library_duplicate,
            library::library_save,
            library::library_archive,
            library::library_add_price,
            library::library_preferred_supplier,
            library::library_set_preferred_supplier,
            library::library_pick_file,
            library::library_import,
            library::library_attach_datasheet,
            library::library_datasheet,
            library::array_choices,
            library::assign_components,
            library::component_updates,
            library::accept_updates,
            library::library_extract_datasheet,
            library::library_import_pvsyst,
            variants::variant_list,
            variants::variant_add,
            variants::variant_open,
            variants::variant_rename,
            variants::variant_delete,
            variants::variant_refresh,
            variants::variant_active,
            variants::variant_share_load,
            settings::api_key_status,
            settings::set_api_key,
            settings::delete_api_key,
            settings::test_api_key,
            settings::ollama_key_status,
            settings::set_ollama_key,
            settings::delete_ollama_key,
            settings::test_ollama_key,
            export::export_dxf,
            export::string_plan,
            export::ballast_plan,
            pvsol::import_pvsol,
            commands::get_module_buffer,
            commands::get_module_buffer_for,
            commands::apply_command,
            commands::undo,
            commands::redo,
            assistant::assistant_ask,
            assistant::assistant_reset,
            assistant::assistant_proposal,
            assistant::assistant_accept,
            assistant::assistant_reject,
            assistant::assistant_local_models,
            assistant::assistant_cloud_models,
            production::simulate_yield,
            consumption::consumption_report,
            consumption::battery_sizes,
            consumption::read_load_curve,
            consumption::load_curve_open,
            consumption::load_curve_options,
            consumption::read_price_curve,
            tariffs::tariff_elcom,
            tariffs::tariff_dynamic,
            optimizers::optimizer_study,
            optimizers::optimizers_apply,
            quote::quote_import_workbook,
            quote::quote_catalog_status,
            quote::quote_products,
            quote::quote_compute,
            quote::quote_investment,
            quote::company_letterhead,
            pdf::save_pdf,
            nibt::nibt_report,
            nibt::save_drawing,
            production::module_shading,
            production::roof_shading,
            production::surroundings_view,
            site::site_search,
            site::site_locate,
            site::site_fetch_weather,
            site::site_fetch_horizon,
            site::site_fetch_surroundings,
            site::site_add_surveyed_building,
            roof_model::site_import_roof_model,
            roof_model::roof_models,
            drone::drone_import,
            drone::drone_ortho,
            drone::drone_cancel,
            drone::drone_status,
            drone::drone_tools_ready,
            drone::drone_install_tools,
            site::site_ortho,
            site::site_sia_suggestion,
            wiring::wiring_report,
            wiring::cabling_report,
            wiring::lifelines,
            wiring::wiring_auto,
            wiring::wiring_paint_string,
            wiring::wiring_propose_inverters,
            compute::get_statics_snapshot,
            note::statics_note,
            compute::project_health,
            compute::get_bom,
            compute::freeze_bom,
            compute::list_bom_snapshots,
            compute::get_bom_snapshot,
            export::save_export,
            bench::platform_info,
            bench::write_bench_report,
        ])
        .events(collect_events![
            commands::ModelChanged,
            compute::ResultReady,
            compute::ComputeState,
            drone::DroneProgress,
            compute::ComputeFailed,
        ])
        .semantic_types(semantic::Configuration::empty().enable_lossless_floats())
}

/// Writes the TypeScript bindings to [`BINDINGS_PATH`].
///
/// # Errors
/// When the exporter fails (e.g. an unsupported type) or the file cannot be written.
pub fn export_bindings(builder: &Builder<tauri::Wry>) -> Result<(), specta_typescript::Error> {
    builder.export(
        Typescript::default()
            .header("// GENERATED by tauri-specta from src-tauri — do not edit. Regenerate with `pnpm bindings`.\n"),
        BINDINGS_PATH,
    )
}

/// Shortest time the splash screen stays up, so that it can be read.
const SPLASH_MIN: std::time::Duration = std::time::Duration::from_millis(1800);
/// The main window is shown after this time even if its page never reported its load.
const SPLASH_MAX: std::time::Duration = std::time::Duration::from_secs(20);

/// Shows the main window and closes the splash screen (once; later calls do nothing).
fn show_main<R: tauri::Runtime>(app: &tauri::AppHandle<R>) {
    let Some(splash) = app.get_webview_window("splash") else {
        return;
    };
    if let Some(main) = app.get_webview_window("main") {
        let _ = main.show();
        let _ = main.set_focus();
    }
    let _ = splash.close();
}

/// Builds and runs the Tauri application.
pub fn run() {
    let builder = specta_builder();
    #[cfg(debug_assertions)]
    export_bindings(&builder).expect("failed to export TypeScript bindings");

    let started = std::time::Instant::now();
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        // The main window starts hidden behind the splash screen: shown once its page has
        // loaded (the splash stays up at least SPLASH_MIN).
        .on_page_load(move |webview, payload| {
            if webview.label() == "main"
                && payload.event() == tauri::webview::PageLoadEvent::Finished
            {
                let app = webview.app_handle().clone();
                std::thread::spawn(move || {
                    std::thread::sleep(SPLASH_MIN.saturating_sub(started.elapsed()));
                    show_main(&app);
                });
            }
        })
        .manage(AppState::default())
        .invoke_handler(builder.invoke_handler())
        .register_uri_scheme_protocol("drone", |ctx, request| {
            drone::protocol(ctx.app_handle(), request.uri().path())
        })
        .setup(move |app| {
            builder.mount_events(app);
            // Never leave the user with the splash alone if the page does not report its load.
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                std::thread::sleep(SPLASH_MAX);
                show_main(&handle);
            });
            // The statics compute thread (pv-pipeline), owner of the dependency graph.
            let state = app.state::<AppState>();
            let handle = compute::start(app.handle(), Arc::clone(&state.results))?;
            state.attach_compute(handle);
            // The user's component library: `PV_LIBRARY_PATH` (tests), else the application
            // data folder. Never on a network drive (SQLite locking).
            let path = std::env::var_os("PV_LIBRARY_PATH")
                .map(std::path::PathBuf::from)
                .or_else(|| {
                    app.path()
                        .app_data_dir()
                        .ok()
                        .map(|d| d.join("library.sqlite"))
                });
            if let Some(path) = path {
                if let Some(dir) = path.parent() {
                    std::fs::create_dir_all(dir)?;
                }
                match pv_library::LibraryStore::open(&path) {
                    Ok(library) => state.set_library(library),
                    // The application still works with the components frozen in projects.
                    Err(e) => eprintln!("component library unavailable ({}): {e}", path.display()),
                }
            }
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("failed to run the PV Studio application");
}
