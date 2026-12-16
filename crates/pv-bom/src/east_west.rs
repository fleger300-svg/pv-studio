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

/// Rail pieces [m] of a system clipped to a trapezoidal sheet (K2 D-Dome 6.10 Classic LS on
/// BasicRail, K2 Base report STEP Orbe, 16.12.2026: 248 rails for 252 pairs): each row of a
/// block carries its own two rails, one per stretch of contiguous pairs along `u`, the two
/// rails of a stretch one after the other.
#[must_use]
pub fn row_rail_pieces(cells: &[PairCell], pitch_m: f64, pair_m: f64) -> Vec<f64> {
    let mut blocks: BTreeMap<Option<usize>, BTreeSet<(u32, u32)>> = BTreeMap::new();
    for (pos, block) in resolved_blocks(cells) {
        blocks.entry(block).or_default().insert(pos);
    }
    let mut out = Vec::new();
    for cells in blocks.values() {
        let mut stretch: Option<(u32, u32, u32)> = None; // row, first and last col
        let close = |s: (u32, u32, u32), out: &mut Vec<f64>| {
            let l = rail_length((s.1, s.2), pitch_m, pair_m);
            out.extend([l, l]);
        };
        for &(row, col) in cells {
            stretch = match stretch {
                Some((r, first, last)) if r == row && last + 1 == col => Some((r, first, col)),
                Some(s) => {
                    close(s, &mut out);
                    Some((row, col, col))
                }
                None => Some((row, col, col)),
            };
        }
        if let Some(s) = stretch {
            close(s, &mut out);
        }
    }
    out
}

/// Clips on the crests under rails crossing them (K2 BasicClip, report STEP Orbe): a rail of
/// length `l` spans `⌊l / crest_m⌋` crests; it is clipped on its first and last crest and on
/// every `every`-th crest between, the grid shifted by one crest on every second rail (K2
/// staggers the two rails of a row). The clip at each rail joint is counted apart.
#[must_use]
pub fn crest_clips(rails: &[f64], crest_m: f64, every: u32) -> u32 {
    if crest_m <= 0.0 || every == 0 {
        return 0;
    }
    rails
        .iter()
        .enumerate()
        .map(|(i, &l)| {
            // Crests under the rail (a hair of tolerance for the millimetre rounding).
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let m = ((l / crest_m + 1e-6).floor() as u32).max(1);
            let phase = if i % 2 == 0 { 0 } else { every - 1 };
            let last = m - 1;
            let grid = (0..=last).filter(|&c| c % every == phase % every).count();
            let ends = [0, last]
                .into_iter()
                .collect::<BTreeSet<_>>()
                .into_iter()
                .filter(|&c| c % every != phase % every)
                .count();
            u32::try_from(grid + ends).unwrap_or(u32::MAX)
        })
        .sum()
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

    /// K2 Base report STEP Orbe (16.12.2026), zone 1: D-Dome 6.10 Classic LS on BasicRail 22
    /// fixed by BasicClips to a trapezoidal sheet (crests 207 mm apart), 504 LR7-60 modules in
    /// 28 blocks of 2 × 3 pairs, 2 of 3 × 3, 30 of 2 × 1, 1 of 3 × 1 and 1 of 1 × 3 (pairs
    /// along `u` × rows). Article list: 248 BasicLocks, 242 FlatConnectors, 2131 BasicClips
    /// (1889 drawn on the crests + one per joint).
    #[test]
    fn step_orbe_matches_the_k2_material_list() {
        let block = |cols: usize, rows: usize| {
            let r = "#".repeat(cols);
            field(&vec![r.as_str(); rows])
        };
        let mut blocks = Vec::new();
        blocks.extend(std::iter::repeat_with(|| block(2, 3)).take(28));
        blocks.extend(std::iter::repeat_with(|| block(3, 3)).take(2));
        blocks.extend(std::iter::repeat_with(|| block(2, 1)).take(30));
        blocks.push(block(3, 1));
        blocks.push(block(1, 3));
        let pairs: usize = blocks.iter().map(Vec::len).sum();
        assert_eq!(pairs * 2, 504);
        let rails: Vec<f64> = blocks
            .iter()
            .flat_map(|f| row_rail_pieces(f, 2.615, 2.568))
            .map(|l| (l * 1000.0).round() / 1000.0)
            .collect();
        assert_eq!(rails.len(), 248, "K2 BasicRail BasicLock 22 Set");
        let mut mm: Vec<i64> = rails.iter().map(|l| (l * 1000.0).round() as i64).collect();
        mm.sort_unstable();
        mm.dedup();
        // K2 cutting list: 2.568, 5.183 and 7.798 m.
        assert_eq!(mm, vec![2568, 5183, 7798]);
        let flat: u64 = rails.iter().map(|&l| joints(l, 4.8)).sum();
        assert_eq!(flat, 242, "Dome FlatConnector Set");
        let on_crests: u32 = blocks
            .iter()
            .map(|f| crest_clips(&row_rail_pieces(f, 2.615, 2.568), 0.207, 4))
            .sum();
        // The plans draw 1889: 8 more where a rail happens to span one more crest.
        assert_eq!(on_crests, 1881);
        let clips = u64::from(on_crests) + flat;
        assert!((2131 - clips) * 100 < 2131, "{clips} BasicClips, K2 2131");
    }

    #[test]
    fn crest_clips_follow_the_orbe_plans() {
        // 25 crests: 7 on the first rail (0, 4, …, 24), 8 on the second (0, 3, 7, …, 23, 24).
        assert_eq!(crest_clips(&[5.183], 0.207, 4), 7);
        assert_eq!(crest_clips(&[5.183, 5.183], 0.207, 4), 15);
        // 12 crests: 0, 4, 8, 11 and 0, 3, 7, 11.
        assert_eq!(crest_clips(&[2.568, 2.568], 0.207, 4), 8);
        // 37 crests: 10 and 11.
        assert_eq!(crest_clips(&[7.798, 7.798], 0.207, 4), 21);
        assert_eq!(crest_clips(&[5.183], 0.0, 4), 0);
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
