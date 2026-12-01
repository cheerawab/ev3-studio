//! Brick devices: UI (LCD frame handling, buttons, LED, run screen), motors, sensors, sound.
//!
//! The UI part follows c_ui.c / d_lcd.c (cUiUpdate, cUiUpdateButtons, dLcdUpdate,
//! dLcdAutoUpdate, cUiRunScreen). Motors and sensors are our own physics models: the firmware's
//! motor regulation lives in the d_pwm kernel module which is not part of the reference sources,
//! so every motor constant here is an ESTIMATE (see README.md).

use crate::font::{Fonts, NORMAL_FONT, SMALL_FONT};
use crate::lcd::Lcd;
use crate::{MotorState, MotorType, SensorKind};

pub const PS_PER_MS: u64 = 1_000_000_000;
pub const UI_TICK_MS: u32 = 10; // UPDATE_TIME2

// ------------------------------------------------------------------------------------ buttons

const BUTTON_ACTIVE: u8 = 0x01;
const BUTTON_PRESSED: u8 = 0x02;
const BUTTON_ACTIVATED: u8 = 0x04;
const BUTTON_LONGPRESS: u8 = 0x08;
const BUTTON_BUMBED: u8 = 0x10;
const BUTTON_LONG_LATCH: u8 = 0x20;
const BUTTON_CLR: u8 = BUTTON_ACTIVATED | BUTTON_LONGPRESS | BUTTON_BUMBED | BUTTON_LONG_LATCH;
const BUTTON_DEBOUNCE_TIME: i32 = 30;
const BUTTON_START_REPEAT_TIME: i32 = 400;
const BUTTON_REPEAT_TIME: i32 = 200;
const LONG_PRESS_TIME: i32 = 3000;
pub const BUTTONS: usize = 6;
const REAL_ANY_BUTTON: i8 = 6;
const REAL_NO_BUTTON: i8 = 7;

pub const LED_GREEN: u8 = 1;
pub const LED_GREEN_PULSE: u8 = 7;

/// Display, buttons and LED (UiInstance).
pub struct Ui {
    pub fonts: Fonts,
    /// LcdSafe – the buffer the program draws into.
    pub draw: Lcd,
    /// UiInstance.LcdBuffer – frame waiting for the next allowed push.
    pending: Lcd,
    /// VMInstance.LcdBuffer – what the display shows.
    pub shown: Lcd,
    store: [Lcd; 3],
    display_update: bool,
    display_timer: u32,
    allow_update: bool,
    pub screen_busy: bool,
    pub pushes: u64,
    pub font: i8,
    pub top_line: bool,
    run_screen: u8,
    run_led: bool,
    update_state: u8,
    ms: u64,
    update_state_timer: u64,
    pub program_name: Vec<u8>,
    // buttons
    pub hw_pressed: [bool; BUTTONS],
    state: [u8; BUTTONS],
    debounce: [i32; BUTTONS],
    timer: [i32; BUTTONS],
    repeat: [i32; BUTTONS],
    pub click: bool,
    pub back_blocked: bool,
    pub led: u8,
}

impl Ui {
    pub fn new(fonts: Fonts, run_screen: bool, program_name: &str) -> Ui {
        Ui {
            fonts,
            draw: Lcd::new(),
            pending: Lcd::new(),
            shown: Lcd::new(),
            store: [Lcd::new(), Lcd::new(), Lcd::new()],
            display_update: false,
            // assumption: the brick menu was idle >= 100 ms before the program started
            display_timer: 100,
            allow_update: true,
            screen_busy: false,
            pushes: 0,
            font: NORMAL_FONT as i8,
            top_line: false,
            // cUiOpen: RunScreenEnabled = 3, RunLedEnabled = 1, LED_GREEN_PULSE
            run_screen: if run_screen { 3 } else { 0 },
            run_led: true,
            update_state: 0,
            ms: 0,
            update_state_timer: 0,
            program_name: program_name.as_bytes().to_vec(),
            hw_pressed: [false; BUTTONS],
            state: [0; BUTTONS],
            debounce: [0; BUTTONS],
            timer: [0; BUTTONS],
            repeat: [0; BUTTONS],
            click: false,
            back_blocked: false,
            led: LED_GREEN_PULSE,
        }
    }

    /// Any UI_DRAW from the user program switches the run screen off (cUiDraw).
    pub fn user_draw(&mut self) {
        self.run_screen = 0;
    }

    /// dLcdExec: push `pending` to the display when it differs.
    fn exec(&mut self) {
        if self.pending != self.shown {
            self.shown = self.pending.clone();
            self.pushes += 1;
        }
    }

