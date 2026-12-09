//! Reads load curves from sheets dumped as JSON (the front end's cell format) and prints
//! what was understood.
//!
//! `cargo run -p pv-storage --example load_table -- <sheets.json>...`

use pv_storage::table::{read, LoadImportOptions, Sheet};

fn main() {
    for path in std::env::args().skip(1) {
        let text = std::fs::read_to_string(&path).expect("read");
        let sheets: Vec<Sheet> = serde_json::from_str(&text).expect("json");
        match read(&sheets, &path, &LoadImportOptions::default()) {
            Ok(r) => {
                let rep = r.report;
                println!(
                    "{path}: sheet {} layout {:?} column {} ({:?}) unit {:?} from file {} step {} min end {} \
                     {}..{} rows {} skipped {} continued {} dropped {} filled h {} annual {:.0} kWh (other unit {:.0}) peak {:.1} kW",
                    rep.sheet,
                    rep.layout,
                    rep.column,
                    rep.columns.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(),
                    rep.unit,
                    rep.unit_from_file,
                    rep.step_min,
                    rep.end_of_interval,
                    rep.first,
                    rep.last,
                    rep.rows,
                    rep.skipped_rows,
                    rep.continued_rows,
                    rep.dropped_rows,
                    rep.filled_hours,
                    rep.annual_kwh,
                    rep.other_unit_annual_kwh,
                    rep.peak_kw,
                );
            }
            Err(e) => println!("{path}: {e:?}"),
        }
    }
}
