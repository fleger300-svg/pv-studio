//! Prints the page of a WebView2 webview to a PDF file (`ICoreWebView2_7::PrintToPdf`): the
//! page as printed (print style sheet), A4 portrait, backgrounds on, no browser header or
//! footer. PV Studio's workspace forbids `unsafe`; WebView2's COM API needs it, so this crate
//! holds that one call and nothing else.

/// Page layout of the PDF, in millimetres.
#[derive(Debug, Clone, Copy)]
pub struct PdfPage {
    pub width_mm: f64,
    pub height_mm: f64,
    pub margin_top_mm: f64,
    pub margin_bottom_mm: f64,
    pub margin_side_mm: f64,
}

impl PdfPage {
    /// A4 portrait, 12 mm margins.
    pub const A4: Self = Self {
        width_mm: 210.0,
        height_mm: 297.0,
        margin_top_mm: 12.0,
        margin_bottom_mm: 12.0,
        margin_side_mm: 12.0,
    };

    /// A4 portrait with room for the Younergy header (logo, category, title) and footer
    /// (« Beyond solar », document name, page numbers), drawn by the page's `@page` margin
    /// boxes.
    pub const A4_BRANDED: Self = Self {
        width_mm: 210.0,
        height_mm: 297.0,
        margin_top_mm: 28.0,
        margin_bottom_mm: 20.0,
        margin_side_mm: 16.0,
    };
}

/// Starts printing the webview's page to `path`. `done` is called on the webview's thread
/// once the file is written (or failed). Must be called on the webview's thread.
///
/// # Errors
/// When the printing cannot start (older WebView2 runtime, invalid path); `done` is then
/// never called.
#[cfg(windows)]
pub fn print_to_pdf(
    controller: &webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Controller,
    environment: &webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Environment,
    path: &std::path::Path,
    page: PdfPage,
    done: impl FnOnce(Result<(), String>) + 'static,
) -> Result<(), String> {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        ICoreWebView2Environment6, ICoreWebView2_7, COREWEBVIEW2_PRINT_ORIENTATION_PORTRAIT,
    };
    use webview2_com::PrintToPdfCompletedHandler;
    use windows_core::{Interface, HSTRING};

    let file = HSTRING::from(path.as_os_str());
    let inch = |mm: f64| mm / 25.4;
    // SAFETY: plain COM calls on live interfaces the caller holds (the webview keeps its
    // controller and environment alive), on the webview's thread as documented above.
    let result = unsafe {
        (|| -> windows_core::Result<()> {
            let core: ICoreWebView2_7 = controller.CoreWebView2()?.cast()?;
            let env: ICoreWebView2Environment6 = environment.cast()?;
            let s = env.CreatePrintSettings()?;
            s.SetOrientation(COREWEBVIEW2_PRINT_ORIENTATION_PORTRAIT)?;
            s.SetPageWidth(inch(page.width_mm))?;
            s.SetPageHeight(inch(page.height_mm))?;
            s.SetMarginTop(inch(page.margin_top_mm))?;
            s.SetMarginBottom(inch(page.margin_bottom_mm))?;
            s.SetMarginLeft(inch(page.margin_side_mm))?;
            s.SetMarginRight(inch(page.margin_side_mm))?;
            s.SetShouldPrintBackgrounds(true)?;
            s.SetShouldPrintHeaderAndFooter(false)?;
            let handler = PrintToPdfCompletedHandler::create(Box::new(move |hr, ok| {
                done(match (hr, ok) {
                    (Ok(()), true) => Ok(()),
                    (Err(e), _) => Err(e.to_string()),
                    (Ok(()), false) => Err("the PDF could not be written".into()),
                });
                Ok(())
            }));
            core.PrintToPdf(&file, &s, &handler)
        })()
    };
    result.map_err(|e| e.to_string())
}