    /// dLcdAutoUpdate
    fn auto_update(&mut self) {
        if self.allow_update && self.display_update {
            self.exec();
            self.display_update = false;
            self.display_timer = 0;
            self.allow_update = false;
        }
    }

    /// dLcdUpdate (MAX_FRAMES_PER_SEC variant)
    fn lcd_update(&mut self) {
        self.pending = self.draw.clone();
        self.display_update = true;
        self.auto_update();
    }

    /// cUiUpdateLcd (top line is disabled while a user program runs: cUiOpen)
    pub fn update_lcd(&mut self) {
        self.font = NORMAL_FONT as i8;
        self.lcd_update();
    }

    /// UI_DRAW(STORE)
    pub fn store(&mut self, no: i8) {
        if (0..3).contains(&no) {
            self.store[no as usize] = self.draw.clone();
        }
    }

    /// UI_DRAW(RESTORE)
    pub fn restore(&mut self, no: i8) -> bool {
        if (0..3).contains(&no) {
            self.draw = self.store[no as usize].clone();
            return true;
        }
        false
    }

    pub fn set_led(&mut self, v: i8) {
        self.led = v.clamp(0, 9) as u8;
        self.run_led = false;
    }

    /// Host "reset state": every brick button released (incl. the debounced/latched state bits
    /// the program reads) and the status light back to its default – green pulse while a program
    /// runs (cUiOpen), steady green when it has ended (what the brick UI shows).
    pub fn reset_hw(&mut self, running: bool) {
        self.hw_pressed = [false; BUTTONS];
        self.state = [0; BUTTONS];
        self.debounce = [0; BUTTONS];
        self.timer = [0; BUTTONS];
        self.repeat = [0; BUTTONS];
        self.click = false;
        self.led = if running { LED_GREEN_PULSE } else { LED_GREEN };
        self.run_led = running;
    }

    /// cUiRunScreen with ORIGINAL placeholder graphics (LEGO's bitmaps are not used).
    fn run_screen_step(&mut self) {
        let mut ops = 0;
        match self.run_screen {
            0 => {}
            1 | 2 => self.run_screen += 1,
            3 | 4 => {
                if self.run_screen == 3 {
                    self.draw.clear();
                    self.update_lcd();
                    // placeholder for the "mindstorms" picture at (8,39)
                    self.draw.rect(&mut ops, 1, 8, 39, 162, 24);
                    self.update_lcd();
                    let name = self.program_name.clone();
                    let font = self.fonts.f[SMALL_FONT].clone();
                    self.draw.draw_text(&mut ops, 1, 8, 79, &font, &name);
                    self.update_lcd();
                }
                if self.run_led {
                    self.led = LED_GREEN_PULSE;
                }
                self.anim(1);
                self.run_screen = 5;
            }
            5..=8 => self.run_screen += 1,
            9..=12 => {
                self.anim(self.run_screen - 7);
                self.run_screen += 1;
            }
            _ => {
                self.anim(6);
                self.run_screen = 4;
            }
        }
    }

    /// Placeholder animation frame `n` (1..6) at (8,67).
    fn anim(&mut self, n: u8) {
        let mut ops = 0;
        self.draw.fill_rect(&mut ops, 0, 8, 67, 162, 8);
        self.draw.fill_rect(&mut ops, 1, 8, 67, 27 * n as i16, 8);
        self.update_lcd();
    }

    /// cUiUpdate(Time) for one 10 ms tick (display part and buttons).
    pub fn tick(&mut self) {
        let time = UI_TICK_MS;
        self.ms += time as u64;
        self.update_buttons(time as i32);
        self.display_timer += time;
        if self.display_timer >= 100 {
            self.allow_update = true;
            if !self.screen_busy {
                self.auto_update();
            }
        }
        if self.ms - self.update_state_timer >= 50 {
            self.update_state_timer = self.ms;
            let st = self.update_state;
            self.update_state += 1;
            match st {
                1 | 3 | 5 => self.run_screen_step(),
                6 => {
                    if !self.screen_busy {
                        self.lcd_update();
                    }
                }
                0 | 2 | 4 => {}
                _ => {
                    self.run_screen_step();
                    self.update_state = 0;
                }
            }
        }
    }

