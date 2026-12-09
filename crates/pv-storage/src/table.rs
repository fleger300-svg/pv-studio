//! Measured load curves from tables: Excel sheets (read in the front end, cell by cell) or
//! CSV files. The rules follow the colleague's PV_Energy_Analyzer (`data_loader.py`):
//!
//! - **Time**: one timestamp column (`2024-01-01 00:15`, `01.01.2024 00:15`, an Excel date),
//!   a date column and a time column, year / month / day / time columns, or year / month /
//!   time without a day — one mean day per month, spread over every day of its month.
//!   Seconds are rounded away (meters write `00:14:59`), stamps are put on the step's grid.
//! - **Value**: the numeric column whose header names a consumption (*Consommation*,
//!   *Verbrauch*, *Bezug*, *load*…), else the first one that is not a production; any other
//!   can be chosen.
//! - **Unit**: from the header, a unit row or a unit column (`kWh`, `kW`, `Wh`, `W`;
//!   *Puissance* / *Leistung* / *power* mean kW), else kWh per step; it can be changed, and
//!   the report gives the year's total in the other reading so the right one is obvious.
//! - **Interval**: the most frequent gap; a file starting at `00:15` labels the end of each
//!   interval (changeable). More than a year: the last 365 days. Hourly or coarser steps are
//!   spread evenly over their quarter hours (the energy is kept, no detail is invented).
//!
//! The values land on the quarter hours of a 365-day year (29 February dropped). Quarters
//! the file does not cover are filled with the mean of the same quarter hour on days of the
//! same type (working day, Saturday, Sunday) of the same month, else of the month, else of
//! the file, and counted.

use pv_model::{LoadProfile, HOURS_PER_YEAR, QUARTERS_PER_YEAR};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::import::{civil_from_days, days_from_civil, parse_value, ImportError, MONTH_DAYS};

/// One cell, as the front end reads it (same shape as the library's price-list import).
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
            Self::Text(s) => s.trim().to_owned(),
            Self::Number(n) => format!("{n}"),
            Self::Empty => String::new(),
        }
    }

    fn number(&self) -> Option<f64> {
        match self {
            Self::Number(n) if n.is_finite() => Some(*n),
            Self::Text(s) => parse_value(s),
            _ => None,
        }
    }
}

/// One sheet of a workbook, or a CSV file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Sheet {
    pub name: String,
    pub rows: Vec<Vec<Cell>>,
}

/// Unit of the values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum LoadUnit {
    /// Energy of each interval [kWh].
    Kwh,
    /// Mean power over each interval [kW].
    Kw,
    /// [Wh] per interval.
    Wh,
    /// [W] mean power.
    W,
}

impl LoadUnit {
    /// kWh of one value over an interval of `step` minutes.
    fn to_kwh(self, step: f64) -> f64 {
        match self {
            Self::Kwh => 1.0,
            Self::Wh => 0.001,
            Self::Kw => step / 60.0,
            Self::W => 0.001 * step / 60.0,
        }
    }

    fn is_power(self) -> bool {
        matches!(self, Self::Kw | Self::W)
    }
}

/// Choices that override what the file suggests.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", default)]
pub struct LoadImportOptions {
    #[specta(optional)]
    pub sheet: Option<String>,
    /// Column of the values (0 = A).
    #[specta(optional)]
    pub column: Option<u32>,
    #[specta(optional)]
    pub unit: Option<LoadUnit>,
    /// The stamps mark the end of each interval.
    #[specta(optional)]
    pub end_of_interval: Option<bool>,
}

/// How the time is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum TimeLayout {
    /// One column with date and time.
    Timestamp,
    /// A date column and a time column.
    DateAndTime,
    /// Year, month, day and time columns.
    YearMonthDayTime,
    /// Year, month and time: one mean day per month.
    MonthlyMeanDay,
}

/// A numeric column that can hold the consumption.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LoadColumn {
    /// 0 = A.
    pub index: u32,
    pub name: String,
}

/// What was read, for the user to check.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LoadImportReport {
    pub sheet: String,
    /// Sheets of the file.
    pub sheets: Vec<String>,
    pub layout: TimeLayout,
    pub columns: Vec<LoadColumn>,
    pub column: u32,
    pub unit: LoadUnit,
    /// The unit was written in the file (else guessed).
    pub unit_from_file: bool,
    /// Interval of the file [min].
    pub step_min: u32,
    pub end_of_interval: bool,
    /// First and last interval used (start, `YYYY-MM-DD HH:MM`).
    pub first: String,
    pub last: String,
    /// Lines read and lines without a time or a value.
    pub rows: u32,
    pub skipped_rows: u32,
    /// Lines with a value but no time, after the last timed one: continued at the same step.
    pub continued_rows: u32,
    /// Earlier lines left out (more than a year in the file).
    pub dropped_rows: u32,
    /// Hours with at least one reconstructed quarter.
    pub filled_hours: u32,
    pub annual_kwh: f64,
    /// The year's consumption had the values been read in the other kind of unit (power
    /// instead of energy or the reverse) [kWh].
    pub other_unit_annual_kwh: f64,
    /// Highest consumption over a step of the stored curve [kW].
    pub peak_kw: f64,
    pub monthly_kwh: Vec<f64>,
}

/// The profile read and its report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LoadImport {
    pub profile: LoadProfile,
    pub report: LoadImportReport,
}

