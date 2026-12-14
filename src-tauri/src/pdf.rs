//! PDF documents (the quote, later the report): the page as printed (print style sheet), A4,
//! written by the webview's own PDF printer (WebView2 `PrintToPdf`), so the file is exactly
//! what the user sees, without a print dialog (`pv-webview-pdf`).

use std::path::PathBuf;
use std::time::Duration;

use pv_model::command::keys;
use pv_model::CommandError;
use tauri::{AppHandle, Webview};
use tauri_plugin_dialog::DialogExt;

fn failure(e: impl std::fmt::Display) -> CommandError {
    CommandError::new(keys::STORE_FAILURE).with_text("detail", e.to_string())
}

/// Saves the calling page, as printed, to a PDF file. Without `path`, asks the user where
/// (native dialog, `suggested_name` pre-filled); `None` when the user cancels. With `path`
/// (automation), writes there without asking. `branded`: margins for the Younergy header and
/// footer drawn by the page's `@page` rules (the project report).
#[tauri::command]
#[specta::specta]
pub async fn save_pdf(
    app: AppHandle,
    webview: Webview,
    suggested_name: String,
    path: Option<String>,
    branded: Option<bool>,
) -> Result<Option<String>, CommandError> {
    let target: PathBuf = match path {
        Some(p) => PathBuf::from(p),
        None => {
            let chosen = app
                .dialog()
                .file()
                .set_file_name(&suggested_name)
                .add_filter("PDF", &["pdf"])
                .blocking_save_file();
            match chosen {
                Some(file) => file.into_path().map_err(failure)?,
                None => return Ok(None),
            }
        }
    };
    let (tx, rx) = std::sync::mpsc::channel::<Result<(), String>>();
    print_to_pdf(&webview, &target, branded.unwrap_or(false), tx)?;
    // The webview prints on its own thread and calls back when the file is written.
    let done =
        tauri::async_runtime::spawn_blocking(move || rx.recv_timeout(Duration::from_secs(60)))
            .await
            .map_err(failure)?;
    match done {
        Ok(Ok(())) => Ok(Some(target.display().to_string())),
        Ok(Err(e)) => Err(failure(e)),
        Err(_) => Err(failure("PDF printing did not finish")),
    }
}

#[cfg(windows)]
fn print_to_pdf(
    webview: &Webview,
    target: &std::path::Path,
    branded: bool,
    tx: std::sync::mpsc::Sender<Result<(), String>>,
) -> Result<(), CommandError> {
    let target = target.to_path_buf();
    webview
        .with_webview(move |pw| {
            let fail = tx.clone();
            let started = pv_webview_pdf::print_to_pdf(
                &pw.controller(),
                &pw.environment(),
                &target,
                if branded {
                    pv_webview_pdf::PdfPage::A4_BRANDED
                } else {
                    pv_webview_pdf::PdfPage::A4
                },
                move |r| {
                    let _ = tx.send(r);
                },
            );
            if let Err(e) = started {
                let _ = fail.send(Err(e));
            }
        })
        .map_err(failure)
}

#[cfg(not(windows))]
fn print_to_pdf(
    _webview: &Webview,
    _target: &std::path::Path,
    _branded: bool,
    _tx: std::sync::mpsc::Sender<Result<(), String>>,
) -> Result<(), CommandError> {
    Err(failure("PDF export is only available on Windows for now"))
}
