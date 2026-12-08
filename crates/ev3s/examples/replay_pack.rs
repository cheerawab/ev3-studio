//! Puts a program that can replay its rounds (see tools/fish_duel_dx/replay.ev3s.in) where the
//! replay web page finds it: `<dir>/<program number>.rbf` and `.json` (where its replay
//! variables are).
//!
//! cargo run -q -p ev3s --example replay_pack -- examples/fish_duel_dx.ev3s site/replay/programs

use ev3_compiler::{compile, CompileOptions};
use std::path::Path;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (src_path, dir) = (Path::new(&a[1]), Path::new(&a[2]));
    let src = std::fs::read_to_string(src_path).unwrap();
    let c = compile(&ev3_lang::parse(&src).expect("syntax"), &CompileOptions::default()).expect("compile");
    let number: u32 = src.lines().find_map(|l| l.strip_prefix("var rp_prog = ")).expect("var rp_prog").trim().parse().unwrap();
    let offsets: Vec<String> = ev3_replay::Offsets::NAMES.iter().map(|n| format!("\"{n}\": {}", c.global(n).unwrap_or_else(|| panic!("no global {n}")).offset)).collect();
    let name = src_path.file_stem().unwrap().to_string_lossy();
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(dir.join(format!("{number}.rbf")), &c.bytes).unwrap();
    std::fs::write(dir.join(format!("{number}.json")), format!("{{\"program\": {number}, \"name\": \"{name}\", \"offsets\": {{{}}}}}\n", offsets.join(", "))).unwrap();
    println!("wrote {}/{number}.rbf ({} bytes) and {number}.json", dir.display(), c.bytes.len());
}
