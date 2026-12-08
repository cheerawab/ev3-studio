//! How much room does a recorded round need? (experiment, see STATUS.md) Fish Duel DX is played by two
//! hand-like players (reaction time, uneven cranking, tremor, overshoot, or plain wild spinning)
//! and everything the game could read from outside is written as a table, one line per 20 ms:
//! `time  degrees B  degrees C  touch 1  touch 2`.
//! It also prints what the game's own recorder needed for the round: style, seed, numbers per
//! stream (reel B, reel C, touch 1, touch 2), bytes, QR code pages.
//!
//! cargo run -q -p ev3s --example dx_trace -- <style> <seed> <out.tsv>
//! styles: ideal calm normal fast shaky chaos

use ev3_compiler::{compile, CompileOptions, Compiled};
use ev3_vm::{BrickButton, RunState, Vm, VmConfig};
use std::fmt::Write;
use std::path::Path;

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
    /// roughly normal, mean 0, deviation 1
    fn gauss(&mut self) -> f64 {
        (0..12).map(|_| self.next()).sum::<f64>() - 6.0
    }
}

#[derive(Clone, Copy)]
struct Style {
    /// fastest hook movement the player makes, px/s (1 px = 3 degrees of the reel)
    vmax: f64,
    /// how quickly the hand reaches a speed, s
    tau: f64,
    /// speed noise from step to step (share of the speed)
    jitter: f64,
    /// uneven speed within one turn of the crank (share of the speed)
    ripple: f64,
    /// degrees of trembling while holding still
    tremor: f64,
    /// reaction time, s
    react: f64,
    /// share of the time spent spinning the reel for no reason
    wild: f64,
}

fn style(name: &str) -> Style {
    match name {
        // no noise at all: the best case a hand cannot reach
        "ideal" => Style { vmax: 30.0, tau: 0.15, jitter: 0.0, ripple: 0.0, tremor: 0.0, react: 0.30, wild: 0.0 },
        "calm" => Style { vmax: 30.0, tau: 0.15, jitter: 0.1, ripple: 0.1, tremor: 0.2, react: 0.30, wild: 0.0 },
        "normal" => Style { vmax: 60.0, tau: 0.10, jitter: 0.2, ripple: 0.25, tremor: 0.5, react: 0.22, wild: 0.0 },
        "fast" => Style { vmax: 120.0, tau: 0.07, jitter: 0.3, ripple: 0.35, tremor: 1.0, react: 0.18, wild: 0.0 },
        "shaky" => Style { vmax: 60.0, tau: 0.10, jitter: 0.6, ripple: 0.5, tremor: 3.0, react: 0.22, wild: 0.0 },
        "chaos" => Style { vmax: 360.0, tau: 0.05, jitter: 0.5, ripple: 0.4, tremor: 3.0, react: 0.18, wild: 0.5 },
        _ => panic!("unknown style {name}"),
    }
}

struct Game {
    vm: Vm,
    c: Compiled,
}

impl Game {
    fn num(&self, name: &str) -> f32 {
        self.vm.global_f32(self.c.global(name).unwrap().offset)
    }
    fn arr(&self, name: &str) -> Vec<f32> {
        self.vm.array_f32(self.vm.global_i16(self.c.global(name).unwrap().offset)).unwrap()
    }
    fn run(&mut self, t: f64) {
        let st = self.vm.run_until(t);
        assert!(!matches!(st, RunState::Error(_)), "VM error: {st:?}");
    }
}

struct Hand {
    p: usize,
    s: Style,
    rng: Rng,
    v: f64,
    /// (time, target) as seen; the hand acts on the one from `react` seconds ago
    seen: Vec<(f64, f64)>,
    press_until: f64,
    wild_until: f64,
    wild_v: f64,
}

