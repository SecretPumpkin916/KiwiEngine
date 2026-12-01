//! Print the diagnostics for one `.kiwi` file, without building anything.
//!
//! ```text
//! cargo run -p kiwi-script --example v3check -- path/to/level.kiwi
//! ```
//!
//! Useful when working on the parser: it is the shortest path from "I changed the
//! grammar" to "here is what a broken file says now", with no backend in the way.

fn main() {
    let path = std::env::args().nth(1).expect("usage: v3check FILE");
    let src = std::fs::read_to_string(&path).expect("read the file");
    let (file, diags) = kiwi_script::parse_file_v3(&path, &src);
    for d in &diags {
        println!("{d}");
    }
    println!("---");
    println!(
        "{} items, {} spawns, {} structs, {} rules",
        file.items.len(),
        file.spawns().count(),
        file.structs().count(),
        file.fns().filter(|f| f.rule_name().is_some()).count()
    );
}
