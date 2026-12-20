use super::*;
use ev3_ir::{Lang, StmtKind};

/// Canonically formatted text using every construct of the language.
const ALL: &str = r#"# all constructs
var score = 0
var speed = -2.5
var name = "EV3 \"Studio\""
var alive = True
var xs = [1, 2, -3.5]

image logo = "4x3:1,2,2,2,1,1,2,1"

# draws the player
def draw(x, y, label: text, big: bool):
    screen.rect(x, y, 10, 4, fill=True)
    screen.rect(x, y, 10, 4, invert=True)
    screen.circle(x, y, 3, fill=True, invert=True)
    screen.line(0, 22, 177, 22)
    screen.pixel(x, y, invert=True)
    screen.image(logo, x, 20)
    screen.image(logo, 3, y + 1, invert=True)
    if big:
        screen.text(label, x, y, font=2)
    else:
        screen.text(label, x, y, font=1, invert=True)

def empty():
    # nothing yet
    pass

thread:
    forever:
        light.green(pulse=True)
        wait 0.5
        light.off()

thread:
    wait until touch(2).pressed or button.center
    sound.tone(440, 0.1, wait=False)
    sound.tone(880, 0.2, volume=50)
    sound.stop()

screen.clear()
screen.text("Score: " + score, 0, 0)
screen.text(score, 8, 10)
screen.update()
timer(1).reset()
gyro(2).reset()
motor.B.on(50)
motor.B.raw(-30)
motor.B.on_for_degrees(50, 360)
motor.C.on_for_rotations(-50, 2.5, brake=False)
medium.A.on_for_seconds(75, 1)
motor.B.off()
motor.C.coast()
motor.B.reset()
tank.BC.on(50, 40)
tank.BC.on_for_degrees(50, 50, 720)
steer.BC.on(0, 60)
steer.BC.on_for_seconds(-30, 50, 2)
tank.BC.off()
steer.BC.coast()
xs[1] = xs[0] + len(xs)
xs.append(score)
repeat 10:
    score = score + 1
repeat until timer(1) > 5:
    wait 0.01
while not touch(1).pressed and score < 100:
    score = (score + 1) * 2 % 7
    if score == 3:
        break
    elif score != 4:
        score = -score
    elif score >= 5:
        pass
    else:
        score = abs(score) + sqrt(4) - floor(1.5) + ceil(0.5) + round(2.5)
forever:
    speed = min(color(3).reflected, max(color(3).ambient, color(3).color))
    speed = ultrasonic(4).cm + ultrasonic(4).inches + gyro(2).angle + gyro(2).rate
    speed = infrared(4).proximity + motor.B.degrees + motor.C.rotations + motor.A.speed
    speed = random(1, 6) + button.id + timer(2)
    speed = sin(1) + cos(1) + tan(1) + asin(1) + acos(1) + atan(1) + ln(2) + log(10)
    speed = 2 ** 3 ** 2 + (-3) ** 2 + -(3) + -speed ** 2 + (1 - 2) * 3 / 4
    alive = not alive == (score < 3) or button.up and button.down
    alive = button.left or button.right or button.back or button.any
    name = name + 1
    if alive:
        break
draw(10, 20, "me", True)
empty()
wait until button.center
stop

# end of file
"#;

#[test]
fn canonical_text_round_trips() {
    let p = parse(ALL).unwrap_or_else(|d| panic!("{:#?}", d.iter().map(|x| x.render(Lang::En)).collect::<Vec<_>>()));
    let printed = print(&p);
    if printed != ALL {
        for (i, (a, b)) in printed.lines().zip(ALL.lines()).enumerate() {
            assert_eq!(a, b, "line {}", i + 1);
        }
        assert_eq!(printed, ALL);
    }
    let d = ev3_ir::check(&p);
    assert!(d.is_empty(), "{:?}", d.iter().map(|x| x.render(Lang::En)).collect::<Vec<_>>());
}

#[test]
fn ir_print_parse_is_identity() {
    let p = parse(ALL).unwrap();
    let q = parse(&print(&p)).unwrap();
    assert_eq!(p.normalized(), q.normalized());
}

