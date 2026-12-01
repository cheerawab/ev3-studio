//! End-to-end tests of the example programs: text → IR → .rbf → simulator with scripted
//! inputs (asserting game state and LCD content), and text → IR → .ev3 → validator.

use ev3_compiler::{compile, CompileOptions, Compiled};
use ev3_vm::{BrickButton, RunState, Vm, VmConfig};
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn load(name: &str) -> (ev3_ir::Program, Compiled) {
    let src = std::fs::read_to_string(root().join("examples").join(name)).unwrap();
    let p = ev3_lang::parse(&src).unwrap();
    let c = compile(&p, &CompileOptions::default()).unwrap();
    (p, c)
}

fn vm_for(c: &Compiled) -> Vm {
    let fonts = root().join("reference/fonts");
    let cfg = VmConfig { font_dir: fonts.exists().then_some(fonts), ..Default::default() };
    Vm::new(&c.bytes, cfg).unwrap()
}

fn num(vm: &Vm, c: &Compiled, name: &str) -> f32 {
    vm.global_f32(c.global(name).unwrap_or_else(|| panic!("no global {name}")).offset)
}

fn flag(vm: &Vm, c: &Compiled, name: &str) -> bool {
    vm.global_i8(c.global(name).unwrap().offset) != 0
}

fn run(vm: &mut Vm, t: f64) {
    let st = vm.run_until(t);
    assert!(!matches!(st, RunState::Error(_)), "VM error at {t}: {st:?}");
}

fn texts(vm: &Vm) -> Vec<String> {
    vm.text_log().iter().map(|t| t.text.clone()).collect()
}

fn press_center(vm: &mut Vm, at: f64) {
    run(vm, at);
    vm.set_button(BrickButton::Enter, true);
    run(vm, at + 0.1);
    vm.set_button(BrickButton::Enter, false);
}

fn export_ok(p: &ev3_ir::Program, title: &str) -> ev3_ev3g::Export {
    let ex = ev3_ev3g::export_ev3(p, &ev3_ev3g::ExportOptions { project_title: title.into(), ..Default::default() }).unwrap();
    let r = ev3_ev3g::validate_ev3(&ex.bytes);
    assert!(r.problems.is_empty(), "{title}: {:?}", r.problems);
    ex
}

#[test]
fn hello_screen() {
    let (p, c) = load("hello.ev3s");
    let mut vm = vm_for(&c);
    run(&mut vm, 0.5);
    assert!(texts(&vm).contains(&"Hello, EV3!".to_string()));
    // the frame is on the displayed LCD (corners of the rectangle)
    assert!(vm.lcd().pixel(10, 40) && vm.lcd().pixel(100, 40), "\n{}", vm.lcd().to_ascii());
    assert!(vm.sound_log().iter().any(|s| (s.frequency as i32) == 440), "{:?}", vm.sound_log());
    run(&mut vm, 4.0);
    assert_eq!(vm.state(), RunState::Finished);
    export_ok(&p, "Hello");
}

#[test]
fn motor_and_touch() {
    let (p, c) = load("motor_touch.ev3s");
    let mut vm = vm_for(&c);
    run(&mut vm, 0.5);
    assert!(vm.motor(1).degrees.abs() < 1.0);
    vm.set_touch(1, true);
    run(&mut vm, 1.5);
    let d1 = vm.motor(1).degrees;
    assert!(d1 > 200.0, "motor B should turn while touch is held: {d1}");
    assert!(num(&vm, &c, "deg") > 150.0);
    vm.set_touch(1, false);
    run(&mut vm, 2.5);
    let d2 = vm.motor(1).degrees;
    run(&mut vm, 3.0);
    assert!((vm.motor(1).degrees - d2).abs() < 2.0, "motor stopped after release");
    assert!(texts(&vm).iter().any(|t| t.starts_with("deg ")));
    vm.set_button(BrickButton::Enter, true);
    run(&mut vm, 3.5);
    assert_eq!(vm.state(), RunState::Finished);
    export_ok(&p, "MotorTouch");
}

