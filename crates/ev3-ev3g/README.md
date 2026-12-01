# ev3-ev3g – EV3-G (.ev3) export / import

IR (`ev3_ir::Program`) ⇄ LEGO MINDSTORMS EV3-G 1.4.5 project (`.ev3` zip), plus a structural
validator and a probe set for testing in real EV3-G.

```rust
export_ev3(&Program, &ExportOptions) -> Result<Export, ExportError>   // Export { bytes, program_xml, project_xml, program_file, warnings, block_count }
validate_ev3p(&str) -> ValidationReport                                // { problems, warnings, scopes, nodes, wires, blocks, targets }
validate_ev3(&[u8]) -> ValidationReport
import_ev3(&[u8]) -> Result<Import, ImportError>                       // Import { program, warnings }
import_ev3p(&str, &[(String, String)]) -> Result<Import, ImportError>  // variables = (name, X3 type) from Project.lvprojx
probes::write_probe_set(&Path) -> io::Result<Vec<PathBuf>>
```

`ExportOptions { project_title, copyright_year, sensor_compare_modes, max_blocks, max_program_bytes }`
(`Default`: "Project", "2018", true, 100, 200 000). Warnings are `code: message` strings
(`ev3g.*` codes, English; the GUI can translate by code).

**Nothing here has been opened in real EV3-G by this crate yet.** Evidence levels below are the
levels of the *block recipes*, taken from `reference/py-generator/skill-references/generated-block-xml.md`
and the real files in `reference/`.

## Project container (decisions)

* Files at the zip root: `___CopyrightYear`, `___ProjectTitle`, `<name>.ev3p`, `Project.lvprojx`
  (deflate, fixed 1980 timestamps → byte-identical output for identical input).
* **No `Activity.x3a` / `ActivityAssets.laz`** and no SourceFileReference / DefinitionReference /
  Namespace entries for them (VERIFIED.md: they crash EV3-G on large programs).
* `.ev3p` and `.lvprojx`: UTF-8 with BOM, CRLF, head/tail copied from the template project.
* Program file name = IR program name reduced to `[A-Za-z0-9_]` (fallback `Program`).
* Variables are declared in `<NamedGlobalData>` (`X3Numeric`, `X3Boolean`, `X3String`,
  `X3NumericArray`). EV3-G starts variables at 0 / False / "" / []; non-default initial values are
  written as Set blocks at the start of the first Start block (warning when there are several
  Start blocks: they all start at the same time).
* Ids: one counter for the whole file (`nN`, `wN`, `DN`), unique in every scope except the per-loop
  built-ins `n0` (LoopIndex) and `n1` (stop condition), like the ev3lib files that opened. The
  counter starts above every id found in preserved XML.
* Layout: port of ev3lib (`CHAIN_Y = 41`, loop width `47 + body + stop + 34`, switch cases
  stacked, case width ≥ 203); left-to-right chains; several Start blocks stacked vertically.
* Size: warning above `max_blocks` (100) or `max_program_bytes` (200 KB). A block costs ~2 KB of XML.
  EV3-G 1.4.5 opened 74–104-block generated files and crashed / hung on 224+ (notes).
* Every export is run through `validate_ev3p`; a problem is returned as `ExportError::Internal`.

## IR → EV3-G mapping