// ---------------------------------------------------------------- headers --

/// Lower case, accents removed, spaces collapsed.
fn norm(s: &str) -> String {
    let mapped: String = s
        .chars()
        .map(|c| match c {
            'à' | 'â' | 'ä' | 'á' | 'À' | 'Â' | 'Ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' | 'É' | 'È' | 'Ê' => 'e',
            'î' | 'ï' | 'í' => 'i',
            'ô' | 'ö' | 'ó' | 'Ô' | 'Ö' => 'o',
            'û' | 'ü' | 'ù' | 'ú' | 'Ü' => 'u',
            'ç' => 'c',
            '\u{a0}' => ' ',
            c => c.to_ascii_lowercase(),
        })
        .collect();
    mapped.split_whitespace().collect::<Vec<_>>().join(" ")
}

const YEAR: &[&str] = &["annee", "year", "jahr", "anno", "ano"];
const MONTH: &[&str] = &["mois", "month", "monat", "mese", "mes"];
const DAY: &[&str] = &["jour", "day", "tag", "giorno", "dia"];
const TIME: &[&str] = &[
    "heure",
    "hour",
    "time",
    "zeit",
    "uhrzeit",
    "ora",
    "hora",
    "heure de debut",
    "startzeit",
];
const LOAD_WORDS: &[&str] = &[
    "consommation",
    "conso",
    "verbrauch",
    "bezug",
    "soutirage",
    "load",
    "consumption",
    "demand",
    "consumo",
    "carga",
];
const PV_WORDS: &[&str] = &[
    "production",
    "produktion",
    "pv",
    "solar",
    "erzeugung",
    "generation",
    "einspeisung",
    "injection",
    "export",
    "onduleur",
];
const POWER_WORDS: &[&str] = &["puissance", "leistung", "power", "potencia", "potenza"];

/// The header names one of `names` exactly (or as its first word before a bracket / unit).
fn named(header: &str, names: &[&str]) -> bool {
    let h = norm(header);
    let head = h
        .split(['[', '(', ':'])
        .next()
        .unwrap_or("")
        .trim()
        .to_owned();
    names.iter().any(|n| h == *n || head == *n)
}

fn has_word(header: &str, words: &[&str]) -> bool {
    let h = norm(header);
    h.split(|c: char| !c.is_ascii_alphanumeric())
        .any(|w| words.contains(&w))
}

/// Unit written in a header or a unit cell.
fn unit_in(text: &str) -> Option<LoadUnit> {
    let h = norm(text);
    let words: Vec<&str> = h
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let has = |u: &str| words.contains(&u);
    if has("kwh") {
        Some(LoadUnit::Kwh)
    } else if has("kw") {
        Some(LoadUnit::Kw)
    } else if has("wh") {
        Some(LoadUnit::Wh)
    } else if has("w") {
        Some(LoadUnit::W)
    } else if words.iter().any(|w| POWER_WORDS.contains(w)) {
        Some(LoadUnit::Kw)
    } else {
        None
    }
}

// ------------------------------------------------------------------ times --

/// A date and a minute of the day (seconds rounded).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct When {
    year: i32,
    month: u32,
    day: u32,
    minute: u32,
}

impl When {
    fn minutes(self) -> i64 {
        i64::from(days_from_civil(self.year, self.month, self.day)) * 1440 + i64::from(self.minute)
    }

    fn from_minutes(m: i64) -> Self {
        let (year, month, day) = civil_from_days(m.div_euclid(1440) as i32);
        Self {
            year,
            month,
            day,
            minute: m.rem_euclid(1440) as u32,
        }
    }
}

fn int(s: &str) -> Option<u32> {
    let t = s.trim();
    (!t.is_empty() && t.len() <= 4 && t.chars().all(|c| c.is_ascii_digit()))
        .then(|| t.parse().ok())
        .flatten()
}

/// `YYYY-MM-DD`, `DD.MM.YYYY` or `DD/MM/YYYY` (year, month, day).
fn parse_date(s: &str) -> Option<(i32, u32, u32)> {
    let parts: Vec<&str> = s.trim().split(['-', '.', '/']).collect();
    if parts.len() != 3 {
        return None;
    }
    let (y, m, d) = if parts[0].trim().len() == 4 {
        (int(parts[0])?, int(parts[1])?, int(parts[2])?)
    } else {
        let y = int(parts[2])?;
        let y = if y < 100 { y + 2000 } else { y };
        (y, int(parts[1])?, int(parts[0])?)
    };
    ((1..=12).contains(&m) && (1..=31).contains(&d) && (1900..=2200).contains(&y))
        .then_some((y as i32, m, d))
}

/// `HH:MM[:SS[.fff]]` [minute of the day, seconds rounded; 24:00 allowed].
fn parse_time(s: &str) -> Option<u32> {
    let s = s.trim();
    let s = s.split(['+', 'Z']).next()?.trim();
    let mut parts = s.split(':');
    let h = int(parts.next()?)?;
    let m = int(parts.next()?)?;
    let sec: f64 = parts
        .next()
        .map_or(Some(0.0), |x| x.trim().parse::<f64>().ok())?;
    (h <= 24 && m < 60 && (0.0..61.0).contains(&sec)).then(|| h * 60 + m + u32::from(sec >= 30.0))
}

