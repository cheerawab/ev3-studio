//! Brick operations for the web version (WebHID / Web Serial in `app/src/lib/platform/webBrick.ts`).
//! The page owns the bytes; the protocol is `ev3-link`'s, the same as in the desktop app, run
//! step by step through [`ReplayTransport`].

use ev3_link::transport::replay::ReplayTransport;
use ev3_link::{Brick, LinkError};
use serde::Deserialize;
use serde_json::{json, Value};
use wasm_bindgen::prelude::*;

type Link<'a> = Brick<ReplayTransport<'a>>;

/// One operation (mirrors the commands of `app/src-tauri/src/brick.rs`).
#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
enum Op {
    Connect,
    /// The `.rbf` image is the operation's data.
    Download { project: String, program: String, run: bool },
    Stop,
    Ports,
    Info,
    Globals { offset: u32, size: u32 },
    Lists { handles: Vec<u16> },
    Screen,
    SensorMode { port: u8, mode: u8 },
    Files { path: String },
    FileRead { path: String },
    FileDelete { path: String },
    RunPath { path: String },
}

/// JSON answer plus, for operations that read bytes, the bytes.
type Answer = (Value, Vec<u8>);

fn to_json<T: serde::Serialize>(v: T) -> Value {
    serde_json::to_value(v).unwrap_or(Value::Null)
}

fn perform(op: &Op, data: &[u8], b: &mut Link) -> ev3_link::Result<Answer> {
    let plain = |v: Value| Ok((v, Vec::new()));
    match op {
        Op::Connect => {
            let (name, firmware, battery) = (b.brick_name()?, b.firmware_version()?, b.battery()?);
            let name = if name.trim().is_empty() { "EV3" } else { name.trim() };
            plain(json!({ "name": name, "firmware": firmware, "battery": battery.level_percent }))
        }
        Op::Download { project, program, run } => {
            // name problems before the running program is stopped
            ev3_link::names::program_path(project, program)?;
            if *run {
                b.stop_program()?;
            }
            let path = b.upload_program(project, program, data)?;
            if *run {
                b.run_program(&path)?;
            }
            plain(json!(path))
        }
        Op::Stop => b.stop_program().and_then(|()| plain(Value::Null)),
        Op::Ports => {
            let mut v = to_json(b.ports()?);
            // a second command: when the brick refuses it, the ports still arrive
            match b.buttons() {
                Ok(s) => v["state"] = to_json(s),
                Err(LinkError::DirectFailed) | Err(LinkError::Protocol(_)) => {}
                Err(e) => return Err(e),
            }
            plain(v)
        }
        Op::Info => plain(to_json(b.system_info()?)),
        Op::Globals { offset, size } => {
            let g = b.read_globals(*offset, (*size).min(8192))?;
            Ok((json!(g.is_some()), g.unwrap_or_default()))
        }
        Op::Lists { handles } => plain(to_json(b.read_lists(&handles[..handles.len().min(256)])?)),
        Op::Screen => {
            let s = b.screen()?;
            Ok((json!(s.is_some()), s.unwrap_or_default()))
        }
        Op::SensorMode { port, mode } => {
            if !(1..=4).contains(port) || *mode > 7 {
                return Err(LinkError::Protocol("port or mode out of range".into()));
            }
            plain(json!(b.set_sensor_mode(port - 1, *mode)?))
        }
        Op::Files { path } => plain(to_json(b.list_files(path)?)),
        Op::FileRead { path } => Ok((Value::Null, b.read_file(path)?)),
        Op::FileDelete { path } => b.delete_file(path).and_then(|()| plain(Value::Null)),
        Op::RunPath { path } => {
            b.stop_program()?;
            b.run_program(path)?;
            plain(Value::Null)
        }
    }
}

/// A running operation. The page calls `step()`, sends every packet `packet()` gives, waits for a
/// packet from the brick, hands it to `reply()` (or calls `timed_out()`), and steps again until
/// `step()` returns true.
#[wasm_bindgen]
pub struct BrickOp {
    op: Op,
    data: Vec<u8>,
    first_counter: u16,
    next_counter: u16,
    replies: Vec<Option<Vec<u8>>>,
    sent: usize,
    out: std::collections::VecDeque<Vec<u8>>,
    result: String,
    bytes: Vec<u8>,
}

