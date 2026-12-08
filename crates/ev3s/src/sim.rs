//! `ev3s run-sim`: run a program in the simulator with scripted inputs, dump LCD PNGs.

use crate::script::{parse_events, Action, Event, SensorKindName};
use ev3_ir::{Lang, Type};
use ev3_vm::{BrickButton, RunState, SensorKind, Vm, VmConfig};
use std::path::PathBuf;

#[derive(clap::Args, Debug)]
pub struct SimArgs {
    /// .ev3s or .rbf file
    pub file: PathBuf,
    /// Virtual seconds to run
    #[arg(long, default_value_t = 10.0)]
    pub until: f64,
    /// Scripted input event, e.g. "t=1.0 touch1=1 center=1 motorB=120 holdB=1 reflect3=40" (repeatable)
    #[arg(long)]
    pub input: Vec<String>,
    /// File with one input event per line
    #[arg(long)]
    pub script: Option<PathBuf>,
    /// Dump the LCD as PNG at a virtual time: "2.0:out.png" (repeatable)
    #[arg(long)]
    pub png: Vec<String>,
    /// PNG scale factor
    #[arg(long, default_value_t = 3)]
    pub scale: u32,
    /// Directory with the brick font BMP files (otherwise the built-in fallback font is used)
    #[arg(long)]
    pub fonts: Option<PathBuf>,
    /// Instructions per virtual second (cost model; default is an estimate)
    #[arg(long)]
    pub ips: Option<f64>,
    /// Print the final state as JSON
    #[arg(long)]
    pub json: bool,
    /// Print the LCD as text at the end
    #[arg(long)]
    pub ascii: bool,
}

pub fn apply(vm: &mut Vm, e: &Event) {
    for a in &e.actions {
        match a {
            Action::Touch(p, on) => vm.set_touch(*p, *on),
            Action::Button(name, on) => {
                let b = match name.as_str() {
                    "up" => BrickButton::Up,
                    "center" => BrickButton::Enter,
                    "down" => BrickButton::Down,
                    "right" => BrickButton::Right,
                    "left" => BrickButton::Left,
                    _ => BrickButton::Back,
                };
                vm.set_button(b, *on)
            }
            Action::MotorPos(p, deg) => vm.set_motor_position(*p, *deg),
            Action::Hold(p, on) => vm.hold_motor(*p, *on),
            Action::Sensor { port, kind, mode, value } => {
                let k = match kind {
                    SensorKindName::Color => SensorKind::Color,
                    SensorKindName::Ultrasonic => SensorKind::Ultrasonic,
                    SensorKindName::Gyro => SensorKind::Gyro,
                    SensorKindName::Infrared => SensorKind::Infrared,
                };
                vm.set_sensor(*port, k);
                vm.set_sensor_value(*port, *mode, *value);
            }
        }
    }
}

/// Global variable values as JSON (needs the compiler's symbol table).
pub fn globals_json(vm: &Vm, c: &ev3_compiler::Compiled) -> serde_json::Value {
    let mut m = serde_json::Map::new();
    for s in &c.globals {
        let v = match s.ty {
            Type::Number => serde_json::json!(vm.global_f32(s.offset)),
            Type::Bool => serde_json::json!(vm.global_i8(s.offset) != 0),
            Type::Text => {
                let g = vm.globals();
                let start = s.offset as usize;
                let end = (start + s.size as usize).min(g.len());
                let bytes: Vec<u8> = g[start..end].iter().copied().take_while(|&b| b != 0).collect();
                serde_json::json!(String::from_utf8_lossy(&bytes))
            }
            Type::NumberArray => serde_json::json!(format!("handle {}", vm.global_i16(s.offset))),
        };
        m.insert(s.name.clone(), v);
    }
    serde_json::Value::Object(m)
}

pub fn run_sim(a: SimArgs, lang: Lang) -> Result<(), String> {
    let (bytes, compiled) = crate::rbf_of(&a.file, lang)?;
    let mut cfg = VmConfig { font_dir: a.fonts.clone(), ..Default::default() };
    if let Some(ips) = a.ips {
        cfg.instructions_per_second = ips;
    }
    let mut vm = Vm::new(&bytes, cfg).map_err(|e| e.to_string())?;
    let mut items: Vec<String> = a.input.clone();
    if let Some(s) = &a.script {
        items.push(std::fs::read_to_string(s).map_err(|e| e.to_string())?);
    }
    let events = parse_events(items.iter().map(|s| s.as_str()))?;
    let mut pngs: Vec<(f64, PathBuf)> = vec![];
    for p in &a.png {
        let (t, path) = p.split_once(':').ok_or_else(|| format!("--png expects TIME:FILE, got '{p}'"))?;
        pngs.push((t.parse().map_err(|_| format!("bad time in '{p}'"))?, PathBuf::from(path)));
    }
    let mut times: Vec<f64> = events.iter().map(|e| e.t).chain(pngs.iter().map(|p| p.0)).chain([a.until]).collect();
    times.sort_by(|x, y| x.partial_cmp(y).unwrap());
    times.dedup();
    for t in times {
        if t > a.until {
            break;
        }
        let st = vm.run_until(t);
        for e in events.iter().filter(|e| e.t == t) {
            apply(&mut vm, e);
        }
        for (_, path) in pngs.iter().filter(|p| p.0 == t) {
            std::fs::write(path, vm.lcd().to_png(a.scale)).map_err(|e| e.to_string())?;
            eprintln!("t={t:.3}s LCD -> {}", path.display());
        }
        if let RunState::Error(e) = &st {
            return Err(format!("VM error at t={:.3}s: {e}", vm.time()));
        }
    }
    let state = vm.state();
    if a.ascii {
        println!("{}", vm.lcd().to_ascii());
    }
    let motors: Vec<serde_json::Value> = (0..4u8)
        .map(|p| {
            let m = vm.motor(p);
            let port = ["A", "B", "C", "D"][p as usize];
            serde_json::json!({"port": port, "degrees": m.degrees, "speed": m.speed, "power": m.power, "running": m.running})
        })
        .collect();
    let summary = serde_json::json!({
        "time": vm.time(),
        "state": format!("{state:?}"),
        "instructions": vm.instructions(),
        "globals": compiled.as_ref().map(|c| globals_json(&vm, c)),
        "motors": motors,
        "led": vm.led(),
        "texts": vm.text_log().iter().rev().take(20).map(|t| serde_json::json!({"t": t.time, "x": t.x, "y": t.y, "text": t.text})).collect::<Vec<_>>(),
        "sounds": vm.sound_log().len(),
        "tones": vm.sound_log().iter().filter(|s| s.frequency > 0).map(|s| serde_json::json!([s.time, s.frequency, s.duration_ms, s.volume])).collect::<Vec<_>>(),
    });
    if a.json {
        println!("{}", serde_json::to_string_pretty(&summary).unwrap());
    } else {
        println!(
            "t={:.3}s state={:?} instructions={} led={}",
            vm.time(),
            state,
            vm.instructions(),
            vm.led()
        );
        if let Some(g) = summary.get("globals").filter(|g| !g.is_null()) {
            println!("globals: {g}");
        }
    }
    if let RunState::Error(e) = state {
        return Err(format!("VM error: {e}"));
    }
    Ok(())
}
