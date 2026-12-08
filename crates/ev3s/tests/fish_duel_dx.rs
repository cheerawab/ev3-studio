//! Fish Duel DX (examples/fish_duel_dx.ev3s) played by two bots in the simulator: the whole
//! round runs without a VM error, fish are caught, the shark comes, the round ends with a result
//! screen, and every displayed frame is complete (the game redraws the whole screen each frame).
//!
//! `FISH_DX_FRAMES=<dir>` writes the displayed LCD as PNG ten times per second and the tones
//! as `sound.txt` (for a video, see tools/fish_duel_dx/video.py);
//! `FISH_DX_FONTS=builtin` uses the built-in font instead of the brick fonts in reference/fonts.

use ev3_compiler::{compile, CompileOptions, Compiled};
use ev3_vm::{BrickButton, RunState, Vm, VmConfig};
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

struct Game {
    vm: Vm,
    c: Compiled,
    frames: Option<PathBuf>,
    next_png: f64,
    png_no: u32,
}

impl Game {
    fn new() -> Game {
        let src = std::fs::read_to_string(root().join("examples/fish_duel_dx.ev3s")).unwrap();
        let p = ev3_lang::parse(&src).unwrap();
        let c = compile(&p, &CompileOptions::default()).unwrap();
        let fonts = root().join("reference/fonts");
        let builtin = std::env::var("FISH_DX_FONTS").map(|v| v == "builtin").unwrap_or(false);
        let cfg = VmConfig { font_dir: (fonts.exists() && !builtin).then_some(fonts), ..Default::default() };
        let vm = Vm::new(&c.bytes, cfg).unwrap();
        let frames = std::env::var("FISH_DX_FRAMES").ok().map(PathBuf::from);
        if let Some(d) = &frames {
            std::fs::create_dir_all(d).unwrap();
        }
        Game { vm, c, frames, next_png: 0.0, png_no: 0 }
    }

    fn num(&self, name: &str) -> f32 {
        self.vm.global_f32(self.c.global(name).unwrap_or_else(|| panic!("no global {name}")).offset)
    }

    fn arr(&self, name: &str) -> Vec<f32> {
        let h = self.vm.global_i16(self.c.global(name).unwrap_or_else(|| panic!("no global {name}")).offset);
        self.vm.array_f32(h).unwrap_or_else(|| panic!("{name} is not a number array"))
    }

    fn run(&mut self, t: f64) {
        while self.vm.time() < t {
            let step = (self.vm.time() + 0.02).min(t).max(self.vm.time() + 1e-6);
            let st = self.vm.run_until(step);
            assert!(!matches!(st, RunState::Error(_)), "VM error at {step}: {st:?}");
            if let Some(dir) = &self.frames {
                while self.vm.time() >= self.next_png {
                    std::fs::write(dir.join(format!("f{:05}.png", self.png_no)), self.vm.lcd().to_png(4)).unwrap();
                    self.png_no += 1;
                    self.next_png += 0.1;
                }
            }
        }
    }

    fn press_center(&mut self, at: f64) {
        self.run(at);
        self.vm.set_button(BrickButton::Enter, true);
        self.run(at + 0.15);
        self.vm.set_button(BrickButton::Enter, false);
    }

    fn texts(&self) -> Vec<String> {
        self.vm.text_log().iter().map(|t| t.text.clone()).collect()
    }

    /// The displayed picture has the Chinese characters of `text` at (x, y), as `screen.text`
    /// lays them out (`scale` 2 = large font). The brick-font letters in between are skipped.
    fn shows(&self, text: &str, x: i32, y: i32, scale: i32) -> bool {
        let lcd = self.vm.lcd();
        let mut x = x;
        for ch in text.chars() {
            if ch.is_ascii() {
                x += 8 * scale;
                continue;
            }
            let g = ev3_glyphs::glyph(ch).unwrap_or_else(|| panic!("no glyph for {ch}"));
            for r in 0..12 {
                for c in 0..g.advance as i32 {
                    if lcd.pixel(x + c * scale, y + r * scale) != g.pixel_at(c, r) {
                        return false;
                    }
                }
            }
            x += g.advance as i32 * scale;
        }
        true
    }
}

