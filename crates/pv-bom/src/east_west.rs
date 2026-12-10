//! Counting on an east-west field (K2 D-Dome): pair runs and rail lines.
//!
//! A field is a grid of module pairs: columns along `u` (east-west, one pair = an east and a
//! west module leaning on each other, one pair pitch apart), rows along `v` (north-south,
//! pairs touching along the modules' long side). Read from the K2 Base reports (D-Dome 6.10
//! on concrete blocks, e.g. PPE Les Vergers, Châtel-Saint-Denis: 6 fields, 30 pairs):
//!
//! - a **run** is a column of pairs touching along `v`; Peak and SD come 2(n + 1) per run of
//!   n pairs, end clamps 8 per run, middle clamps 4(n − 1);
//! - a **rail line** (K2 BasicRail 22) runs along `u` at each boundary between rows and at
//!   the two outer edges; it carries the pairs of the rows on either side. Where those pairs
//!   are contiguous along `u` the line is one rail of `(k − 1)·pitch + pair` for `k` pairs
//!   (2.32, 4.78, 7.24, 9.70 m with the 2.46 m pitch of the LR7-54); a missing pair splits
//!   it. Rails are bought in bars and spliced with a Dome FlatConnector per joint.

use std::collections::{BTreeMap, BTreeSet};

/// One pair of an east-west field: its grid position and its mounting block (`None`:
/// unknown, joins its neighbours).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PairCell {
    /// Along `v` (north-south).
    pub row: u32,
    /// Along `u` (east-west).
    pub col: u32,
    pub block: Option<usize>,
}

/// Two cells side by side belong together unless both blocks are known and differ (an
/// expansion joint).
fn same_block(a: Option<usize>, b: Option<usize>) -> bool {
    a.is_none() || b.is_none() || a == b
}

/// Pairs of each run: a column of pairs touching along `v`, split where the block changes.
#[must_use]
pub fn pair_runs(cells: &[PairCell]) -> Vec<u32> {
    let by_pos: BTreeMap<(u32, u32), Option<usize>> =
        cells.iter().map(|c| ((c.col, c.row), c.block)).collect();
    // Current run: (col, last row, block of the run so far, pairs).
    let mut runs: Vec<u32> = Vec::new();
    let mut run: Option<(u32, u32, Option<usize>)> = None;
    for (&(col, row), &block) in &by_pos {
        run = match (run, runs.last_mut()) {
            (Some((c, r, b)), Some(n)) if c == col && r + 1 == row && same_block(b, block) => {
                *n += 1;
                Some((col, row, b.or(block)))
            }
            _ => {
                runs.push(1);
                Some((col, row, block))
            }
        };
    }
    runs
}

/// Blocks of the cells, a `None` taking the block of a neighbour (along `u`, else `v`) that
/// has one; `None` stays only in a field without any known block.
fn resolved_blocks(cells: &[PairCell]) -> BTreeMap<(u32, u32), Option<usize>> {
    let mut by_pos: BTreeMap<(u32, u32), Option<usize>> =
        cells.iter().map(|c| ((c.row, c.col), c.block)).collect();
    loop {
        let fills: Vec<((u32, u32), usize)> = by_pos
            .iter()
            .filter(|(_, b)| b.is_none())
            .filter_map(|(&(r, c), _)| {
                // The same row first: a run of pairs along `u` rarely spans two blocks.
                let near = [
                    c.checked_sub(1).map(|c| (r, c)),
                    Some((r, c + 1)),
                    r.checked_sub(1).map(|r| (r, c)),
                    Some((r + 1, c)),
                ];
                near.into_iter()
                    .flatten()
                    .find_map(|p| by_pos.get(&p).copied().flatten())
                    .map(|b| ((r, c), b))
            })
            .collect();
        if fills.is_empty() {
            return by_pos;
        }
        for (p, b) in fills {
            by_pos.insert(p, Some(b));
        }
    }
}

/// Rail pieces [m]: in each block (blocks are apart, each has its own rails), on each line
/// between rows and at both edges, one rail per stretch of contiguous pairs along `u`,
/// `(k − 1)·pitch_m + pair_m` long.
#[must_use]
pub fn rail_pieces(cells: &[PairCell], pitch_m: f64, pair_m: f64) -> Vec<f64> {
    let mut blocks: BTreeMap<Option<usize>, BTreeSet<(u32, u32)>> = BTreeMap::new();
    for (pos, block) in resolved_blocks(cells) {
        blocks.entry(block).or_default().insert(pos);
    }
    let mut out = Vec::new();
    for cells in blocks.values() {
        let rows: BTreeSet<u32> = cells.iter().map(|&(r, _)| r).collect();
        // Lines: below each row and above it (row r has lines r and r + 1).
        let lines: BTreeSet<u32> = rows.iter().flat_map(|&r| [r, r + 1]).collect();
        for line in lines {
            // Pairs touching the line: in the row below it (line − 1) or above it (line).
            let covered: BTreeSet<u32> = [line.checked_sub(1), Some(line)]
                .into_iter()
                .flatten()
                .flat_map(|row| cells.range((row, 0)..=(row, u32::MAX)).map(|&(_, c)| c))
                .collect();
            let mut stretch: Option<(u32, u32)> = None; // first and last col
            for col in covered {
                stretch = match stretch {
                    Some((first, last)) if last + 1 == col => Some((first, col)),
                    Some(s) => {
                        out.push(rail_length(s, pitch_m, pair_m));
                        Some((col, col))
                    }
                    None => Some((col, col)),
                };
            }
            if let Some(s) = stretch {
                out.push(rail_length(s, pitch_m, pair_m));
            }
        }
    }
    out
}

