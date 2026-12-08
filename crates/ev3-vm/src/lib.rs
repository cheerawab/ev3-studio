//! Deterministic LEGO MINDSTORMS EV3 brick simulator that executes `.rbf` bytecode.
//!
//! The interpreter follows the lms2012 firmware sources (`reference/lms2012`, not part of this
//! repository) function by function; the functions it re-implements are named in comments
//! (`PrimParPointer`, `mSchedCtrl`, `cMoveFto8`, `dLcdDrawLine`, ...). See `README.md` of this
//! crate for what is modelled, which constants are estimates and what still needs measuring on a
//! real brick.
//!
//! ```no_run
//! use ev3_vm::{Vm, VmConfig, RunState};
//! let rbf = std::fs::read("prog.rbf").unwrap();
//! let mut vm = Vm::new(&rbf, VmConfig::default()).unwrap();
//! assert_eq!(vm.run_until(5.0), RunState::Finished);
//! println!("{}", vm.lcd().to_ascii());
//! ```

mod cfmt;
mod devices;
mod font;
mod lcd;
mod ops;
mod vm;

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub use lcd::{Lcd, LCD_BUFFER_SIZE, LCD_HEIGHT, LCD_WIDTH};
pub use vm::Vm;
pub use font::{fallback_bitmap, FONT_FILES, FONT_SIZES};

/// Simulator configuration. Every number marked "estimate" has not been measured on a brick.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VmConfig {
    /// Bytecode instructions per second of virtual time (ESTIMATE, default 1 000 000; the
    /// real rate has not been measured yet, see docs/VERIFIED.md).
    pub instructions_per_second: f64,
    /// Directory with the brick font bitmaps (`brick_font_2011_v1.3-regular.bmp`,
    /// `brick_font_2011_v1.3-bold.bmp`, `brick_font_LARGE.bmp`, `small_font.bmp`). `None` =
    /// original fallback font with the same cell sizes.
    pub font_dir: Option<PathBuf>,
    /// Brick font BMP files given as bytes (normal, bold, large, tiny; same format as the files in
    /// `font_dir`). An empty entry keeps the original fallback font for that size. Takes
    /// precedence over `font_dir` (the browser/WASM build has no file system).
    #[serde(default)]
    pub font_bmps: Option<Vec<Vec<u8>>>,
    /// Seed for the glibc `rand()` emulation used by `RANDOM` (1 = the sequence of the first
    /// program run after the brick booted, because the firmware never calls `srand`).
    pub seed: u64,
    /// Motor type per output port A..D.
    pub motor_types: [MotorType; 4],
    /// Load on all motors, 0.0 (free running) .. 0.9: unregulated (POWER) motors run this
    /// fraction slower, regulated (SPEED) motors cannot exceed `(1 - load) * max speed`.
    pub motor_load: f64,
    /// Extra cost of LCD drawing in instruction-equivalents per pixel touched (ESTIMATE 0.1).
    pub draw_cost_per_pixel: f64,
    /// Value of the brick's microsecond clock (`TIMER_READ_US`) at program start
    /// (ESTIMATE/assumption: 60 s of uptime).
    pub clock_base_us: u64,
    /// Model the firmware "run screen" (cUiRunScreen) that is drawn 100 ms after start when the
    /// program has not drawn anything yet. Our placeholder graphics are original, not LEGO's.
    pub run_screen: bool,
    /// Program name shown on the run screen.
    pub program_name: String,
    /// A short press of BACK stops the program (what the brick's UI program does).
    pub back_button_stops: bool,
    /// Time a UART sensor (colour, ultrasonic, gyro, IR) is busy after a mode change
    /// (ESTIMATE 0.03 s).
    pub sensor_mode_switch_s: f64,
    /// Playing time assumed for a sound file (`SOUND(PLAY)`), ESTIMATE 0.5 s.
    pub sound_file_duration_s: f64,
    /// Free user memory in KB used by the allocation check of `ARRAY(CREATE..)`
    /// (cMemoryMalloc: 6000 KB minus used flash; ESTIMATE 5000).
    pub memory_free_kb: u32,
}

impl Default for VmConfig {
    fn default() -> Self {
        VmConfig {
            instructions_per_second: 1_000_000.0,
            font_dir: None,
            font_bmps: None,
            seed: 1,
            motor_types: [MotorType::Large, MotorType::Large, MotorType::Large, MotorType::Large],
            motor_load: 0.0,
            draw_cost_per_pixel: 0.1,
            clock_base_us: 60_000_000,
            run_screen: true,
            program_name: String::new(),
            back_button_stops: true,
            sensor_mode_switch_s: 0.03,
            sound_file_duration_s: 0.5,
            memory_free_kb: 5000,
        }
    }
}

