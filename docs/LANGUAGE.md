# EV3 Studio text language（文字程式語言）

A small, Python-like language that maps 1:1 to the block program model (`ev3-ir`). Files use the
extension `.ev3s`. Keywords are English; error messages are shown in Traditional Chinese (or
English). `ev3s fmt` rewrites a file in the canonical layout shown here.

```python
# Two-player example
var score = 0

def show(n):
    screen.text("Score: " + n, 0, 0)

thread:                      # runs at the same time as the main program
    forever:
        light.green(pulse=True)
        wait 1

screen.clear()
repeat 10:
    if touch(1).pressed:
        score = score + 1
        show(score)
    wait 0.5
```

## Structure 結構

| | |
|---|---|
| `var name = value` | global variable; the type comes from the initial value: number `0`, text `"hi"`, true/false `True`/`False`, number array `[1, 2, 3]`. Initial values must be constants. All variables are set before the program starts. |
| `def name(a, b: text, c: bool):` | user block ("My Block"); parameters are numbers unless annotated `: text` / `: bool`. No return value – write results into variables. Blocks may not call themselves (the EV3 VM has no recursion). |
| `thread:` | an extra start block: runs in parallel with the main program from the start. |
| top-level statements | the main program (first start block). |
| `image name = "WxH:runs"` | a black and white picture made in the drawing pad (toolbar 畫板 / Drawing pad). `W`, `H` = size (up to 178 × 128); `runs` = lengths of the pixels row by row, white first (`1,2,2,2,1,1,2,1` for a 4 × 3 picture), adding up to `W × H`. The pad writes these lines for you. |
| `# comment` | comment line (kept by the formatter). A comment at the end of a line is moved to its own line. |

Indentation is 4 spaces in canonical form (any consistent number of spaces is accepted, tabs are
an error). `pass` is an empty statement. Canonical order: variables, `def`s, `thread:`s, main program.

## Statements 指令

| statement | meaning |
|---|---|
| `x = expr` | set a variable (a number can be assigned to a text variable) |
| `xs[i] = expr`, `xs.append(expr)` | array element / append (index from 0) |
| `if c:` / `elif c:` / `else:` | condition |
| `repeat n:` | repeat n times |
| `forever:` | repeat forever |
| `while c:` | repeat while c is true (checked before each round) |
| `repeat until c:` | repeat until c becomes true (checked before each round) |
| `break` | leave the innermost loop |
| `wait 0.5` | wait seconds |
| `wait until c` | wait until c is true (checked every 1 ms) |
| `stop` | stop the whole program |
| `name(args)` | call a user block |

### Motors 馬達 (ports A–D)
`motor.B...` = large motor, `medium.A...` = medium motor. Power is -100..100.

| | |
|---|---|
| `motor.B.on(power)` | on, speed regulated |
| `motor.B.raw(power)` | on, unregulated power (EV3-G "Unregulated Motor") |
| `motor.B.on_for_degrees(power, deg)` / `on_for_rotations(power, rot)` / `on_for_seconds(power, s)` | run then stop; waits until done. Negative distance runs backwards. Optional `brake=False` (coast at the end). |
| `motor.B.off()` / `motor.B.coast()` | stop with brake / let it roll |
| `motor.B.reset()` | rotation sensor to 0 |
| `tank.BC.on(left, right)` / `tank.BC.on_for_degrees(left, right, deg)` ... | two motors (left port first) |
| `steer.BC.on(steering, power)` / `steer.BC.on_for_rotations(steering, power, rot)` ... | steering -100 (left) .. 100 (right) |
| `tank.BC.off()` / `tank.BC.coast()` | stop both |

### Screen 螢幕 (178 × 128 pixels, origin top-left)
| | |
|---|---|
| `screen.clear()` | clear |
| `screen.text(value, x, y)` | text or number (numbers: up to 4 decimals, trailing zeros removed). Options `font=0` normal 8×9, `1` bold 8×8, `2` large 16×16; `invert=True` |
| `screen.line(x1, y1, x2, y2)` | line; `invert=True` draws in white (erase) |
| `screen.rect(x, y, w, h)` | rectangle; `fill=True`, `invert=True` |
| `screen.circle(x, y, r)` | circle; `fill=True`, `invert=True` |
| `screen.pixel(x, y)` | one pixel; `invert=True` |
| `screen.image(name, x, y)` | draws the picture `name` (an `image` line) with its top-left corner at x, y; its black pixels are drawn, `invert=True` draws them white. The compiler turns it into filled rectangles, so a busy picture makes a bigger `.rbf` (and an EV3-G export with many Display blocks: one per rectangle). |
| `screen.update()` | show now (normally automatic, see below) |