    /// cUiUpdateButtons
    fn update_buttons(&mut self, time: i32) {
        for b in 0..BUTTONS {
            if self.hw_pressed[b] {
                if self.debounce[b] == 0 {
                    self.state[b] |= BUTTON_ACTIVE;
                }
                self.debounce[b] = BUTTON_DEBOUNCE_TIME;
            } else if self.debounce[b] > 0 {
                self.debounce[b] -= time;
                if self.debounce[b] <= 0 {
                    self.state[b] &= !BUTTON_ACTIVE;
                    self.debounce[b] = 0;
                }
            }
            if self.state[b] & BUTTON_ACTIVE != 0 {
                if self.state[b] & BUTTON_PRESSED == 0 {
                    self.state[b] |= BUTTON_PRESSED | BUTTON_ACTIVATED;
                    self.timer[b] = 0;
                    self.repeat[b] = BUTTON_START_REPEAT_TIME;
                }
                if self.repeat[b] > time {
                    self.repeat[b] -= time;
                } else if b != 1 && b != 5 {
                    self.state[b] |= BUTTON_ACTIVATED;
                    self.repeat[b] = BUTTON_REPEAT_TIME;
                }
                self.timer[b] += time;
                if self.timer[b] >= LONG_PRESS_TIME {
                    self.state[b] |= BUTTON_LONG_LATCH | BUTTON_LONGPRESS;
                }
            } else if self.state[b] & BUTTON_PRESSED != 0 {
                self.state[b] &= !(BUTTON_PRESSED | BUTTON_LONG_LATCH);
                self.state[b] |= BUTTON_BUMBED;
            }
        }
    }

    /// cUiButtonRemap
    fn remap(mapped: i8) -> i8 {
        match mapped {
            0 => REAL_NO_BUTTON,
            1..=6 => mapped - 1,
            _ => REAL_ANY_BUTTON,
        }
    }

    /// cUiSetPress (UI_BUTTON PRESS / RELEASE)
    pub fn set_press(&mut self, button: i8, press: bool) {
        let b = Self::remap(button);
        let apply = |s: &mut u8| {
            if press {
                *s |= BUTTON_ACTIVE
            } else {
                *s &= !BUTTON_ACTIVE
            }
        };
        if (0..BUTTONS as i8).contains(&b) {
            apply(&mut self.state[b as usize]);
        } else if b == REAL_ANY_BUTTON {
            self.state.iter_mut().for_each(apply);
        }
    }

    /// Generic query on a state bit: `clear` consumes it (Get*), NO_BUTTON inverts (Test*/Get*).
    fn query(&mut self, button: i8, bit: u8, clear: bool, allow_none: bool) -> bool {
        let b = Self::remap(button);
        if (0..BUTTONS as i8).contains(&b) {
            let s = &mut self.state[b as usize];
            if *s & bit != 0 {
                if clear {
                    *s &= !bit;
                }
                return true;
            }
            false
        } else if b == REAL_ANY_BUTTON {
            let mut r = false;
            for s in self.state.iter_mut() {
                if *s & bit != 0 {
                    if clear {
                        *s &= !bit;
                    }
                    r = true;
                }
            }
            r
        } else if allow_none && b == REAL_NO_BUTTON {
            let mut r = true;
            for s in self.state.iter_mut() {
                if *s & bit != 0 {
                    if clear {
                        *s &= !bit;
                    }
                    r = false;
                }
            }
            r
        } else {
            false
        }
    }

    /// cUiGetPress
    pub fn get_press(&mut self, button: i8) -> bool {
        self.query(button, BUTTON_PRESSED, false, false)
    }
    /// cUiTestShortPress
    pub fn test_short(&mut self, button: i8) -> bool {
        self.query(button, BUTTON_ACTIVATED, false, true)
    }
    /// cUiGetShortPress
    pub fn get_short(&mut self, button: i8) -> bool {
        let r = self.query(button, BUTTON_ACTIVATED, true, true);
        if r {
            self.click = true;
        }
        r
    }
    /// cUiGetBumbed
    pub fn get_bumbed(&mut self, button: i8) -> bool {
        self.query(button, BUTTON_BUMBED, true, true)
    }
    /// cUiTestLongPress
    pub fn test_long(&mut self, button: i8) -> bool {
        self.query(button, BUTTON_LONGPRESS, false, true)
    }
    /// cUiGetLongPress
    pub fn get_long(&mut self, button: i8) -> bool {
        let r = self.query(button, BUTTON_LONGPRESS, true, true);
        if r {
            self.click = true;
        }
        r
    }
    /// cUiButtonFlush / cUiButtonClr
    pub fn flush(&mut self) {
        for s in self.state.iter_mut() {
            *s &= !BUTTON_CLR;
        }
    }

    /// What ui.lms does while a user program runs: BACK long press, or BACK short press when
    /// not blocked, stops the program (and the short press is consumed).
    pub fn back_abort(&mut self) -> bool {
        let long = self.test_long(6);
        let short = self.test_short(6);
        if long || (!self.back_blocked && short) {
            self.get_short(6);
            return true;
        }
        false
    }
}

// ------------------------------------------------------------------------------------- motors

