//! Golden tests: our encoder (via the `.lms` assembler) must produce byte-identical images to
//! LEGO's `assembler.jar`.
//!
//! * `tests/golden/*.lms` are our own sources; the `.rbf` next to them were produced by
//!   `tools/make_golden.sh` (LEGO assembler) and are committed.
//! * LEGO's firmware apps in `reference/lms2012/apps-lms` (not committed) are assembled with the
//!   jar at test time when Java and the reference folder exist; otherwise that test is skipped.

use ev3_bytecode::disasm::disassemble;
use ev3_bytecode::lms::assemble;
use ev3_bytecode::StrPrefix;
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn first_diff(a: &[u8], b: &[u8]) -> String {
    let i = a.iter().zip(b).position(|(x, y)| x != y).unwrap_or(a.len().min(b.len()));
    format!(
        "lengths ours={} lego={}, first difference at 0x{:X}: ours={:02X?} lego={:02X?}",
        a.len(),
        b.len(),
        i,
        &a[i..(i + 8).min(a.len())],
        &b[i..(i + 8).min(b.len())]
    )
}

#[test]
fn our_golden_sources_match_lego_assembler() {
    let dir = root().join("tests/golden");
    let mut n = 0;
    for e in std::fs::read_dir(&dir).unwrap() {
        let p = e.unwrap().path();
        if p.extension().and_then(|s| s.to_str()) != Some("lms") {
            continue;
        }
        let rbf = p.with_extension("rbf");
        let expected = std::fs::read(&rbf).unwrap_or_else(|_| panic!("missing {}", rbf.display()));
        let src = std::fs::read_to_string(&p).unwrap();
        let img = assemble(&src, StrPrefix::Old).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
        let ours = img.to_bytes();
        assert!(ours == expected, "{}: {}", p.display(), first_diff(&ours, &expected));
        // the disassembler understands every instruction
        let listing = disassemble(&ours).unwrap();
        assert!(!listing.contains("unknown"), "{}:\n{listing}", p.display());
        n += 1;
    }
    assert!(n >= 3, "expected golden sources in {}", dir.display());
}

fn java() -> Option<PathBuf> {
    let candidates = [std::env::var("JAVA").ok(), Some("/opt/homebrew/opt/openjdk/bin/java".into()), Some("java".into())];
    for c in candidates.into_iter().flatten() {
        if std::process::Command::new(&c).arg("-version").output().map(|o| o.status.success()).unwrap_or(false) {
            return Some(PathBuf::from(c));
        }
    }
    None
}

#[test]
fn lego_firmware_apps_match_lego_assembler() {
    let r = root();
    let apps = r.join("reference/lms2012/apps-lms");
    let asm_dir = r.join("reference/lms2012/lmsasm");
    let Some(java) = java() else {
        eprintln!("skipped: no java");
        return;
    };
    if !apps.exists() || !asm_dir.join("assembler.jar").exists() {
        eprintln!("skipped: reference/ not present");
        return;
    }
    let work = r.join("target/lmsasm-apps");
    std::fs::create_dir_all(&work).unwrap();
    for f in ["assembler.jar", "assembler.logo", "fileread.logo", "startup.logo"] {
        std::fs::copy(asm_dir.join(f), work.join(f)).unwrap();
    }
    for f in ["bytecodes.h", "bytecodes.c"] {
        std::fs::copy(r.join("reference/lms2012/vm-source").join(f), work.join(f)).unwrap();
    }
    let mut checked = 0;
    for app in ["Motor Control", "Port View", "IR Control", "Demo", "Brick Program"] {
        let src_path = apps.join(app).join(format!("{app}.lms"));
        let Ok(src) = std::fs::read_to_string(&src_path).or_else(|_| {
            std::fs::read(&src_path).map(|b| b.iter().map(|&c| c as char).collect::<String>())
        }) else {
            continue;
        };
        let name = app.replace(' ', "_");
        std::fs::write(work.join(format!("{name}.lms")), std::fs::read(&src_path).unwrap()).unwrap();
        let out = std::process::Command::new(&java).arg("-jar").arg("assembler.jar").arg(&name).current_dir(&work).output().unwrap();
        assert!(out.status.success(), "assembler.jar failed for {app}");
        let lego = std::fs::read(work.join(format!("{name}.rbf"))).unwrap();
        let ours = assemble(&src, StrPrefix::Old).unwrap_or_else(|e| panic!("{app}: {e}")).to_bytes();
        assert!(ours == lego, "{app}: {}", first_diff(&ours, &lego));
        let listing = disassemble(&ours).unwrap();
        assert!(!listing.contains("unknown"), "{app}: disassembler hit unknown bytes");
        checked += 1;
    }
    eprintln!("checked {checked} LEGO apps");
}
