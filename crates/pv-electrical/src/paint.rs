//! Strings drawn by hand: the modules picked in the 3-D view, in the order they were picked,
//! become one locked string of a tracker. The modules are taken out of the strings that held
//! them before (a string left empty is dropped).

use pv_model::command::keys;
use pv_model::{
    CommandError, InverterId, ModuleRef, ModuleState, Project, PvString, StringId, Wiring,
};

/// The project's wiring with a new locked string on `tracker` of `inverter`, made of the
/// modules `module_ids` (first = plus pole): in that order when `in_pick_order`, else row
/// by row in a snake (a box selection has no order). Unknown ids, inactive modules and
/// repeats are skipped; an empty pick is refused. The result is checked by `SetWiring`.
pub fn paint_string(
    project: &Project,
    inverter: InverterId,
    tracker: u32,
    module_ids: &[u32],
    in_pick_order: bool,
) -> Result<Wiring, CommandError> {
    let mut picked: Vec<ModuleRef> = Vec::new();
    for &id in module_ids {
        let Some(m) = project
            .modules
            .iter()
            .find(|m| m.id.0 == id && m.state == ModuleState::Active)
        else {
            continue;
        };
        let r = ModuleRef {
            array: m.array_id,
            row: m.row,
            col: m.col,
        };
        if !picked.contains(&r) {
            picked.push(r);
        }
    }
    if !in_pick_order {
        snake(&mut picked);
    }
    if picked.is_empty() {
        return Err(CommandError::new(keys::ENTITY_INVALID).with_text("field", "modules"));
    }
    let mut wiring = project.wiring.clone();
    wiring.strings = wiring
        .strings
        .into_iter()
        .filter_map(|s| without(s, &picked))
        .collect();
    wiring.strings.push(PvString {
        id: StringId::new(),
        inverter,
        tracker,
        modules: picked,
        locked: true,
        optimizer: None,
        optimized: Vec::new(),
        optimizer_parallel: None,
    });
    Ok(wiring)
}

/// Row by row (array by array), left to right on even rows and back on odd ones: the
/// shortest cable run through a block of modules.
fn snake(refs: &mut [ModuleRef]) {
    refs.sort_by_key(|r| {
        let col = if r.row % 2 == 0 {
            i64::from(r.col)
        } else {
            -i64::from(r.col)
        };
        (r.array, r.row, col)
    });
}

/// `s` without the modules in `taken` (the optimizer positions follow); `None` when nothing
/// is left of it.
fn without(mut s: PvString, taken: &[ModuleRef]) -> Option<PvString> {
    if !s.modules.iter().any(|m| taken.contains(m)) {
        return Some(s);
    }
    let mut modules = Vec::new();
    let mut optimized = Vec::new();
    for (i, m) in s.modules.iter().enumerate() {
        if taken.contains(m) {
            continue;
        }
        if s.optimized.iter().any(|&k| k as usize == i) {
            optimized.push(modules.len() as u32);
        }
        modules.push(*m);
    }
    if modules.is_empty() {
        return None;
    }
    s.modules = modules;
    s.optimized = optimized;
    if s.optimized.is_empty() {
        s.optimizer = None;
    }
    Some(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pv_model::ArrayId;

    fn r(col: u32) -> ModuleRef {
        thread_local!(static ARRAY: ArrayId = ArrayId::new());
        ModuleRef {
            array: ARRAY.with(|a| *a),
            row: 0,
            col,
        }
    }

    #[test]
    fn taking_modules_keeps_the_optimizer_positions() {
        let s = PvString {
            id: StringId::new(),
            inverter: InverterId::new(),
            tracker: 0,
            modules: vec![r(0), r(1), r(2), r(3)],
            locked: false,
            optimizer: None,
            optimized: vec![1, 3],
            optimizer_parallel: None,
        };
        let left = without(s.clone(), &[r(0), r(2)]).unwrap();
        assert_eq!(left.modules, vec![r(1), r(3)]);
        assert_eq!(left.optimized, vec![0, 1]);
        assert!(without(s, &[r(0), r(1), r(2), r(3)]).is_none());
    }

    #[test]
    fn a_selection_is_wired_in_a_snake() {
        let at = |row, col| ModuleRef { row, ..r(col) };
        let mut refs = vec![at(1, 0), at(0, 1), at(1, 1), at(0, 0)];
        snake(&mut refs);
        assert_eq!(refs, vec![at(0, 0), at(0, 1), at(1, 1), at(1, 0)]);
    }
}
