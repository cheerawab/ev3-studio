//! The replay recorder with other inputs than Fish Duel DX's (tests/data/replay_demo.ev3s, made
//! by tools/fish_duel_dx/replay.py): a distance, a motor turned by hand, a brick button, a touch
//! sensor and reflected light. What the program writes down is what it took, and the same
//! program plays the round again from it, without any of the sensors.

mod common;

use common::decode_replay;
use ev3_compiler::{compile, CompileOptions};
use ev3_vm::{BrickButton, RunState, SensorKind, Vm, VmConfig};
use std::path::Path;

#[test]
fn other_inputs_are_recorded_and_replayed() {
    let src = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/replay_demo.ev3s")).unwrap();
    let c = compile(&ev3_lang::parse(&src).unwrap(), &CompileOptions::default()).unwrap();
    let off = |name: &str| c.global(name).unwrap_or_else(|| panic!("no global {name}")).offset;
    let mut vm = Vm::new(&c.bytes, VmConfig::default()).unwrap();
    vm.set_sensor(4, SensorKind::Ultrasonic);
    vm.set_sensor(1, SensorKind::Color);
    vm.set_touch(3, false);
    let num = |vm: &Vm, name: &str| vm.global_f32(off(name));
    let arr = |vm: &Vm, name: &str| vm.array_f32(vm.global_i16(off(name))).unwrap();

    // the inputs follow a fixed script, 20 ms at a time
    let mut moves: Vec<f32> = vec![];
    let mut step = 0u32;
    vm.set_sensor_value(4, 0, 37.0);
    vm.set_sensor_value(1, 0, 12.0);
    while num(&vm, "done") != 1.0 {
        step += 1;
        let t = step as f64 * 0.02;
        assert!(t < 30.0, "the round ends");
        assert!(!matches!(vm.run_until(t), RunState::Error(_)));
        vm.set_button(BrickButton::Enter, (0.5..0.7).contains(&t));
        // the distance wanders, the light jumps
        vm.set_sensor_value(4, 0, (37.0 + 30.0 * (t * 1.3).sin() + 8.0 * (t * 7.1).sin()) as f32);
        vm.set_sensor_value(1, 0, if (4.0..7.0).contains(&t) { 95.0 } else { 12.0 + (t * 3.0).sin().abs() as f32 * 20.0 });
        // the motor is turned in bursts, both ways, once very fast
        let speed = if (2.0..3.5).contains(&t) {
            400.0
        } else if (5.0..5.6).contains(&t) {
            -2500.0
        } else if (8.0..10.0).contains(&t) {
            -150.0 * (t * 9.0).sin()
        } else {
            0.0
        };
        let deg = vm.motor(0).degrees;
        vm.set_motor_position(0, deg + speed * 0.02);
        vm.hold_motor(0, true);
        vm.set_button(BrickButton::Up, (3.0..3.6).contains(&t) || (9.0..9.3).contains(&t));
        // a press of 40 ms between two ticks, and a long one
        vm.set_touch(3, (6.02..6.06).contains(&t) || (10.0..11.0).contains(&t));
        let ticks = num(&vm, "rp_n") as usize;
        if ticks * 5 > moves.len() {
            moves.extend(arr(&vm, "rp_v"));
            assert_eq!(moves.len(), ticks * 5, "every tick was seen");
        }
    }
    assert_eq!(moves.len(), 120 * 5);
    let col = |c: usize| moves.chunks(5).map(|m| m[c]).collect::<Vec<f32>>();
    // every input left its mark
    assert!(col(0).iter().filter(|v| **v != 0.0).count() > 40, "distance {:?}", col(0));
    // 2500 degrees/s backwards = 50 steps of 5 degrees per tick
    assert!(col(1).iter().any(|v| *v <= -45.0) && col(1).iter().any(|v| *v > 0.0) && col(1).iter().all(|v| v.abs() <= 60.0), "motor {:?}", col(1));
    // button up: 0.6 s and 0.3 s (the brick notices a button a little late and holds it a little longer)
    let up = col(2).iter().sum::<f32>();
    assert!((9.0..=14.0).contains(&up), "button up for {up} ticks");
    // touch: the press of 40 ms between two ticks is not lost (one tick), then the long one
    let runs: Vec<usize> = col(3).split(|v| *v == 0.0).filter(|r| !r.is_empty()).map(|r| r.len()).collect();
    assert!(runs.len() == 2 && runs[0] == 1 && (10..=11).contains(&runs[1]), "touch presses {runs:?}");
    // the light jumps by about 70 %: more than the 60 steps a tick can hold, the rest follows
    // in the next tick
    let light = col(4);
    let up = light.iter().position(|v| *v == 60.0).expect("jump up");
    let down = light.iter().position(|v| *v == -60.0).expect("jump down");
    assert!(light[up + 1] > 3.0 && light[down + 1] < -3.0, "light {light:?}");

    // what the program wrote down
    let words: Vec<u32> = arr(&vm, "rp_w").iter().map(|w| *w as u32).collect();
    let used = arr(&vm, "rp_len")[5] as usize;
    let rec = decode_replay(&words[..used]);
    assert_eq!((rec.format, rec.ticks, rec.words), (2, 120, used));
    assert_eq!(rec.kinds, [0, 0, 1, 1, 0]);
    assert_eq!((rec.seed, rec.check), (num(&vm, "rp_seed") as u32, num(&vm, "score").abs() as u32 % 1024));
    assert!(num(&vm, "score") < 0.0, "this round's check number is negative: its sign is dropped");
    assert!(rec.moves == moves, "the decoded moves are the ones taken");
    eprintln!("recording: {used} numbers, per channel {:?}", rec.lens);

    // the same recording as a test case for the web page's decoder (app/tests/replay-full.test.ts);
    // FISH_DX_FIXTURE=1 writes it anew
    let list = |v: &[f32]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",");
    let fixture =
        format!("{{\n\"seed\": {},\n\"check\": {},\n\"kinds\": [0, 0, 1, 1, 0],\n\"words\": [{}],\n\"moves\": [{}]\n}}\n", rec.seed, rec.check, list(&arr(&vm, "rp_w")[..used]), list(&rec.moves));
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/replay_demo.json");
    if std::env::var("FISH_DX_FIXTURE").is_ok() {
        std::fs::write(&path, &fixture).unwrap();
    }
    assert!(std::fs::read_to_string(&path).ok().as_deref() == Some(fixture.as_str()), "tests/data/replay_demo.json is out of date: run this test with FISH_DX_FIXTURE=1");

    // the same program plays it again, with no sensor attached
    let at = ev3_replay::Offsets::NAMES.map(off);
    let at = ev3_replay::Offsets::new(at[0], at[1], at[2], at[3], at[4]);
    let film = ev3_replay::replay(&c.bytes, &at, &rec.moves, 5, rec.seed, 1.0).unwrap();
    assert_eq!((film.ticks(), film.check()), (120, rec.check));
    // other moves or another seed: another round
    let mut other = rec.moves.clone();
    other[5 * 30] += 1.0;
    assert_ne!(ev3_replay::replay(&c.bytes, &at, &other, 5, rec.seed, 1.0).unwrap().check(), rec.check);
    assert_ne!(ev3_replay::replay(&c.bytes, &at, &rec.moves, 5, rec.seed + 1, 1.0).unwrap().check(), rec.check);
    assert!(ev3_replay::replay(&c.bytes, &at, &rec.moves[1..], 5, rec.seed, 1.0).is_err());
}
