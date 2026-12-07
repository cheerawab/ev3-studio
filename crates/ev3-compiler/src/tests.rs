use crate::{compile, CompileOptions};
use ev3_bytecode::disasm::{decode_instr, disassemble};
use ev3_bytecode::image::parse_header;

fn build(src: &str) -> crate::Compiled {
    let p = ev3_lang::parse(src).unwrap_or_else(|d| panic!("{d:?}"));
    compile(&p, &CompileOptions::default()).unwrap_or_else(|d| panic!("{:?}", d.iter().map(|x| x.render(ev3_ir::Lang::En)).collect::<Vec<_>>()))
}

/// Every object decodes instruction by instruction to exactly its end with the firmware's
/// parameter templates, i.e. we emitted the right number/kind of operands everywhere.
fn assert_well_formed(bytes: &[u8]) -> String {
    let info = parse_header(bytes).unwrap();
    let mut starts: Vec<usize> = info.objects.iter().map(|o| o.offset as usize).collect();
    starts.push(bytes.len());
    for (i, h) in info.objects.iter().enumerate() {
        let mut p = h.offset as usize;
        if h.is_subcall() {
            let n = bytes[p] as usize;
            p += 1;
            for _ in 0..n {
                let t = bytes[p];
                p += if t & 7 == 4 { 2 } else { 1 };
            }
        }
        let end = starts[i + 1];
        let mut last = 0u8;
        while p < end {
            let ins = decode_instr(bytes, p).unwrap_or_else(|e| panic!("object {} bad instruction at {:X}: {e:?}\n{}", i + 1, p, disassemble(bytes).unwrap()));
            last = ins.opcode;
            p += ins.len;
        }
        assert_eq!(p, end, "object {} overruns", i + 1);
        assert_eq!(last, ev3_bytecode::op::OBJECT_END, "object {} must end with OBJECT_END", i + 1);
    }
    disassemble(bytes).unwrap()
}

const BIG: &str = r#"
var score = 0
var name = "EV3"
var alive = True
var xs = [1, 2, 3]

def draw(x, y, label: text, big: bool):
    screen.rect(x, y, 10, 4, fill=True)
    if big:
        screen.text(label, x, y, font=2)

thread:
    forever:
        light.green(pulse=True)
        wait 0.5
        light.off()

screen.clear()
screen.text("Score: " + score, 0, 0)
timer(1).reset()
gyro(2).reset()
motor.B.on(50)
motor.B.raw(score)
motor.B.on_for_degrees(50, -360)
motor.C.on_for_rotations(score, score, brake=False)
medium.A.on_for_seconds(75, score)
motor.B.off()
motor.B.reset()
tank.BC.on(50, 40)
tank.CB.on_for_degrees(score, 20, 720)
steer.BC.on(score, 60)
steer.BC.on_for_seconds(-30, 50, -2)
tank.BC.off()
xs[1] = xs[0] + len(xs)
xs.append(score)
repeat score:
    score = score + 1
repeat until timer(1) > 5:
    wait 0.01
while not touch(1).pressed and score < 100:
    score = (score + 1) * 2 % 7
    if score == 3:
        break
    elif name == "x":
        score = -score
    else:
        score = abs(score) + min(score, 3) + random(1, 6) + button.id
forever:
    score = color(3).reflected + ultrasonic(4).cm + gyro(2).angle + infrared(4).proximity
    score = motor.B.degrees + motor.C.rotations + motor.A.speed + timer(1) + sin(30) ** 2
    alive = alive == button.center or score >= 2
    name = name + score
    sound.tone(440, 0.1, volume=score, wait=False)
    sound.tone(score, score)
    if alive:
        break
draw(10, 20, "me", True)
draw(score, score, score, alive)
wait until button.center
stop
"#;

