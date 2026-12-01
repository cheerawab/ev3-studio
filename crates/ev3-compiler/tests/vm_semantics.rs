//! Compiler semantics checked by executing the produced `.rbf` in the simulator.

use ev3_compiler::{compile, CompileOptions, Compiled};
use ev3_vm::{BrickButton, RunState, Vm, VmConfig};

fn build(src: &str) -> Compiled {
    let p = ev3_lang::parse(src).unwrap_or_else(|d| panic!("{d:?}"));
    compile(&p, &CompileOptions::default())
        .unwrap_or_else(|d| panic!("{:?}", d.iter().map(|x| x.render(ev3_ir::Lang::En)).collect::<Vec<_>>()))
}

fn vm(c: &Compiled) -> Vm {
    Vm::new(&c.bytes, VmConfig { run_screen: false, ..Default::default() }).unwrap()
}

fn run_to_end(src: &str) -> (Compiled, Vm) {
    let c = build(src);
    let mut v = vm(&c);
    let st = v.run_until(30.0);
    assert_eq!(st, RunState::Finished, "program did not finish: {st:?}");
    (c, v)
}

fn f(c: &Compiled, v: &Vm, n: &str) -> f32 {
    v.global_f32(c.global(n).unwrap().offset)
}
fn b(c: &Compiled, v: &Vm, n: &str) -> bool {
    v.global_i8(c.global(n).unwrap().offset) != 0
}
fn s(c: &Compiled, v: &Vm, n: &str) -> String {
    v.global_str(c.global(n).unwrap().offset)
}

#[test]
fn arithmetic_and_functions() {
    let (c, v) = run_to_end(
        "var a = 0\nvar b2 = 0\nvar m = 0\nvar r = 0\nvar t = 0\n\
         a = (1 + 2) * 4 - 10 / 4\nb2 = 7 % 3\nm = min(3, -2) + max(4, 9)\n\
         r = abs(-2.5) + sqrt(16) + floor(1.7) + ceil(1.2) + round(2.6)\nt = sin(30) + 2 ** 3\n",
    );
    assert_eq!(f(&c, &v, "a"), 9.5);
    assert_eq!(f(&c, &v, "b2"), 1.0);
    assert_eq!(f(&c, &v, "m"), 7.0);
    assert_eq!(f(&c, &v, "r"), 2.5 + 4.0 + 1.0 + 2.0 + 3.0);
    assert!((f(&c, &v, "t") - 8.5).abs() < 1e-4, "sin in degrees: {}", f(&c, &v, "t"));
}

#[test]
fn runtime_values_not_constants() {
    // same as above but through variables, so nothing is folded at compile time
    let (c, v) = run_to_end("var x = 3\nvar y = 4\nvar z = 0\nvar w = 0\nz = sqrt(x * x + y * y)\nw = -x % 2\n");
    assert_eq!(f(&c, &v, "z"), 5.0);
    assert_eq!(f(&c, &v, "w"), -1.0, "fmod keeps the sign of the left side");
}

#[test]
fn control_flow() {
    let (c, v) = run_to_end(
        "var n = 0\nvar k = 0\nvar w = 0\nvar u = 0\n\
         repeat 5:\n    n = n + 1\n\
         repeat n * 2:\n    k = k + 1\n\
         while w < 3:\n    w = w + 1\n\
         repeat until u >= 4:\n    u = u + 2\n\
         forever:\n    if n > 7:\n        break\n    elif n == 6:\n        n = n + 2\n    else:\n        n = n + 1\n",
    );
    assert_eq!(f(&c, &v, "k"), 10.0);
    assert_eq!(f(&c, &v, "w"), 3.0);
    assert_eq!(f(&c, &v, "u"), 4.0);
    assert_eq!(f(&c, &v, "n"), 8.0);
}

#[test]
fn booleans_and_text() {
    let (c, v) = run_to_end(
        "var p = False\nvar q = False\nvar t = \"\"\nvar u = \"\"\nvar e = False\n\
         p = 3 > 2 and not (1 == 2)\nq = p == False or 2 <= 1\n\
         t = \"Score: \" + 12 + \" / \" + 2.5\nu = \"x\" + 1 / 3\ne = t != \"a\"\n",
    );
    assert!(b(&c, &v, "p"));
    assert!(!b(&c, &v, "q"));
    assert_eq!(s(&c, &v, "t"), "Score: 12 / 2.5");
    assert_eq!(s(&c, &v, "u"), "x0.3333");
    assert!(b(&c, &v, "e"));
}

#[test]
fn long_text_is_cut_not_overflowed() {
    let src = format!(
        "var t = \"{}\"\nvar n = 7\nt = t + t + t\n",
        "abcdefghij".repeat(6) // 60 bytes
    );
    let (c, v) = run_to_end(&src);
    let t = s(&c, &v, "t");
    assert_eq!(t.len(), 63);
    assert_eq!(f(&c, &v, "n"), 7.0, "the variable after the text buffer is intact");
}

#[test]
fn arrays() {
    let (c, v) = run_to_end("var xs = [1, 2, 3]\nvar n = 0\nvar s = 0\nxs[1] = 20\nxs.append(4)\nn = len(xs)\nrepeat n:\n    s = s + xs[n - 1]\n    n = n - 1\n");
    assert_eq!(f(&c, &v, "s"), 1.0 + 20.0 + 3.0 + 4.0);
}