/// Reads the QR code on the screen like a phone camera would (4x enlarged, white margin).
fn read_qr(lcd: &ev3_vm::Lcd) -> Result<String, String> {
    let (w, h) = (4 * 178 + 80, 4 * 128 + 80);
    let mut img = rqrr::PreparedImage::prepare_from_greyscale(w, h, |x, y| {
        let (px, py) = (x as i32 - 40, y as i32 - 40);
        let on = px >= 0 && py >= 0 && lcd.pixel(px / 4, py / 4);
        if on {
            0
        } else {
            255
        }
    });
    let grids = img.detect_grids();
    let grid = grids.first().ok_or("no QR code found")?;
    let (meta, content) = grid.decode().map_err(|e| format!("{e:?}"))?;
    if meta.version.0 != 5 {
        return Err(format!("version {} instead of 5", meta.version.0));
    }
    Ok(content)
}

/// A player: turns the reel towards the next fish, strikes, reels in. `speed` = hook speed in
/// px/s, `sloppy` = strikes a little late.
struct Bot {
    p: usize,
    depth: f64,
    speed: f64,
    sloppy: f64,
    press_until: f64,
    /// lets go of the reel once while a fish of this kind is on the hook ("the fish gets away")
    drop_kind: Option<f32>,
    dropping: bool,
    /// keeps a hooked fish in the shark's way instead of reeling it in
    bait: bool,
}

impl Bot {
    fn step(&mut self, g: &mut Game, dt: f64) {
        let p = self.p;
        let hx = 44.0 + 90.0 * p as f32;
        let (st, kind, fx, fy, fv) = (g.arr("f_st"), g.arr("f_k"), g.arr("f_x"), g.arr("f_y"), g.arr("f_v"));
        let hooked = g.arr("p_f")[p];
        let hw = g.arr("k_hw");
        let now = g.vm.time();
        let motor = 1 + p as u8;
        // where the game has the hook (it follows the reel)
        self.depth = g.arr("p_d")[p] as f64;
        let mut target = self.depth;
        let mut hold = true;
        if hooked >= 0.0 {
            target = 0.0;
            if self.bait && g.num("sh_st") >= 1.0 {
                target = (g.num("sh_y") as f64 - 40.0).clamp(8.0, 80.0);
            }
            if self.drop_kind == Some(kind[hooked as usize]) {
                hold = false;
                self.dropping = true;
            }
        } else {
            if self.dropping {
                // the fish got away: from now on this player holds on
                self.dropping = false;
                self.drop_kind = None;
            }
            // the fish that reaches the hook first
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
                let lead = self.sloppy * fv[i].abs() as f64;
                if dx + lead <= hw[kind[i] as usize] as f64 && (self.depth - target).abs() < 5.0 && now > self.press_until + 0.3 {
                    self.press_until = now + 0.08;
                }
            }
        }
        if hold {
            let step = self.speed * dt;
            let turn = (target - self.depth).clamp(-step, step) * 3.0;
            let deg = g.vm.motor(motor).degrees;
            g.vm.set_motor_position(motor, deg + turn);
        }
        // not held: the fish pulls the free reel
        g.vm.hold_motor(motor, hold);
        g.vm.set_touch(1 + p as u8, now < self.press_until);
    }
}