#[test]
fn every_construct_compiles_to_well_formed_bytecode() {
    let c = build(BIG);
    let listing = assert_well_formed(&c.bytes);
    assert_eq!(c.objects, vec!["MAIN", "THREAD2", "draw"]);
    assert!(listing.contains("OBJECT_START(2)"), "{listing}");
    assert!(listing.contains("CALL(3,4,"), "{listing}");
    assert!(listing.contains("OUTPUT_STEP_SYNC"), "{listing}");
    assert!(listing.contains("INPUT_DEVICE(READY_SI,0,1,0,1,1,"), "gyro reset: {listing}");
    assert!(c.global("score").is_some() && c.global("xs").unwrap().size == 2);
}

#[test]
fn constants_are_folded_and_floats_encoded() {
    let c = build("var x = 0\nx = 2 * 3 + 0.5\nmotor.B.on_for_degrees(50, -1 * 360)\n");
    let l = assert_well_formed(&c.bytes);
    assert!(l.contains("MOVEF_F(6.5F,GV(0))"), "{l}");
    // negative distance -> reversed speed, positive steps
    assert!(l.contains("OUTPUT_STEP_SPEED(0,2,-50,0,360,0,1)"), "{l}");
    assert!(l.contains("OUTPUT_READY(0,2)"), "{l}");
}

fn count(l: &str, s: &str) -> usize {
    l.matches(s).count()
}

#[test]
fn display_update_rule() {
    // one UPDATE per frame (at the loop back edge), none after each primitive
    let c = build("var x = 0\nforever:\n    screen.rect(x, 0, 5, 5, fill=True)\n    screen.rect(x, 0, 5, 5, invert=True)\n    x = x + 1\n");
    let l = assert_well_formed(&c.bytes);
    assert_eq!(count(&l, "UI_DRAW(UPDATE)"), 1, "{l}");

    // a wait inside the loop syncs before waiting; the back edge then has nothing to show
    let c = build("forever:\n    screen.clear()\n    screen.text(\"a\", 0, 0)\n    wait 0.1\n");
    let l = assert_well_formed(&c.bytes);
    assert_eq!(count(&l, "UI_DRAW(UPDATE)"), 1, "{l}");
    let upd = l.find("UI_DRAW(UPDATE)").unwrap();
    let wait = l.find("TIMER_WAIT").unwrap();
    assert!(upd < wait);

    // drawing then ending the thread updates once at the end
    let c = build("screen.text(\"hi\", 0, 0)\nscreen.line(0, 0, 10, 10)\n");
    let l = assert_well_formed(&c.bytes);
    assert_eq!(count(&l, "UI_DRAW(UPDATE)"), 1, "{l}");

    // no drawing -> no update at all
    let c = build("var x = 0\nforever:\n    x = x + 1\n");
    assert_eq!(count(&assert_well_formed(&c.bytes), "UPDATE"), 0);

    // a user block that draws makes the caller dirty; the block itself does not update
    let c = build("def d():\n    screen.pixel(1, 1)\n\nforever:\n    d()\n");
    let l = assert_well_formed(&c.bytes);
    assert_eq!(count(&l, "UI_DRAW(UPDATE)"), 1, "{l}");
    let main_part = &l[..l.find("subcall").unwrap()];
    assert_eq!(count(main_part, "UI_DRAW(UPDATE)"), 1, "{l}");
}

#[test]
fn tank_turn_matches_firmware_examples() {
    use crate::codegen::tank_turn;
    // c_output.c header: speed 100 turn 50 -> second motor 50; turn 150 -> second -50
    assert_eq!(tank_turn(100.0, 50.0), (100.0, 50.0));
    assert_eq!(tank_turn(100.0, -50.0), (100.0, 150.0));
    // first slower: turn -50 makes first run at 50
    assert_eq!(tank_turn(50.0, 100.0), (100.0, -50.0));
    assert_eq!(tank_turn(0.0, 0.0), (0.0, 0.0));
    let c = build("tank.BC.on_for_rotations(50, 25, 1)\ntank.CB.on(30, 60)\nsteer.CB.on(20, 40)\n");
    let l = assert_well_formed(&c.bytes);
    assert!(l.contains("OUTPUT_STEP_SYNC(0,6,50,50,360,1)"), "{l}");
    // CB: first (B) is the right side → (60, 30)
    assert!(l.contains("OUTPUT_STEP_SYNC(0,6,60,50,0,0)"), "{l}");
    assert!(l.contains("OUTPUT_STEP_SYNC(0,6,40,-40,0,0)"), "{l}");
}