| IR | EV3-G |
|---|---|
| thread | one `StartBlock` each (`X3\.Lib:StartBlockTest`) |
| `x = e` | Global Set (Single / Boolean / String / NumericArray) |
| variable read | Global Get, **read once per scope and fanned out** (`B(0)` branches, VERIFIED syntax); the cache is dropped for a variable after it is written, after a nested loop/switch that writes it, and never used for variables shared between threads |
| numeric expression | Math Advanced blocks: constants inline in the equation, ≤ 4 wired inputs (letters a b c d = X Y C D, assigned in order of first use, never by text replace); larger trees are split (largest sub-tree with 2–4 inputs first). `min/max(a,b)` = `(a+b∓abs(a-b))/2`. Powers and negations always in parentheses (`a%(2^c)` rule); negative literal `(-3)`, negated literal `(-(3))` |
| comparison | Compare blocks (`Comparison_*`), result terminals always present |
| `and / or / not`, bool `==`/`!=` | Logic Operations (`Boolean_And/Or/Not`, `XOr`, `Not(XOr)`) |
| `random(lo, hi)` | Random Numeric (`RandomSingle`) |
| text `+` | Text Merge (`ConcatenateStrings`, 3 inputs per block, left spine flattened); numbers/bools wired into text inputs |
| sensors | Measure blocks (ColorValue, ColorReflected/AmbientIntensity, DistanceCM/Inches, GyroDegrees/Rate, IRProximity, TimerValue, RotationValue, RotationValueRotations, MotorSpeedSensor, ButtonValue); `touch(p).pressed` = TouchCompare (state 1) `Result`; `button.x` = ButtonCompare (`[id]`, Action 1) `Result`; `button.any` = `[1,2,3,4,5]`; `button.back` is an error (not readable in EV3-G) |
| `if/elif/else` | Logic switch (`CaseSelector_Boolean`, cases True/False, default = True); elif = nested switch. When the condition is one sensor comparison with a constant (`touch(1).pressed`, `ultrasonic(4).cm < 20`, …) the sensor Compare block itself is the selector. `text == "lit"` → Text switch (`CaseSelector_String`, case `"lit"` + default case) |
| `repeat N` | Count loop (`StopAfterNumberIterations`); constant N rounded, N < 1 not exported; computed N wired into `Iterations To Run` inside the loop (a hidden variable `_repeatK` set before the loop if the body changes it); warning: EV3-G count loops run at least once |
| `forever` | loop with `StopNever` |
| `forever` whose last statement is `if c: break` | do-while loop stopped by `c` (`StopIfTrue` wired, or the sensor Compare block as stop condition) |
| `while c` / `repeat until c` | `loop { s = stop condition; switch s { True: — False: body } } until s` (one evaluation per iteration, no interrupt). For `while`, `s = not c` with comparisons folded (`x < 5` → `x >= 5`) |
| `break` | Loop Interrupt (`ToggleInterrupt`, InterruptName of the innermost loop; loops are named 01, 02, …) |
| `wait s` | `ConfigurableWaitFor` `TimeCompare` (VERIFIED) |
| `wait until <sensor compare>` | `ConfigurableWaitFor` with the sensor Compare block (Touch, Button, Color set, Reflected, Ambient, Ultrasonic cm/in, Gyro angle/rate, IR proximity, Timer, Rotation degrees/rotations, Motor speed) |
| `wait until <other condition>` | polling loop: `StopIfTrue` wired from the condition computed inside the loop |
| motors | Large / Medium Motor blocks (On = `MotorUnlimited`, On for Degrees/Rotations/Seconds, Off with Brake At End), `motor.X.raw` = Unregulated Motor (`RawMotorOn`), reset = `RotationReset` |
| tank / steer | Move Tank / Move Steering (ports always written ascending `1.B+C`; a descending pair swaps the speeds / negates steering, with a warning) |
| display | DisplayString (Text hidden when constant, first plug + `Wired_…` marker when wired), DisplayLine, DisplayRect, DisplayCircle, DisplayPoint; font = Size 0/1/2; `screen.clear()` is merged into the next display block (`Clear Screen` = True) or written as DisplayPoint(Clear, Invert) (a blank screen). The EV3-G "Reset Screen" (`DisplayClear`) is **not** used: it calls `PBrickUIInitRun` (shows the running-program screen). `screen.update()` dropped (every EV3-G display block updates) |
| sound | `PlayTone` (Play Type 0 = wait, 1 = play once), `PlaySoundStop` |
| light | `LedOn` (Color 0 green / 1 orange / 2 red, Pulse), `LedOff` |
| `timer(t).reset()`, `gyro(p).reset()` | `TimerReset`, `GyroReset` |
| `stop` | Stop Program (`StopBlock`, no SequenceOut; statements after it are dropped with a warning; inside a loop the stop condition is left unconnected) |
| My Blocks (functions) | **inlined** at every call (EV3-G My Block files are not verified); parameters become hidden globals `<block>_<param>` set at the call site |
| comments | dropped with a warning (no saved sample of a comment) |
| `Unsupported { target, xml }` | the preserved element (block, loop, or selector + switch) is written back with new ids, new position, old `Wire` attributes of its own terminals removed and new sequence wires |

