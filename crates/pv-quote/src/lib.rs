//! PV Studio quote (« chiffrage »): the best of Younergy's pricing workbook (V4) and of its
//! Python port in energyswitCH (`younergy-suite/core/quote.py`), fed by the design.
//!
//! # Flow
//!
//! 1. [`workbook::read`]: the workbook's sheets (raw cells sent by the front end) become a
//!    [`Catalog`] of products in CHF and the constants of the automatic estimates. The
//!    catalog stays on this computer: prices are never committed nor sent.
//! 2. [`link::input_from_project`]: modules, structures, inverters, strings, optimizers,
//!    battery and cable metres of the design, each tied to a catalog product (the user's pick
//!    in the quote settings, else the closest one).
//!    A project designed without 3-D ([`quick`]) counts modules from the peak power typed in
//!    and takes the cheapest inverters around a target DC/AC ratio.
//! 3. [`engine::compute`]: the workbook's « Pricing » sheet — 18 sections, overhead, margin,
//!    rounding, VAT, gross-margin check — with the user's corrections line by line.

pub mod catalog;
pub mod engine;
pub mod link;
pub mod quick;
pub mod workbook;

pub use catalog::{closest_packs, series_word, Catalog, Category, Params, Product};
pub use engine::{
    compute, DesignItem, InverterUse, Quote, QuoteInput, QuoteLine, QuoteWarning, SectionTotal,
    SECTIONS,
};
pub use link::{input_from_project, input_with_names};
pub use quick::{
    is_quick, quick_sizing, suggest, suggest_with_battery, BatteryWish, InverterSet, QuickBattery,
    QuickSizing,
};
pub use workbook::{CatalogImportReport, Cell, Sheets};