#[test]
fn bots_play_a_round() {
    let mut g = Game::new();
    // title
    g.run(1.5);
    assert!(g.shows("釣魚對決", 41, 41, 2), "title\n{}", g.vm.lcd().to_ascii());
    assert!(g.vm.lcd().count_in(0, 119, 178, 9) > 1200, "sea bed drawn\n{}", g.vm.lcd().to_ascii());
    g.press_center(3.0);
    // 3 2 1 GO
    g.run(5.6);
    let t = g.texts();
    assert!(t.contains(&"3".to_string()) && t.contains(&"1".to_string()), "countdown shown");
    let round = g.num("round_s") as f64;
    let mut bots = [
        Bot { p: 0, depth: 0.0, speed: 38.0, sloppy: 0.02, press_until: 0.0, drop_kind: None, dropping: false, bait: true },
        Bot { p: 1, depth: 0.0, speed: 40.0, sloppy: 0.03, press_until: 0.0, drop_kind: Some(2.0), dropping: false, bait: false },
    ];
    let start = g.vm.time();
    let (mut shark_seen, mut double_seen, mut hooked_seen) = (false, false, false);
    let (mut gulp_seen, mut lost_seen) = (false, false);
    let (mut go_seen, mut reel_seen) = (false, false);
    let mut pushes = g.vm.lcd_pushes();
    let mut last_ev = String::new();
    let mut paused = false;
    while g.num("tleft") > 0.0 && g.vm.time() < start + round + 9.0 {
        // the center button pauses the round: nothing moves and the clock stands still
        if !paused && g.vm.time() > start + 20.0 {
            paused = true;
            let at = g.vm.time();
            g.press_center(at);
            g.run(at + 0.5);
            assert!(g.shows("暫停", 65, 44, 2) && g.shows("按中鍵繼續", 59, 73, 1), "pause sign\n{}", g.vm.lcd().to_ascii());
            let before = (g.num("tleft"), g.arr("f_x"), g.arr("p_d"), g.arr("p_sc"), g.num("frames"), g.vm.lcd().as_bytes().to_vec());
            // the reels are free while paused: turning them changes nothing
            for m in [1u8, 2] {
                let deg = g.vm.motor(m).degrees;
                g.vm.set_motor_position(m, deg + 90.0);
            }
            g.run(at + 3.0);
            let after = (g.num("tleft"), g.arr("f_x"), g.arr("p_d"), g.arr("p_sc"), g.num("frames"), g.vm.lcd().as_bytes().to_vec());
            assert!(before == after, "the game stands still while paused");
            g.press_center(at + 3.0);
            g.run(at + 3.4);
            let (tl, d) = (g.num("tleft"), g.arr("p_d"));
            assert!(tl < before.0 && tl > before.0 - 0.6, "the clock goes on where it stopped: {} -> {tl}", before.0);
            assert!((0..2).all(|p| (d[p] - before.2[p]).abs() < 12.0), "hooks stay where they were: {:?} -> {d:?}", before.2);
            assert!(!g.shows("暫停", 65, 44, 2), "pause sign gone");
        }
        let t = g.vm.time() + 0.02;
        g.run(t);
        for b in bots.iter_mut() {
            b.step(&mut g, 0.02);
        }
        if g.frames.is_some() {
            let ev = (g.num("sh_st"), g.arr("p_pop"), g.arr("p_popv"), g.num("mult"));
            let key = format!("shark {} pop {:?} {:?} x{}", ev.0, ev.1.iter().map(|v| *v > 0.0).collect::<Vec<_>>(), ev.2, ev.3);
            if key != last_ev {
                eprintln!("t={:.1} frame {} {key} scores {:?}", g.vm.time(), g.png_no, g.arr("p_sc"));
                last_ev = key;
            }
        }
        let (pop, popv) = (g.arr("p_pop"), g.arr("p_popv"));
        gulp_seen |= (0..2).any(|p| pop[p] > 0.0 && popv[p] == -1.0);
        lost_seen |= (0..2).any(|p| pop[p] > 0.0 && popv[p] == 0.0);
        shark_seen |= g.num("sh_st") == 2.0;
        double_seen |= g.num("mult") == 2.0;
        hooked_seen |= g.arr("p_f").iter().any(|&f| f >= 0.0);
        // every displayed frame is whole: score bar, boat hull and sea bed are on it
        if g.vm.lcd_pushes() != pushes {
            pushes = g.vm.lcd_pushes();
            go_seen |= g.shows("開始！", 53, 55, 2);
            reel_seen |= g.shows("收線！", 2, 12, 1) || g.shows("收線！", 140, 12, 1);
            let lcd = g.vm.lcd();
            assert!(lcd.pixel(60, 0) && lcd.pixel(120, 9), "score bar missing at t={t}\n{}", lcd.to_ascii());
            assert!(lcd.pixel(89, 26), "boat missing at t={t}\n{}", lcd.to_ascii());
            assert!(lcd.pixel(5, 126), "sea bed missing at t={t}\n{}", lcd.to_ascii());
        }
    }
    assert!(paused, "the pause was tried");
    let sc = g.arr("p_sc");
    let n = g.arr("p_n");
    assert!(hooked_seen && n[0] >= 3.0, "P1 lands fish: scores {sc:?}, fish {n:?}");
    assert!(sc[0] > 0.0 && sc[1] >= 0.0);
    assert!(shark_seen, "the shark crossed");
    assert!(gulp_seen, "the shark ate a fish from a hook");
    assert!(lost_seen, "a fish dragged its player to the bottom and got away");
    assert!(double_seen, "double points in the last seconds");
    assert!(go_seen, "開始！ shown at the start of the round");
    assert!(reel_seen, "收線！ shown while a big fish pulls a player down");
    // the game ran at more than 10 frames per second of game logic
    assert!(g.num("frames") as f64 > round * 10.0, "frames {}", g.num("frames"));
    // motors are released at the end, result screen follows
    let end = g.vm.time();
    g.run(end + 1.0);
    assert!(g.shows("時間到！", 41, 55, 2), "time up\n{}", g.vm.lcd().to_ascii());
    g.run(end + 3.5);
    assert!(g.shows("P1 獲勝！", 29, 37, 2) || g.shows("P2 獲勝！", 29, 37, 2) || g.shows("平手！", 53, 37, 2), "result\n{}", g.vm.lcd().to_ascii());
    assert!(g.shows("最高 ", 24, 91, 1), "best score line\n{}", g.vm.lcd().to_ascii());
    assert_eq!(g.num("best"), sc[0].max(sc[1]));
    // sounds: strike, catch and the shark warning were played
    let freqs: Vec<i32> = g.vm.sound_log().iter().map(|s| s.frequency as i32).collect();
    for f in [2093, 1568, 165] {
        assert!(freqs.contains(&f), "tone {f} Hz missing");
    }
    // for the video: every tone as "time frequency duration_ms volume"
    if let Some(dir) = &g.frames {
        let lines: Vec<String> = g.vm.sound_log().iter().map(|e| format!("{} {} {} {}", e.time, e.frequency, e.duration_ms, e.volume)).collect();
        std::fs::write(dir.join("sound.txt"), lines.join("\n")).unwrap();
    }
    // DOWN on the result screen: the replay link as a QR code, worked out on the brick
    g.run(end + 5.0);
    assert!(g.shows("中鍵再玩 下鍵回放", 37, 104, 1) || { g.run(end + 5.25); g.shows("中鍵再玩 下鍵回放", 37, 104, 1) }, "hint\n{}", g.vm.lcd().to_ascii());
    g.vm.set_button(BrickButton::Down, true);
    g.run(end + 5.3);
    g.vm.set_button(BrickButton::Down, false);
    let (t0, i0) = (g.vm.time(), g.vm.instructions());
    while !g.shows("看回放", 131, 46, 1) && g.vm.time() < t0 + 60.0 {
        let t = g.vm.time() + 0.1;
        g.run(t);
    }
    let (made_s, made_i) = (g.vm.time() - t0, g.vm.instructions() - i0);
    eprintln!("QR code after {made_s:.1} s (simulated), {made_i} instructions");
    assert!(made_s < 15.0, "QR code took {made_s} s");
    // a QR reader finds the link in the picture ...
    let link = read_qr(g.vm.lcd()).unwrap_or_else(|e| panic!("QR code not readable: {e}\n{}", g.vm.lcd().to_ascii()));
    // ... and it says what happened in the round
    let (ev, ev_n) = (g.arr("ev"), g.num("ev_n") as usize);
    let mut pairs = vec![sc[0] as u32, sc[1] as u32, 45 + ev_n as u32];
    pairs.extend((0..44).map(|i| if i < ev_n { ev[i] as u32 } else { 0 }));
    const B36: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ";
    let payload: String = pairs.iter().flat_map(|v| [B36[(v / 36) as usize] as char, B36[(v % 36) as usize] as char]).collect();
    assert_eq!(link, format!("https://cheerawab.github.io/ev3-studio/#{payload}"));
    // (the log holds 44 events; these bots stay below that, so nothing is cut off)
    assert!(ev_n > 8 && ev_n < 44, "{ev_n} events");
    let (mut pts, mut fish, mut kinds) = ([0.0f32; 2], [0.0f32; 2], [0u32; 7]);
    let mut last_step = 0;
    for e in &ev[..ev_n] {
        let e = *e as u32;
        let (p, kind, step) = ((e % 2) as usize, (e / 2 % 7) as usize, e / 14);
        assert!(step >= last_step && step < 92, "events are in time order");
        last_step = step;
        kinds[kind] += 1;
        if kind < 4 {
            pts[p] += [1.0, 2.0, 5.0, 8.0][kind] * if step >= 69 { 2.0 } else { 1.0 };
            fish[p] += 1.0;
        }
    }
    assert_eq!((pts.to_vec(), fish.to_vec()), (sc.clone(), n.clone()), "the events add up to the scores");
    assert!(kinds[4] > 0 && kinds[5] > 0 && kinds[6] > 0, "got away / eaten / shark are in the log: {kinds:?}");
    if let Some(dir) = &g.frames {
        std::fs::write(dir.join("qr.png"), g.vm.lcd().to_png(4)).unwrap();
        std::fs::write(dir.join("link.txt"), &link).unwrap();
    }
    // back to the title and a second round starts
    let end = g.vm.time();
    g.press_center(end + 1.0);
    g.run(end + 2.0);
    assert!(g.shows("釣魚對決", 41, 41, 2), "title again\n{}", g.vm.lcd().to_ascii());
    g.press_center(end + 2.5);
    g.run(end + 6.0);
    assert!(g.num("tleft") > round as f32 - 3.0 && g.arr("p_sc") == vec![0.0, 0.0], "second round started");
}