#[wasm_bindgen]
impl BrickOp {
    /// `op_json`: `{"op": "ports"}` ...; `counter`: message counter to start with
    /// (`next_counter()` of the operation before on this link).
    #[wasm_bindgen(constructor)]
    pub fn new(op_json: &str, data: Vec<u8>, counter: u16) -> Result<BrickOp, String> {
        let op = serde_json::from_str(op_json).map_err(|e| e.to_string())?;
        Ok(BrickOp { op, data, first_counter: counter, next_counter: counter, replies: vec![], sent: 0, out: Default::default(), result: String::new(), bytes: vec![] })
    }

    /// Goes as far as the replies reach. True = finished, see `result()`.
    pub fn step(&mut self) -> bool {
        let mut b = Brick::new(ReplayTransport::new(&self.replies, self.sent));
        b.set_next_counter(self.first_counter);
        let r = perform(&self.op, &self.data, &mut b);
        self.next_counter = b.next_counter();
        let t = b.into_transport();
        let waiting = t.waiting();
        let fresh = t.into_fresh();
        self.sent += fresh.len();
        self.out.extend(fresh);
        if waiting {
            return false;
        }
        self.result = match r {
            Ok((v, bytes)) => {
                self.bytes = bytes;
                json!({ "ok": v }).to_string()
            }
            Err(e) => {
                let (code, detail) = e.code_detail();
                json!({ "error": { "code": code, "detail": detail } }).to_string()
            }
        };
        true
    }

    /// The next packet to put on the wire.
    pub fn packet(&mut self) -> Option<Vec<u8>> {
        self.out.pop_front()
    }

    pub fn reply(&mut self, packet: Vec<u8>) {
        self.replies.push(Some(packet));
    }

    /// No reply came in time.
    pub fn timed_out(&mut self) {
        self.replies.push(None);
    }

    pub fn next_counter(&self) -> u16 {
        self.next_counter
    }

    /// `{"ok": ...}` or `{"error": {"code", "detail"}}`.
    pub fn result(&self) -> String {
        self.result.clone()
    }