/// A date with its time (`None` for a time alone).
fn parse_when(cell: &Cell) -> Option<When> {
    match cell {
        Cell::Text(s) => {
            let s = s.trim().trim_matches('"');
            let (date, time) = match s.split_once(['T', ' ']) {
                Some((d, t)) => (d, Some(t.trim())),
                None => (s, None),
            };
            let (year, month, day) = parse_date(date)?;
            let minute = match time {
                Some(t) if !t.is_empty() => parse_time(t)?,
                _ => 0,
            };
            // Excel's day 0 (1899-12-30 / 1900-01-00) carries a time alone.
            (year > 1900).then_some(When {
                year,
                month,
                day,
                minute,
            })
        }
        _ => None,
    }
}

/// An Excel serial date (days since 1899-12-30, fraction = time of day).
fn from_serial(v: f64) -> Option<When> {
    if !(20_000.0..80_000.0).contains(&v) {
        return None;
    }
    let total = (v * 1440.0).round() as i64;
    let base = i64::from(days_from_civil(1899, 12, 30)) * 1440;
    Some(When::from_minutes(base + total))
}

/// A time of day alone: `00:15`, Excel's day 0 with a time, a day fraction.
fn time_of(cell: &Cell) -> Option<u32> {
    match cell {
        Cell::Text(s) => {
            let s = s.trim();
            match s.split_once(['T', ' ']) {
                Some((d, t)) if parse_date(d).is_none_or(|(y, _, _)| y <= 1900) => parse_time(t),
                Some(_) => None,
                None => parse_time(s),
            }
        }
        Cell::Number(v) if (0.0..=1.0).contains(v) => Some((v * 1440.0).round() as u32),
        _ => None,
    }
}

/// A calendar date alone (any time ignored).
fn date_of(cell: &Cell) -> Option<(i32, u32, u32)> {
    match cell {
        Cell::Text(s) => {
            let s = s.trim();
            let d = s.split_once(['T', ' ']).map_or(s, |(d, _)| d);
            parse_date(d).filter(|(y, _, _)| *y > 1900)
        }
        Cell::Number(v) => from_serial(v.floor()).map(|w| (w.year, w.month, w.day)),
        Cell::Empty => None,
    }
}

// ----------------------------------------------------------------- layout --

/// Columns that give the time, and how.
#[derive(Debug, Clone, Copy)]
enum Clock {
    Stamp(usize),
    DateTime(usize, usize),
    Ymdt(usize, usize, usize, usize),
    MonthlyMean(usize, usize, usize),
}

impl Clock {
    fn layout(self) -> TimeLayout {
        match self {
            Self::Stamp(_) => TimeLayout::Timestamp,
            Self::DateTime(..) => TimeLayout::DateAndTime,
            Self::Ymdt(..) => TimeLayout::YearMonthDayTime,
            Self::MonthlyMean(..) => TimeLayout::MonthlyMeanDay,
        }
    }

    fn uses(self, c: usize) -> bool {
        match self {
            Self::Stamp(a) => c == a,
            Self::DateTime(a, b) => c == a || c == b,
            Self::Ymdt(a, b, d, t) => [a, b, d, t].contains(&c),
            Self::MonthlyMean(a, b, t) => [a, b, t].contains(&c),
        }
    }

    /// The cells that give the time are all empty.
    fn time_cells_empty(self, row: &[Cell]) -> bool {
        let empty = |c: usize| matches!(row.get(c), None | Some(Cell::Empty));
        match self {
            Self::Stamp(a) => empty(a),
            Self::DateTime(a, b) => empty(a) && empty(b),
            Self::Ymdt(a, b, d, t) => [a, b, d, t].into_iter().all(empty),
            // A mean day has no sequence to continue.
            Self::MonthlyMean(..) => false,
        }
    }

    /// Date (year, month, day or `None` for a mean day) and minute of a row.
    fn read(self, row: &[Cell]) -> Option<(i32, u32, Option<u32>, u32)> {
        let cell = |c: usize| row.get(c).unwrap_or(&Cell::Empty);
        let num = |c: usize| cell(c).number().filter(|v| v.fract() == 0.0 && *v >= 0.0);
        match self {
            Self::Stamp(c) => {
                let w = parse_when(cell(c)).or_else(|| cell(c).number().and_then(from_serial))?;
                Some((w.year, w.month, Some(w.day), w.minute))
            }
            Self::DateTime(d, t) => {
                let (y, m, day) = date_of(cell(d))?;
                Some((y, m, Some(day), time_of(cell(t))?))
            }
            Self::Ymdt(y, m, d, t) => Some((
                num(y)? as i32,
                num(m)? as u32,
                Some(num(d)? as u32),
                time_of(cell(t))?,
            )),
            Self::MonthlyMean(y, m, t) => {
                Some((num(y)? as i32, num(m)? as u32, None, time_of(cell(t))?))
            }
        }
    }
}

/// The header row (the last text row before the data) and the first data row.
fn header_row(rows: &[Vec<Cell>]) -> (Option<usize>, usize) {
    let is_data = |r: &[Cell]| {
        r.iter()
            .any(|c| matches!(c, Cell::Number(_)) || c.number().is_some())
            && r.iter()
                .any(|c| parse_when(c).is_some() || time_of(c).is_some() || date_of(c).is_some())
    };
    let first = rows.iter().take(60).position(|r| is_data(r)).unwrap_or(0);
    let header = (0..first).rev().find(|&i| {
        rows[i]
            .iter()
            .filter(|c| matches!(c, Cell::Text(t) if !t.trim().is_empty()))
            .count()
            >= 2
    });
    (header, first)
}

