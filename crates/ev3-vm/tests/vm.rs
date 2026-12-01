//! Integration tests: `.lms` programs assembled with ev3-bytecode and executed by the VM.
#![allow(clippy::approx_constant)] // 3.14 / 3.14159 are firmware test values, not PI

use ev3_bytecode::lms::assemble;
use ev3_bytecode::{Image, Object, ObjectKind, StrPrefix};
use ev3_vm::{BrickButton, RunState, SensorKind, SoundEventKind, Vm, VmConfig};
use std::path::PathBuf;

fn rbf(src: &str) -> Vec<u8> {
    assemble(src, StrPrefix::Lcs).unwrap_or_else(|e| panic!("{e}")).to_bytes()
}

fn vm_cfg(src: &str, cfg: VmConfig) -> Vm {
    Vm::new(&rbf(src), cfg).unwrap()
}

fn vm(src: &str) -> Vm {
    vm_cfg(src, VmConfig::default())
}

fn run(src: &str) -> Vm {
    let mut v = vm(src);
    let st = v.run_until(10.0);
    assert_eq!(st, RunState::Finished, "program did not finish");
    v
}

fn approx(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-4
}

#[test]
fn arithmetic_and_conversions() {
    let v = run(r"
DATAF  A
DATAF  B
DATAF  C
DATAF  D
DATA32 I
DATA32 J
DATA32 K
DATA16 H
DATA16 H2
DATA8  X
DATA8  Y
DATA8  Z
DATA8  W
DATA8  V
DATA8  U
vmthread MAIN
{
  MOVEF_F(1.5F,A)
  ADDF(A,2.25F,A)
  MULF(A,2F,B)
  MOVEF_8(B,X)
  MOVEF_8(300F,Y)
  MOVEF_8(-300F,Z)
  MOVEF_32(-2.9F,I)
  MOVE8_F(-128,C)
  MOVEF_8(C,W)
  DIV32(7,0,J)
  DIV32(-7,2,K)
  SUB16(5,7,H)
  MOVE16_8(1000,V)
  MUL8(-1,40,U)
  MOVE32_16(100000,H2)
  MATH(ROUND,-2.5F,D)
}
");
    assert_eq!(v.global_f32(0), 3.75);
    assert_eq!(v.global_f32(4), 7.5);
    assert!(v.global_f32(8).is_nan(), "MOVE8_F(-128) is DATAF NaN");
    assert_eq!(v.global_f32(12), -3.0);
    assert_eq!(v.global_i32(16), -2, "MOVEF_32 truncates");
    assert_eq!(v.global_i32(20), i32::MAX, "DIV32 by zero");
    assert_eq!(v.global_i32(24), -3);
    assert_eq!(v.global_i16(28), -2);
    assert_eq!(v.global_i16(30), 32767, "MOVE32_16 clamps");
    assert_eq!(v.global_i8(32), 7);
    assert_eq!(v.global_i8(33), 127);
    assert_eq!(v.global_i8(34), -127);
    assert_eq!(v.global_i8(35), -128, "NaN -> DATA8_NAN");
    assert_eq!(v.global_i8(36), 127);
    assert_eq!(v.global_i8(37), -40);
}

#[test]
fn math_and_random() {
    let v = run(r"
DATAF A
DATAF B
DATAF C
DATAF D
DATAF E
DATAF F
DATAF G
DATA16 R
DATA16 R2
vmthread MAIN
{
  MATH(SQRT,16F,A)
  MATH(MOD,7.5F,2F,B)
  MATH(SIN,30F,C)
  MATH(TRUNC,3.14159F,2,D)
  MATH(FLOOR,-1.5F,E)
  MATH(POW,2F,10F,F)
  MATH(ATAN,1F,G)
  RANDOM(0,10,R)
  RANDOM(0,100,R2)
}
");
    assert_eq!(v.global_f32(0), 4.0);
    assert_eq!(v.global_f32(4), 1.5);
    assert!((v.global_f32(8) - 0.5).abs() < 1e-5, "SIN works in degrees");
    assert!(approx(v.global_f32(12), 3.14));
    assert_eq!(v.global_f32(16), -2.0);
    assert_eq!(v.global_f32(20), 1024.0);
    assert!((v.global_f32(24) - 45.0).abs() < 1e-3);
    // glibc rand() after srand(1): 1804289383 -> (DATA16) 17767 -> (17767*10+16383)/32767 = 5
    assert_eq!(v.global_i16(28), 5);
    let r2 = v.global_i16(30);
    assert!((0..=100).contains(&r2));
}

#[test]
fn jumps_and_loops() {
    let v = run(r"
DATA32 S
DATA32 I
DATA8  F
DATA8  G
vmthread MAIN
{
  MOVE32_32(0,S)
  MOVE32_32(1,I)
Loop:
  ADD32(S,I,S)
  ADD32(I,1,I)
  JR_LTEQ32(I,100,Loop)
  CP_GT32(S,5000,F)
  JR_FALSE(F,Skip)
  MOVE8_8(1,G)
Skip:
}
");
    assert_eq!(v.global_i32(0), 5050);
    assert_eq!(v.global_i8(8), 1);
    assert_eq!(v.global_i8(9), 1);
}

#[test]
fn subcall_parameters() {
    let v = run(r"
DATAF R
DATAF N
DATAS Out 16
DATAS Out2 16
vmthread MAIN
{
  MOVEF_F(1F,N)
  CALL(WORK,3F,R,N,'hello',Out)
  CALL(WORK,2F,R,N,'a very long text',Out2)
}
subcall WORK
{
  IN_F  X
  OUT_F Y
  IO_F  Z
  IN_S  T 8
  OUT_S U 8
  MULF(X,X,Y)
  ADDF(Z,10F,Z)
  STRINGS(DUPLICATE,T,U)
}
");
    assert_eq!(v.global_f32(0), 4.0);
    assert_eq!(v.global_f32(4), 21.0);
    assert_eq!(v.global_str(8), "hello");
    assert_eq!(v.global_str(24), "a very ", "IN_S 8 keeps 7 characters");
}

#[test]
fn threads_interleave_with_timers_and_object_wait() {
    let src = r"
ARRAY8 Log 8
DATA8  Idx
vmthread MAIN
{
  DATA32 T
  OBJECT_START(OTHER)
  TIMER_WAIT(100,T)
  TIMER_READY(T)
  WRITE8(1,Idx,Log)
  ADD8(Idx,1,Idx)
  TIMER_WAIT(100,T)
  TIMER_READY(T)
  WRITE8(1,Idx,Log)
  ADD8(Idx,1,Idx)
  OBJECT_WAIT(OTHER)
  WRITE8(4,Idx,Log)
  ADD8(Idx,1,Idx)
}
vmthread OTHER
{
  DATA32 T2
  TIMER_WAIT(150,T2)
  TIMER_READY(T2)
  WRITE8(2,Idx,Log)
  ADD8(Idx,1,Idx)
  TIMER_WAIT(200,T2)
  TIMER_READY(T2)
  WRITE8(3,Idx,Log)
  ADD8(Idx,1,Idx)
}
";
    let v = run(src);
    assert_eq!(&v.globals()[0..6], &[1, 2, 1, 3, 4, 0]);
    assert_eq!(v.global_i8(8), 5);
    assert!(v.time() > 0.35 && v.time() < 0.352, "time {}", v.time());
    // waiting threads do not burn instructions: the clock jumps
    assert!(v.instructions() < 200, "instructions {}", v.instructions());
}

#[test]
fn arrays() {
    let mut v = vm(r"
HANDLE A
DATA32 N
DATAF  V
DATAF  W
DATA32 M
vmthread MAIN
{
  ARRAY(CREATEF,3,A)
  ARRAY_WRITE(A,0,1.5F)
  ARRAY_WRITE(A,5,2.5F)
  ARRAY(SIZE,A,N)
  ARRAY_READ(A,5,V)
  ARRAY_READ(A,1,W)
  ARRAY(RESIZE,A,2)
  ARRAY(FILL,A,7F)
  ARRAY(SIZE,A,M)
  ARRAY_READ(A,2,V)
}
");
    let st = v.run_until(1.0);
    assert_eq!(v.global_i16(0), 1, "first array handle is 1 (0 = program memory)");
    assert_eq!(v.global_i32(4), 6, "ARRAY_WRITE grows the array");
    assert_eq!(v.global_f32(8), 2.5);
    assert_eq!(v.global_f32(12), 0.0);
    assert_eq!(v.global_i32(16), 2);
    assert_eq!(v.array_f32(1), Some(vec![7.0, 7.0]));
    match st {
        RunState::Error(m) => assert!(m.contains("ARRAY_READ"), "{m}"),
        other => panic!("out-of-range ARRAY_READ must stop the program, got {other:?}"),
    }
}

#[test]
fn strings_and_value_to_string() {
    let v = run(r"
DATAS S1 16
DATAS S2 16
DATAS S3 16
DATAS S4 16
DATAS S5 16
DATAS S6 32
DATA16 L
DATA8  Eq
DATAF  F
vmthread MAIN
{
  STRINGS(VALUE_TO_STRING,12F,-12,4,S1)
  STRINGS(VALUE_TO_STRING,3.14159F,-12,4,S2)
  STRINGS(VALUE_TO_STRING,-5.5F,-12,4,S3)
  MATH(SQRT,-1F,F)
  STRINGS(VALUE_TO_STRING,F,-12,4,S4)
  STRINGS(NUMBER_TO_STRING,42,5,S5)
  STRINGS(ADD,S2,' cm',S6)
  STRINGS(GET_SIZE,S6,L)
  STRINGS(COMPARE,S1,'12',Eq)
  STRINGS(STRING_TO_VALUE,'2,5',F)
}
");
    assert_eq!(v.global_str(0), "12");
    assert_eq!(v.global_str(16), "3.1416");
    assert_eq!(v.global_str(32), "-5.5");
    assert_eq!(v.global_str(48), "----        ");
    assert_eq!(v.global_str(64), "00042");
    assert_eq!(v.global_str(80), "3.1416 cm");
    assert_eq!(v.global_i16(112), 9);
    assert_eq!(v.global_i8(114), 1);
    assert_eq!(v.global_f32(116), 2.5);
}

#[test]
fn lcd_primitives() {
    let src = |body: &str| format!("vmthread MAIN\n{{\n  UI_DRAW(CLEAN)\n{body}\n  UI_DRAW(UPDATE)\n}}\n");
    let count = |body: &str| run(&src(body)).lcd().count_on();
    assert_eq!(count("  UI_DRAW(FILLRECT,1,10,10,20,10)"), 200);
    assert_eq!(count("  UI_DRAW(RECT,1,10,10,20,10)"), 56);
    assert_eq!(count("  UI_DRAW(LINE,1,0,0,20,10)"), 21);
    assert_eq!(count("  UI_DRAW(PIXEL,1,177,127)\n  UI_DRAW(PIXEL,1,178,0)"), 1);
    let v = run(&src("  UI_DRAW(FILLRECT,1,0,0,20,10)\n  UI_DRAW(INVERSERECT,10,0,20,10)"));
    assert_eq!(v.lcd().count_on(), 200);
    assert!(v.lcd().pixel(5, 5) && !v.lcd().pixel(15, 5) && v.lcd().pixel(25, 5));
    assert_eq!(count("  UI_DRAW(DOTLINE,1,0,5,19,5,2,2)"), 10);
    let v = run(&src("  UI_DRAW(CIRCLE,1,50,50,10)"));
    let l = v.lcd();
    for (x, y) in [(60, 50), (40, 50), (50, 60), (50, 40)] {
        assert!(l.pixel(x, y), "circle point {x},{y}");
    }
    assert!(!l.pixel(50, 50));
    let n = l.count_on();
    assert!((50..=70).contains(&n), "circle pixels {n}");
    let v = run(&src("  UI_DRAW(FILLCIRCLE,1,50,50,10)"));
    let n = v.lcd().count_on();
    assert!((300..=360).contains(&n), "filled circle pixels {n}");
    // white on black
    let v = run(&src("  UI_DRAW(FILLRECT,1,0,0,30,30)\n  UI_DRAW(FILLRECT,0,10,10,10,10)"));
    assert_eq!(v.lcd().count_on(), 800);
    assert_eq!(v.lcd(), v.draw_buffer());
    assert_eq!(&v.lcd().to_png(1)[1..4], b"PNG");
    assert_eq!(v.lcd().to_ascii().lines().count(), 128);
}

#[test]
fn display_pushes_at_most_ten_frames_per_second() {
    let mut v = vm(r"
vmthread MAIN
{
  DATA32 T
  TIMER_WAIT(10,T)
  TIMER_READY(T)
  UI_DRAW(FILLRECT,1,0,0,10,10)
  UI_DRAW(UPDATE)
  TIMER_WAIT(40,T)
  TIMER_READY(T)
  UI_DRAW(FILLRECT,1,20,0,10,10)
  UI_DRAW(UPDATE)
  TIMER_WAIT(200,T)
  TIMER_READY(T)
  UI_DRAW(FILLRECT,1,40,0,10,10)
  TIMER_WAIT(1000,T)
  TIMER_READY(T)
}
");
    v.run_until(0.02);
    assert_eq!(v.lcd().count_on(), 100, "first UPDATE is pushed at once (>= 100 ms since the last push)");
    v.run_until(0.06);
    assert_eq!(v.draw_buffer().count_on(), 200);
    assert_eq!(v.lcd().count_on(), 100, "second UPDATE waits for the 100 ms frame slot");
    v.run_until(0.105);
    assert_eq!(v.lcd().count_on(), 100);
    v.run_until(0.115);
    assert_eq!(v.lcd().count_on(), 200, "pushed on the 10 ms tick 100 ms after the first push");
    assert_eq!(v.run_until(2.0), RunState::Finished);
    assert_eq!(v.draw_buffer().count_on(), 300);
    assert_eq!(v.lcd().count_on(), 200, "drawing without UPDATE is never shown");
    assert_eq!(v.lcd_pushes(), 2);
}

#[test]
fn run_screen_placeholder_when_nothing_is_drawn() {
    let src = "vmthread MAIN\n{\n  DATA32 T\n  TIMER_WAIT(500,T)\n  TIMER_READY(T)\n}\n";
    let mut v = vm(src);
    v.run_until(0.4);
    assert!(v.lcd().count_on() > 0);
    assert_eq!(v.led(), 7, "LED green pulse while running");
    let mut v = vm_cfg(src, VmConfig { run_screen: false, ..VmConfig::default() });
    v.run_until(0.4);
    assert_eq!(v.lcd().count_on(), 0);
}

#[test]
fn text_with_fallback_font_and_log() {
    let v = run(r"
vmthread MAIN
{
  UI_DRAW(CLEAN)
  UI_DRAW(SELECT_FONT,2)
  UI_DRAW(TEXT,1,8,20,'Hi')
  UI_DRAW(VALUE,1,0,60,3.14159F,5,2)
  UI_DRAW(UPDATE)
  UI_DRAW(TEXT,1,0,100,'after update')
}
");
    let log = v.text_log();
    assert_eq!(log.len(), 3);
    assert_eq!((log[0].x, log[0].y, log[0].font, log[0].text.as_str(), log[0].color), (8, 20, 2, "Hi", 1));
    assert_eq!(log[1].text, " 3.14");
    assert_eq!(log[2].font, 0, "UPDATE resets the font to NORMAL_FONT");
    let l = v.draw_buffer();
    assert!(l.count_in(8, 20, 32, 16) > 10);
    assert_eq!(l.count_in(0, 0, 178, 20), 0);
    assert_eq!(l.count_in(40, 20, 138, 16), 0);
}

fn font_dir() -> Option<PathBuf> {
    let d = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../reference/fonts");
    d.join("brick_font_LARGE.bmp").exists().then_some(d)
}

#[test]
fn text_with_brick_fonts() {
    let Some(dir) = font_dir() else {
        eprintln!("reference/fonts missing - skipped");
        return;
    };
    let cfg = VmConfig { font_dir: Some(dir), ..VmConfig::default() };
    for font in 0..4 {
        let (w, h) = [(8, 9), (8, 8), (16, 16), (5, 7)][font];
        let src = format!(
            "vmthread MAIN\n{{\n  UI_DRAW(SELECT_FONT,{font})\n  UI_DRAW(TEXT,1,16,16,'A')\n  UI_DRAW(SELECT_FONT,{font})\n  UI_DRAW(TEXT,1,51,64,'A')\n  UI_DRAW(SELECT_FONT,{font})\n  UI_DRAW(TEXT,0,96,96,' ')\n}}\n"
        );
        let mut v = vm_cfg(&src, cfg.clone());
        assert_eq!(v.run_until(1.0), RunState::Finished);
        let l = v.draw_buffer();
        // aligned (byte copy) and unaligned (pixel) paths draw the same glyph
        let mut a = vec![];
        let mut b = vec![];
        for y in 0..h {
            for x in 0..w {
                a.push(l.pixel(16 + x, 16 + y));
                b.push(l.pixel(51 + x, 64 + y));
            }
        }
        assert_eq!(a, b, "font {font}");
        let on = a.iter().filter(|p| **p).count();
        assert!(on > 5, "font {font}: glyph A has {on} pixels");
        assert_eq!(l.count_in(16, 16, w, h), on);
        // inverse space = full cell
        assert_eq!(l.count_in(96, 96, w, h), (w * h) as usize, "font {font}");
    }
    // loading a missing directory is an error
    let bad = VmConfig { font_dir: Some(PathBuf::from("/nonexistent-ev3-fonts")), ..VmConfig::default() };
    assert!(Vm::new(&rbf("vmthread MAIN\n{\n}\n"), bad).is_err());
}

#[test]
fn buttons() {
    let mut v = vm(r"
DATA8 P
DATA8 B
vmthread MAIN
{
Loop:
  UI_BUTTON(PRESSED,2,P)
  JR_FALSE(P,Loop)
Wait:
  UI_BUTTON(GET_BUMBED,2,B)
  JR_FALSE(B,Wait)
  UI_BUTTON(PRESSED,7,P)
}
");
    assert_eq!(v.run_until(0.1), RunState::Running);
    v.set_button(BrickButton::Enter, true);
    v.run_until(0.2);
    assert_eq!(v.global_i8(0), 1);
    assert_eq!(v.state(), RunState::Running);
    v.set_button(BrickButton::Enter, false);
    assert_eq!(v.run_until(0.3), RunState::Finished);
    assert_eq!(v.global_i8(1), 1);
    assert_eq!(v.global_i8(0), 0, "ANY_BUTTON no longer pressed");
}

#[test]
fn back_button_stops_program_and_wait_for_press() {
    let mut v = vm("vmthread MAIN\n{\n  UI_BUTTON(WAIT_FOR_PRESS)\nLoop:\n  JR(Loop)\n}\n");
    assert_eq!(v.run_until(0.5), RunState::Running);
    assert!(v.instructions() < 200, "WAIT_FOR_PRESS waits without burning instructions");
    v.set_button(BrickButton::Down, true);
    v.run_until(0.6);
    v.set_button(BrickButton::Down, false);
    v.run_until(0.7);
    assert!(v.instructions() > 1000, "now spinning in the loop");
    v.set_button(BrickButton::Back, true);
    assert_eq!(v.run_until(1.0), RunState::Finished);
    assert!(v.time() < 0.73);
    assert_eq!(v.led(), 1, "LED back to green");
}

#[test]
fn timers_follow_the_virtual_clock() {
    let v = run(r"
DATA32 Ms
DATA32 Us0
DATA32 Us1
vmthread MAIN
{
  DATA32 T
  TIMER_READ_US(Us0)
  TIMER_WAIT(500,T)
  TIMER_READY(T)
  TIMER_READ(Ms)
  TIMER_READ_US(Us1)
}
");
    assert_eq!(v.global_i32(0), 500);
    let d = v.global_i32(8).wrapping_sub(v.global_i32(4));
    assert!((500_000..500_100).contains(&d), "{d}");
    assert_eq!(v.global_i32(4), 60_000_000, "clock_base_us");
    assert!((v.time() - 0.5).abs() < 0.001);
}

#[test]
fn cost_model_instructions_per_second() {
    let src = "DATA32 I\nvmthread MAIN\n{\nLoop:\n  ADD32(I,1,I)\n  JR_LT32(I,100000,Loop)\n}\n";
    let v = run(src);
    // 200000 instructions + 1 at 1 MHz
    assert!((v.time() - 0.2).abs() < 0.001, "{}", v.time());
    let mut v = vm_cfg(src, VmConfig { instructions_per_second: 2_000_000.0, ..VmConfig::default() });
    v.run_until(1.0);
    assert!((v.time() - 0.1).abs() < 0.001);
}

#[test]
fn motor_step_speed_ready_and_counts() {
    let mut v = vm(r"
DATA32 C
DATA32 C2
DATA32 C3
DATA8  S
vmthread MAIN
{
  OUTPUT_STEP_SPEED(0,1,50,0,360,0,1)
  OUTPUT_READY(0,1)
  OUTPUT_GET_COUNT(0,0,C)
  OUTPUT_CLR_COUNT(0,1)
  OUTPUT_GET_COUNT(0,0,C2)
  OUTPUT_READ(0,0,S,C3)
}
");
    assert_eq!(v.run_until(0.1), RunState::Running);
    let m = v.motor(0);
    assert!(m.busy && m.running && m.speed > 100.0);
    assert_eq!(v.run_until(3.0), RunState::Finished);
    let t = v.time();
    assert!(t > 0.6 && t < 0.9, "STEP 360 deg at 50 % took {t}");
    let c = v.global_i32(0);
    assert!((355..=375).contains(&c), "count {c}");
    assert_eq!(v.global_i32(4), 0, "CLR_COUNT");
    assert!((355..=375).contains(&v.global_i32(8)), "OUTPUT_READ tacho is not cleared by CLR_COUNT");
    assert!((v.motor(0).degrees - 360.0).abs() < 15.0);
}

#[test]
fn motor_time_speed_and_hold() {
    let mut v = vm(r"
vmthread MAIN
{
  OUTPUT_TIME_SPEED(0,2,40,0,500,0,1)
  OUTPUT_READY(0,2)
  OUTPUT_STEP_POWER(0,4,60,0,90,0,0)
  OUTPUT_READY(0,4)
}
");
    v.hold_motor(2, true);
    v.run_until(0.45);
    assert!(v.motor(1).busy);
    v.run_until(0.52);
    assert!(!v.motor(1).busy, "TIME_SPEED 500 ms done");
    let d = v.motor(1).degrees;
    assert!(d > 150.0 && d < 230.0, "B moved {d}");
    v.run_until(3.0);
    assert_eq!(v.state(), RunState::Running, "held motor C never reaches its 90 degrees");
    assert_eq!(v.motor(2).degrees, 0.0);
    v.hold_motor(2, false);
    assert_eq!(v.run_until(4.0), RunState::Finished);
    assert!(v.motor(2).degrees >= 90.0);
}

#[test]
fn motor_sync_turn_ratio_and_unlimited() {
    // turn 50: left (A) at speed, right (B) at half speed
    let mut v = vm("vmthread MAIN\n{\n  OUTPUT_STEP_SYNC(0,3,50,50,360,1)\n  OUTPUT_READY(0,3)\n}\n");
    assert_eq!(v.run_until(3.0), RunState::Finished);
    let (a, b) = (v.motor(0).degrees, v.motor(1).degrees);
    assert!((355.0..375.0).contains(&a), "A {a}");
    assert!((170.0..195.0).contains(&b), "B {b}");
    // turn 150: right motor reverses; turn -50: left slowed
    let mut v = vm("vmthread MAIN\n{\n  OUTPUT_STEP_SYNC(0,3,50,150,360,1)\n  OUTPUT_READY(0,3)\n  OUTPUT_TIME_SYNC(0,12,50,-50,500,1)\n  OUTPUT_READY(0,12)\n}\n");
    assert_eq!(v.run_until(5.0), RunState::Finished);
    let b = v.motor(1).degrees;
    assert!((-195.0..-170.0).contains(&b), "B {b}");
    let (c, d) = (v.motor(2).degrees, v.motor(3).degrees);
    assert!(d > 200.0 && (c / d - 0.5).abs() < 0.1, "C {c} D {d}");
    // STEP 0 = unlimited, not busy; MUL8 reverses
    let mut v = vm(r"
DATA8 Sp
vmthread MAIN
{
  DATA32 T
  MUL8(40,-1,Sp)
  OUTPUT_STEP_SYNC(0,6,Sp,0,0,0)
  TIMER_WAIT(1000,T)
  TIMER_READY(T)
  OUTPUT_STOP(0,6,1)
}
");
    v.run_until(0.5);
    assert!(v.motor(1).running && !v.motor(1).busy);
    assert_eq!(v.run_until(2.0), RunState::Finished);
    let (b, c) = (v.motor(1).degrees, v.motor(2).degrees);
    assert!(b < -350.0 && (b - c).abs() < 1.0, "B {b} C {c}");
}

#[test]
fn sensors_ready_si() {
    let src = r"
DATAF Touch
DATAF Col
DATAF G1
DATAF G2
DATAF G3
DATAF None
vmthread MAIN
{
  DATA32 T
  INPUT_DEVICE(READY_SI,0,0,0,0,1,Touch)
  INPUT_DEVICE(READY_SI,0,1,0,2,1,Col)
  INPUT_DEVICE(READY_SI,0,2,0,0,1,G1)
  INPUT_DEVICE(READY_SI,0,2,0,1,1,G2)
  INPUT_DEVICE(READY_SI,0,2,0,0,1,G2)
  TIMER_WAIT(200,T)
  TIMER_READY(T)
  INPUT_DEVICE(READY_SI,0,2,0,0,1,G3)
  INPUT_DEVICE(READY_SI,0,3,0,0,1,None)
}
";
    let mut v = vm(src);
    v.set_touch(1, true);
    v.set_sensor(2, SensorKind::Color);
    v.set_sensor_value(2, 2, 5.0);
    v.set_sensor(3, SensorKind::Gyro);
    v.set_sensor_value(3, 0, 90.0);
    v.run_until(0.1);
    v.set_sensor_value(3, 0, 100.0);
    assert_eq!(v.run_until(1.0), RunState::Finished);
    assert_eq!(v.global_f32(0), 1.0);
    assert_eq!(v.global_f32(4), 5.0, "colour mode 2 after the mode switch");
    assert_eq!(v.global_f32(8), 90.0);
    assert_eq!(v.global_f32(12), 0.0, "gyro angle reset by the mode change");
    assert_eq!(v.global_f32(16), 10.0);
    assert!(v.global_f32(20).is_nan(), "empty port reads NaN");
}

#[test]
fn sound_tone_and_ready() {
    let mut v = vm("vmthread MAIN\n{\n  SOUND(TONE,50,440,200)\n  SOUND_READY()\n  SOUND(TONE,100,880,100)\n  SOUND_READY()\n}\n");
    assert_eq!(v.run_until(1.0), RunState::Finished);
    assert!((v.time() - 0.3).abs() < 0.002, "{}", v.time());
    let log = v.sound_log();
    assert_eq!(log.len(), 2);
    assert_eq!((log[0].kind, log[0].frequency, log[0].duration_ms, log[0].volume), (SoundEventKind::Tone, 440, 200, 50));
    assert!(log[1].time > 0.199 && log[1].time < 0.202);
}

#[test]
fn led_and_program_stop() {
    let mut v = vm("vmthread MAIN\n{\n  UI_WRITE(LED,2)\n  PROGRAM_STOP(-1)\n  UI_WRITE(LED,3)\n}\n");
    assert_eq!(v.led(), 7);
    v.run_until(0.0001);
    assert_eq!(v.state(), RunState::Finished);
    assert_eq!(v.led(), 1, "the brick UI sets the LED green when the program ends");
}

fn image(code: Vec<u8>) -> Vec<u8> {
    Image::new(0, vec![Object { name: "MAIN".into(), kind: ObjectKind::VmThread, local_bytes: 0, code }]).to_bytes()
}

#[test]
fn unknown_and_unsupported_opcodes_are_errors() {
    let mut v = Vm::new(&image(vec![0x01, 0x23, 0x0A]), VmConfig::default()).unwrap();
    match v.run_until(1.0) {
        RunState::Error(m) => assert!(m.contains("0x23") && m.contains("offset 29"), "{m}"),
        s => panic!("{s:?}"),
    }
    let mut v = Vm::new(&image(vec![0xC0, 0x01, 0x0A]), VmConfig::default()).unwrap();
    match v.run_until(1.0) {
        RunState::Error(m) => assert!(m.contains("FILE"), "{m}"),
        s => panic!("{s:?}"),
    }
    // truncated code / garbage never panics
    for code in [vec![0x30], vec![0x30, 0x81], vec![0x40, 0x83, 0x7F, 0x7F, 0x7F, 0x7F], vec![0x09, 0x05, 0x00]] {
        let mut v = Vm::new(&image(code), VmConfig::default()).unwrap();
        assert!(matches!(v.run_until(1.0), RunState::Error(_)));
    }
    assert!(Vm::new(b"LEGO", VmConfig::default()).is_err());
    assert!(Vm::new(&[], VmConfig::default()).is_err());
}

#[test]
fn deterministic() {
    let src = r"
DATA16 R
DATAF  F
DATA32 C
vmthread MAIN
{
  DATA32 T
  OBJECT_START(OTHER)
  OUTPUT_STEP_SPEED(0,1,30,0,200,0,0)
Loop:
  RANDOM(0,170,R)
  UI_DRAW(PIXEL,1,R,R)
  MOVE16_F(R,F)
  JR_LT16(R,160,Loop)
  OUTPUT_READY(0,1)
  OUTPUT_GET_COUNT(0,0,C)
  UI_DRAW(UPDATE)
}
vmthread OTHER
{
  DATA32 T2
  TIMER_WAIT(30,T2)
  TIMER_READY(T2)
  UI_DRAW(LINE,1,0,0,100,50)
}
";
    let go = || {
        let mut v = vm(src);
        v.run_until(5.0);
        (v.globals().to_vec(), v.lcd().clone(), v.time(), v.instructions(), v.motor(0).degrees)
    };
    assert_eq!(go(), go());
    let mut v = vm_cfg(src, VmConfig { seed: 7, ..VmConfig::default() });
    v.run_until(5.0);
    assert_ne!(v.globals().to_vec(), go().0, "another seed gives another sequence");
}

#[test]
fn split_runs_equal_one_run() {
    let src = "vmthread MAIN\n{\n  DATA32 T\n  TIMER_WAIT(700,T)\n  TIMER_READY(T)\n  UI_DRAW(PIXEL,1,1,1)\n  UI_DRAW(UPDATE)\n}\n";
    let mut a = vm(src);
    a.run_until(5.0);
    let mut b = vm(src);
    for i in 1..=50 {
        b.run_until(i as f64 * 0.1);
    }
    assert_eq!((a.time(), a.instructions()), (b.time(), b.instructions()));
}

#[test]
fn golden_programs_run_without_panicking() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/golden");
    let Ok(entries) = std::fs::read_dir(&dir) else { return };
    for e in entries.flatten() {
        let p = e.path();
        if p.extension().and_then(|x| x.to_str()) != Some("lms") {
            continue;
        }
        let src = std::fs::read_to_string(&p).unwrap();
        let Ok(img) = assemble(&src, StrPrefix::Lcs) else { continue };
        let mut v = Vm::new(&img.to_bytes(), VmConfig::default()).unwrap();
        let st = v.run_until(0.5);
        eprintln!("{}: {st:?} after {} instructions", p.display(), v.instructions());
    }
}

// ------------------------------------------------------------------ host "reset state"

#[test]
fn reset_devices_while_running_keeps_the_program_running() {
    // globals: C 0, G 4, Bumps 8, Tch 12, Loops 16, P 20
    let mut v = vm(r"
DATA32 C
DATAF  G
DATAF  Bumps
DATAF  Tch
DATA32 Loops
DATA8  P
vmthread MAIN
{
  DATA32 T
  OUTPUT_SPEED(0,1,50)
  OUTPUT_START(0,1)
  UI_WRITE(LED,2)
  INPUT_DEVICE(READY_SI,0,2,0,1,1,G)
Loop:
  OUTPUT_GET_COUNT(0,0,C)
  INPUT_DEVICE(READY_SI,0,2,0,0,1,G)
  INPUT_DEVICE(GET_BUMPS,0,0,Bumps)
  INPUT_DEVICE(READY_SI,0,0,0,0,1,Tch)
  UI_BUTTON(PRESSED,2,P)
  ADD32(Loops,1,Loops)
  TIMER_WAIT(10,T)
  TIMER_READY(T)
  JR(Loop)
}
");
    v.set_touch(1, true);
    v.set_sensor(3, SensorKind::Gyro);
    v.set_sensor_value(3, 0, 30.0); // physical angle at start; the mode switches zero it
    v.run_until(0.2);
    v.set_touch(1, false); // one bump
    v.set_touch(1, true);
    v.set_sensor_value(3, 0, 100.0);
    v.set_button(BrickButton::Enter, true);
    assert_eq!(v.run_until(0.6), RunState::Running);
    assert!(v.global_i32(0) > 100, "motor A turned: {}", v.global_i32(0));
    assert_eq!(v.global_f32(4), 70.0, "gyro relative to the last mode change");
    assert_eq!(v.global_f32(8), 1.0, "bump counted");
    assert_eq!(v.global_f32(12), 1.0);
    assert_eq!(v.global_i8(20), 1, "ENTER pressed");
    assert_eq!(v.led(), 2);
    let (t0, loops0) = (v.time(), v.global_i32(16));

    v.reset_devices();
    let m = v.motor(0);
    assert_eq!((m.degrees, m.speed, m.power, m.running, m.busy), (0.0, 0.0, 0.0, false, false));
    assert_eq!(v.led(), 7, "status light back to the run default (green pulse)");
    assert_eq!(v.time(), t0, "the virtual clock is not reset");

    assert_eq!(v.run_until(0.8), RunState::Running, "the program keeps running");
    assert!(v.global_i32(16) > loops0 + 5, "still looping");
    assert_eq!(v.global_i32(0), 0, "tacho count 0 and the motor stays stopped");
    assert_eq!(v.motor(0).degrees, 0.0);
    assert_eq!(v.global_f32(4), 0.0, "gyro angle 0 (offset of the old mode change cleared)");
    assert_eq!(v.global_f32(8), 0.0, "bump count cleared");
    assert_eq!(v.global_f32(12), 0.0, "touch released");
    assert_eq!(v.global_i8(20), 0, "ENTER released");
    // the host's controls apply again after the reset
    v.set_sensor_value(3, 0, 15.0);
    v.set_touch(1, true);
    v.run_until(0.9);
    assert_eq!(v.global_f32(4), 15.0);
    assert_eq!(v.global_f32(12), 1.0);
}

#[test]
fn reset_devices_cancels_a_motor_command_and_ready_goes_on() {
    let mut v = vm("DATA8 Done\nvmthread MAIN\n{\n  OUTPUT_STEP_SPEED(0,1,50,0,3600,0,1)\n  OUTPUT_READY(0,1)\n  MOVE8_8(1,Done)\n}\n");
    assert_eq!(v.run_until(0.5), RunState::Running);
    assert!(v.motor(0).busy && v.motor(0).degrees > 100.0);
    v.reset_devices();
    assert_eq!(v.run_until(0.6), RunState::Finished);
    assert_eq!(v.global_i8(0), 1);
    assert_eq!(v.motor(0).degrees, 0.0);
    // after the end the light is steady green, also after a reset
    v.reset_devices();
    assert_eq!(v.led(), 1);
    assert_eq!(v.state(), RunState::Finished);
}

#[test]
fn reset_motor_and_sensor_touch_one_port_only() {
    // globals: T1 0, T2 4
    let mut v = vm(r"
DATAF T1
DATAF T2
vmthread MAIN
{
  DATA32 T
  OUTPUT_SPEED(0,3,50)
  OUTPUT_START(0,3)
Loop:
  INPUT_DEVICE(READY_SI,0,0,0,0,1,T1)
  INPUT_DEVICE(READY_SI,0,1,0,0,1,T2)
  TIMER_WAIT(10,T)
  TIMER_READY(T)
  JR(Loop)
}
");
    v.set_touch(1, true);
    v.set_touch(2, true);
    v.run_until(0.5);
    let b0 = v.motor(1).degrees;
    assert!(v.motor(0).degrees > 100.0 && b0 > 100.0);
    v.reset_motor(0);
    v.reset_sensor(2);
    assert_eq!(v.motor(0).degrees, 0.0);
    assert!(!v.motor(0).running);
    assert!(v.motor(1).running, "motor B untouched");
    v.run_until(0.7);
    assert_eq!(v.motor(0).degrees, 0.0);
    assert!(v.motor(1).degrees > b0 + 50.0);
    assert_eq!(v.global_f32(0), 1.0, "touch 1 untouched");
    assert_eq!(v.global_f32(4), 0.0, "touch 2 released");
    // out-of-range ports are ignored
    v.reset_motor(9);
    v.reset_sensor(0);
    v.reset_sensor(5);
    assert_eq!(v.run_until(0.8), RunState::Running);

    // a synchronised pair: resetting one motor stops its partner too
    let mut v = vm("vmthread MAIN\n{\n  DATA32 T\n  OUTPUT_STEP_SYNC(0,3,50,0,0,0)\n  TIMER_WAIT(5000,T)\n  TIMER_READY(T)\n}\n");
    v.run_until(0.5);
    assert!(v.motor(0).running && v.motor(1).running);
    v.reset_motor(0);
    v.run_until(0.6);
    assert!(!v.motor(0).running && !v.motor(1).running);
    assert_eq!(v.motor(0).degrees, 0.0);
}