/// Physics constants per motor type – all ESTIMATES (not measured).
#[derive(Clone, Copy, Debug)]
struct MotorParams {
    /// Speed at 100 % [deg/s].
    vmax: f64,
    /// Time constant of the unregulated (POWER) response [s].
    tau_power: f64,
    /// Time constant of the regulated (SPEED) response [s].
    tau_speed: f64,
    /// Time constant of coasting down [s].
    tau_coast: f64,
    /// Time constant of braking [s].
    tau_brake: f64,
}

fn params(t: MotorType) -> MotorParams {
    match t {
        MotorType::Large => MotorParams { vmax: 1050.0, tau_power: 0.08, tau_speed: 0.04, tau_coast: 0.15, tau_brake: 0.01 },
        MotorType::Medium => MotorParams { vmax: 1560.0, tau_power: 0.04, tau_speed: 0.025, tau_coast: 0.08, tau_brake: 0.008 },
    }
}

/// Lowest speed fraction used inside ramps (so a ramp starting at 0 moves at all). ESTIMATE.
const MIN_RAMP: f64 = 0.1;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Limit {
    /// step1, step2, step3 in degrees
    Steps(f64, f64, f64),
    /// t1, t2, t3 in ms
    Time(f64, f64, f64),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Drive {
    Coast,
    Brake,
    /// unregulated percent
    Power(f64),
    /// regulated percent
    Speed(f64),
    /// STEP_/TIME_ POWER/SPEED profile
    Profile { regulated: bool, value: f64, limit: Limit, start_pos: f64, start_step: u64, brake: bool },
    /// master of a synchronised pair (SYNC commands); `limit` uses only the middle part
    SyncMaster { value: f64, slave: usize, ratio: f64, limit: Option<Limit>, start_pos: f64, start_step: u64, brake: bool },
    SyncSlave { master: usize },
}

#[derive(Clone, Debug)]
pub struct Motor {
    ty: MotorType,
    pub pos: f64,
    vel: f64,
    pub held: bool,
    zero_counts: f64,
    zero_sensor: f64,
    drive: Drive,
    pub busy: bool,
    pub owner: u16,
    set_speed: f64,
    set_power: f64,
    regulated: bool,
    polarity: f64,
    target_pct: f64,
}

impl Motor {
    fn new(ty: MotorType) -> Motor {
        Motor {
            ty,
            pos: 0.0,
            vel: 0.0,
            held: false,
            zero_counts: 0.0,
            zero_sensor: 0.0,
            drive: Drive::Coast,
            busy: false,
            owner: 0,
            set_speed: 0.0,
            set_power: 0.0,
            regulated: true,
            polarity: 1.0,
            target_pct: 0.0,
        }
    }

    fn running(&self) -> bool {
        !matches!(self.drive, Drive::Coast | Drive::Brake)
    }

    /// Host "reset state": shaft back at 0 with both tacho counters 0, standing still, not
    /// driven (a running command is cancelled, so OUTPUT_READY no longer waits) and not held.
    /// Settings the program made (polarity, last SPEED/POWER value, owner) are kept.
    fn reset_hw(&mut self) {
        self.pos = 0.0;
        self.vel = 0.0;
        self.held = false;
        self.zero_counts = 0.0;
        self.zero_sensor = 0.0;
        self.drive = Drive::Coast;
        self.busy = false;
        self.target_pct = 0.0;
    }

    pub fn type_id(&self) -> i8 {
        match self.ty {
            MotorType::Large => 7,
            MotorType::Medium => 8,
        }
    }

    /// TachoCounts (cleared by OUTPUT_RESET)
    pub fn tacho_counts(&self) -> i32 {
        round_i32(self.pos - self.zero_counts)
    }

    /// TachoSensor (cleared by OUTPUT_CLR_COUNT)
    pub fn tacho_sensor(&self) -> i32 {
        round_i32(self.pos - self.zero_sensor)
    }

    /// Speed in percent of the type's maximum (OUTPUT_READ).
    pub fn speed_pct(&self) -> i8 {
        (self.vel / params(self.ty).vmax * 100.0).round().clamp(-100.0, 100.0) as i8
    }

    pub fn state(&self) -> MotorState {
        MotorState {
            degrees: self.pos,
            speed: self.vel as f32,
            power: if self.running() { self.target_pct as f32 } else { 0.0 },
            running: self.running(),
            busy: self.busy,
            count: self.tacho_sensor(),
        }
    }
}

fn round_i32(v: f64) -> i32 {
    v.round().clamp(i32::MIN as f64, i32::MAX as f64) as i32
}

/// All four outputs; integrated in fixed 1 ms steps from program start.
pub struct Motors {
    pub m: [Motor; 4],
    load: f64,
    /// number of 1 ms steps integrated so far
    pub steps: u64,
}

fn approach(v: f64, target: f64, tau: f64, dt: f64) -> f64 {
    v + (target - v) * (1.0 - (-dt / tau).exp())
}

impl Motors {
    pub fn new(types: [MotorType; 4], load: f64) -> Motors {
        Motors { m: types.map(Motor::new), load: load.clamp(0.0, 0.95), steps: 0 }
    }

    /// Integrates every 1 ms step whose end is <= `now_ps`.
    pub fn sync(&mut self, now_ps: u64) {
        let target = now_ps / PS_PER_MS;
        while self.steps < target {
            if self.m.iter().all(|m| m.vel == 0.0 && !m.running()) {
                self.steps = target;
                break;
            }
            self.step();
        }
    }

    /// Time of the next physics step boundary after `now_ps`.
    pub fn next_step_ps(&self, now_ps: u64) -> u64 {
        (now_ps / PS_PER_MS + 1) * PS_PER_MS
    }

    fn eff_max(&self, i: usize) -> f64 {
        params(self.m[i].ty).vmax * (1.0 - self.load)
    }

    /// Target velocity [deg/s] and time constant for motor `i`.
    fn target(&mut self, i: usize) -> (f64, f64) {
        let p = params(self.m[i].ty);
        let vmax = p.vmax;
        let eff = self.eff_max(i);
        let pos = self.m[i].pos;
        let now_step = self.steps;
        match self.m[i].drive {
            Drive::Coast => (0.0, p.tau_coast),
            Drive::Brake => (0.0, p.tau_brake),
            Drive::Power(pct) => {
                self.m[i].target_pct = pct;
                (pct / 100.0 * vmax * (1.0 - self.load), p.tau_power)
            }
            Drive::Speed(pct) => {
                self.m[i].target_pct = pct;
                ((pct / 100.0 * vmax).clamp(-eff, eff), p.tau_speed)
            }
            Drive::Profile { regulated, value, limit, start_pos, start_step, .. } => {
                let f = ramp_fraction(limit, (pos - start_pos).abs(), (now_step - start_step) as f64);
                let pct = value * f;
                self.m[i].target_pct = pct;
                if regulated {
                    ((pct / 100.0 * vmax).clamp(-eff, eff), p.tau_speed)
                } else {
                    (pct / 100.0 * vmax * (1.0 - self.load), p.tau_power)
                }
            }
            Drive::SyncMaster { value, limit, start_pos, start_step, .. } => {
                let f = match limit {
                    Some(l) => ramp_fraction(l, (pos - start_pos).abs(), (now_step - start_step) as f64),
                    None => 1.0,
                };
                let pct = value * f;
                self.m[i].target_pct = pct;
                ((pct / 100.0 * vmax).clamp(-eff, eff), p.tau_speed)
            }
            Drive::SyncSlave { master } => {
                let (mv, ratio) = match self.m[master].drive {
                    Drive::SyncMaster { ratio, .. } => (self.m[master].target_pct, ratio),
                    _ => (0.0, 0.0),
                };
                let pct = mv * ratio;
                self.m[i].target_pct = pct;
                ((pct / 100.0 * vmax).clamp(-eff, eff), p.tau_speed)
            }
        }
    }

    fn step(&mut self) {
        let dt = 0.001;
        // masters before slaves so a slave follows the master's current target
        let mut order: Vec<usize> = (0..4).filter(|&i| !matches!(self.m[i].drive, Drive::SyncSlave { .. })).collect();
        order.extend((0..4).filter(|&i| matches!(self.m[i].drive, Drive::SyncSlave { .. })));
        for i in order {
            let (target, tau) = self.target(i);
            let m = &mut self.m[i];
            if m.held {
                m.vel = 0.0;
                continue;
            }
            m.vel = approach(m.vel, target, tau, dt);
            if !m.running() && m.vel.abs() < 0.5 {
                m.vel = 0.0;
            }
            m.pos += m.vel * dt;
        }
        self.steps += 1;
        // completion of profiles
        for i in 0..4 {
            let pos = self.m[i].pos;
            match self.m[i].drive {
                Drive::Profile { limit, start_pos, start_step, brake, .. } => {
                    if limit_done(limit, (pos - start_pos).abs(), (self.steps - start_step) as f64) {
                        self.finish(i, brake);
                    }
                }
                Drive::SyncMaster { limit: Some(l), start_pos, start_step, brake, slave, .. }
                    if limit_done(l, (pos - start_pos).abs(), (self.steps - start_step) as f64) =>
                {
                    self.finish(i, brake);
                    self.finish(slave, brake);
                }
                _ => {}
            }
        }
    }

    fn finish(&mut self, i: usize, brake: bool) {
        let m = &mut self.m[i];
        m.drive = if brake { Drive::Brake } else { Drive::Coast };
        m.busy = false;
        m.target_pct = 0.0;
    }

    fn each(nos: i8, mut f: impl FnMut(usize)) {
        for i in 0..4 {
            if nos as u8 & (1 << i) != 0 {
                f(i);
            }
        }
    }

    /// Stops sync partners of motors that get a new command.
    fn detach(&mut self, i: usize) {
        match self.m[i].drive {
            Drive::SyncMaster { slave, brake, .. } => {
                if matches!(self.m[slave].drive, Drive::SyncSlave { master } if master == i) {
                    self.finish(slave, brake);
                }
            }
            Drive::SyncSlave { master } => {
                if let Drive::SyncMaster { slave, brake, .. } = self.m[master].drive {
                    if slave == i {
                        self.finish(master, brake);
                    }
                }
            }
            _ => {}
        }
    }

    pub fn speed(&mut self, nos: i8, speed: i8) {
        Self::each(nos, |i| {
            let m = &mut self.m[i];
            m.set_speed = speed as f64 * m.polarity;
            m.regulated = true;
            if matches!(m.drive, Drive::Speed(_) | Drive::Power(_)) {
                m.drive = Drive::Speed(m.set_speed);
            }
        });
    }

    pub fn power(&mut self, nos: i8, power: i8) {
        Self::each(nos, |i| {
            let m = &mut self.m[i];
            m.set_power = power as f64 * m.polarity;
            m.regulated = false;
            if matches!(m.drive, Drive::Speed(_) | Drive::Power(_)) {
                m.drive = Drive::Power(m.set_power);
            }
        });
    }

    pub fn start(&mut self, nos: i8, owner: u16) {
        for i in 0..4 {
            if nos as u8 & (1 << i) != 0 {
                self.detach(i);
                let m = &mut self.m[i];
                m.drive = if m.regulated { Drive::Speed(m.set_speed) } else { Drive::Power(m.set_power) };
                m.busy = false;
                m.owner = owner;
            }
        }
    }

    pub fn stop(&mut self, nos: i8, brake: bool) {
        for i in 0..4 {
            if nos as u8 & (1 << i) != 0 {
                self.detach(i);
                self.finish(i, brake);
            }
        }
    }

    pub fn polarity(&mut self, nos: i8, pol: i8) {
        Self::each(nos, |i| {
            let m = &mut self.m[i];
            m.polarity = match pol {
                0 => -m.polarity,
                p if p < 0 => -1.0,
                _ => 1.0,
            };
        });
    }

    pub fn reset(&mut self, nos: i8) {
        Self::each(nos, |i| self.m[i].zero_counts = self.m[i].pos);
    }

    /// Host "reset state" of motor `i` (0..3). A synchronised partner stops as well (its master
    /// or slave is gone), like a new command on one motor of a pair.
    pub fn reset_hw(&mut self, i: usize) {
        if i < self.m.len() {
            self.detach(i);
            self.m[i].reset_hw();
        }
    }

    pub fn clr_count(&mut self, nos: i8) {
        Self::each(nos, |i| self.m[i].zero_sensor = self.m[i].pos);
    }

    /// OUTPUT_STEP_/TIME_ POWER/SPEED
    #[allow(clippy::too_many_arguments)]
    pub fn profile(&mut self, nos: i8, regulated: bool, value: i8, a: i32, b: i32, c: i32, time: bool, brake: bool, owner: u16) {
        let (a, b, c) = ((a as f64).abs(), (b as f64).abs(), (c as f64).abs());
        for i in 0..4 {
            if nos as u8 & (1 << i) == 0 {
                continue;
            }
            self.detach(i);
            let steps = self.steps;
            let m = &mut self.m[i];
            let v = value as f64 * m.polarity;
            m.owner = owner;
            if a + b + c == 0.0 {
                // 0 = infinite: runs like SPEED/POWER, not busy
                m.drive = if regulated { Drive::Speed(v) } else { Drive::Power(v) };
                m.busy = false;
            } else {
                let limit = if time { Limit::Time(a, b, c) } else { Limit::Steps(a, b, c) };
                m.drive = Drive::Profile { regulated, value: v, limit, start_pos: m.pos, start_step: steps, brake };
                m.busy = true;
            }
        }
    }

    /// OUTPUT_STEP_SYNC / OUTPUT_TIME_SYNC. Turn ratio as documented in c_output.c: the lower
    /// port is the "left" motor; turn > 0 slows the right (higher) motor, turn < 0 the left one,
    /// |turn| > 100 reverses it.
    #[allow(clippy::too_many_arguments)]
    pub fn sync_cmd(&mut self, nos: i8, speed: i8, turn: i16, amount: i32, time: bool, brake: bool, owner: u16) {
        let ports: Vec<usize> = (0..4).filter(|i| nos as u8 & (1 << i) != 0).collect();
        if ports.is_empty() {
            return;
        }
        if ports.len() == 1 {
            let a = amount.unsigned_abs().min(i32::MAX as u32) as i32;
            self.profile(nos, true, speed, 0, a, 0, time, brake, owner);
            return;
        }
        let (left, right) = (ports[0], ports[1]);
        let turn = (turn as f64).clamp(-200.0, 200.0);
        let (master, slave, ratio) = if turn >= 0.0 { (left, right, (100.0 - turn) / 100.0) } else { (right, left, (100.0 + turn) / 100.0) };
        self.detach(master);
        self.detach(slave);
        let amount = (amount as f64).abs();
        let limit = if amount == 0.0 {
            None
        } else if time {
            Some(Limit::Time(0.0, amount, 0.0))
        } else {
            Some(Limit::Steps(0.0, amount, 0.0))
        };
        let steps = self.steps;
        let v = speed as f64 * self.m[master].polarity;
        let mpos = self.m[master].pos;
        self.m[master].drive = Drive::SyncMaster { value: v, slave, ratio, limit, start_pos: mpos, start_step: steps, brake };
        self.m[slave].drive = Drive::SyncSlave { master };
        for &i in &[master, slave] {
            self.m[i].busy = limit.is_some();
            self.m[i].owner = owner;
        }
    }

    /// OUTPUT_READY busy test: busy flags of motors owned by `owner`.
    pub fn ready_busy(&self, nos: i8, owner: u16) -> bool {
        (0..4).any(|i| nos as u8 & (1 << i) != 0 && self.m[i].busy && self.m[i].owner == owner)
    }

    /// OUTPUT_TEST
    pub fn test_busy(&self, nos: i8) -> bool {
        (0..4).any(|i| nos as u8 & (1 << i) != 0 && self.m[i].busy)
    }

    /// OUTPUT_PRG_STOP / end of program: everything coasts.
    pub fn prg_stop(&mut self) {
        for i in 0..4 {
            self.finish(i, false);
            self.m[i].owner = 0;
        }
    }
}

fn ramp_fraction(limit: Limit, moved: f64, elapsed_ms: f64) -> f64 {
    let (a, b, c, x) = match limit {
        Limit::Steps(a, b, c) => (a, b, c, moved),
        Limit::Time(a, b, c) => (a, b, c, elapsed_ms),
    };
    if x < a {
        (x / a).max(MIN_RAMP)
    } else if x < a + b {
        1.0
    } else if c > 0.0 {
        ((a + b + c - x) / c).clamp(MIN_RAMP, 1.0)
    } else {
        1.0
    }
}

fn limit_done(limit: Limit, moved: f64, elapsed_ms: f64) -> bool {
    match limit {
        Limit::Steps(a, b, c) => moved >= a + b + c,
        Limit::Time(a, b, c) => elapsed_ms >= a + b + c,
    }
}

// ------------------------------------------------------------------------------------ sensors

#[derive(Clone, Debug)]
pub struct Sensor {
    pub kind: SensorKind,
    pub mode: i8,
    /// host values per mode (data set 0..7)
    pub values: [[f32; 8]; 8],
    gyro_offset: f32,
    /// DevStatus BUSY until (ps)
    pub busy_until: u64,
    pub owner: u16,
    pub busy_flag: bool,
    pub timeout_until: u64,
    pub changes: f32,
    pub bumps: f32,
}

impl Sensor {
    pub fn new() -> Sensor {
        Sensor {
            kind: SensorKind::None,
            mode: 0,
            values: [[0.0; 8]; 8],
            gyro_offset: 0.0,
            busy_until: 0,
            owner: 0,
            busy_flag: false,
            timeout_until: 0,
            changes: 0.0,
            bumps: 0.0,
        }
    }

    pub fn is_uart(&self) -> bool {
        matches!(self.kind, SensorKind::Color | SensorKind::Ultrasonic | SensorKind::Gyro | SensorKind::Infrared)
    }

    /// cInputSetDeviceType: mode change (UART sensors are busy for a while; the gyro resets
    /// its angle).
    pub fn set_mode(&mut self, mode: i8, now: u64, switch_ps: u64) {
        if mode == self.mode {
            return;
        }
        self.mode = mode;
        if self.is_uart() {
            self.busy_until = now + switch_ps;
        }
        if self.kind == SensorKind::Gyro {
            self.gyro_offset = self.values[0][0];
        }
    }

    /// Host "reset state": every value back to its start value 0 (touch released, bump count 0,
    /// gyro angle and rate 0 – also relative to the last mode change), change/bump counters 0.
    /// The attached kind and the mode the program selected are kept. The host pushes the values
    /// of its controls afterwards; the gyro angle the program sees is `pushed angle - 0`.
    pub fn reset_hw(&mut self) {
        self.values = [[0.0; 8]; 8];
        self.gyro_offset = 0.0;
        self.changes = 0.0;
        self.bumps = 0.0;
    }

    pub fn dev_busy(&self, now: u64) -> bool {
        now < self.busy_until
    }

    /// SI value of data set `idx` in the current mode.
    pub fn si(&self, idx: usize) -> f32 {
        if self.kind == SensorKind::None {
            return f32::NAN;
        }
        let m = (self.mode.clamp(0, 7)) as usize;
        let idx = idx.min(7);
        match self.kind {
            SensorKind::Gyro => match (m, idx) {
                (0, 0) | (3, 0) => self.values[0][0] - self.gyro_offset,
                (3, 1) => self.values[1][0],
                _ => self.values[m][idx],
            },
            _ => self.values[m][idx],
        }
    }

    pub fn set_value(&mut self, mode: usize, idx: usize, v: f32) {
        if mode < 8 && idx < 8 {
            let old = self.values[mode][idx];
            if old != v {
                self.changes += 1.0;
                if self.kind == SensorKind::Touch && mode == 0 && idx == 0 && old != 0.0 && v == 0.0 {
                    self.bumps += 1.0;
                    self.values[1][0] += 1.0;
                }
            }
            self.values[mode][idx] = v;
        }
    }
}

// -------------------------------------------------------------------------------------- sound

#[derive(Clone, Debug, Default)]
pub struct Sound {
    /// busy until (ps); u64::MAX = until SOUND(BREAK)
    pub until: Option<u64>,
}

impl Sound {
    pub fn busy(&self, now: u64) -> bool {
        matches!(self.until, Some(t) if now < t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn motor_reset_keeps_program_settings() {
        let mut ms = Motors::new([MotorType::Large; 4], 0.0);
        ms.polarity(1, -1);
        ms.speed(1, 40);
        ms.start(1, 3);
        ms.sync(300 * PS_PER_MS);
        assert!(ms.m[0].pos < -100.0, "reversed: {}", ms.m[0].pos);
        ms.reset(1);
        ms.m[0].held = true;
        ms.reset_hw(0);
        let m = &ms.m[0];
        assert_eq!((m.pos, m.vel, m.tacho_counts(), m.tacho_sensor(), m.held, m.busy), (0.0, 0.0, 0, 0, false, false));
        assert_eq!(m.state().power, 0.0);
        assert!(!m.running());
        assert_eq!((m.polarity, m.set_speed, m.owner), (-1.0, -40.0, 3), "program settings kept");
        // the next START runs with the kept settings
        ms.start(1, 3);
        ms.sync(600 * PS_PER_MS);
        assert!(ms.m[0].pos < -100.0);
        ms.reset_hw(7); // out of range: ignored
    }

    #[test]
    fn sensor_reset_keeps_kind_and_mode() {
        let mut s = Sensor::new();
        s.kind = SensorKind::Gyro;
        s.set_value(0, 0, 40.0);
        s.set_mode(1, 0, 0);
        s.set_value(1, 0, 25.0);
        assert_eq!(s.si(0), 25.0);
        s.reset_hw();
        assert_eq!((s.kind, s.mode, s.changes, s.bumps), (SensorKind::Gyro, 1, 0.0, 0.0));
        assert_eq!(s.si(0), 0.0, "rate 0");
        s.set_mode(0, 0, 0);
        assert_eq!(s.si(0), 0.0, "angle 0");
        s.set_value(0, 0, 10.0);
        assert_eq!(s.si(0), 10.0);
    }

    #[test]
    fn ui_reset_releases_buttons_and_sets_the_default_light() {
        let mut ui = Ui::new(crate::font::fallback(), false, "p");
        ui.hw_pressed[1] = true;
        for _ in 0..5 {
            ui.tick();
        }
        assert!(ui.get_press(2));
        ui.set_led(5);
        ui.reset_hw(true);
        assert!(!ui.get_press(2) && !ui.test_short(2) && !ui.get_bumbed(2));
        assert!(ui.hw_pressed.iter().all(|p| !p));
        assert_eq!(ui.led, LED_GREEN_PULSE);
        ui.tick();
        assert!(!ui.get_press(2), "stays released at the next tick");
        ui.reset_hw(false);
        assert_eq!(ui.led, LED_GREEN);
    }
}