#[test]
fn ids_are_stable_for_same_text() {
    let a = parse(ALL).unwrap();
    let b = parse(ALL).unwrap();
    assert_eq!(a, b);
    assert!(a.max_id().0 > 100);
}

#[test]
fn formatting_normalises_layout() {
    let src = "var x=1\nif x>1 :\n  x=x+1 # inc\nelse :\n      x = 2\nwhile x<3: \n  x = x+1\n";
    let out = format(src).unwrap();
    assert_eq!(out, "var x = 1\n\nif x > 1:\n    x = x + 1\n    # inc\nelse:\n    x = 2\nwhile x < 3:\n    x = x + 1\n");
}

#[test]
fn spans_point_at_source() {
    let p = parse("var a = 0\n\nforever:\n    a = a + 1\n").unwrap();
    let StmtKind::Forever { body } = &p.threads[0].body[0].kind else { panic!() };
    assert_eq!((body[0].span.line, body[0].span.col), (4, 5));
    let StmtKind::Set { value, .. } = &body[0].kind else { panic!() };
    assert_eq!((value.span.line, value.span.col), (4, 9));
}

fn errors(src: &str) -> Vec<String> {
    let (_, d) = parse_and_check(src);
    d.iter().map(|x| x.render(Lang::ZhHant)).collect()
}

#[test]
fn error_messages_have_location_and_chinese_text() {
    let e = errors("x = 1\n");
    assert_eq!(e.len(), 1);
    assert!(e[0].starts_with("第 1 行第 1 欄"), "{}", e[0]);
    assert!(e[0].contains("沒有叫做「x」的變數"), "{}", e[0]);

    let e = errors("forever:\nwait 1\n");
    assert!(e[0].contains("縮排"), "{e:?}");

    let e = errors("motor.E.on(50)\n");
    assert!(e[0].contains("埠"), "{e:?}");

    let e = errors("screen.text(\"a\", 1)\n");
    assert!(e[0].contains("需要 3 個參數"), "{e:?}");

    let e = errors("screen.rect(1, 2, 3, 4, color=1)\n");
    assert!(e[0].contains("color"), "{e:?}");

    let e = errors("var a = 1\nif a:\n    break\n");
    assert!(e.iter().any(|x| x.contains("真假值")), "{e:?}");
    assert!(e.iter().any(|x| x.contains("break")), "{e:?}");

    let e = errors("var s = \"abc\nwait 1\n");
    assert!(e[0].contains("引號"), "{e:?}");

    let e = errors("touch(1).pressed\n");
    assert!(e[0].contains("不是指令"), "{e:?}");

    let e = errors("x = $\n");
    assert!(e[0].contains("$"), "{e:?}");

    let (_, d) = parse_and_check("var a = 1\nrepeat 3:\n\twait 1\n");
    assert!(d.iter().any(|x| x.key == "lex.tab"));
}

#[test]
fn english_messages() {
    let (_, d) = parse_and_check("wait until 3\n");
    let m = d[0].render(Lang::En);
    assert!(m.starts_with("1:12: error:"), "{m}");
    assert!(m.contains("true/false"), "{m}");
}

#[test]
fn multiple_errors_are_reported() {
    let (_, d) = parse_lenient("motor.X.on(1)\nscreen.foo()\nwait 1\nsound.tone()\n");
    assert_eq!(d.len(), 3, "{:?}", d);
}

#[test]
fn negative_numbers_and_powers() {
    let p = parse("var a = 0\na = -2 ** 2\na = -a\na = 3 - -2\n").unwrap();
    let t = print(&p);
    assert_eq!(t, "var a = 0\n\na = -2 ** 2\na = -a\na = 3 - -2\n");
    // -2 ** 2 is -(2 ** 2) like Python
    let StmtKind::Set { value, .. } = &p.threads[0].body[0].kind else { panic!() };
    assert!(matches!(value.kind, ev3_ir::ExprKind::Unary { .. }));
}