**Chinese and other non-ASCII text.** The brick fonts only have the characters 0x20–0x7F. Every
other character of a `screen.text` value is drawn by the compiler from a built-in table of 11×11
pixel glyphs (`crates/ev3-glyphs`: about 9,000 Traditional Chinese characters, bopomofo, kana,
full-width punctuation, accented letters):

- a full-width character takes a 12 × 12 pixel cell (24 × 24 with `font=2`, the glyph doubled);
  `x`, `y` is the top-left corner of the first cell. About 14 characters fit in a line and 10
  lines on the screen;
- letters and digits in the same text keep the chosen brick font and are moved down (1 pixel,
  3 with `font=2`) so they sit in the middle of the line; every piece gets the line's background;
- `"分數 " + n`: the number follows where the fixed text ends, later pieces follow the number;
- text variables and text parameters may hold Chinese too (`var name = "玩家一"`). Such values
  are drawn by a small routine on the brick that reads the text character by character; it knows
  every non-ASCII character the program's texts contain. A text value holds 63 bytes = 21
  Chinese characters (3 bytes each); text written directly in `screen.text` has no such limit;
- a character without a glyph (emoji, rare characters) is drawn as a box and reported as a
  warning (`check.no_glyph`);
- a program without non-ASCII text compiles exactly as before; each used character adds roughly
  150–250 bytes to the `.rbf`;
- EV3-G exports cannot show these characters (warning `ev3g.text_glyphs`).

**Display rule.** The brick shows a new picture at most 10 times per second. The compiler shows
the screen once per *step*: at the end of every loop round, before every wait (time, condition,
motor `on_for_*`, `sound.tone`), and at the end of a thread – only if something was drawn. It never
shows half-drawn frames, so erase-and-redraw inside a loop does not flicker. Tip: erase old shapes
with `invert=True` instead of clearing the whole screen in a game loop.

### Sound, light, timers 聲音、燈號、計時器
| | |
|---|---|
| `sound.tone(freq, seconds)` | tone in Hz; options `volume=100`, `wait=False` (do not wait) |
| `sound.stop()` | stop sound |
| `light.green()` / `light.orange()` / `light.red()` | brick status light; option `pulse=True` |
| `light.off()` | light off |
| `timer(1).reset()` | timers 1–8 start at program start |
| `gyro(2).reset()` | gyro angle to 0 |

## Expressions 運算式

Numbers: `12`, `-3.5`, `1e3`. Text: `"hi"` (also `'hi'`, escapes `\"` `\\` `\n`). True/false:
`True`, `False`. Operators by precedence (low → high): `or`, `and`, `not`, comparisons
`< <= > >= == !=`, `+ -`, `* / %`, unary `-`, `**` (power, right-assoc). `%` keeps the sign of the
left number (C `fmod`, like EV3-G). Text: `+` joins (numbers are converted), `==`/`!=` compare.

Functions: `abs sqrt floor ceil round sin cos tan asin acos atan ln log min max`, `random(lo, hi)`
(whole number lo..hi), `len(xs)`. Angles for `sin cos tan asin acos atan` are in **degrees**
(as on the brick). `log` is base 10, `ln` natural.

### Sensors 感測器 (ports 1–4)
| | |
|---|---|
| `touch(1).pressed` | true/false |
| `color(3).color` / `.reflected` / `.ambient` | colour 0 none 1 black 2 blue 3 green 4 yellow 5 red 6 white 7 brown / light 0–100 |
| `ultrasonic(4).cm` / `.inches` | distance |
| `gyro(2).angle` / `.rate` | degrees / degrees per second |
| `infrared(4).proximity` | 0–100 |
| `button.up .down .left .right .center .back .any` | brick button pressed (true/false). The BACK button normally aborts a running program on the brick. |
| `button.id` | 0 none, 1 left, 2 center, 3 right, 4 up, 5 down |
| `timer(1)` | seconds since reset |
| `motor.B.degrees` / `.rotations` / `.speed` | rotation sensor / current speed (-100..100) |

## Errors 錯誤訊息

Errors carry line and column, e.g. `第 3 行第 5 欄：錯誤：沒有叫做「scor」的變數（先用 var scor = 0 宣告）`
(English: `3:5: error: Unknown variable 'scor' (declare it first: var scor = 0)`). Several errors
are reported at once. Message keys live in `crates/ev3-ir/src/i18n.rs`.

## Round trip with blocks 與積木互轉

Text → blocks → text gives the same text in canonical form; blocks → text → blocks gives the same
program. Block ids are assigned in reading order when text is parsed. EV3-G blocks that cannot be
expressed (imported from `.ev3`) appear as `# [EV3-G block not supported: ...]` comments in text
and are kept unchanged when exporting back to EV3-G.
