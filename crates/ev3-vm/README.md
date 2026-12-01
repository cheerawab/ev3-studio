# ev3-vm – EV3 brick simulator

Executes `.rbf` bytes (lms2012 bytecode) deterministically. The interpreter re-implements the
LEGO firmware sources in `reference/lms2012` (not part of this repository) function by function;
comments name the firmware function each piece follows (`PrimParPointer`, `mSchedCtrl`,
`ObjectCall`, `cMoveFto8`, `cMemoryArray`, `cUiDraw`, `dLcdDrawLine`, ...).

## Host API

```rust
let mut vm = Vm::new(&rbf, VmConfig::default())?;   // Result<Vm, VmError>
vm.run_until(2.0);            // -> RunState::{Running, Finished, Error(String)}
vm.run_for(0.5); vm.time(); vm.state(); vm.instructions();
vm.set_button(BrickButton::Enter, true);
vm.set_sensor(1, SensorKind::Gyro); vm.set_sensor_value(1, 0, 90.0); vm.set_touch(2, true);
vm.set_motor_position(0, 45.0); vm.hold_motor(0, true);      // motor ports 0..3 = A..D
vm.reset_devices(); vm.reset_motor(0); vm.reset_sensor(1);  // host "reset state" (see below)
vm.lcd(); vm.draw_buffer(); vm.lcd_pushes();                 // Lcd::pixel / to_png / to_ascii
vm.text_log(); vm.sound_log(); vm.motor(0); vm.led();
vm.globals(); vm.global_f32(off); vm.global_i8/i16/i32(off); vm.global_str(off); vm.array_f32(h);
```

Sensor ports in the host API are 1..4 (as printed on the brick); the bytecode uses 0..3.

`reset_devices()` is the app's "reset state" button – the robot picked up and put back: every
motor at 0° with both tacho counters 0, stopped (a running command is cancelled, so a program in
`OUTPUT_READY` goes on; a SYNC partner stops too) and not held; every sensor value 0 incl. the
touch bump count and the gyro angle relative to the last mode change; change/bump counters 0;
brick buttons released (debounced state bits too); status light green pulse while running
(green after the end). Not touched: the program (variables, timers, virtual clock, LCD, sound),
sensor kinds and modes, motor polarity / last SPEED or POWER value. `reset_motor(port 0..3)` and
`reset_sensor(port 1..4)` do the same for one port. This is a simulator feature, not firmware
behaviour.

## Modelled exactly as the firmware source does it

* Image loading (`IMGHEAD`/`OBJHEAD`), VMTHREAD/SUBCALL/BLOCK objects, BLOCKs share their
  owner's locals, object 1 starts (ProgramReset).
* Operand decoding incl. short/long constants, locals/globals, handles `@` (an invalid handle
  leaves the pointer on the handle variable, as in the firmware), addresses `&` (decoded into a
  virtual address space; no implemented opcode produces addresses), string constants 0x80/0x84,
  old-style label numbers. Constants are read through `VMInstance.Value` reinterpretation
  (a float parameter given as integer constant `1` is the bit pattern 1).
* Scheduler: round robin over RUNNING objects, slices of `PRG_PRIORITY` = 200 instructions
  (`DISABLE_PREEMPTED_VM` is defined in lms2012.h, so the 2000-instruction variant is off),
  a slice ends early on BUSY/STOP/SLEEP breaks; busy opcodes rewind the IP (TIMER_READY,
  OUTPUT_READY, SOUND_READY, OBJECT_WAIT, CALL of a busy subcall with the "new call mutex",
  READY_SI while the device is busy, WAIT_FOR_PRESS, ARRAY(FILL) on a bad handle ...).
  CALL copies parameters (CopyParsToLocals / CopyLocalsToPars incl. alignment, IN/OUT/IO,
  string truncation) and runs the callee in the same slice. The program ends when no object is
  RUNNING, on PROGRAM_STOP, on a FAIL break (e.g. ARRAY_READ out of range, failed ARRAY_WRITE
  or RESIZE) – the latter is reported as `RunState::Error`.