#[test]
fn type_errors_block_compilation() {
    let p = ev3_lang::parse("var a = 1\nwait until a\n").unwrap();
    let e = compile(&p, &CompileOptions::default()).unwrap_err();
    assert_eq!(e[0].key, "check.type_mismatch");
}

#[test]
fn lms_assembler_and_compiler_agree_on_encoding() {
    // The compiler's string prefix option reproduces LEGO's 0x80 strings.
    let p = ev3_lang::parse("screen.text(\"A\", 0, 0)\n").unwrap();
    let c = compile(&p, &CompileOptions { str_prefix: ev3_bytecode::StrPrefix::Old }).unwrap();
    let src = "vmthread MAIN\n{\n  UI_DRAW(SELECT_FONT,0)\n  UI_DRAW(TEXT,FG_COLOR,0,0,'A')\n  UI_DRAW(UPDATE)\n}\n";
    let img = ev3_bytecode::lms::assemble(src, ev3_bytecode::StrPrefix::Old).unwrap();
    assert_eq!(c.bytes, img.to_bytes());
}

#[test]
fn examples_compile_and_are_canonically_formatted() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let mut n = 0;
    for e in std::fs::read_dir(&dir).unwrap() {
        let p = e.unwrap().path();
        if p.extension().and_then(|s| s.to_str()) != Some("ev3s") {
            continue;
        }
        let src = std::fs::read_to_string(&p).unwrap();
        let c = build(&src);
        assert_well_formed(&c.bytes);
        let formatted = ev3_lang::format(&src).unwrap();
        assert_eq!(formatted, src, "{} is not in canonical format", p.display());
        n += 1;
    }
    assert!(n >= 4);
}

// ------------------------------------------------------------------ Chinese (non-ASCII) text

fn run(src: &str) -> (crate::Compiled, ev3_vm::Vm) {
    let c = build(src);
    assert_well_formed(&c.bytes);
    let mut vm = ev3_vm::Vm::new(&c.bytes, ev3_vm::VmConfig::default()).unwrap();
    let st = vm.run_until(0.5);
    assert!(!matches!(st, ev3_vm::RunState::Error(_)), "{st:?}");
    (c, vm)
}

/// The glyph of `ch` is on the screen at (x, y): ink and the background of its cell.
fn assert_glyph(vm: &ev3_vm::Vm, ch: char, x: i32, y: i32, scale: i32, inverted: bool) {
    let g = ev3_glyphs::glyph_or_box(ch);
    for r in 0..12 {
        for c in 0..g.advance as i32 {
            for (sx, sy) in [(0, 0), (scale - 1, scale - 1)] {
                let (px, py) = (x + c * scale + sx, y + r * scale + sy);
                assert_eq!(vm.lcd().pixel(px, py), g.pixel_at(c, r) != inverted, "{ch} at ({x}, {y}): pixel ({px}, {py})\n{}", vm.lcd().to_ascii());
            }
        }
    }
}

/// The region (x, y, w, h) shows the same pixels in both simulators.
fn assert_same(a: &ev3_vm::Vm, b: &ev3_vm::Vm, x: i32, y: i32, w: i32, h: i32) {
    for py in y..y + h {
        for px in x..x + w {
            assert_eq!(a.lcd().pixel(px, py), b.lcd().pixel(px, py), "pixel ({px}, {py})\n{}\n--- expected\n{}", a.lcd().to_ascii(), b.lcd().to_ascii());
        }
    }
}

