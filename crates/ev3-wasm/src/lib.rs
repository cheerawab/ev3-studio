//! EV3 Studio core for the web UI (browser and Tauri webview), built with
//! `wasm-pack build --target web` (see `app/package.json`, script `wasm`).
//!
//! The bindings are thin: structured results are returned as JSON strings (parsed in
//! `app/src/lib/core.ts`), binary results as `Uint8Array`. The logic lives in [`api`], which is
//! tested natively with `cargo test -p ev3-wasm`.

pub mod api;
pub mod brick;

use wasm_bindgen::prelude::*;

fn json<T: serde::Serialize>(v: &T) -> String {
    serde_json::to_string(v).unwrap_or_else(|e| format!("{{\"error\":\"json: {e}\"}}"))
}

/// Result with a JSON part and a binary part (`.rbf` / `.ev3` bytes, empty on failure).
#[wasm_bindgen]
pub struct Output {
    json: String,
    bytes: Vec<u8>,
}

#[wasm_bindgen]
impl Output {
    #[wasm_bindgen(getter)]
    pub fn json(&self) -> String {
        self.json.clone()
    }
    #[wasm_bindgen(getter)]
    pub fn bytes(&self) -> Vec<u8> {
        self.bytes.clone()
    }
}

#[wasm_bindgen]
pub fn version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

/// Notice and licence of the Chinese glyphs built into the compiler (shown in Settings).
#[wasm_bindgen(js_name = glyphLicense)]
pub fn glyph_license() -> String {
    format!("{}\n\n{}", ev3_glyphs::NOTICE, ev3_glyphs::LICENSE)
}

#[wasm_bindgen]
pub fn catalog() -> String {
    ev3_blocks::catalog().to_string()
}

#[wasm_bindgen]
pub fn check(text: &str, lang: &str) -> String {
    json(&api::check(text, api::lang(lang)))
}

#[wasm_bindgen]
pub fn format(text: &str, lang: &str) -> String {
    json(&api::format(text, api::lang(lang)))
}

/// `layout_json` may be empty.
#[wasm_bindgen]
pub fn text_to_blocks(text: &str, layout_json: &str, lang: &str) -> String {
    let layout: Option<ev3_blocks::Layout> = serde_json::from_str(layout_json).ok();
    json(&api::text_to_blocks(text, layout.as_ref(), api::lang(lang)))
}

#[wasm_bindgen]
pub fn blocks_to_text(doc_json: &str, lang: &str) -> String {
    match serde_json::from_str::<ev3_blocks::BlocksDoc>(doc_json) {
        Ok(doc) => json(&api::blocks_to_text(&doc, api::lang(lang))),
        Err(e) => format!("{{\"error\":{}}}", serde_json::Value::String(format!("blocks JSON: {e}"))),
    }
}

#[wasm_bindgen]
pub fn compile(text: &str, lang: &str) -> Output {
    let (out, bytes) = api::compile(text, api::lang(lang));
    Output { json: json(&out), bytes }
}

#[wasm_bindgen]
pub fn export_ev3(text: &str, title: &str, lang: &str) -> Output {
    let (out, bytes) = api::export_ev3(text, title, api::lang(lang));
    Output { json: json(&out), bytes }
}

#[wasm_bindgen]
pub fn import_ev3(bytes: &[u8]) -> String {
    json(&api::import_ev3(bytes))
}

/// JSON `Ports` or `null`.
#[wasm_bindgen]
pub fn infer_ports(text: &str) -> String {
    json(&api::infer_ports(text))
}

/// The simulator: one running `.rbf` program in `ev3-vm`.
#[wasm_bindgen]
pub struct Sim {
    vm: ev3_vm::Vm,
    state: ev3_vm::RunState,
}

#[wasm_bindgen]
impl Sim {
    /// `cfg_json`: `{"motorTypes": ["Large", ...], "programName": "..."}`. `f0..f3`: optional
    /// brick font BMPs (normal, bold, large, tiny).
    #[wasm_bindgen(constructor)]
    pub fn new(
        rbf: &[u8],
        cfg_json: &str,
        f0: Option<Vec<u8>>,
        f1: Option<Vec<u8>>,
        f2: Option<Vec<u8>>,
        f3: Option<Vec<u8>>,
    ) -> Result<Sim, String> {
        let cfg: api::SimConfig = serde_json::from_str(cfg_json).map_err(|e| format!("config: {e}"))?;
        let fonts = [f0, f1, f2, f3];
        let fonts = if fonts.iter().any(|f| f.as_ref().is_some_and(|b| !b.is_empty())) {
            Some(fonts.into_iter().map(|f| f.unwrap_or_default()).collect())
        } else {
            None
        };
        let vm = ev3_vm::Vm::new(rbf, api::vm_config(&cfg, fonts)).map_err(|e| e.to_string())?;
        Ok(Sim { vm, state: ev3_vm::RunState::Running })
    }

    /// Runs until virtual time `t` (seconds since start). Returns "running" | "finished" | "error".
    pub fn run_until(&mut self, t: f64) -> String {
        if self.state == ev3_vm::RunState::Running {
            self.state = self.vm.run_until(t);
        }
        match self.state {
            ev3_vm::RunState::Running => "running",
            ev3_vm::RunState::Finished => "finished",
            ev3_vm::RunState::Error(_) => "error",
        }
        .into()
    }