/// Share of the sample rows where `f` holds for column `c`.
fn share(sample: &[&Vec<Cell>], c: usize, f: impl Fn(&Cell) -> bool) -> f64 {
    if sample.is_empty() {
        return 0.0;
    }
    let n = sample.iter().filter(|r| r.get(c).is_some_and(&f)).count();
    n as f64 / sample.len() as f64
}

fn find_clock(names: &[String], sample: &[&Vec<Cell>], width: usize) -> Option<Clock> {
    let by_name = |list: &[&str]| names.iter().position(|n| named(n, list));
    // Year / month / (day) / time columns, by their names.
    if let (Some(y), Some(m), Some(t)) = (by_name(YEAR), by_name(MONTH), by_name(TIME)) {
        return Some(match by_name(DAY) {
            Some(d) => Clock::Ymdt(y, m, d, t),
            None => Clock::MonthlyMean(y, m, t),
        });
    }
    // A column of full timestamps whose times vary.
    let mut best: Option<(f64, usize)> = None;
    for c in 0..width {
        let s = share(sample, c, |x| {
            parse_when(x).is_some() || x.number().and_then(from_serial).is_some()
        });
        if s < 0.8 {
            continue;
        }
        let times_vary = sample
            .iter()
            .filter_map(|r| r.get(c))
            .filter_map(|x| parse_when(x).or_else(|| x.number().and_then(from_serial)))
            .any(|w| w.minute != 0);
        if times_vary && best.is_none_or(|(b, _)| s > b) {
            best = Some((s, c));
        }
    }
    if let Some((_, c)) = best {
        return Some(Clock::Stamp(c));
    }
    // A date column and a time column.
    let date = (0..width).find(|&c| share(sample, c, |x| date_of(x).is_some()) >= 0.8);
    let time =
        (0..width).find(|&c| Some(c) != date && share(sample, c, |x| time_of(x).is_some()) >= 0.8);
    match (date, time) {
        (Some(d), Some(t)) => Some(Clock::DateTime(d, t)),
        // Daily values: a date alone is a timestamp at midnight.
        (Some(d), None) => Some(Clock::Stamp(d)),
        _ => None,
    }
}

// ------------------------------------------------------------------- read --

/// One sheet understood.
struct Parsed {
    clock: Clock,
    names: Vec<String>,
    header: Option<usize>,
    columns: Vec<LoadColumn>,
}

fn understand(sheet: &Sheet) -> Option<Parsed> {
    let rows = &sheet.rows;
    let (header, first) = header_row(rows);
    let width = rows
        .iter()
        .take(first + 200)
        .map(Vec::len)
        .max()
        .unwrap_or(0);
    let names: Vec<String> = (0..width)
        .map(|c| {
            header
                .and_then(|h| rows[h].get(c))
                .map(Cell::text)
                .unwrap_or_default()
        })
        .collect();
    // A sample spread over the data.
    let data = &rows[first.min(rows.len())..];
    let stride = (data.len() / 2000).max(1);
    let sample: Vec<&Vec<Cell>> = data.iter().step_by(stride).take(2000).collect();
    let clock = find_clock(&names, &sample, width)?;
    let columns: Vec<LoadColumn> = (0..width)
        .filter(|&c| !clock.uses(c))
        .filter(|&c| !named(&names[c], YEAR) && !named(&names[c], MONTH) && !named(&names[c], DAY))
        .filter(|&c| share(&sample, c, |x| x.number().is_some()) >= 0.5)
        .map(|c| LoadColumn {
            index: c as u32,
            name: if names[c].is_empty() {
                column_letter(c)
            } else {
                names[c].clone()
            },
        })
        .collect();
    (!columns.is_empty()).then_some(Parsed {
        clock,
        names,
        header,
        columns,
    })
}

fn column_letter(mut c: usize) -> String {
    let mut s = String::new();
    loop {
        s.insert(0, (b'A' + (c % 26) as u8) as char);
        if c < 26 {
            return s;
        }
        c = c / 26 - 1;
    }
}

/// The consumption column the file suggests.
fn default_column(cols: &[LoadColumn]) -> u32 {
    cols.iter()
        .find(|c| has_word(&c.name, LOAD_WORDS) || norm(&c.name).contains("consommation"))
        .or_else(|| cols.iter().find(|c| !has_word(&c.name, PV_WORDS)))
        .or(cols.first())
        .map_or(0, |c| c.index)
}

/// Unit in the header, the cells under it or a unit column.
fn file_unit(sheet: &Sheet, p: &Parsed, column: usize) -> Option<LoadUnit> {
    if let Some(u) = unit_in(&p.names[column]) {
        return Some(u);
    }
    let start = p.header.map_or(0, |h| h + 1);
    for row in sheet.rows.iter().skip(start).take(4) {
        if let Some(Cell::Text(t)) = row.get(column) {
            if let Some(u) = unit_in(t) {
                return Some(u);
            }
        }
    }
    let unit_col = p
        .names
        .iter()
        .position(|n| named(n, &["unite", "unit", "units", "einheit", "unidad", "unita"]))?;
    sheet
        .rows
        .iter()
        .skip(start)
        .take(20)
        .find_map(|r| r.get(unit_col).and_then(|c| unit_in(&c.text())))
}