    pub fn bytes(&self) -> Vec<u8> {
        self.bytes.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ev3_link::mock::{MockBrick, MockTransport};
    use ev3_link::Transport;
    use std::time::Duration;

    struct Page {
        link: MockTransport,
        counter: u16,
        packets: usize,
    }

    impl Page {
        /// What webBrick.ts does, against the mock brick.
        fn run(&mut self, op: Value, data: &[u8]) -> (Value, Vec<u8>) {
            let mut o = BrickOp::new(&op.to_string(), data.to_vec(), self.counter).unwrap();
            while !o.step() {
                while let Some(p) = o.packet() {
                    self.packets += 1;
                    self.link.send(&p).unwrap();
                }
                o.reply(self.link.receive(Duration::from_millis(10)).unwrap());
            }
            assert!(o.packet().is_none(), "nothing left unsent");
            self.counter = o.next_counter();
            (serde_json::from_str(&o.result()).unwrap(), o.bytes())
        }
    }

    fn page() -> Page {
        let mut b = MockBrick::new();
        b.set_brick_name("Robo");
        b.set_sensor(1, 16, 0, 1.0);
        b.set_motor(1, 7, 0, 90);
        b.set_program_array(3, &[1.0, 2.5]);
        Page { link: MockTransport::new(b), counter: 65530, packets: 0 }
    }

    #[test]
    fn every_operation_against_the_mock_brick() {
        let mut p = page();
        let (r, _) = p.run(json!({ "op": "connect" }), &[]);
        assert_eq!(r, json!({ "ok": { "name": "Robo", "firmware": "V1.10E", "battery": 80 } }));
        assert_eq!(p.packets, 3, "each packet goes out once although the operation is run again per reply");

        // 100 KB: many chunks; the counter wraps around on the way
        let rbf: Vec<u8> = b"LEGO".iter().copied().chain((0..100_000u32).map(|i| (i % 251) as u8)).collect();
        p.packets = 0;
        let (r, _) = p.run(json!({ "op": "download", "project": "Demo", "program": "big", "run": true }), &rbf);
        assert_eq!(r, json!({ "ok": "../prjs/Demo/big.rbf" }));
        // stop, folder, begin, chunks, run
        assert_eq!(p.packets, 4 + rbf.len().div_ceil(1017));
        assert_eq!(p.link.brick().file("../prjs/Demo/big.rbf"), Some(&rbf[..]));
        assert!(p.link.brick().running_program().is_some());

        let (r, _) = p.run(json!({ "op": "ports" }), &[]);
        assert_eq!(r["ok"]["sensors"][0], json!({ "type": 16, "mode": 0, "value": 1.0 }));
        assert_eq!(r["ok"]["motors"][1]["degrees"], 90);
        assert_eq!(r["ok"]["state"]["running"], true);
        let (r, g) = p.run(json!({ "op": "globals", "offset": 0, "size": 600 }), &[]);
        assert_eq!((r, g.len()), (json!({ "ok": true }), 600));
        assert_eq!(p.run(json!({ "op": "lists", "handles": [3] }), &[]).0, json!({ "ok": [{ "length": 2, "items": [1.0, 2.5] }] }));
        assert_eq!(p.run(json!({ "op": "screen" }), &[]).0, json!({ "ok": false }));
        assert!(p.run(json!({ "op": "info" }), &[]).0["ok"]["volume"].is_number());
        let (r, _) = p.run(json!({ "op": "files", "path": "../prjs/Demo" }), &[]);
        assert_eq!((r["ok"][0]["name"].as_str(), r["ok"][0]["size"].as_u64()), (Some("big.rbf"), Some(rbf.len() as u64)));
        assert_eq!(p.run(json!({ "op": "file_read", "path": "../prjs/Demo/big.rbf" }), &[]).1, rbf);

        assert_eq!(p.run(json!({ "op": "stop" }), &[]).0, json!({ "ok": null }));
        assert!(p.link.brick().running_program().is_none());
        let (r, g) = p.run(json!({ "op": "globals", "offset": 0, "size": 8 }), &[]);
        assert_eq!((r, g.len()), (json!({ "ok": false }), 0));
        assert_eq!(p.run(json!({ "op": "run_path", "path": "../prjs/Demo/big.rbf" }), &[]).0, json!({ "ok": null }));
        assert_eq!(p.run(json!({ "op": "sensor_mode", "port": 1, "mode": 1 }), &[]).0["error"], Value::Null);
        p.run(json!({ "op": "file_delete", "path": "../prjs/Demo/big.rbf" }), &[]);
        assert!(p.link.brick().file("../prjs/Demo/big.rbf").is_none());
        assert_eq!(p.link.brick().violations().to_vec(), Vec::<String>::new());
    }

    #[test]
    fn errors_and_timeouts() {
        let mut p = page();
        let (r, _) = p.run(json!({ "op": "download", "project": "釣魚", "program": "x", "run": true }), b"LEGO");
        assert_eq!(r, json!({ "error": { "code": "name_char", "detail": "釣" } }));
        assert_eq!(p.packets, 0);
        let (r, _) = p.run(json!({ "op": "run_path", "path": "../prjs/Demo/none.rbf" }), &[]);
        assert_eq!(r["error"]["code"], "program_not_loaded");

        let mut o = BrickOp::new(r#"{"op":"connect"}"#, vec![], 7).unwrap();
        assert!(!o.step());
        assert!(o.packet().is_some() && o.packet().is_none());
        o.timed_out();
        assert!(o.step());
        assert!(o.result().contains("\"timeout\""));
        assert_eq!(o.next_counter(), 8);
        assert!(BrickOp::new(r#"{"op":"nope"}"#, vec![], 0).is_err());
    }
}
