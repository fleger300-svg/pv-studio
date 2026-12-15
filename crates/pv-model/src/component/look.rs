//! How a module looks in the 3-D view, read from its datasheet: the grid of its cells (from
//! the cell count), half-cut cells, the frame and backsheet colours (Â« full black Â»,
//! glass-glass bifacial) and the cell tint (mono or poly). A generic module (no component)
//! keeps the plain look.

use serde::{Deserialize, Serialize};
use specta::Type;

use super::{Component, ComponentSpec};

/// Colour of the cells.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum CellTint {
    /// The plain dark blue of a generic module.
    #[default]
    Plain,
    /// Monocrystalline: near black.
    Mono,
    /// Polycrystalline: blue.
    Poly,
    /// Thin film: uniform, no cells.
    ThinFilm,
}

/// Colour of what shows between the cells.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum Backsheet {
    #[default]
    White,
    Black,
    /// Glass-glass: the roof shows through, a light grey.
    Glass,
}

/// The look of a module.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ModuleLook {
    /// Cells across the module's width and along its length (0: no cells drawn).
    pub cell_cols: u32,
    pub cell_rows: u32,
    /// Half-cut cells: the module is split in two halves along its length.
    pub half_cut: bool,
    pub black_frame: bool,
    pub backsheet: Backsheet,
    pub tint: CellTint,
}

/// Whether `text` holds `word` as a word of its own (case ignored).
fn has_word(text: &str, word: &str) -> bool {
    text.split(|c: char| !c.is_ascii_alphanumeric())
        .any(|w| w.eq_ignore_ascii_case(word))
}

/// The cells' grid of `count` cells on a module `length` Ã— `width` (m): the split whose
/// cells come closest to square (full cells) or 2 : 1 (half cells), 6 columns on a near-tie
/// (60, 72, 108, 120, 132, 144 cells). Half-cut: the cells are about half as long as wide.
fn grid(count: u32, length: f64, width: f64) -> (u32, u32, bool) {
    if count == 0 || length <= 0.0 || width <= 0.0 {
        return (0, 0, false);
    }
    let shape = |cols: u32| {
        let rows = count / cols;
        (length / f64::from(rows)) / (width / f64::from(cols))
    };
    // How far a split is from square (full) or 2 : 1 (half) cells; 6 columns, the common
    // layout, wins near-ties.
    let off = |c: u32| {
        let s = shape(c);
        let o = (s - 1.0).abs().min((s - 0.5).abs());
        if c == 6 {
            o - 0.02
        } else {
            o
        }
    };
    let cols = (2..=12)
        .filter(|c| count.is_multiple_of(*c) && count / c >= *c)
        .min_by(|&a, &b| off(a).total_cmp(&off(b)))
        .unwrap_or(0);
    if cols == 0 {
        return (0, 0, false);
    }
    let rows = count / cols;
    (cols, rows, shape(cols) < 0.75)
}

/// The look of `component` (a module); the plain look for anything else.
#[must_use]
pub fn module_look(component: &Component) -> ModuleLook {
    let ComponentSpec::Module(m) = &component.spec else {
        return ModuleLook::default();
    };
    let d = &m.details;
    let text = format!(
        "{} {} {} {}",
        component.label,
        component.model,
        d.series.as_deref().unwrap_or_default(),
        d.cell_type.as_deref().unwrap_or_default()
    );
    let lower = text.to_lowercase();
    let black = lower.contains("full black")
        || lower.contains("all black")
        || lower.contains("full-black")
        || lower.contains("all-black")
        || has_word(&text, "black")
        || has_word(&text, "FB");
    let cell = d.cell_type.as_deref().unwrap_or_default().to_lowercase();
    let tint = if cell.contains("thin")
        || cell.contains("cigs")
        || cell.contains("cdte")
        || cell.contains("amorph")
    {
        CellTint::ThinFilm
    } else if cell.contains("poly") || cell.contains("multi") {
        CellTint::Poly
    } else if cell.is_empty() && d.cell_count.is_none() {
        // Nothing on the cells (a generic module): keep the plain colour.
        CellTint::Plain
    } else {
        CellTint::Mono
    };
    let (cols, rows, half_cut) = match tint {
        CellTint::ThinFilm => (0, 0, false),
        _ => grid(d.cell_count.unwrap_or(0), m.length_m, m.width_m),
    };
    let glass =
        d.bifacial == Some(true) || lower.contains("glass-glass") || lower.contains("dual glass");
    ModuleLook {
        cell_cols: cols,
        cell_rows: rows,
        half_cut,
        black_frame: black,
        backsheet: if black {
            Backsheet::Black
        } else if glass {
            Backsheet::Glass
        } else {
            Backsheet::White
        },
        tint,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cell_grids_of_common_modules() {
        // 108 half cells on 1.722 Ã— 1.134 m: 6 Ã— 18, half-cut.
        assert_eq!(grid(108, 1.722, 1.134), (6, 18, true));
        // 60 full cells on 1.65 Ã— 0.99 m.
        assert_eq!(grid(60, 1.65, 0.99), (6, 10, false));
        // 132 half cells of 210 mm on 2.384 Ã— 1.303 m.
        assert_eq!(grid(132, 2.384, 1.303), (6, 22, true));
        // 96 full cells on 1.559 Ã— 1.046 m: 8 Ã— 12.
        assert_eq!(grid(96, 1.559, 1.046), (8, 12, false));
        assert_eq!(grid(0, 1.7, 1.1), (0, 0, false));
        // A prime count has no grid.
        assert_eq!(grid(7, 1.7, 1.1).0, 0);
    }

    #[test]
    fn words_of_the_datasheet() {
        assert!(has_word("Vertex S+ TSM-NEG9R.28 Full Black", "black"));
        assert!(has_word("AE 450 FB", "fb"));
        assert!(!has_word("Blackstone module", "black"));
    }
}
