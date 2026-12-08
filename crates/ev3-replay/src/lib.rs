//! Plays a recorded round again: the program (`.rbf`) runs in the simulator with `rp_mode = 1`
//! and takes its moves from `rp_log` instead of the sensors (see
//! `tools/fish_duel_dx/replay.ev3s.in` for the program side; the program goes into that mode
//! when LEFT and RIGHT are held down while it starts). The result is a film: the LCD
//! ten times per second, the brick light and every tone with its time.
//!
//! The program must have these number globals (their byte offsets are passed in): `rp_log`
//! (array), `rp_seed`, `rp_mode`, `rp_n` (ticks done) and `rp_check`. Which inputs it records
//! (motors, sensors, buttons; any number of channels) is up to the program.

use ev3_vm::{BrickButton, RunState, SoundEventKind, Vm, VmConfig};
use wasm_bindgen::prelude::*;

/// Bytes of one LCD picture (firmware layout: 128 rows of 23 bytes, lowest bit = left pixel).
pub const FRAME_BYTES: usize = 23 * 128;
/// Seconds the program gets to start before the moves are handed over.
const BOOT: f64 = 0.5;
/// Pictures per second of the film.
const FPS: f64 = 10.0;

/// Byte offsets of the program's replay globals.
#[wasm_bindgen]
#[derive(Clone, Copy, Debug)]
pub struct Offsets {
    pub log: u32,
    pub seed: u32,
    pub mode: u32,
    pub ticks: u32,
    pub check: u32,
}

impl Offsets {
    /// Names of the globals, in the order of the fields.
    pub const NAMES: [&'static str; 5] = ["rp_log", "rp_seed", "rp_mode", "rp_n", "rp_check"];
}

#[wasm_bindgen]
impl Offsets {
    #[wasm_bindgen(constructor)]
    pub fn new(log: u32, seed: u32, mode: u32, ticks: u32, check: u32) -> Offsets {
        Offsets { log, seed, mode, ticks, check }
    }
}

/// The finished film.
#[wasm_bindgen]
pub struct Film {
    frames: Vec<u8>,
    leds: Vec<u8>,
    tones: Vec<f64>,
    check: u32,
    ticks: u32,
    round_end: f64,
}

#[wasm_bindgen]
impl Film {
    /// Number of pictures (10 per second).
    pub fn len(&self) -> usize {
        self.leds.len()
    }

    pub fn is_empty(&self) -> bool {
        self.leds.is_empty()
    }

    /// All pictures one after the other, `FRAME_BYTES` each.
    pub fn frames(&self) -> Vec<u8> {
        self.frames.clone()
    }

    /// Brick light per picture (0 off, 1 green, 2 red, 3 orange, 4-6 the same flashing,
    /// 7-9 pulsing).
    pub fn leds(&self) -> Vec<u8> {
        self.leds.clone()
    }

    /// Tones as groups of four numbers: start in seconds, frequency in Hz, length in seconds,
    /// volume 0..100.
    pub fn tones(&self) -> Vec<f64> {
        self.tones.clone()
    }

    /// The program's check value at the end of the round (compare with the recording's).
    pub fn check(&self) -> u32 {
        self.check
    }

    /// Ticks the program played.
    pub fn ticks(&self) -> u32 {
        self.ticks
    }

    /// Second of the film at which the round was over.
    pub fn round_end(&self) -> f64 {
        self.round_end
    }
}

/// Runs `rbf` with the recorded `moves` (`channels` numbers per tick) and `seed`. `tail` =
/// seconds of film after the round (result screen). Which inputs the channels are is the
/// program's business: it reads none of them during a replay.
#[wasm_bindgen]
pub fn replay(rbf: &[u8], at: &Offsets, moves: &[f32], channels: u32, seed: u32, tail: f64) -> Result<Film, String> {
    if channels == 0 || !moves.len().is_multiple_of(channels as usize) {
        return Err("the recording is not complete".into());
    }
    let ticks = (moves.len() / channels as usize) as u32;
    let mut vm = Vm::new(rbf, VmConfig::default()).map_err(|e| e.to_string())?;
    let run = |vm: &mut Vm, t: f64| match vm.run_until(t) {
        RunState::Error(e) => Err(format!("the program stopped: {e}")),
        _ => Ok(()),
    };
    // LEFT + RIGHT at the start = "this is a replay"; the program then waits for the moves
    vm.set_button(BrickButton::Left, true);
    vm.set_button(BrickButton::Right, true);
    run(&mut vm, BOOT)?;
    vm.set_button(BrickButton::Left, false);
    vm.set_button(BrickButton::Right, false);
    let handle = vm.global_i16(at.log);
    if vm.global_f32(at.mode) != 1.0 || !vm.set_global_f32(at.seed, seed as f32) || !vm.set_array_f32(handle, moves) {
        return Err("this program cannot take a replay".into());
    }
    let mut film = Film { frames: vec![], leds: vec![], tones: vec![], check: 0, ticks: 0, round_end: 0.0 };
    let mut end: Option<f64> = None;
    // generous limit: the round in real time plus the countdown, twice over
    let limit = BOOT + 2.0 * (ticks as f64 / 10.0 + 10.0) + tail;
    let mut n = 0u32;
    loop {
        n += 1;
        let t = BOOT + n as f64 / FPS;
        run(&mut vm, t)?;
        film.frames.extend_from_slice(vm.lcd().as_bytes());
        film.leds.push(vm.led());
        if end.is_none() && vm.global_f32(at.ticks) as u32 >= ticks {
            end = Some(t);
            film.round_end = t - BOOT;
        }
        if end.is_some_and(|e| t >= e + tail) {
            break;
        }
        if t > limit {
            return Err("the replay did not reach the end of the round".into());
        }
    }
    film.check = vm.global_f32(at.check) as u32;
    film.ticks = vm.global_f32(at.ticks) as u32;
    for s in vm.sound_log() {
        if s.kind == SoundEventKind::Tone && s.time >= BOOT {
            film.tones.extend([s.time - BOOT, s.frequency as f64, s.duration_ms as f64 / 1000.0, s.volume as f64]);
        }
    }
    Ok(film)
}