    pub fn error(&self) -> String {
        match &self.state {
            ev3_vm::RunState::Error(e) => e.clone(),
            _ => String::new(),
        }
    }

    pub fn time(&self) -> f64 {
        self.vm.time()
    }

    pub fn instructions(&self) -> f64 {
        self.vm.instructions() as f64
    }

    pub fn lcd(&self) -> Vec<u8> {
        api::lcd_bytes(self.vm.lcd())
    }

    pub fn lcd_pushes(&self) -> f64 {
        self.vm.lcd_pushes() as f64
    }

    pub fn set_button(&mut self, button: &str, pressed: bool) {
        if let Some(b) = api::brick_button(button) {
            self.vm.set_button(b, pressed);
        }
    }

    pub fn set_sensor(&mut self, port: u8, kind: &str) {
        self.vm.set_sensor(port, api::sensor_kind(kind));
    }

    pub fn set_sensor_value(&mut self, port: u8, mode: u8, value: f32) {
        self.vm.set_sensor_value(port, mode, value);
    }

    pub fn set_touch(&mut self, port: u8, pressed: bool) {
        self.vm.set_touch(port, pressed);
    }

    pub fn set_motor_position(&mut self, port: u8, degrees: f64) {
        self.vm.set_motor_position(port, degrees);
    }

    pub fn hold_motor(&mut self, port: u8, held: bool) {
        self.vm.hold_motor(port, held);
    }

    /// "Reset state": motors, sensors, brick buttons and the status light back to their start
    /// state; the program keeps running (`ev3_vm::Vm::reset_devices`).
    pub fn reset_devices(&mut self) {
        self.vm.reset_devices();
    }

    /// Resets motor 0..3 (A..D) only.
    pub fn reset_motor(&mut self, port: u8) {
        self.vm.reset_motor(port);
    }

    /// Resets the sensor on port 1..4 only.
    pub fn reset_sensor(&mut self, port: u8) {
        self.vm.reset_sensor(port);
    }

    /// 4 x [degrees, speed deg/s, power %, running 0/1, busy 0/1, rotation count the program reads].
    pub fn motors(&self) -> Vec<f64> {
        let mut v = Vec::with_capacity(24);
        for p in 0..4 {
            let m = self.vm.motor(p);
            v.extend_from_slice(&[m.degrees, m.speed as f64, m.power as f64, m.running as u8 as f64, m.busy as u8 as f64, m.count as f64]);
        }
        v
    }

    pub fn led(&self) -> u8 {
        self.vm.led()
    }

    pub fn sound_count(&self) -> u32 {
        self.vm.sound_log().len() as u32
    }

    /// JSON array of the sound events from index `from`.
    pub fn sound_events(&self, from: u32) -> String {
        let log = self.vm.sound_log();
        let from = (from as usize).min(log.len());
        json(&log[from..].to_vec())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn motor_touch() -> Sim {
        let src = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/motor_touch.ev3s")).unwrap();
        let (out, rbf) = api::compile(&src, ev3_ir::Lang::En);
        assert!(out.ok);
        Sim::new(&rbf, r#"{"motorTypes":["Large","Large","Large","Large"],"programName":"t"}"#, None, None, None, None).unwrap()
    }

    #[test]
    fn reset_rotation_zeroes_the_count_not_the_shaft() {
        let src = "motor.B.on(50)\nwait 1\nmotor.B.off()\nwait 0.3\nmotor.B.reset()\nwait 0.5\n";
        let (out, rbf) = api::compile(src, ev3_ir::Lang::En);
        assert!(out.ok, "{:?}", out.diagnostics);
        let mut s = Sim::new(&rbf, r#"{"motorTypes":["Large","Large","Large","Large"],"programName":"t"}"#, None, None, None, None).unwrap();
        s.run_until(1.2);
        let m = s.motors();
        assert!(m[6] > 100.0 && (m[11] - m[6].round()).abs() <= 1.0, "count follows the shaft: {:?}", &m[6..12]);
        s.run_until(1.6);
        let m = s.motors();
        assert!(m[6] > 100.0, "the shaft does not move back");
        assert_eq!(m[11], 0.0, "the program's rotation count is 0 after reset");
    }

    #[test]
    fn reset_devices_through_the_binding() {
        let mut s = motor_touch();
        s.set_sensor(1, "touch");
        s.set_touch(1, true);
        assert_eq!(s.run_until(1.0), "running");
        assert!(s.motors()[6] > 100.0, "motor B runs while touch 1 is held");
        s.reset_devices();
        let m = s.motors();
        assert_eq!(&m[6..12], &[0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        assert_eq!(s.led(), 7);
        assert_eq!(s.run_until(1.5), "running", "the program keeps running");
        assert_eq!(s.motors()[6], 0.0, "touch released by the reset, so the program keeps B off");
        s.set_touch(1, true);
        s.run_until(2.0);
        assert!(s.motors()[6] > 50.0);
        s.reset_motor(1);
        assert_eq!(s.motors()[6], 0.0);
        s.reset_sensor(1);
        s.run_until(2.5);
        assert_eq!(s.motors()[6], 0.0, "touch 1 released again");
        assert!((s.time() - 2.5).abs() < 0.01, "clock not reset");
    }
}
