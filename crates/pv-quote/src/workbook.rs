//! The pricing workbook (« pricing file.xlsm », V4) read from its raw cells.
//!
//! The front end reads the sheets (exceljs in a Web Worker, as for the K2 price lists) and
//! sends the cell values; everything that matters lives here. Columns are found by the
//! workbook's own titles and headers, not by fixed letters: the versions in use differ
//! (Younergy V4 2026.09.04 and the SEB copy shift the BESS columns and add BMS / EV blocks).
//!
//! A database block is a title in row 1 (« PV Module - database »), the headers in row 2,
//! sometimes a units row (`blank`, `CHF`…), then one product per row until the next title
//! column.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::catalog::{Catalog, Category, Crane, NamedPrice, Params, Product};

/// One cell as read from the workbook (same shape as the library's price-list import).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", tag = "kind", content = "value")]
pub enum Cell {
    Empty,
    Text(String),
    Number(f64),
}

impl Cell {
    fn text(&self) -> String {
        match self {
            Self::Text(s) => {
                let t = s.trim();
                if t.eq_ignore_ascii_case("blank") || t.starts_with('=') {
                    String::new()
                } else {
                    t.to_owned()
                }
            }
            Self::Number(n) => {
                if n.fract() == 0.0 && n.abs() < 1e15 {
                    format!("{}", *n as i64)
                } else {
                    format!("{n}")
                }
            }
            Self::Empty => String::new(),
        }
    }

    fn number(&self) -> Option<f64> {
        match self {
            Self::Number(n) if n.is_finite() => Some(*n),
            Self::Text(s) => {
                // `4kg`, `6.9`, `1'234.5`, `0,7`: the leading number.
                let t: String = s
                    .trim()
                    .replace('\'', "")
                    .replace(',', ".")
                    .chars()
                    .take_while(|c| c.is_ascii_digit() || *c == '.' || *c == '-')
                    .collect();
                t.parse::<f64>().ok().filter(|n| n.is_finite())
            }
            _ => None,
        }
    }
}

/// The sheets of a workbook: name → rows of cells (row 1 first, column A first).
pub type Sheets = BTreeMap<String, Vec<Vec<Cell>>>;

/// What the import found, for the user.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CatalogImportReport {
    /// Products per family.
    pub counts: BTreeMap<Category, u32>,
    /// Families the workbook has no block for (older versions).
    pub missing: Vec<Category>,
    /// Constants left at their default value.
    pub defaults: Vec<String>,
}

fn cell<'a>(sheets: &'a Sheets, sheet: &str, row: usize, col: usize) -> Option<&'a Cell> {
    sheets.get(sheet)?.get(row)?.get(col)
}

/// Column index of an A1 column (`A` → 0, `AB` → 27).
fn col(letters: &str) -> usize {
    letters
        .bytes()
        .fold(0usize, |n, b| n * 26 + usize::from(b - b'A' + 1))
        - 1
}