## EV3-G → IR (import)

* Threads = Start blocks sorted top-to-bottom; blocks not connected to a Start block are skipped (warning).
* Chains are followed along sequence wires; data operations become expressions inlined into
  their consumer; a temporary `_tN` is introduced only when inlining would change the meaning
  (sensor/random value used twice, or a variable it reads is written before the last use).
  Logic → number wires become `_t = 0; if c: _t = 1`.
* Leading constant Set blocks of the first thread become initial values (inverse of the export).
* Loops: `StopNever` → `forever`; `StopIfTrue` → `forever: …; if c: break` (empty body → `wait until c`;
  the exporter's pre-checked shape → `while` / `repeat until`); Count → `repeat`; sensor stops →
  `if <compare>: break`; Loop Index wired → hidden counter variable. Other stop modes → Unsupported.
* Switches: Logic / sensor Compare → `if/else`; Numeric / Text / sensor Measure → `if/elif` chain on the
  value (default case = `else`). Loop Interrupt of the innermost loop → `break`.
* Math Advanced equations are parsed (`equation.rs`); `(P+Q±abs(P-Q))/2` → `max/min`; basic Math,
  Round (nearest/up/down), Range, Random Logic (`random(1,100) <= p`), Text Merge, arrays
  (read/write/append/length, constant arrays at the start → initial value), constants.
* Wired Brake / Fill / Invert / Clear Screen / Pulse flags → `if c: <block with True> else: <with False>`.
* Unsupported (kept as XML, warning): Display file / grid text, sound file / note, LED reset, Change and
  bumped modes, raw sensor, third-party blocks, Truncate, Boolean arrays, wired ports, Move blocks on a
  port that is also driven as a medium motor, …

Round trip (tests): `import(export(p))` equals `p` after this normalisation (applied to both sides):
functions inlined, comments and `screen.update()` dropped, `while c` ≡ `repeat until (not c)`,
`forever: if c: break` ≡ `wait until c`, `screen.text(5, …)` ≡ `screen.text("5", …)`, statements after
`stop` dropped, leading constant assignments of the main thread ≡ initial values.

## Validator

Port of `check.py`: per-scope duplicate node/wire ids, wire joints syntax (`N v h B`, fractional
`v/h` seen in real files), every wire end exists, has the `Wire` attribute and the right direction
(first end Output, others Input), terminals refer to existing wires. Plus: Math equations parse,
switch ↔ selector pairing, default case exists, loops have LoopIndex + StopCondition.
`warnings` (allowed in real files, never in our exports): unconnected blocks, ids reused across
scopes, targets outside the recipe table, terminal lists that differ from the recipe, Activity files.
`validate_ev3` also checks: files at the zip root, Project.lvprojx references every `.ev3p` and
vice versa, every variable used is declared with the right type.
All mindpile samples and the three template projects pass (`problems` empty).

## Probe set (`probes::write_probe_set`)

`probe_01_numeric_switch`, `02_constants`, `03_math_wired`, `04_fan_out`, `05_logic_switch`,
`06_nested_switch`, `07_loop_logic_stop`, `08_count_loop`, `09_loop_interrupt`, `10_wait_time`,
`11_wait_touch`, `12_wait_button`, `13_display`, `14_sound`, `15_light`, `16_large_motor`,
`17_medium_motor`, `18_move_tank`, `19_move_steer`, `20_sensor_color`, `21_sensor_ultrasonic`,
`22_sensor_gyro`, `23_sensor_infrared`, `24_motor_reads`, `25_timer_buttons`, `26_variables`,
`27_arrays`, `28_threads`, `29_while_loop`, `30_wait_ultrasonic`, `31_wait_color`,
`32_wait_reflected`, `33_wait_gyro`, `34_wait_timer`, `35_wait_rotation`, `36_wait_infrared`,
`37_wait_logic`, `38_text_merge`, `39_stop_block`, `40_sensor_switch`, `41_compare_logic`,
`42_random`, `43_my_block_inlined`, `44_repeat_variable`, `45_touch_value`, `46_loop_sensor_stop`.
Open each in EV3-G; when one crashes, the recipes it uses (table below) are the suspects.

## Recipe table

Status: [opened] = a generated file with this recipe opened in EV3-G 1.4.5; [sample] = copied
from a real saved `.ev3p` (mindpile samples); [vix] = terminal list only from the `.vix`
`<DataItem>`s / `blocks.xml`. Context notes: TouchCompare as switch selector is [sample], as wait
only an external sample (caian11/projeto-si); every other sensor Compare block used as wait /
selector / stop is [vix]; Logic switch (`CaseSelector_Boolean`), Count loop, Loop Interrupt,
Stop Program inside a switch case and number/logic wires into text inputs are new and only
covered by the probes.

| target | status | kind | use | note |
|---|---|---|---|---|
| `X3.Lib:StartBlockTest` | [opened] | StartBlock | export+import |  |
| `LoopIndex.vix` | [opened] | LoopIndex | export+import |  |
| `StopNever.vix` | [opened] | Stop | export+import |  |
| `StopIfTrue.vix` | [opened] | Stop | export+import |  |
| `StopAfterNumberIterations.vix` | [vix] | Stop | export+import | Count loop |
| `TimeCompare.vix` | [opened] | Wait | export+import |  |
| `ToggleInterrupt.vix` | [vix] | Method | export+import | Loop Interrupt (break) |
| `CaseSelector_Numeric.vix` | [opened] | Selector | export+import |  |
| `CaseSelector_Boolean.vix` | [vix] | Selector | export+import | Logic switch |
| `CaseSelector_String.vix` | [sample] | Selector | export+import | Text switch |
| `StopBlock.vix` | [sample] | Method | export+import | Stop Program; has no SequenceOut |
| `X3.Lib:GlobalGetSingle` | [opened] | Method | export+import |  |
| `X3.Lib:GlobalSetSingle` | [opened] | Method | export+import |  |
| `X3.Lib:GlobalGetBoolean` | [sample] | Method | export+import |  |
| `X3.Lib:GlobalSetBoolean` | [sample] | Method | export+import |  |
| `X3.Lib:GlobalGetString` | [sample] | Method | export+import |  |
| `X3.Lib:GlobalSetString` | [sample] | Method | export+import |  |
| `X3.Lib:GlobalGetNumericArray` | [sample] | Method | export+import |  |
| `X3.Lib:GlobalSetNumericArray` | [sample] | Method | export+import |  |
| `X3.Lib:GlobalGetBooleanArray` | [sample] | Method | import |  |
| `X3.Lib:GlobalSetBooleanArray` | [sample] | Method | import |  |
| `X3.Lib:GlobalConstSingle` | [sample] | Method | import |  |
| `X3.Lib:GlobalConstBoolean` | [sample] | Method | import |  |
| `X3.Lib:GlobalConstString` | [sample] | Method | import |  |
| `X3.Lib:GlobalConstNumericArray` | [sample] | Method | import |  |
| `X3.Lib:GlobalConstBooleanArray` | [sample] | Method | import |  |
| `ArrayReadAtIndex.vix` | [sample] | Method | export+import |  |
| `ArrayWriteAtIndex.vix` | [sample] | Method | export+import |  |
| `ArrayBuild.vix` | [sample] | Method | export+import | Array Append |
| `ArrayGetSize.vix` | [sample] | Method | export+import | Array Length |
| `ArrayReadAtIndexBoolean.vix` | [sample] | Method | import |  |
| `ArrayWriteAtIndexBoolean.vix` | [sample] | Method | import |  |
| `ArrayBuildBoolean.vix` | [sample] | Method | import |  |
| `ArrayGetSizeBoolean.vix` | [sample] | Method | import |  |
| `…_MathEquation.vix` | [opened] | Method | export+import | Math Advanced; inputs X/Y/C/D = letters a/b/c/d |
| `Comparison_Equal.vix` | [sample] | Method | export+import |  |
| `Comparison_NotEqual.vix` | [sample] | Method | export+import |  |
| `Comparison_Greater.vix` | [sample] | Method | export+import |  |
| `Comparison_GreaterEqual.vix` | [sample] | Method | export+import |  |
| `Comparison_Less.vix` | [opened] | Method | export+import |  |
| `Comparison_LessEqual.vix` | [sample] | Method | export+import |  |
| `Boolean_And.vix` | [sample] | Method | export+import |  |
| `Boolean_Or.vix` | [sample] | Method | export+import |  |
| `Boolean_XOr.vix` | [sample] | Method | export+import |  |
| `Boolean_Not.vix` | [sample] | Method | export+import |  |
| `RandomSingle.vix` | [opened] | Method | export+import |  |
| `ConcatenateStrings.vix` | [sample] | Method | export+import | Text Merge |
| `RandomBoolean.vix` | [sample] | Method | import |  |
| `Arithmetic_Add.vix` | [sample] | Method | import |  |
| `Arithmetic_Subtract.vix` | [sample] | Method | import |  |
| `Arithmetic_Multiply.vix` | [sample] | Method | import |  |
| `Arithmetic_Divide.vix` | [sample] | Method | import |  |
| `Arithmetic_AbsoluteValue.vix` | [sample] | Method | import |  |
| `Arithmetic_SquareRoot.vix` | [sample] | Method | import |  |
| `Arithmetic_Power.vix` | [sample] | Method | import |  |
| `Round_Nearest.vix` | [sample] | Method | import |  |
| `Round_Up.vix` | [sample] | Method | import |  |
| `Round_Down.vix` | [sample] | Method | import |  |
| `Round_Truncate.vix` | [sample] | Method | import |  |
| `InsideRange.vix` | [sample] | Method | import |  |
| `OutsideRange.vix` | [sample] | Method | import |  |
| `TouchValue.vix` | [vix] | Method | import |  |
| `ButtonValue.vix` | [opened] | Method | export+import |  |
| `ColorValue.vix` | [sample] | Method | export+import |  |
| `ColorReflectedIntensity.vix` | [vix] | Method | export+import |  |
| `ColorAmbientIntensity.vix` | [vix] | Method | export+import |  |
| `DistanceCM.vix` | [vix] | Method | export+import |  |
| `DistanceInches.vix` | [vix] | Method | export+import |  |
| `GyroDegrees.vix` | [vix] | Method | export+import |  |
| `GyroRate.vix` | [vix] | Method | export+import |  |
| `IRProximity.vix` | [vix] | Method | export+import |  |
| `TimerValue.vix` | [opened] | Method | export+import |  |
| `RotationValue.vix` | [opened] | Method | export+import |  |
| `RotationValueRotations.vix` | [vix] | Method | export+import |  |
| `MotorSpeedSensor.vix` | [vix] | Method | export+import |  |
| `RawSensorValue.vix` | [sample] | Method | import |  |
| `TouchCompare.vix` | [opened] | Compare | export+import | opened as value block (fishing3); switch selector [sample]; wait [external sample] |
| `ButtonCompare.vix` | [opened] | Compare | export+import | opened as loop stop |
| `ColorCompare.vix` | [vix] | Compare | export+import |  |
| `ColorReflectedIntensityCompare.vix` | [vix] | Compare | export+import |  |
| `ColorAmbientIntensityCompare.vix` | [vix] | Compare | export+import |  |
| `DistanceCMCompare.vix` | [vix] | Compare | export+import |  |
| `DistanceInchesCompare.vix` | [vix] | Compare | export+import |  |
| `GyroAngleCompare.vix` | [vix] | Compare | export+import |  |
| `GyroRateCompare.vix` | [vix] | Compare | export+import |  |
| `IRProximityCompare.vix` | [vix] | Compare | export+import |  |
| `TimerCompare.vix` | [vix] | Compare | export+import |  |
| `RotationDegreesCompare.vix` | [vix] | Compare | export+import |  |
| `RotationRotationsCompare.vix` | [vix] | Compare | export+import |  |
| `MotorSpeedCompare.vix` | [vix] | Compare | export+import |  |
| `MotorUnlimited.vix` | [sample] | Method | export+import |  |
| `MotorDistance.vix` | [sample] | Method | export+import |  |
| `MotorDistanceRotations.vix` | [opened] | Method | export+import |  |
| `MotorTime.vix` | [sample] | Method | export+import |  |
| `MotorStop.vix` | [opened] | Method | export+import |  |
| `MediumMotorUnlimited.vix` | [sample] | Method | export+import |  |
| `MediumMotorDistance.vix` | [sample] | Method | export+import |  |
| `MediumMotorDistanceRotations.vix` | [sample] | Method | export+import |  |
| `MediumMotorTime.vix` | [sample] | Method | export+import |  |
| `MediumMotorStop.vix` | [sample] | Method | export+import |  |
| `RawMotorOn.vix` | [opened] | Method | export+import | Unregulated Motor |
| `RotationReset.vix` | [opened] | Method | export+import |  |
| `MoveTankMode.vix` | [sample] | Method | export+import |  |
| `MoveTankDistance.vix` | [sample] | Method | export+import |  |
| `MoveTankDistanceRotations.vix` | [sample] | Method | export+import |  |
| `MoveTankTime.vix` | [sample] | Method | export+import |  |
| `MoveTankStop.vix` | [sample] | Method | export+import |  |
| `MoveUnlimited.vix` | [sample] | Method | export+import |  |
| `MoveDistance.vix` | [sample] | Method | export+import |  |
| `MoveDistanceRotations.vix` | [sample] | Method | export+import |  |
| `MoveTime.vix` | [sample] | Method | export+import |  |
| `MoveStop.vix` | [sample] | Method | export+import |  |
| `DisplayString.vix` | [opened] | Method | export+import | Display Text (pixels); wired Text = first plug + Wired_ marker [opened in Dino] |
| `DisplayLine.vix` | [opened] | Method | export+import |  |
| `DisplayRect.vix` | [opened] | Method | export+import |  |
| `DisplayCircle.vix` | [sample] | Method | export+import |  |
| `DisplayPoint.vix` | [sample] | Method | export+import |  |
| `DisplayClear.vix` | [sample] | Method | import |  |
| `DisplayStringGrid.vix` | [sample] | Method | import |  |
| `DisplayFile.vix` | [sample] | Method | import |  |
| `PlayTone.vix` | [opened] | Method | export+import | Play Type 0 = wait for completion, 1 = play once |
| `PlaySoundStop.vix` | [sample] | Method | export+import |  |
| `PlayNote.vix` | [sample] | Method | import |  |
| `PlaySoundFile.vix` | [sample] | Method | import |  |
| `LedOn.vix` | [sample] | Method | export+import | Color 0 green, 1 orange, 2 red |
| `LedOff.vix` | [sample] | Method | export+import |  |
| `LedReset.vix` | [sample] | Method | import |  |
| `TimerReset.vix` | [vix] | Method | export+import |  |
| `GyroReset.vix` | [vix] | Method | export+import |  |

## Known limitations

* Not opened in real EV3-G: every [vix] recipe, Logic switches, Count loops, Loop Interrupts,
  sensor-compare waits/selectors other than Touch/Button, wired text inputs other than Display Text.
* Text comparison only as `if text == "literal"` (Text switch); elsewhere an export error.
* `button.back` cannot be exported. EV3-G count loops run at least once (computed counts < 1).
* My Blocks are inlined (bigger programs); comments are lost.
* Import keeps unknown blocks as XML (`Unsupported`); data wires into them are lost (warning).
* Fractional numeric-switch values: EV3-G converts to Int32, the importer compares with `==`.
