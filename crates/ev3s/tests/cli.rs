//! Runs the `ev3s` binary end to end on the examples.

use std::path::{Path, PathBuf};
use std::process::Command;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn tmp(name: &str) -> PathBuf {
    let d = root().join("target/ev3s-cli-test");
    std::fs::create_dir_all(&d).unwrap();
    d.join(name)
}

fn ev3s(args: &[&str]) -> (bool, String, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_ev3s")).args(args).current_dir(root()).output().unwrap();
    (o.status.success(), String::from_utf8_lossy(&o.stdout).to_string(), String::from_utf8_lossy(&o.stderr).to_string())
}

#[test]
fn check_fmt_build_disasm() {
    let (ok, out, _) = ev3s(&["check", "examples/fishing.ev3s"]);
    assert!(ok && out.starts_with("OK"), "{out}");
    let bad = tmp("bad.ev3s");
    std::fs::write(&bad, "var a = 0\nscore = a + 1\n").unwrap();
    let (ok, _, err) = ev3s(&["check", bad.to_str().unwrap()]);
    assert!(!ok);
    assert!(err.contains("第 2 行第 1 欄") && err.contains("score"), "{err}");
    let (_, _, err) = ev3s(&["--lang", "en", "check", bad.to_str().unwrap()]);
    assert!(err.contains("2:1: error: Unknown variable 'score'"), "{err}");

    let (ok, out, _) = ev3s(&["fmt", "examples/dino.ev3s"]);
    assert!(ok);
    assert_eq!(out, std::fs::read_to_string(root().join("examples/dino.ev3s")).unwrap());

    let rbf = tmp("hello.rbf");
    let (ok, out, err) = ev3s(&["build", "examples/hello.ev3s", "-o", rbf.to_str().unwrap()]);
    assert!(ok, "{err}");
    assert!(out.contains("bytes"));
    let bytes = std::fs::read(&rbf).unwrap();
    assert_eq!(&bytes[0..4], b"LEGO");
    let (ok, out, _) = ev3s(&["disasm", rbf.to_str().unwrap()]);
    assert!(ok && out.contains("UI_DRAW(TEXT,1,40,50,'Hello, EV3!')"), "{out}");
}

#[test]
fn run_sim_with_inputs_and_png() {
    let png = tmp("motor.png");
    let png_arg = format!("1.0:{}", png.display());
    let (ok, out, err) = ev3s(&[
        "run-sim",
        "examples/motor_touch.ev3s",
        "--until",
        "2",
        "--input",
        "t=0.2 touch1=1",
        "--input",
        "t=1.2 touch1=0",
        "--png",
        &png_arg,
        "--json",
    ]);
    assert!(ok, "{err}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert!(v["globals"]["deg"].as_f64().unwrap() > 100.0, "{out}");
    let p = std::fs::read(&png).unwrap();
    assert_eq!(&p[1..4], b"PNG");
}

#[test]
fn export_import_upload() {
    let ev3 = tmp("fishing.ev3");
    let (ok, out, err) = ev3s(&["export-ev3", "examples/fishing.ev3s", "-o", ev3.to_str().unwrap()]);
    assert!(ok, "{err}");
    assert!(out.contains("validator OK"));
    let (ok, out, err) = ev3s(&["import-ev3", ev3.to_str().unwrap()]);
    assert!(ok, "{err}");
    assert!(out.contains("forever:"), "{out}");

    let (ok, out, err) = ev3s(&["upload", "examples/hello.ev3s", "--project", "Studio", "--mock", "--run"]);
    assert!(ok, "{err}");
    assert!(out.contains("../prjs/Studio/hello.rbf"), "{out}");

    let sd = tmp("sd");
    std::fs::create_dir_all(&sd).unwrap(); // the mounted card folder must exist
    let (ok, _, err) = ev3s(&["upload", "examples/hello.ev3s", "--project", "Studio", "--sd", sd.to_str().unwrap()]);
    assert!(ok, "{err}");
    assert!(sd.join("Studio/hello.rbf").exists());
}