fn norm_header(s: &str) -> String {
    s.to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Product fields, recognised from a header text (lower case, single spaces).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Field {
    Key,
    Oem,
    Model,
    PriceChf,
    PriceOther,
    Supplier,
    Note,
    Wp,
    Kw,
    Kwh,
    Mm2,
    Section,
    Cable,
    Length,
    Width,
    Height,
    Area,
    Weight,
    PerDay,
    Amps,
    Hybrid,
    Coupling,
    Location,
}

fn field_of(cat: Category, header: &str) -> Option<Field> {
    let h = header;
    let f = if h.starts_with("concatenate for list") {
        Field::Key
    } else if h == "oem" {
        Field::Oem
    } else if h.starts_with("product reference")
        || h == "mounting system model"
        || h == "ballast type"
        || (h == "product" && cat == Category::CommDevices)
    {
        Field::Model
    } else if h == "price in chf"
        || h == "price per panel (estimate)"
        || h == "price per unit"
        || h == "price/ml"
        || h == "price (chf)"
        || h == "cost"
    {
        Field::PriceChf
    } else if h == "price" {
        Field::PriceOther
    } else if h.starts_with("supplier") {
        Field::Supplier
    } else if h.starts_with("comment") || h == "date of price" || h == "date of the price" {
        Field::Note
    } else if h == "power" && cat == Category::Modules {
        Field::Wp
    } else if h.starts_with("rated ac active power")
        || h.starts_with("max. charging")
        || (h == "power" && cat != Category::Modules)
    {
        Field::Kw
    } else if h == "capacity" {
        Field::Kwh
    } else if h == "section (mm2)" {
        Field::Mm2
    } else if h.starts_with("section (xgxxx)") {
        Field::Section
    } else if h.starts_with("recommended cable section") {
        Field::Cable
    } else if h == "length" {
        Field::Length
    } else if h == "width" {
        Field::Width
    } else if h == "height" {
        Field::Height
    } else if h == "surface" {
        Field::Area
    } else if h == "weight" {
        Field::Weight
    } else if h.starts_with("panels per day") {
        Field::PerDay
    } else if h.starts_with("measurement range") {
        Field::Amps
    } else if h.starts_with("hybrid") {
        Field::Hybrid
    } else if h.starts_with("coupling") {
        Field::Coupling
    } else if h.starts_with("location") || h.starts_with("indoor") {
        Field::Location
    } else {
        return None;
    };
    Some(f)
}

/// Sheet and title (lower-case prefix) of each family's block.
const BLOCKS: &[(Category, &str, &str)] = &[
    (Category::Modules, "data_PV", "pv module - database"),
    (
        Category::FakeModules,
        "data_PV",
        "pv fake module - database",
    ),
    (
        Category::Inverters,
        "data_PV Inverter",
        "pv inverter - database",
    ),
    (
        Category::Optimizers,
        "data_PV Inverter",
        "pv optimizer - database",
    ),
    (Category::Bess, "data_BESS", "bess - database"),
    (Category::Bms, "data_BESS", "bms"),
    (
        Category::Structures,
        "data_PV Structure",
        "pv structure - database",
    ),
    (
        Category::Ballast,
        "data_PV Structure",
        "pv structure ballast - database",
    ),
    (Category::DcCabinets, "data_DC", "dc cabinet"),
    (
        Category::DcCables,
        "data_DC",
        "dc power conductors - database",
    ),
    (
        Category::DcConnectors,
        "data_DC",
        "dc connectors - database",
    ),
    (
        Category::AcCables,
        "data_AC",
        "ac power conductors - database",
    ),
    (
        Category::RotarySwitches,
        "data_AC",
        "ac rotary switches - database",
    ),
    (
        Category::SmartMeters,
        "data_Smart Meter",
        "smart meter - database",
    ),
    (Category::CommDevices, "data_Various", "monitoring"),
    (
        Category::Trays,
        "data_Accessories",
        "cable ducts & trays - database",
    ),
    (
        Category::EarthCables,
        "data_Earthing",
        "earthing cables & connectors - database",
    ),
];

/// Title cells of row 1: (column, lower-case title).
fn titles(rows: &[Vec<Cell>]) -> Vec<(usize, String)> {
    rows.first()
        .map(|r| {
            r.iter()
                .enumerate()
                .map(|(i, c)| (i, norm_header(&c.text())))
                .filter(|(_, t)| !t.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

/// Columns `[start, end)` of the block whose title starts with `prefix`.
fn block_span(rows: &[Vec<Cell>], prefix: &str) -> Option<(usize, usize)> {
    let t = titles(rows);
    let i = t.iter().position(|(_, s)| s.starts_with(prefix))?;
    let start = t[i].0;
    let end = t.get(i + 1).map_or(usize::MAX, |(c, _)| *c);
    Some((start, end))
}

fn products(rows: &[Vec<Cell>], cat: Category, span: (usize, usize)) -> Vec<Product> {
    let Some(headers) = rows.get(1) else {
        return Vec::new();
    };
    let mut fields: Vec<(usize, Field)> = Vec::new();
    for (i, h) in headers.iter().enumerate() {
        if i < span.0 || i >= span.1 {
            continue;
        }
        if let Some(f) = field_of(cat, &norm_header(&h.text())) {
            // The first column of a field wins (« Price » then « Price in CHF » are distinct).
            if !fields.iter().any(|(_, g)| *g == f) {
                fields.push((i, f));
            }
        }
    }
    // A block without a key column (Monitoring) is keyed by its product name.
    let key_field = if fields.iter().any(|(_, f)| *f == Field::Key) {
        Field::Key
    } else {
        Field::Model
    };
    let has_chf = fields.iter().any(|(_, f)| *f == Field::PriceChf);
    let mut out: Vec<Product> = Vec::new();
    for r in rows.iter().skip(2) {
        let get = |f: Field| {
            fields
                .iter()
                .find(|(_, g)| *g == f)
                .and_then(|(i, _)| r.get(*i))
        };
        let key = get(key_field).map(Cell::text).unwrap_or_default();
        let lower = key.to_lowercase();
        if key.is_empty() || lower.starts_with("concatenate") || lower == "product" {
            continue;
        }
        let price = get(if has_chf {
            Field::PriceChf
        } else {
            Field::PriceOther
        })
        .and_then(Cell::number);
        let Some(price) = price else { continue };
        if out.iter().any(|p| p.key == key) {
            continue;
        }
        let num = |f: Field| get(f).and_then(Cell::number);
        let txt = |f: Field| get(f).map(Cell::text).unwrap_or_default();
        let mut p = Product {
            key: key.clone(),
            oem: txt(Field::Oem),
            model: txt(Field::Model),
            price,
            supplier: txt(Field::Supplier),
            note: txt(Field::Note),
            wp: num(Field::Wp),
            kw: num(Field::Kw),
            kwh: num(Field::Kwh),
            mm2: num(Field::Mm2),
            section: txt(Field::Section),
            cable: txt(Field::Cable),
            length_mm: num(Field::Length),
            width_mm: num(Field::Width),
            height_mm: num(Field::Height),
            area_m2: num(Field::Area),
            weight_kg: num(Field::Weight),
            per_day: num(Field::PerDay),
            amps: num(Field::Amps),
            hybrid: txt(Field::Hybrid).to_lowercase().starts_with('y'),
            coupling: txt(Field::Coupling),
            location: txt(Field::Location),
        };
        if cat == Category::CommDevices && p.oem.is_empty() {
            p.oem = p.key.split_whitespace().next().unwrap_or("").to_owned();
        }
        // The inverter's cable column holds a section (`5G16`) only in some versions.
        if !p.cable.to_uppercase().contains('G') || p.cable.len() > 12 {
            p.cable.clear();
        }
        out.push(p);
    }
    out
}

/// Rows of a parameter block: the cells of the given headers, for each data row.
fn param_rows(rows: &[Vec<Cell>], title: &str, n: usize) -> Vec<Vec<Cell>> {
    let Some((start, _)) = block_span(rows, title) else {
        return Vec::new();
    };
    rows.iter()
        .skip(2)
        .map(|r| {
            (0..n)
                .map(|k| r.get(start + k).cloned().unwrap_or(Cell::Empty))
                .collect::<Vec<_>>()
        })
        .filter(|r| !r[0].text().is_empty())
        .collect()
}

/// Reads the catalog of a pricing workbook.
///
/// # Errors
/// A text naming what is missing when the sheets are not a pricing workbook (no `Pricing`
/// sheet, or no module nor inverter block).
pub fn read(
    sheets: &Sheets,
    source: &str,
    imported: &str,
) -> Result<(Catalog, CatalogImportReport), String> {
    if !sheets.contains_key("Pricing") {
        return Err("no Pricing sheet".into());
    }
    let mut items = BTreeMap::new();
    let mut report = CatalogImportReport::default();
    for &(cat, sheet, title) in BLOCKS {
        let found = sheets
            .get(sheet)
            .and_then(|rows| Some((rows, block_span(rows, title)?)))
            .map(|(rows, span)| products(rows, cat, span));
        match found {
            Some(list) => {
                report
                    .counts
                    .insert(cat, u32::try_from(list.len()).unwrap_or(u32::MAX));
                items.insert(cat, list);
            }
            None => report.missing.push(cat),
        }
    }
    let empty = |c: Category| items.get(&c).is_none_or(Vec::is_empty);
    if empty(Category::Modules) && empty(Category::Inverters) {
        return Err("no module nor inverter list".into());
    }

    // Constants: fixed cells of the Pricing sheet, lists of data_Various and data_AC.
    let mut params = Params::default();
    let mut fixed = |row: usize, column: &str, name: &str, scale: f64, slot: &mut f64| match cell(
        sheets,
        "Pricing",
        row,
        col(column),
    )
    .and_then(Cell::number)
    {
        Some(v) => *slot = v * scale,
        None => report.defaults.push(name.to_owned()),
    };
    fixed(1, "O", "minMarginPct", 100.0, &mut params.min_margin_pct);
    fixed(2, "O", "vatPct", 100.0, &mut params.vat_pct);
    fixed(3, "O", "eurChf", 1.0, &mut params.eur_chf);
    fixed(11, "J", "overheadPct", 100.0, &mut params.overhead_pct);
    fixed(11, "L", "marginPct", 100.0, &mut params.margin_pct);
    let version = cell(sheets, "Pricing", 7, col("O"))
        .map(Cell::text)
        .unwrap_or_default();

    if let Some(rows) = sheets.get("data_Various") {
        params.towers = param_rows(rows, "scaffolding tower price - database", 3)
            .iter()
            .filter_map(|r| {
                Some(NamedPrice {
                    name: r[0].text(),
                    height_m: r[1].number(),
                    price: r[2].number()?,
                })
            })
            .collect();
        params.trenching = param_rows(rows, "trenching - database", 2)
            .iter()
            .filter_map(|r| {
                Some(NamedPrice {
                    name: r[0].text(),
                    price: r[1].number()?,
                    height_m: None,
                })
            })
            .collect();
        // Cranes: name, zone, travel in « Craning - database », 1-8 h in the next block.
        if let (Some((c0, _)), Some((h0, _))) = (
            block_span(rows, "craning - database"),
            block_span(rows, "intervention time"),
        ) {
            for r in rows.iter().skip(2) {
                let name = r.get(c0).map(Cell::text).unwrap_or_default();
                let travel = r.get(c0 + 2).and_then(Cell::number);
                if name.is_empty() || travel.is_none() {
                    continue;
                }
                let hours = (0..8)
                    .map(|k| r.get(h0 + k).and_then(Cell::number).unwrap_or(0.0))
                    .collect();
                params.cranes.push(Crane {
                    name,
                    travel: travel.unwrap_or(0.0),
                    hours,
                });
            }
        }
        if let Some(hook) = param_rows(rows, "lifeline - database", 3)
            .iter()
            .find(|r| r[0].text().to_lowercase().starts_with("hook k2"))
            .and_then(|r| r[2].number())
        {
            params.lifeline_hook_chf = hook;
        } else {
            report.defaults.push("lifelineHookChf".into());
        }
    }
    if let Some(rows) = sheets.get("data_AC") {
        params.breakers = param_rows(rows, "ac power conductors - size to power", 2)
            .iter()
            .filter_map(|r| r[1].number())
            .filter(|a| *a > 0.0)
            .collect();
    }
    if params.breakers.is_empty() {
        report.defaults.push("breakers".into());
        params.breakers = vec![
            6.0, 13.0, 16.0, 20.0, 25.0, 32.0, 40.0, 63.0, 80.0, 100.0, 125.0, 160.0, 200.0, 250.0,
            300.0, 350.0, 400.0,
        ];
    }
    // INOBAT fee (SEB version only: data_BESS AD3 / AD4).
    if let Some(v) = cell(sheets, "data_BESS", 2, col("AD")).and_then(Cell::number) {
        params.inobat_chf_kg = v;
    }
    if let Some(v) = cell(sheets, "data_BESS", 3, col("AD")).and_then(Cell::number) {
        params.inobat_chf_kwh = v;
    }
    // Snow bars: the example's total price per metre (G4).
    match cell(sheets, "data_Snow Bar (A12 hook)", 3, col("G")).and_then(Cell::number) {
        Some(v) => params.snowbar_chf_m = v,
        None => report.defaults.push("snowbarChfM".into()),
    }

    Ok((
        Catalog {
            source: source.to_owned(),
            version,
            imported: imported.to_owned(),
            items,
            params,
        },
        report,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(s: &str) -> Cell {
        Cell::Text(s.into())
    }
    fn n(v: f64) -> Cell {
        Cell::Number(v)
    }
    const E: Cell = Cell::Empty;

    /// A miniature workbook: the V4 layout of a few blocks.
    pub(crate) fn sample() -> Sheets {
        let mut s = Sheets::new();
        let mut pricing = vec![vec![E; 16]; 12];
        pricing[1][14] = n(0.2);
        pricing[2][14] = n(0.081);
        pricing[3][14] = n(0.97);
        pricing[7][14] = t("V4 2026.09.04");
        pricing[11][9] = n(0.16);
        pricing[11][11] = n(0.15);
        s.insert("Pricing".into(), pricing);
        s.insert(
            "data_PV".into(),
            vec![
                vec![t("PV Module - database")],
                vec![
                    t("Concatenate for list"),
                    t("OEM"),
                    t("Product Reference/Model"),
                    t("Power"),
                    t("Product Warranty"),
                    t("Price"),
                    t("Currency"),
                    t("Price in CHF"),
                    t("Price / Wp"),
                    t("Supplier"),
                    E,
                    E,
                    E,
                    E,
                    t("Length"),
                    t("Width"),
                    t("Height"),
                    t("Surface"),
                ],
                vec![t("blank"), t("blank"), t("blank"), t("Wp")],
                vec![
                    t("TRINA TSM-460 | 460Wp"),
                    t("TRINA"),
                    t("TSM-460"),
                    n(460.0),
                    n(15.0),
                    n(65.0),
                    t("EUR"),
                    n(100.5),
                    E,
                    t("Supplier A"),
                    E,
                    E,
                    E,
                    E,
                    n(1762.0),
                    n(1134.0),
                    n(30.0),
                    n(1.998),
                ],
            ],
        );
        s.insert(
            "data_PV Inverter".into(),
            vec![
                vec![
                    t("PV Inverter Structure: List"),
                    E,
                    t("PV Inverter - database"),
                ],
                vec![
                    t("Supplier"),
                    t("Total Price"),
                    t("Concatenate for list"),
                    t("OEM"),
                    t("Product Reference/Model"),
                    t("Rated AC Active Power"),
                    t("Price"),
                    t("Price in CHF"),
                    t("Supplier"),
                    t("Recommended Cable section (5 cores)"),
                ],
                vec![E, E, t("blank"), t("blank"), t("blank"), t("kW")],
                vec![
                    t("TOTAL"),
                    n(0.0),
                    t("Huawei SUN2000-30K-MC0 | 30kW"),
                    t("Huawei"),
                    t("SUN2000-30K-MC0"),
                    n(30.0),
                    n(1000.0),
                    n(1000.0),
                    t("Supplier A"),
                    t("5G16"),
                ],
            ],
        );
        s.insert(
            "data_BESS".into(),
            vec![
                vec![t("BESS - database")],
                vec![
                    t("Concatenate for list"),
                    t("OEM"),
                    t("Product Reference/Model"),
                    t("Capacity"),
                    t("Price"),
                    t("Currency"),
                    t("Price in CHF"),
                    t("Price / Wp"),
                    t("Supplier"),
                    t("Max. charging & discharging "),
                ],
                vec![E, E, E, t("kWh")],
                vec![
                    t("Huawei LUNA2000-7-S1 | 6.9Kwh"),
                    t("Huawei"),
                    t("LUNA2000-7-S1"),
                    t("6.9"),
                    t("2000.5"),
                    t("CHF"),
                    t("2000.5"),
                    E,
                    t("Supplier B"),
                    t("3.5"),
                ],
            ],
        );
        s.insert(
            "data_Various".into(),
            vec![
                vec![
                    t("Scaffolding tower price - database"),
                    E,
                    E,
                    t("Craning - database"),
                    E,
                    E,
                    t("Intervention time (hours)"),
                    E,
                    E,
                    E,
                    E,
                    E,
                    E,
                    E,
                    t("Lifeline - database"),
                    E,
                    E,
                    t("Monitoring"),
                ],
                vec![
                    t("Type of tower"),
                    t("Tower Height"),
                    t("Tower price"),
                    t("Craning type"),
                    t("Displacement zone"),
                    t("Displacement price"),
                    t("1"),
                    t("2"),
                    t("3"),
                    t("4"),
                    t("5"),
                    t("6"),
                    t("7"),
                    t("8"),
                    t("Product"),
                    t("Unit"),
                    t("Price (CHF)"),
                    t("Product"),
                    t("Unit"),
                    t("Price (CHF)"),
                    t("Supplier"),
                ],
                vec![
                    t("Tower 12m"),
                    n(12.0),
                    n(500.0),
                    t("Crane 1"),
                    t("B"),
                    n(100.0),
                    n(110.0),
                    n(120.0),
                    n(130.0),
                    n(140.0),
                    n(150.0),
                    n(160.0),
                    n(170.0),
                    n(180.0),
                    t("Hook k2"),
                    t("#"),
                    n(50.0),
                    t("Router X"),
                    n(1.0),
                    n(100.0),
                    t("Supplier C"),
                ],
            ],
        );
        s
    }

    #[test]
    fn reads_products_by_their_headers() {
        let (c, report) = read(&sample(), "pricing file.xlsm", "2026-12-10 10:00").unwrap();
        let m = &c.products(Category::Modules)[0];
        assert_eq!(m.key, "TRINA TSM-460 | 460Wp");
        assert_eq!(m.price, 100.5, "the CHF column, not the EUR one");
        assert_eq!(m.wp, Some(460.0));
        assert_eq!(m.width_mm, Some(1134.0));
        assert_eq!(m.area_m2, Some(1.998));
        let i = &c.products(Category::Inverters)[0];
        assert_eq!((i.kw, i.cable.as_str()), (Some(30.0), "5G16"));
        assert_eq!(
            i.supplier, "Supplier A",
            "the block's supplier, not the list's"
        );
        let b = &c.products(Category::Bess)[0];
        assert_eq!((b.kwh, b.kw, b.price), (Some(6.9), Some(3.5), 2000.5));
        assert_eq!(b.supplier, "Supplier B");
        let d = &c.products(Category::CommDevices)[0];
        assert_eq!(
            (d.key.as_str(), d.oem.as_str(), d.price),
            ("Router X", "Router", 100.0)
        );
        assert!(report.missing.contains(&Category::DcCables));
        assert_eq!(report.counts[&Category::Modules], 1);
    }

    #[test]
    fn reads_the_constants() {
        let (c, _) = read(&sample(), "x", "t").unwrap();
        let p = &c.params;
        assert!((p.vat_pct - 8.1).abs() < 1e-9);
        assert!((p.overhead_pct - 16.0).abs() < 1e-9);
        assert!((p.margin_pct - 15.0).abs() < 1e-9);
        assert!((p.min_margin_pct - 20.0).abs() < 1e-9);
        assert_eq!(c.version, "V4 2026.09.04");
        assert_eq!(p.towers[0].height_m, Some(12.0));
        assert_eq!(p.cranes[0].name, "Crane 1");
        assert_eq!(p.cranes[0].travel, 100.0);
        assert_eq!(p.cranes[0].hours[7], 180.0);
        assert_eq!(p.lifeline_hook_chf, 50.0);
        assert!(
            !p.breakers.is_empty(),
            "standard ratings when data_AC is missing"
        );
    }

    #[test]
    fn refuses_what_is_not_a_pricing_workbook() {
        let mut s = sample();
        s.remove("Pricing");
        assert!(read(&s, "x", "t").is_err());
        let mut s = sample();
        s.remove("data_PV");
        s.remove("data_PV Inverter");
        assert!(read(&s, "x", "t").is_err());
    }

    #[test]
    fn numbers_in_text() {
        assert_eq!(t("4kg").number(), Some(4.0));
        assert_eq!(t("1'234,5").number(), Some(1234.5));
        assert_eq!(t("blank").text(), "");
        assert_eq!(n(777806253.0).text(), "777806253");
    }
}
