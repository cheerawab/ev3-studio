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