#[test]
fn chinese_text_is_drawn_with_glyphs() {
    let (c, vm) = run("screen.text(\"釣魚\", 10, 20)\nwait 1\n");
    assert_eq!(c.objects, vec!["MAIN", "GLYPH_91E3_1", "GLYPH_9B5A_1"]);
    assert_glyph(&vm, '釣', 10, 20, 1, false);
    assert_glyph(&vm, '魚', 22, 20, 1, false);
    assert_eq!(vm.lcd().count_in(0, 0, 178, 20), 0);
    assert_eq!(vm.lcd().count_in(34, 0, 144, 128), 0);
    // a glyph is drawn once per use but exists once in the program
    let (c, vm) = run("screen.text(\"魚魚\", 0, 0)\nscreen.text(\"魚\", 100, 50, invert=True)\nwait 1\n");
    assert_eq!(c.objects, vec!["MAIN", "GLYPH_9B5A_1"]);
    assert_glyph(&vm, '魚', 12, 0, 1, false);
    // inverted: white character on a black cell
    assert_glyph(&vm, '魚', 100, 50, 1, true);
    assert!(c.warnings.is_empty(), "{:?}", c.warnings);
}

#[test]
fn chinese_text_mixes_with_letters_and_numbers() {
    let (c, vm) = run("var n = 7\nscreen.text(\"分數 \" + n + \" 分A\", 0, 20)\nwait 1\n");
    assert_eq!(c.objects, vec!["MAIN", "GLYPH_5206_1", "GLYPH_6578_1"]);
    assert_glyph(&vm, '分', 0, 20, 1, false);
    assert_glyph(&vm, '數', 12, 20, 1, false);
    // "7" follows the space after the two characters (24 + 8), one pixel lower than the
    // characters' top; the pieces after the number start where it ends
    let (_, plain) = run("screen.text(\"7\", 32, 21)\nscreen.text(\"A\", 60, 21)\nwait 1\n");
    assert_same(&vm, &plain, 24, 20, 24, 12);
    assert_glyph(&vm, '分', 48, 20, 1, false);
    assert_same(&vm, &plain, 60, 20, 8, 12);
    // a longer number moves what follows
    let (_, vm) = run("var n = 123\nscreen.text(\"分\" + n + \"數\", 0, 0)\nwait 1\n");
    assert_glyph(&vm, '數', 12 + 3 * 8, 0, 1, false);
    // constant positions need no arithmetic at run time, variable ones do
    let l = assert_well_formed(&build("var x = 5\nscreen.text(\"魚a魚\", 3, 4)\nscreen.text(\"魚a魚\", x, x)\n").bytes);
    assert!(l.contains("CALL(2,4,1,0,3,4)") && l.contains("CALL(2,4,1,0,23,4)"), "{l}");
    assert!(l.contains("UI_DRAW(TEXT,1,15,5,'a')"), "{l}");
}

#[test]
fn large_font_doubles_the_glyphs() {
    let (c, vm) = run("screen.text(\"魚A\", 4, 6, font=2)\nwait 1\n");
    assert_eq!(c.objects, vec!["MAIN", "GLYPH_9B5A_2"]);
    assert_glyph(&vm, '魚', 4, 6, 2, false);
    let (_, plain) = run("screen.text(\"A\", 28, 9, font=2)\nwait 1\n");
    assert_same(&vm, &plain, 28, 6, 16, 24);
}