/// Reads the consumption of the first sheet that holds a load curve (or `options.sheet`).
///
/// # Errors
/// [`ImportError`].
pub fn read(
    sheets: &[Sheet],
    source: &str,
    options: &LoadImportOptions,
) -> Result<LoadImport, ImportError> {
    let order: Vec<&Sheet> = options
        .sheet
        .as_ref()
        .and_then(|n| sheets.iter().find(|s| &s.name == n))
        .into_iter()
        .chain(sheets.iter())
        .collect();
    let (sheet, parsed) = order
        .into_iter()
        .find_map(|s| understand(s).map(|p| (s, p)))
        .ok_or(ImportError::NoData)?;
    let column = options
        .column
        .filter(|c| parsed.columns.iter().any(|x| x.index == *c))
        .unwrap_or_else(|| default_column(&parsed.columns)) as usize;
    let from_file = file_unit(sheet, &parsed, column);
    let unit = options.unit.or(from_file).unwrap_or(LoadUnit::Kwh);

    // (minute stamp or mean-day key, value).
    let mut points: Vec<(i64, f64)> = Vec::new();
    let mut mean_day: Vec<(i32, u32, u32, f64)> = Vec::new();
    let mut skipped = 0u32;
    let mut rows = 0u32;
    // Values under a time column that stops early: (last stamp, rows after it, value).
    let mut untimed: Vec<(i64, i64, f64)> = Vec::new();
    let mut last_stamp: Option<(i64, i64)> = None;
    let mut highest = 0.0f64;
    for row in &sheet.rows {
        let when = parsed.clock.read(row);
        let value = row.get(column).and_then(Cell::number);
        match (when, value) {
            (Some((y, m, day, minute)), Some(v)) if (1..=12).contains(&m) => {
                rows += 1;
                highest = highest.max(v);
                match day {
                    Some(d) => {
                        let at = When {
                            year: y,
                            month: m,
                            day: d,
                            minute,
                        }
                        .minutes();
                        points.push((at, v.max(0.0)));
                        last_stamp = Some((at, 0));
                    }
                    None => mean_day.push((y, m, minute, v.max(0.0))),
                }
            }
            // No time at all (empty cells, not a « Total » line), a value of the same size.
            (None, Some(v))
                if last_stamp.is_some()
                    && parsed.clock.time_cells_empty(row)
                    && v <= 5.0 * highest =>
            {
                let (at, k) = last_stamp.unwrap_or_default();
                last_stamp = Some((at, k + 1));
                untimed.push((at, k + 1, v.max(0.0)));
            }
            _ if rows > 0 => {
                skipped += 1;
                last_stamp = None;
            }
            _ => {}
        }
    }
    if !mean_day.is_empty() {
        points = spread_mean_days(&mean_day);
    }
    if points.len() < 2 {
        return Err(ImportError::NoData);
    }
    points.sort_by_key(|p| p.0);
    // Interval: the most frequent positive gap.
    let mut gaps: Vec<i64> = points
        .windows(2)
        .map(|w| w[1].0 - w[0].0)
        .filter(|g| *g > 0)
        .collect();
    gaps.sort_unstable();
    let step = mode(&gaps).unwrap_or(60).clamp(1, 1440);
    let continued = untimed.len() as u32;
    points.extend(untimed.iter().map(|&(at, k, v)| (at + k * step, v)));
    points.sort_by_key(|p| p.0);
    // Stamps on the step's grid (meters write 00:14:59).
    if 1440 % step == 0 {
        for p in &mut points {
            p.0 = ((p.0 as f64 / step as f64).round() as i64) * step;
        }
    }
    let first_minute = points[0].0.rem_euclid(1440);
    let end = options
        .end_of_interval
        .unwrap_or(first_minute == step % 1440 && step < 1440);
    if end {
        for p in &mut points {
            p.0 -= step;
        }
    }
    // More than a (leap) year: the last 365 days.
    let last = points.last().map_or(0, |p| p.0);
    let before = points.len();
    if last + step - points[0].0 > 366 * 1440 {
        let from = last + step - 365 * 1440;
        points.retain(|p| p.0 >= from);
    }
    let dropped = (before - points.len()) as u32;
    if (points.len() as i64) * step < 7 * 1440 {
        return Err(ImportError::TooShort);
    }

    let kwh = unit.to_kwh(step as f64);
    let (quarters, filled) = to_quarters(&points, step, kwh);
    let hourly: Vec<f32> = quarters
        .chunks(4)
        .map(|q| q.iter().sum::<f64>() as f32)
        .collect();
    let fine = step <= 15;
    let annual: f64 = quarters.iter().sum();
    let peak_kw = if fine {
        quarters.iter().fold(0.0f64, |m, &x| m.max(x)) * 4.0
    } else {
        hourly.iter().fold(0.0f64, |m, &x| m.max(f64::from(x)))
    };
    let mut monthly = vec![0.0; 12];
    let mut q0 = 0;
    for (m, days) in MONTH_DAYS.iter().enumerate() {
        let n = *days as usize * 96;
        monthly[m] = quarters[q0..q0 + n].iter().sum();
        q0 += n;
    }
    let ratio = if unit.is_power() {
        60.0 / step as f64
    } else {
        step as f64 / 60.0
    };
    let stamp = |m: i64| {
        let w = When::from_minutes(m);
        format!(
            "{:04}-{:02}-{:02} {:02}:{:02}",
            w.year,
            w.month,
            w.day,
            w.minute / 60,
            w.minute % 60
        )
    };
    let report = LoadImportReport {
        sheet: sheet.name.clone(),
        sheets: sheets.iter().map(|s| s.name.clone()).collect(),
        layout: parsed.clock.layout(),
        columns: parsed.columns.clone(),
        column: column as u32,
        unit,
        unit_from_file: options.unit.is_none() && from_file.is_some(),
        step_min: step as u32,
        end_of_interval: end,
        first: stamp(points[0].0),
        last: stamp(points[points.len() - 1].0),
        rows: rows + continued,
        skipped_rows: skipped,
        continued_rows: continued,
        dropped_rows: dropped,
        filled_hours: filled,
        annual_kwh: annual,
        other_unit_annual_kwh: annual * ratio,
        peak_kw,
        monthly_kwh: monthly,
    };
    Ok(LoadImport {
        profile: LoadProfile::Measured {
            source: source.to_owned(),
            hourly_kwh: hourly,
            filled_hours: filled,
            quarter_kwh: if fine {
                quarters.iter().map(|&x| x as f32).collect()
            } else {
                Vec::new()
            },
        },
        report,
    })
}