impl Hand {
    fn step(&mut self, g: &mut Game, dt: f64) {
        let p = self.p;
        let hx = 44.0 + 90.0 * p as f32;
        let (st, kind, fx, fy, fv) = (g.arr("f_st"), g.arr("f_k"), g.arr("f_x"), g.arr("f_y"), g.arr("f_v"));
        let hooked = g.arr("p_f")[p];
        let hw = g.arr("k_hw");
        let now = g.vm.time();
        let motor = 1 + p as u8;
        let depth = g.arr("p_d")[p] as f64;
        let mut target = depth;
        if hooked >= 0.0 {
            target = 0.0;
        } else {
            let mut best: Option<(f32, usize)> = None;
            for i in 0..4 {
                if st[i] != 0.0 {
                    continue;
                }
                let eta = (hx - fx[i]) / fv[i];
                if eta > -0.1 && best.is_none_or(|(b, _)| eta < b) {
                    best = Some((eta, i));
                }
            }
            if let Some((_, i)) = best {
                target = (fy[i] as f64 - 40.0).clamp(4.0, 80.0);
                let dx = (fx[i] - hx).abs() as f64;
                if dx <= hw[kind[i] as usize] as f64 && (depth - target).abs() < 6.0 && now > self.press_until + 0.3 {
                    self.press_until = now + 0.08 + 0.2 * self.rng.next();
                }
            }
        }
        // nervous extra presses
        if self.rng.next() < 0.004 && now > self.press_until + 0.3 {
            self.press_until = now + 0.06 + 0.1 * self.rng.next();
        }
        self.seen.push((now, target));
        let old = self.seen.iter().rev().find(|(t, _)| *t <= now - self.s.react).map(|x| x.1).unwrap_or(depth);
        self.seen.retain(|(t, _)| *t > now - 1.0);
        let mut want = ((old - depth) * 6.0).clamp(-self.s.vmax, self.s.vmax);
        if self.s.wild > 0.0 {
            if now >= self.wild_until {
                let wild = self.rng.next() < self.s.wild;
                self.wild_until = now + 0.3 + 1.5 * self.rng.next();
                self.wild_v = if wild { (2.0 * self.rng.next() - 1.0) * self.s.vmax } else { 0.0 };
            }
            if self.wild_v != 0.0 {
                want = self.wild_v;
            }
        }
        self.v += (want - self.v) * (dt / self.s.tau).min(1.0);
        let deg = g.vm.motor(motor).degrees;
        let crank = 1.0 + self.s.ripple * (deg.to_radians()).sin();
        let mut turn = self.v * 3.0 * dt * crank * (1.0 + self.s.jitter * self.rng.gauss());
        // a pulling fish and a hand that never rests completely
        let pull = if hooked >= 0.0 { 3.0 } else { 1.0 };
        turn += self.s.tremor * pull * dt * 10.0 * self.rng.gauss();
        g.vm.set_motor_position(motor, deg + turn);
        g.vm.hold_motor(motor, true);
        g.vm.set_touch(1 + p as u8, now < self.press_until);
    }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (name, seed, out) = (&a[1], a[2].parse::<u64>().unwrap(), &a[3]);
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let src = std::fs::read_to_string(root.join("examples/fish_duel_dx.ev3s")).unwrap();
    let c = compile(&ev3_lang::parse(&src).unwrap(), &CompileOptions::default()).unwrap();
    let vm = Vm::new(&c.bytes, VmConfig::default()).unwrap();
    let mut g = Game { vm, c };
    // the title screen draws a random number per frame: another start time = another round
    let start = 2.0 + 0.37 * seed as f64;
    g.run(start);
    g.vm.set_button(BrickButton::Enter, true);
    g.run(start + 0.15);
    g.vm.set_button(BrickButton::Enter, false);
    g.run(start + 2.6);
    let s = style(name);
    let mut hands: Vec<Hand> = (0..2)
        .map(|p| Hand { p, s, rng: Rng(0x9E37_79B9_7F4A_7C15 ^ (seed * 2 + p as u64 + 1).wrapping_mul(0xD129_0A5B_3C4D_7E11)), v: 0.0, seen: vec![], press_until: 0.0, wild_until: 0.0, wild_v: 0.0 })
        .collect();
    let mut text = String::new();
    let t0 = g.vm.time();
    while g.num("tleft") > 0.0 && g.vm.time() < t0 + 70.0 {
        let t = g.vm.time() + 0.02;
        g.run(t);
        for h in hands.iter_mut() {
            h.step(&mut g, 0.02);
        }
        let (b, cc) = (g.vm.motor(1).degrees, g.vm.motor(2).degrees);
        writeln!(text, "{:.2}\t{:.2}\t{:.2}\t{}\t{}", g.vm.time() - t0, b, cc, (hands[0].press_until > g.vm.time()) as u8, (hands[1].press_until > g.vm.time()) as u8).unwrap();
    }
    std::fs::write(out, text).unwrap();
    // what the game itself wrote down (tools/fish_duel_dx/replay.ev3s.in): 10 numbers of
    // header (11 for four channels), then the four streams; 165 numbers of 10 bits per QR code page
    let end = g.vm.time() + 0.5;
    g.run(end);
    let len = g.arr("rp_len");
    let numbers = 11.0 + len[..4].iter().sum::<f32>();
    println!("{name} {seed} {} {} {} {} {} {}", len[0], len[1], len[2], len[3], (numbers * 10.0 / 8.0).ceil(), (numbers / 165.0).ceil());
    eprintln!("{name} seed {seed}: scores {:?} fish {:?}", g.arr("p_sc"), g.arr("p_n"));
}