* Arithmetic: wrapping integer math, DIVx by zero (MAX/MIN/0), MOVE conversions with NaN
  codes (-128 / -32768 / 0x80000000 / NaN) and clamping to ±127/±32767/±2147483647,
  CP_*/JR_*/SELECT, MATH incl. ROUND (float add), TRUNC (via "%f"), trig in degrees with the
  firmware's double constants, RANDOM with glibc `rand()` (seed 1 reproduces the first program
  run after boot – the firmware never calls `srand`).
* STRINGS: VALUE_TO_STRING exactly (snprintf width/size, trailing-zero stripping incl. the
  firmware quirk that strips zeros of a truncated integer, NaN as `----`), NUMBER_TO_STRING,
  ADD, DUPLICATE, COMPARE, GET_SIZE, STRIP, SUB (incl. glibc's "(null)"), STRING_TO_VALUE
  (',' -> '.' written back), VALUE/NUMBER_FORMATTED (printf subset). Handle destinations are
  resized like `VmMemoryResize`.
* ARRAY: CREATE8/16/32/F (handle 0 is the program's memory, so arrays start at 1; allocation
  check of cMemoryMalloc), SIZE, RESIZE, DELETE, FILL, COPY, INIT8..F, READ/WRITE_CONTENT,
  READ_SIZE, ARRAY_READ/WRITE (auto-grow)/APPEND, READx/WRITEx.
* LCD: 178x128 frame in the firmware byte layout; d_lcd.c primitives with the same DATA16
  arithmetic (line, dotted line, rect, fill rect, inverse rect, circle, filled circle, pixel,
  scroll, text incl. the byte-copy path for 8-aligned glyphs that also writes "off" pixels),
  FILLWINDOW, STORE/RESTORE, VALUE / VIEW_VALUE formatting. `UPDATE` resets the font to
  NORMAL (cUiUpdateLcd) – programs must SELECT_FONT after each UPDATE.
* 10 frames/s: drawing sets ScreenBusy, UPDATE copies the draw buffer to the pending frame and
  clears ScreenBusy; a 10 ms UI tick (UPDATE_TIME2) counts DisplayTimer and pushes the pending
  frame when >= 100 ms passed and the screen is not busy; an UPDATE is pushed immediately when
  the 100 ms slot is already open. Every 400 ms the UI pushes the draw buffer if not busy.
  `lcd_pushes()` counts pushes that changed the display (dLcdExec memcmp).
* Run screen: if the program has not drawn anything, cUiRunScreen clears the screen 100 ms
  after start and animates every 100 ms. Timing is the firmware's; the graphics are an
  ORIGINAL placeholder (LEGO's bitmaps are not used). Disable with `VmConfig::run_screen`.
* Buttons: cUiUpdateButtons state machine (30 ms release debounce, ACTIVATED/BUMBED/LONGPRESS,
  auto repeat) and all UI_BUTTON sub codes; BACK short press stops the program unless
  SET_BACK_BLOCK (what ui.lms does). LED: UI_WRITE(LED); green pulse while running, green after.
* Timers: TIMER_WAIT/READY/READ (ms) and TIMER_READ_US on a virtual wall clock
  (`clock_base_us` + time).

## Estimates (not measured – must be measured on a real brick)

| constant | value | where |
|---|---|---|
| instructions per second | 1 000 000 | `VmConfig::instructions_per_second` |
| drawing cost | 0.1 instruction per pixel touched | `draw_cost_per_pixel` |
| brick clock at program start | 60 s uptime | `clock_base_us` |
| motor speed at 100 % | Large 1050 °/s, Medium 1560 °/s | `devices.rs` |
| motor time constants | Large: power 80 ms, regulated 40 ms, coast 150 ms, brake 10 ms; Medium 40/25/80/8 ms | `devices.rs` |
| minimum speed inside ramps | 10 % | `devices.rs` |
| UART sensor busy after a mode change | 30 ms | `sensor_mode_switch_s` |
| sound file length | 0.5 s | `sound_file_duration_s` |
| free memory for arrays | 5000 KB | `memory_free_kb` |
| display push slot open at program start | yes | `devices.rs` |

## Simplified / not modelled (deviations from the firmware)

* Motors: the d_pwm kernel driver is not in the reference sources, so regulation, ramps and
  synchronisation are our own first-order model. STEP/TIME commands with all steps/times 0 and
  SYNC with STEP/TIME 0 run unlimited and are **not** busy (unverified). OUTPUT_TEST uses the
  same busy flag as OUTPUT_READY (the firmware reads a second flag from the driver). SYNC: the
  full-speed motor is the master and its travel ends the command; the other motor just runs at
  the turn ratio (no position coupling); stopping one motor of a pair stops both. Polarity only
  flips commands. Braking decays speed quickly (a few degrees overshoot), it does not hold a
  position against the host. At program end all motors coast (ui.lms STOP_ALL).
* Sensors: values are set by the host per mode; PCT is the SI value clamped to 0..100, RAW is
  the SI value; requested device *types* other than 0 (keep) are ignored; motors read as input
  devices 16..19 give degrees / rotations / speed %. Calibration sub codes are accepted and
  ignored. A port without sensor reads NaN and ends the slice (firmware `SetInstructions(0)`).
* Sound: tones/files are only logged; a tone of duration 0 is treated as "until SOUND(BREAK)"
  (unverified, c_sound.c is not in the reference sources). Sound stops at program end.
* Not executed (→ `RunState::Error` "not supported by the simulator"): FILE, FILENAME, COM_*,
  MAILBOX_*, PROGRAM_START, DO, SYSTEM, BP*, TST, MEMORY_READ/WRITE, INPUT_SAMPLE/READEXT,
  UI_DRAW dialogs (NOTIFICATION, QUESTION, KEYBOARD, BROWSE, TEXTBOX, GRAPH, POPUP, VERTBAR,
  VIEW_UNIT), some UI_READ/UI_WRITE/INPUT_DEVICE sub codes. ICON/BMPFILE/PICTURE are decoded but
  draw nothing (bitmaps/files not available). Daisy-chain layers ≠ 0 are errors.
* The real brick validates the whole image before starting (cValidateProgram) and refuses to
  run a program with an unknown opcode; the simulator reports the error when the opcode is
  executed (with object, byte offset and opcode name).
* Memory: out-of-range reads/writes (which corrupt neighbouring memory on the brick) stop the
  simulation with an error; reading a string stops at the end of its memory region. New array
  elements are zero (malloc/realloc on the brick give undefined contents). Deleting handle 0
  is ignored. Constants are captured when decoded (the firmware's shared `VMInstance.Value`
  could be overwritten by a later operand).
* Polling while every thread waits is not executed: the clock jumps to the next wake-up
  (timer, 1 ms motor step, 10 ms UI tick, sensor/sound end), never past the `run_until`
  target, so `instructions()` is lower than on the brick. A running slice is completed, so the
  clock may pass the target by up to 200 instructions. After the program ends the clock stops;
  `lcd()` shows the last pushed frame (the brick would return to its menu).
* Libm: `sinf/powf/...` come from Rust; results can differ from the brick's glibc in the last
  bit. printf rounding (ties to even on the exact value) matches glibc.
* The top line (UI_DRAW TOPLINE) is recorded but not drawn.

## Fonts

`VmConfig::font_dir` loads `brick_font_2011_v1.3-regular.bmp` (NORMAL 8x9),
`brick_font_2011_v1.3-bold.bmp` (SMALL 8x8), `brick_font_LARGE.bmp` (LARGE 16x16) and
`small_font.bmp` (TINY 5x7): 24/32-bit BMP, 16 glyphs per row from 0x20, glyph cells
`(width+7)/8*8` pixels wide, dark pixel = on. Without a font directory an original 5x7 font
(drawn for this project) is placed in the same cell sizes. Tests that need the real glyphs skip
when `reference/fonts` is absent.

## To measure on a real brick

1. Instructions per second (EV3Fishing3's loop/s screen; compare with `instructions()`).
2. Motor speed at 50/100 % for Large/Medium, stop overshoot with brake/coast, ramp behaviour,
   SYNC turn ratios, OUTPUT_TEST vs OUTPUT_READY after unlimited commands.
3. Sensor mode-switch time (gyro reset idiom READY_SI mode 1 → 0).
4. `TIMER_READ_US` value at program start; whether the first UPDATE is shown immediately.
5. Tone with duration 0; what the screen shows after the program ends.