fn mode(sorted: &[i64]) -> Option<i64> {
    let mut best: Option<(usize, i64)> = None;
    let mut i = 0;
    while i < sorted.len() {
        let j = sorted[i..].iter().take_while(|g| **g == sorted[i]).count();
        if best.is_none_or(|(n, _)| j > n) {
            best = Some((j, sorted[i]));
        }
        i += j;
    }
    best.map(|b| b.1)
}

/// A mean day per month spread over every day of its month.
fn spread_mean_days(rows: &[(i32, u32, u32, f64)]) -> Vec<(i64, f64)> {
    use std::collections::BTreeMap;
    let mut means: BTreeMap<(i32, u32, u32), (f64, u32)> = BTreeMap::new();
    for &(y, m, minute, v) in rows {
        let e = means.entry((y, m, minute)).or_insert((0.0, 0));
        e.0 += v;
        e.1 += 1;
    }
    let mut out = Vec::new();
    for (&(y, m, minute), &(sum, n)) in &means {
        let days = if m == 2 && (y % 4 == 0 && (y % 100 != 0 || y % 400 == 0)) {
            29
        } else {
            MONTH_DAYS[m as usize - 1]
        };
        for d in 1..=days {
            let w = When {
                year: y,
                month: m,
                day: d,
                minute: minute.min(1439),
            };
            out.push((
                w.minutes() + i64::from(minute / 1440) * 1440,
                sum / f64::from(n),
            ));
        }
    }
    out
}

/// Quarter of the 365-day year of an interval start; `None` on 29 February.
fn quarter_of(minutes: i64) -> Option<usize> {
    let w = When::from_minutes(minutes);
    if w.month == 2 && w.day == 29 {
        return None;
    }
    let doy: u32 = MONTH_DAYS[..w.month as usize - 1].iter().sum::<u32>() + w.day - 1;
    Some(doy as usize * 96 + (w.minute / 15) as usize)
}

/// Energies on the quarter hours of the year, gaps filled; (values, hours filled).
fn to_quarters(points: &[(i64, f64)], step: i64, kwh: f64) -> (Vec<f64>, u32) {
    let n = QUARTERS_PER_YEAR;
    let mut sum = vec![0.0f64; n];
    let mut seen = vec![0u32; n];
    let mut weekday: Vec<Option<u8>> = vec![None; 365];
    // Intervals per quarter (finer steps), or quarters per interval (coarser).
    let per_quarter = (15 / step.max(1)).max(1) as u32;
    let spread = (step / 15).max(1);
    for &(start, v) in points {
        let e = v * kwh / spread as f64;
        for s in 0..spread {
            let m = start + s * 15;
            if let Some(q) = quarter_of(m) {
                sum[q] += e;
                seen[q] += 1;
                weekday[q / 96] = Some(((m.div_euclid(1440) + 3).rem_euclid(7)) as u8);
            }
        }
    }
    // Missing intervals scaled up, repeated ones (clock change) averaged.
    let mut have = vec![false; n];
    for q in 0..n {
        if seen[q] > 0 {
            sum[q] *= f64::from(per_quarter) / f64::from(seen[q]);
            have[q] = true;
        }
    }
    let anchor = weekday
        .iter()
        .enumerate()
        .find_map(|(d, w)| w.map(|w| (d, w)));
    let day_type = |d: usize| -> usize {
        let w =
            weekday[d].or_else(|| anchor.map(|(a, w)| ((w as usize + d + 7 * 53 - a) % 7) as u8));
        match w {
            Some(5) => 1,
            Some(6) => 2,
            _ => 0,
        }
    };
    let month_of = |d: usize| -> usize {
        let mut acc = 0;
        for (m, days) in MONTH_DAYS.iter().enumerate() {
            acc += *days as usize;
            if d < acc {
                return m;
            }
        }
        11
    };
    let mut by_type = vec![(0.0, 0u32); 12 * 3 * 96];
    let mut by_month = vec![(0.0, 0u32); 12 * 96];
    let mut by_quarter = vec![(0.0, 0u32); 96];
    for q in (0..n).filter(|q| have[*q]) {
        let (d, qd) = (q / 96, q % 96);
        let (m, t) = (month_of(d), day_type(d));
        for e in [
            &mut by_type[(m * 3 + t) * 96 + qd],
            &mut by_month[m * 96 + qd],
        ] {
            e.0 += sum[q];
            e.1 += 1;
        }
        by_quarter[qd].0 += sum[q];
        by_quarter[qd].1 += 1;
    }
    let mean = |e: (f64, u32)| (e.1 > 0).then(|| e.0 / f64::from(e.1));
    let mut filled_hours = vec![false; HOURS_PER_YEAR];
    for q in (0..n).filter(|q| !have[*q]) {
        let (d, qd) = (q / 96, q % 96);
        let (m, t) = (month_of(d), day_type(d));
        sum[q] = mean(by_type[(m * 3 + t) * 96 + qd])
            .or_else(|| mean(by_month[m * 96 + qd]))
            .or_else(|| mean(by_quarter[qd]))
            .unwrap_or(0.0);
        filled_hours[q / 4] = true;
    }
    (sum, filled_hours.iter().filter(|f| **f).count() as u32)
}

