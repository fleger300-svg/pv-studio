//! Diagnostic: the surface altitude of a downloaded swissSURFACE3D tile at LV95 points.
//! `cargo run -p pv-survey --example survey_point -- tile.tif E N [E N ...]`

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let b = std::fs::read(&args[1]).expect("read");
    let cog = pv_survey::Cog::parse(&b).expect("parse");
    println!(
        "{} x {} px {} m, NW {} {}, nodata {:?}",
        cog.width, cog.height, cog.pixel_x, cog.west, cog.north, cog.nodata
    );
    for p in args[2..].chunks(2) {
        let (e, n): (f64, f64) = (p[0].parse().unwrap(), p[1].parse().unwrap());
        let mut g = pv_survey::Grid::new(e - 0.25, n - 0.25, e + 0.25, n + 0.25, 0.5);
        for t in cog.tiles_in(e - 0.25, n - 0.25, e + 0.25, n + 0.25) {
            let (s, x) = cog.tile_range(t);
            let v = cog.decode_tile(&b[s as usize..x as usize]).expect("tile");
            cog.paint(t, &v, &mut g);
        }
        println!("{e} {n}: {}", g.alt[0]);
    }
}