#[test]
fn dino_game() {
    let (p, c) = load("dino.ev3s");
    // no input: the first cactus hits the dino
    let mut vm = vm_for(&c);
    press_center(&mut vm, 0.3);
    run(&mut vm, 1.0);
    assert!(flag(&vm, &c, "alive"));
    assert!(vm.lcd().pixel(100, 100), "ground line visible");
    run(&mut vm, 6.0);
    assert!(!flag(&vm, &c, "alive"));
    assert_eq!(num(&vm, &c, "score"), 0.0);
    assert!(texts(&vm).contains(&"GAME OVER".to_string()));

    // pressing CENTER makes the dino jump
    let mut vm = vm_for(&c);
    press_center(&mut vm, 0.3);
    run(&mut vm, 0.8);
    vm.set_button(BrickButton::Enter, true);
    run(&mut vm, 1.0);
    vm.set_button(BrickButton::Enter, false);
    assert!(num(&vm, &c, "y") > 10.0, "dino in the air: y={}", num(&vm, &c, "y"));
    export_ok(&p, "Dino");
}

#[test]
fn fishing_game() {
    let (p, c) = load("fishing.ev3s");
    let mut vm = vm_for(&c);
    press_center(&mut vm, 0.3);
    // P1 lowers the hook to the fish's depth (fish starts at y=60 -> depth ~40 -> 120 degrees)
    // and holds the motor and the touch sensor.
    run(&mut vm, 0.5);
    vm.set_motor_position(1, 120.0);
    vm.hold_motor(1, true);
    vm.set_touch(1, true);
    // no flicker: the water line and P1's fishing line are on every displayed frame
    let mut t = 0.6;
    while t < 2.5 {
        run(&mut vm, t);
        assert!(vm.lcd().pixel(100, 22), "water line missing at t={t}\n{}", vm.lcd().to_ascii());
        assert!(vm.lcd().pixel(44, 15), "fishing line missing at t={t}");
        t += 0.013;
    }
    // the fish swims right at 1 px/frame and gets hooked at the hook (x=44)
    let mut hooked_at = None;
    while vm.time() < 8.0 {
        let t = vm.time() + 0.05;
        run(&mut vm, t);
        if num(&vm, &c, "fs") == 1.0 {
            hooked_at = Some(vm.time());
            break;
        }
    }
    let t_hook = hooked_at.expect("fish hooked by P1");
    // a hooked fish pulls the motor: release the hand for 0.5 s
    assert!(num(&vm, &c, "pw1") >= 15.0);
    let before = vm.motor(1).degrees;
    vm.hold_motor(1, false);
    run(&mut vm, t_hook + 0.5);
    let after = vm.motor(1).degrees;
    assert!(after > before + 20.0, "fish pulls the line deeper: {before} -> {after}");
    vm.hold_motor(1, true);
    // reel in to the surface -> P1 scores
    vm.set_motor_position(1, 0.0);
    run(&mut vm, t_hook + 1.0);
    assert_eq!(num(&vm, &c, "sc1"), 1.0);
    assert_eq!(num(&vm, &c, "sc2"), 0.0);
    assert_eq!(num(&vm, &c, "fs"), 0.0, "new fish after landing");
    assert!(vm.sound_log().iter().any(|s| (s.frequency as i32) == 1200));
    // the round ends after 90 s with the result screen
    vm.set_touch(1, false);
    run(&mut vm, 93.0);
    let tx = texts(&vm);
    assert!(tx.contains(&"TIME UP!".to_string()), "{:?}", &tx[tx.len().saturating_sub(10)..]);
    assert!(vm.motor(1).power.abs() < 1.0, "motors stopped at the end");
    let fps = num(&vm, &c, "frames") / 90.0;
    assert!(fps > 10.0 && fps < 30.0, "frame rate {fps}");
    let ex = export_ok(&p, "FishDuel");
    assert!(ex.block_count > 0);
}

#[test]
fn every_example_exports_and_validates() {
    for e in std::fs::read_dir(root().join("examples")).unwrap() {
        let path = e.unwrap().path();
        if path.extension().and_then(|s| s.to_str()) != Some("ev3s") {
            continue;
        }
        let p = ev3_lang::parse(&std::fs::read_to_string(&path).unwrap()).unwrap();
        export_ok(&p, path.file_stem().unwrap().to_str().unwrap());
    }
}