#[test]
fn text_variables_with_chinese_are_drawn_by_the_text_routine() {
    let src = "var s = \"魚\"\n\ndef show(m: text):\n    screen.text(m, 0, 30)\n\ns = s + \"A釣\"\nscreen.text(s, 0, 0)\nshow(\"好 OK\")\nscreen.text(\"大\" + s, 2, 60, font=2)\nscreen.text(\"國\", 150, 0)\nwait 1\n";
    let (c, vm) = run(src);
    assert!(c.objects.contains(&"TEXT_1".to_string()) && c.objects.contains(&"TEXT_2".to_string()), "{:?}", c.objects);
    // line 1: variable s = 魚A釣
    assert_glyph(&vm, '魚', 0, 0, 1, false);
    let (_, plain) = run("screen.text(\"A\", 12, 1)\nscreen.text(\"OK\", 20, 31)\nscreen.text(\"A\", 50, 63, font=2)\nwait 1\n");
    assert_same(&vm, &plain, 12, 0, 8, 12);
    assert_glyph(&vm, '釣', 20, 0, 1, false);
    // line 2: a text parameter
    assert_glyph(&vm, '好', 0, 30, 1, false);
    assert_same(&vm, &plain, 20, 30, 16, 12);
    // line 3: fixed piece + variable, large
    assert_glyph(&vm, '大', 2, 60, 2, false);
    assert_glyph(&vm, '魚', 26, 60, 2, false);
    assert_same(&vm, &plain, 50, 60, 16, 24);
    assert_glyph(&vm, '釣', 66, 60, 2, false);
    // a text that never meets a variable is still laid out by the compiler
    assert_glyph(&vm, '國', 150, 0, 1, false);
    // a text that is all ASCII when it is drawn looks exactly as in a program without Chinese
    let (_, a) = run("var s = \"魚\"\nvar t = \"gy\"\nt = t + \"Q\"\nscreen.text(t, 3, 5)\nscreen.text(t + 1, 90, 40, font=2, invert=True)\nwait 1\n");
    let (_, b) = run("var s = \"x\"\nvar t = \"gy\"\nt = t + \"Q\"\nscreen.text(t, 3, 5)\nscreen.text(t + 1, 90, 40, font=2, invert=True)\nwait 1\n");
    assert_same(&a, &b, 0, 0, 178, 128);
    assert!(a.lcd().count_in(0, 0, 178, 128) > 100);
    // no Chinese in any variable: a text variable is drawn the plain way
    let c = build("var s = \"hi\"\nscreen.text(s, 0, 0)\nscreen.text(\"魚\" + s, 0, 20)\n");
    assert_eq!(c.objects, vec!["MAIN", "GLYPH_9B5A_1"]);
}

#[test]
fn characters_without_a_glyph_show_a_box_and_warn() {
    let (c, vm) = run("var s = \"\u{1F600}b\"\nscreen.text(\"a\u{1F600}魚\", 0, 0)\nscreen.text(s, 0, 20)\nwait 1\n");
    assert_eq!(c.warnings.iter().filter(|w| w.key == "check.no_glyph").count(), 2, "{:?}", c.warnings);
    assert_glyph(&vm, '\u{1F600}', 8, 0, 1, false);
    assert_glyph(&vm, '魚', 20, 0, 1, false);
    assert_glyph(&vm, '\u{1F600}', 0, 20, 1, false);
    let (_, plain) = run("screen.text(\"b\", 12, 21)\nwait 1\n");
    assert_same(&vm, &plain, 12, 20, 8, 12);
}

#[test]
fn long_chinese_text_fits_when_written_directly() {
    // 30 characters = 90 bytes: more than a text variable holds, fine as a fixed piece
    let long = "一二三四五六七八九十一二三四五六七八九十一二三四五六七八九十";
    let (_, vm) = run(&format!("var n = 1\nscreen.text(\"{long}\" + n, 0, 0)\nwait 1\n"));
    assert_glyph(&vm, '十', 9 * 12, 0, 1, false);
    let p = ev3_lang::parse(&format!("var s = \"\"\ns = \"{long}\"\n")).unwrap();
    let e = compile(&p, &CompileOptions::default()).unwrap_err();
    assert_eq!(e[0].key, "check.text_too_long");
}