#[test]
fn user_blocks_with_parameters() {
    let (c, v) = run_to_end(
        "var total = 0\nvar msg = \"\"\n\
         def add(a, b):\n    total = total + a * b\n\n\
         def label(t: text, on: bool):\n    if on:\n        msg = t + \"!\"\n\n\
         add(2, 3)\nadd(total, 2)\nlabel(\"hi\", True)\n",
    );
    assert_eq!(f(&c, &v, "total"), 6.0 + 12.0);
    assert_eq!(s(&c, &v, "msg"), "hi!");
}

#[test]
fn threads_run_in_parallel() {
    let c = build("var a = 0\nvar b = 0\n\nthread:\n    repeat 10:\n        b = b + 1\n        wait 0.1\n\nrepeat 10:\n    a = a + 1\n    wait 0.1\n");
    let mut v = vm(&c);
    v.run_until(0.55);
    let (a, b) = (f(&c, &v, "a"), f(&c, &v, "b"));
    assert!((5.0..=6.0).contains(&a) && (5.0..=6.0).contains(&b), "a={a} b={b}");
    assert_eq!(v.run_until(5.0), RunState::Finished);
    assert_eq!(f(&c, &v, "a") + f(&c, &v, "b"), 20.0);
}

#[test]
fn waits_and_timers() {
    let c = build("var t = 0\ntimer(1).reset()\nwait 1.5\nt = timer(1)\n");
    let mut v = vm(&c);
    assert_eq!(v.run_until(3.0), RunState::Finished);
    let t = f(&c, &v, "t");
    assert!((1.49..1.52).contains(&t), "{t}"); // TIMER_WAIT counts ms, the timer reads µs
}

#[test]
fn buttons_and_wait_until() {
    let c = build("var id = 0\nwait until button.center\nid = button.id\n");
    let mut v = vm(&c);
    v.run_until(1.0);
    assert_eq!(v.state(), RunState::Running);
    v.set_button(BrickButton::Enter, true);
    v.run_until(1.1);
    assert_eq!(v.state(), RunState::Finished);
    assert_eq!(f(&c, &v, "id"), 2.0);
}

#[test]
fn motors() {
    let c = build("var d = 0\nmotor.B.on_for_degrees(50, 360)\nd = motor.B.degrees\nmotor.C.on_for_rotations(-50, 1)\ntank.AD.on_for_seconds(30, 60, 1)\n");
    let mut v = vm(&c);
    assert_eq!(v.run_until(10.0), RunState::Finished);
    let d = f(&c, &v, "d");
    assert!((d - 360.0).abs() < 25.0, "degrees after on_for_degrees: {d}");
    assert!((v.motor(2).degrees + 360.0).abs() < 25.0, "C reversed: {}", v.motor(2).degrees);
    // tank 30/60 for 1 s: D turns about twice as far as A
    let (a, dd) = (v.motor(0).degrees, v.motor(3).degrees);
    assert!(a > 50.0 && (dd / a - 2.0).abs() < 0.3, "A={a} D={dd}");
}

#[test]
fn sensors() {
    let c = build("var r = 0\nvar g = 0\nvar g2 = 0\nwait until touch(1).pressed\nr = color(3).reflected\ng = gyro(2).angle\ngyro(2).reset()\ng2 = gyro(2).angle\n");
    let mut v = vm(&c);
    v.set_sensor(3, ev3_vm::SensorKind::Color);
    v.set_sensor_value(3, 0, 42.0);
    v.set_sensor(2, ev3_vm::SensorKind::Gyro);
    v.set_sensor_value(2, 0, 90.0);
    v.run_until(0.5);
    v.set_touch(1, true);
    assert_eq!(v.run_until(2.0), RunState::Finished);
    assert_eq!(f(&c, &v, "r"), 42.0);
    assert_eq!(f(&c, &v, "g"), 90.0);
    assert_eq!(f(&c, &v, "g2"), 0.0, "gyro reset");
}

#[test]
fn display_and_sound() {
    let c = build("screen.clear()\nscreen.rect(10, 10, 20, 10, fill=True)\nscreen.text(42, 0, 100)\nsound.tone(440, 0.2)\nlight.red()\nwait 0.5\n");
    let mut v = vm(&c);
    v.run_until(0.4);
    assert!(v.lcd().pixel(15, 15));
    assert!(v.text_log().iter().any(|t| t.text == "42"));
    assert_eq!(v.sound_log()[0].frequency as i32, 440);
    assert_ne!(v.led(), 0);
}

#[test]
fn no_half_drawn_frames_reach_the_lcd() {
    // clear + redraw every frame: the displayed LCD always contains the box
    let c = build("var x = 0\nforever:\n    screen.clear()\n    screen.rect(80, 50, 20, 20, fill=True)\n    x = x + 1\n");
    let mut v = vm(&c);
    let mut t = 0.15;
    while t < 2.0 {
        v.run_until(t);
        assert!(v.lcd().pixel(90, 60), "box missing on the LCD at t={t}");
        t += 0.007;
    }
}

#[test]
fn stop_ends_program() {
    let (c, v) = run_to_end("var x = 0\nthread:\n    forever:\n        x = x + 1\n\nwait 0.2\nstop\n");
    assert!(f(&c, &v, "x") > 10.0);
    assert!(v.time() < 0.3);
}