/// EV3 motor kinds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MotorType {
    Large,
    Medium,
}

/// State of the simulated program.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RunState {
    Running,
    Finished,
    /// The program stopped because of an error (firmware: FAIL/INSTR break or a simulator
    /// limitation); the message names the object and byte offset.
    Error(String),
}

/// Errors of [`Vm::new`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum VmError {
    /// The bytes are not a usable `.rbf` image.
    Image(String),
    /// A font file could not be loaded from `font_dir`.
    Font(String),
    /// Invalid configuration value.
    Config(String),
}

impl std::fmt::Display for VmError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            VmError::Image(m) => write!(f, "invalid image: {m}"),
            VmError::Font(m) => write!(f, "font: {m}"),
            VmError::Config(m) => write!(f, "config: {m}"),
        }
    }
}
impl std::error::Error for VmError {}

/// Brick buttons with the firmware numbering (bytecodes.h `UP_BUTTON` .. `BACK_BUTTON`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum BrickButton {
    Up = 1,
    Enter = 2,
    Down = 3,
    Right = 4,
    Left = 5,
    Back = 6,
}

impl BrickButton {
    /// Index of the hardware button (c_ui.c `MappedToReal`).
    pub fn real_index(self) -> usize {
        self as usize - 1
    }
}

/// Sensor attached to an input port.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SensorKind {
    None,
    /// EV3 touch sensor (type 16): mode 0 = pressed 0/1, mode 1 = bump count.
    Touch,
    /// EV3 colour sensor (type 29): 0 reflected %, 1 ambient %, 2 colour 0..7, 3 raw reflected,
    /// 4 RGB raw.
    Color,
    /// EV3 ultrasonic sensor (type 30): 0 cm, 1 inch, 2 listen.
    Ultrasonic,
    /// EV3 gyro sensor (type 32): 0 angle, 1 rate, 2 fast, 3 angle+rate, 4 calibration. The angle
    /// is reset when the mode changes (as on the real sensor).
    Gyro,
    /// EV3 infrared sensor (type 33): 0 proximity, 1 seek, 2 remote.
    Infrared,
}

impl SensorKind {
    /// Firmware device type number.
    pub fn type_id(self) -> i8 {
        match self {
            SensorKind::None => 126,
            SensorKind::Touch => 16,
            SensorKind::Color => 29,
            SensorKind::Ultrasonic => 30,
            SensorKind::Gyro => 32,
            SensorKind::Infrared => 33,
        }
    }
}

/// Motor state for the host.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct MotorState {
    /// Shaft position in degrees (absolute, never reset by the program).
    pub degrees: f64,
    /// Rotation speed in degrees per second.
    pub speed: f32,
    /// Commanded power / speed in percent (-100..100), 0 when stopped.
    pub power: f32,
    /// The motor is driven (not coasting or braking).
    pub running: bool,
    /// A STEP/TIME/SYNC command is in progress (what OUTPUT_READY waits for).
    pub busy: bool,
    /// Rotation count the program reads (TachoSensor: cleared by "reset rotation" /
    /// OUTPUT_CLR_COUNT, unlike `degrees`).
    pub count: i32,
}

/// One `UI_DRAW(TEXT/VALUE/VIEW_VALUE)` call.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TextEvent {
    /// Virtual time in seconds.
    pub time: f64,
    pub x: i16,
    pub y: i16,
    /// Font (0 normal, 1 small/bold, 2 large, 3 tiny).
    pub font: u8,
    pub text: String,
    /// Colour (1 = foreground/black, 0 = background).
    pub color: u8,
}

/// Kind of a sound event.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SoundEventKind {
    Tone,
    File,
    RepeatFile,
    Break,
}

/// One `SOUND(...)` call.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SoundEvent {
    /// Virtual time in seconds.
    pub time: f64,
    pub kind: SoundEventKind,
    /// Tone frequency in Hz (0 for files / break).
    pub frequency: u16,
    /// Tone duration in ms (0 = until SOUND(BREAK)).
    pub duration_ms: u16,
    /// Volume 0..100.
    pub volume: u8,
    /// File name for `File` / `RepeatFile`.
    pub file: String,
}