fn rail_length((first, last): (u32, u32), pitch_m: f64, pair_m: f64) -> f64 {
    f64::from(last - first) * pitch_m + pair_m
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::cutting::{cut, joints};

    /// Pairs of a field drawn as rows from north to south ('#' a pair, '.' none).
    fn field(rows: &[&str]) -> Vec<PairCell> {
        let n = rows.len() as u32;
        rows.iter()
            .enumerate()
            .flat_map(|(i, r)| {
                r.chars()
                    .enumerate()
                    .filter(|(_, ch)| *ch == '#')
                    .map(move |(c, _)| PairCell {
                        row: n - 1 - i as u32,
                        col: c as u32,
                        block: None,
                    })
            })
            .collect()
    }

    /// The six fields of PPE Les Vergers (K2 Base 3.2.119, 07.12.2026), as drawn.
    fn les_vergers() -> Vec<Vec<PairCell>> {
        vec![
            field(&["####"]),
            field(&["###"]),
            field(&["##..", "##.#", "####"]),
            field(&["###"]),
            field(&[".##", "###", "###"]),
            field(&["###"]),
        ]
    }

    #[test]
    fn les_vergers_matches_the_k2_material_list() {
        let fields = les_vergers();
        let pairs: usize = fields.iter().map(Vec::len).sum();
        assert_eq!(pairs, 30, "60 modules");
        let runs: Vec<u32> = fields.iter().flat_map(|f| pair_runs(f)).collect();
        let r = runs.len() as u64;
        let p: u64 = runs.iter().map(|&n| u64::from(n)).sum();
        assert_eq!(p, 30);
        assert_eq!(2 * (p + r), 100, "Dome 6.10 Peak");
        assert_eq!(8 * r, 160, "DomeClamp EC");
        assert_eq!(4 * (p - r), 40, "DomeClamp MC");

        let pieces: Vec<f64> = fields
            .iter()
            .flat_map(|f| rail_pieces(f, 2.46, 2.32))
            .collect();
        let mut mm: Vec<i64> = pieces.iter().map(|l| (l * 1000.0).round() as i64).collect();
        mm.sort_unstable();
        let count = |l: i64| mm.iter().filter(|&&x| x == l).count();
        // K2 cutting list: 1 × 2.32, 3 × 4.78, 9 × 7.24, 4 × 9.70 m.
        assert_eq!(
            (count(2320), count(4780), count(7240), count(9700)),
            (1, 3, 9, 4),
            "{mm:?}"
        );
        assert_eq!(pieces.len(), 17);
        let flat: u64 = pieces.iter().map(|&l| joints(l, 4.8)).sum();
        assert_eq!(flat, 17, "Dome FlatConnector Set");
        let plan = cut("2004278", &pieces, 4.8, 0.01).unwrap();
        assert_eq!(plan.bar_count(), 29, "K2 BasicRail 22; 4.80 m");
    }

    #[test]
    fn a_block_change_splits_runs_and_rails() {
        let mut f = field(&["####", "####"]);
        for c in &mut f {
            c.block = Some(usize::from(c.col >= 2));
        }
        assert_eq!(pair_runs(&f), vec![2, 2, 2, 2]);
        // 3 lines, each split in two rails of 2 pairs.
        let pieces = rail_pieces(&f, 2.46, 2.32);
        assert_eq!(pieces.len(), 6);
        assert!(pieces.iter().all(|&l| (l - 4.78).abs() < 1e-9));
        for c in &mut f {
            c.block = Some(usize::from(c.row >= 1));
        }
        assert_eq!(pair_runs(&f), vec![1, 1, 1, 1, 1, 1, 1, 1]);
        // Each block has its two edge lines: 4 rails of 4 pairs, not 3.
        let pieces = rail_pieces(&f, 2.46, 2.32);
        assert_eq!(pieces.len(), 4);
        assert!(pieces.iter().all(|&l| (l - 9.70).abs() < 1e-9));
        // A cell of unknown block joins its neighbour's.
        f[0].block = None;
        assert_eq!(rail_pieces(&f, 2.46, 2.32).len(), 4);
    }
}