/// A CSV file as one sheet of text cells (separator `;`, tab or `,`, the most frequent).
#[must_use]
pub fn csv_sheet(name: &str, text: &str) -> Sheet {
    let sep = [';', '\t', ',']
        .into_iter()
        .max_by_key(|c| text.lines().take(30).filter(|l| l.contains(*c)).count())
        .unwrap_or(';');
    let rows = text
        .lines()
        .map(|line| {
            line.split(sep)
                .map(|c| {
                    let c = c.trim().trim_matches('"').trim();
                    if c.is_empty() {
                        Cell::Empty
                    } else {
                        Cell::Text(c.to_owned())
                    }
                })
                .collect()
        })
        .collect();
    Sheet {
        name: name.to_owned(),
        rows,
    }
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

    /// A year of quarter hours from `start` (end-labelled when `end`), `value(q)` per row.
    fn year_rows(end: bool, value: impl Fn(usize) -> f64) -> Vec<Vec<Cell>> {
        let start = i64::from(days_from_civil(2024, 1, 1)) * 1440;
        let mut rows = vec![vec![t("Date/ heure"), t("Production"), t("Consommation")]];
        // 2024 is a leap year: 366 days.
        for q in 0..366 * 96 {
            let m = start + (q as i64 + i64::from(end)) * 15;
            let w = When::from_minutes(m);
            rows.push(vec![
                t(&format!(
                    "{:04}-{:02}-{:02} {:02}:{:02}:00",
                    w.year,
                    w.month,
                    w.day,
                    w.minute / 60,
                    w.minute % 60
                )),
                n(0.0),
                n(value(q)),
            ]);
        }
        rows
    }

    fn sheet(rows: Vec<Vec<Cell>>) -> Vec<Sheet> {
        vec![
            Sheet {
                name: "Notes".into(),
                rows: vec![vec![t("Méthode")], vec![t("Texte libre")]],
            },
            Sheet {
                name: "Feuil1".into(),
                rows,
            },
        ]
    }

    #[test]
    fn a_meter_export_in_kwh_per_quarter_hour() {
        // 0.5 kWh each quarter, 5 kWh at 07:00 (a 20 kW quarter hour).
        let rows = year_rows(true, |q| if q % 96 == 28 { 5.0 } else { 0.5 });
        let r = read(&sheet(rows), "Conso.xlsx", &LoadImportOptions::default()).unwrap();
        let rep = &r.report;
        assert_eq!(rep.sheet, "Feuil1");
        assert_eq!(rep.layout, TimeLayout::Timestamp);
        assert_eq!(rep.column, 2, "the consumption, not the production");
        assert_eq!(rep.unit, LoadUnit::Kwh);
        assert!(!rep.unit_from_file);
        assert_eq!(rep.step_min, 15);
        assert!(rep.end_of_interval, "starts at 00:15");
        assert_eq!(rep.first, "2024-01-01 00:00");
        assert_eq!(rep.filled_hours, 0);
        // 365 days of 95 × 0.5 + 5 kWh.
        let expected = 365.0 * (95.0 * 0.5 + 5.0);
        assert!(
            (rep.annual_kwh - expected).abs() < 1e-6,
            "{}",
            rep.annual_kwh
        );
        assert!((rep.peak_kw - 20.0).abs() < 1e-9);
        // Read as kW it would be four times less.
        assert!((rep.other_unit_annual_kwh - expected / 4.0).abs() < 1e-6);
        let LoadProfile::Measured {
            quarter_kwh,
            hourly_kwh,
            ..
        } = &r.profile
        else {
            panic!()
        };
        assert_eq!(quarter_kwh.len(), QUARTERS_PER_YEAR);
        assert!((quarter_kwh[28] - 5.0).abs() < 1e-6, "07:00 on 1 January");
        assert!((hourly_kwh[7] - 6.5).abs() < 1e-6);
    }

    #[test]
    fn power_columns_and_unit_override() {
        let mut rows = year_rows(false, |_| 4.0);
        rows[0][2] = t("Puissance");
        let r = read(&sheet(rows.clone()), "c", &LoadImportOptions::default()).unwrap();
        assert_eq!(r.report.unit, LoadUnit::Kw);
        assert!(r.report.unit_from_file);
        assert!(!r.report.end_of_interval);
        assert!((r.report.annual_kwh - 4.0 * 8760.0).abs() < 1e-6);
        let o = LoadImportOptions {
            unit: Some(LoadUnit::Kwh),
            ..Default::default()
        };
        let r = read(&sheet(rows), "c", &o).unwrap();
        assert!((r.report.annual_kwh - 16.0 * 8760.0).abs() < 1e-6);
    }

    #[test]
    fn split_date_and_time_with_noisy_seconds() {
        // CSV: Datum;Zeit;Bezug [kWh], hourly, two weeks, seconds off by one.
        let mut text = String::from("Datum;Zeit;Bezug [kWh]\n");
        for h in 0..14 * 24 {
            let (d, hr) = (1 + h / 24, h % 24);
            let (hh, mm, ss) = if hr == 0 {
                (23, 59, 59)
            } else {
                (hr - 1, 59, 59)
            };
            let day = if hr == 0 { d - 1 } else { d };
            if day == 0 {
                continue;
            }
            text.push_str(&format!("{day:02}.03.2025;{hh:02}:{mm:02}:{ss:02};1,5\n"));
        }
        let sheets = vec![csv_sheet("conso.csv", &text)];
        let r = read(&sheets, "conso.csv", &LoadImportOptions::default()).unwrap();
        assert_eq!(r.report.layout, TimeLayout::DateAndTime);
        assert_eq!(r.report.unit, LoadUnit::Kwh);
        assert_eq!(r.report.step_min, 60);
        let LoadProfile::Measured {
            quarter_kwh,
            hourly_kwh,
            ..
        } = &r.profile
        else {
            panic!()
        };
        assert!(quarter_kwh.is_empty(), "hourly file: no quarter hours");
        let march = 59 * 24;
        assert!((hourly_kwh[march + 5] - 1.5).abs() < 1e-6);
        assert!(r.report.filled_hours > 8000);
    }

    #[test]
    fn a_mean_day_per_month() {
        // Année; Mois; Heure; Valeur [kW]: 12 × 96 rows, 10 kW, 30 kW at 04:00 (bakery).
        let mut rows = vec![vec![t("Année"), t("Mois"), t("Heure"), t("Valeur [kW]")]];
        for m in 1..=12 {
            for q in 0..96 {
                rows.push(vec![
                    n(2022.0),
                    n(f64::from(m)),
                    t(&format!("{:02}:{:02}", q / 4, (q % 4) * 15)),
                    n(if q == 16 { 30.0 } else { 10.0 }),
                ]);
            }
        }
        let r = read(&sheet(rows), "c", &LoadImportOptions::default()).unwrap();
        assert_eq!(r.report.layout, TimeLayout::MonthlyMeanDay);
        assert_eq!(r.report.unit, LoadUnit::Kw);
        assert_eq!(r.report.filled_hours, 0);
        let day = 95.0 * 2.5 + 7.5;
        assert!(
            (r.report.annual_kwh - 365.0 * day).abs() < 1e-6,
            "{}",
            r.report.annual_kwh
        );
        assert!((r.report.monthly_kwh[1] - 28.0 * day).abs() < 1e-6);
    }

    #[test]
    fn several_years_keep_the_last_one() {
        let mut text = String::from("time,load kWh\n");
        for d in 0..(2 * 365) {
            let w = When::from_minutes((i64::from(days_from_civil(2023, 1, 1)) + d) * 1440);
            for h in 0..24 {
                let v = if w.year == 2023 { 1.0 } else { 2.0 };
                text.push_str(&format!(
                    "{:04}-{:02}-{:02}T{h:02}:00,{v}\n",
                    w.year, w.month, w.day
                ));
            }
        }
        let r = read(&[csv_sheet("x", &text)], "x", &LoadImportOptions::default()).unwrap();
        assert!(r.report.dropped_rows > 8000);
        assert!(
            r.report.first.starts_with("2024-01-0"),
            "{}",
            r.report.first
        );
        // 2024 is a leap year: 29 Feb dropped, the last 365 days start on 2 January.
        assert!((r.report.annual_kwh - 2.0 * 8760.0).abs() < 2.0 * 24.0 + 1e-6);
    }

    #[test]
    fn units_in_headers() {
        assert_eq!(unit_in("Verbrauch [kWh]"), Some(LoadUnit::Kwh));
        assert_eq!(unit_in("P (kW)"), Some(LoadUnit::Kw));
        assert_eq!(unit_in("Leistung"), Some(LoadUnit::Kw));
        assert_eq!(unit_in("Wirkleistung W"), Some(LoadUnit::W));
        assert_eq!(unit_in("Consommation"), None);
        assert_eq!(parse_time("00:14:59"), Some(15));
        assert_eq!(time_of(&t("1899-12-30T00:15:00")), Some(15));
        assert_eq!(date_of(&n(45_292.0)), Some((2024, 1, 1)));
        assert_eq!(column_letter(27), "AB");
    }

    #[test]
    fn no_time_column_is_no_data() {
        let s = vec![Sheet {
            name: "x".into(),
            rows: vec![vec![t("a"), t("b")], vec![n(1.0), n(2.0)]],
        }];
        assert_eq!(
            read(&s, "x", &LoadImportOptions::default()).err(),
            Some(ImportError::NoData)
        );
    }
}
