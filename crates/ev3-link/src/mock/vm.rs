//! Direct-command interpreter of the mock brick (a small subset of the VM).

use super::{resolve, MockBrick, Tone};
use crate::bytecode::{decode_param, op, sub, Param, USER_SLOT};
use crate::protocol::{DirectCommand, DirectReply, MAX_COMMAND_GLOBALS};

/// Largest byte-code length `cComDirectCommand` accepts (`< sizeof(Image) - headers`).
const MAX_CODE_LEN: usize = 1021;
/// `MAX_COMMAND_LOCALS`
const MAX_LOCALS: u8 = 64;
const DEBUG_SLOT: i32 = 4;
const CURRENT_SLOT: i32 = -1;

struct Mem {
    globals: Vec<u8>,
    global_len: usize,
    locals: Vec<u8>,
}

impl Mem {
    fn slot(&mut self, p: &Param, n: usize) -> Result<&mut [u8], String> {
        let (buf, len, off, what) = match p {
            Param::Global(o) => (&mut self.globals, self.global_len, *o as usize, "global"),
            Param::Local(o) => {
                let len = self.locals.len();
                (&mut self.locals, len, *o as usize, "local")
            }
            other => return Err(format!("destination {other:?} is not a variable")),
        };
        if off + n > len {
            return Err(format!(
                "{what} write of {n} bytes at {off} exceeds the {len} reserved bytes"
            ));
        }
        Ok(&mut buf[off..off + n])
    }

    /// Read a parameter of `width` bytes (1, 2 or 4) as a signed value.
    fn value(&mut self, p: &Param, width: usize) -> Result<i32, String> {
        match p {
            Param::Const(v) => Ok(*v),
            Param::Str(_) => Err("string where a number was expected".into()),
            var => {
                let b = self.slot(var, width)?;
                Ok(match width {
                    1 => b[0] as i8 as i32,
                    2 => i16::from_le_bytes([b[0], b[1]]) as i32,
                    _ => i32::from_le_bytes([b[0], b[1], b[2], b[3]]),
                })
            }
        }
    }

    fn write(&mut self, p: &Param, bytes: &[u8]) -> Result<(), String> {
        self.slot(p, bytes.len())?.copy_from_slice(bytes);
        Ok(())
    }

    /// `snprintf(dest, len, "%s", s)`
    fn write_string(&mut self, p: &Param, len: i32, s: &str) -> Result<(), String> {
        if len <= 0 {
            return Ok(());
        }
        let n = (len as usize - 1).min(s.len());
        let mut bytes = s.as_bytes()[..n].to_vec();
        bytes.push(0);
        self.write(p, &bytes)
    }
}

struct Cursor<'a> {
    code: &'a [u8],
    pos: usize,
}

impl Cursor<'_> {
    fn param(&mut self) -> Result<Param, String> {
        decode_param(self.code, &mut self.pos).map_err(|e| e.to_string())
    }
}

/// Start of the message of a command the brick refuses without the client being wrong.
const REFUSED: &str = "refused:";

impl MockBrick {
    pub(super) fn direct(&mut self, counter: u16, cmd: &DirectCommand) -> DirectReply {
        // cComDirectCommand: size and allocation checks; failure -> 3-byte error reply.
        if cmd.code.is_empty()
            || cmd.code.len() > MAX_CODE_LEN
            || cmd.locals > MAX_LOCALS
            || cmd.globals > MAX_COMMAND_GLOBALS
        {
            return DirectReply {
                counter,
                error: true,
                globals: vec![],
            };
        }
        let mut mem = Mem {
            globals: std::mem::take(&mut self.globals),
            global_len: cmd.globals as usize,
            locals: vec![0; cmd.locals as usize],
        };
        let result = self.interpret(&cmd.code, &mut mem);
        self.globals = mem.globals;
        let error = match result {
            Ok(()) => false,
            // the firmware itself refuses these (FAILBREAK): a failed reply, but no mistake of
            // the client's
            Err(msg) if msg.starts_with(REFUSED) => true,
            Err(msg) => {
                self.violations.push(format!("direct command: {msg}"));
                true
            }
        };
        DirectReply {
            counter,
            error,
            globals: self.globals[..cmd.globals as usize].to_vec(),
        }
    }

    fn interpret(&mut self, code: &[u8], mem: &mut Mem) -> Result<(), String> {
        let mut c = Cursor { code, pos: 0 };
        while c.pos < code.len() {
            let opcode = code[c.pos];
            c.pos += 1;
            match opcode {
                op::NOP => {}
                op::MOVE32_32 => {
                    let src = c.param()?;
                    let v = mem.value(&src, 4)?;
                    let dst = c.param()?;
                    mem.write(&dst, &v.to_le_bytes())?;
                }
                op::FILE => {
                    let p = c.param()?;
                    let subcode = mem.value(&p, 1)?;
                    if subcode != sub::LOAD_IMAGE as i32 {
                        return Err(format!("opFILE sub-code {subcode} is not emulated"));
                    }
                    let p = c.param()?;
                    let slot = mem.value(&p, 2)?;
                    let name = match c.param()? {
                        Param::Str(s) => s,
                        other => {
                            return Err(format!(
                                "LOAD_IMAGE name {other:?} is not a string constant"
                            ))
                        }
                    };
                    let size_dst = c.param()?;
                    let ip_dst = c.param()?;
                    self.load_image(slot, &name, &size_dst, &ip_dst, mem)?;
                }
                op::PROGRAM_START => {
                    let p = c.param()?;
                    let slot = mem.value(&p, 2)?;
                    let p = c.param()?;
                    let _size = mem.value(&p, 4)?;
                    let p = c.param()?;
                    let ip = mem.value(&p, 4)?;
                    let p = c.param()?;
                    let _debug = mem.value(&p, 1)?;
                    // Started from CMD_SLOT: user and debug slots must be stopped.
                    let others_stopped = self.running.is_none();
                    if slot == USER_SLOT && others_stopped {
                        if let Some(path) = self.images.get(&ip).cloned() {
                            self.running = Some(path.clone());
                            self.started.push(path);
                        }
                    } else if slot != USER_SLOT && slot != DEBUG_SLOT {
                        return Err(format!("opPROGRAM_START slot {slot} is not emulated"));
                    }
                }
                op::PROGRAM_STOP => {
                    let p = c.param()?;
                    let slot = mem.value(&p, 2)?;
                    if slot == USER_SLOT {
                        self.running = None;
                    } else if slot != CURRENT_SLOT {
                        return Err(format!("opPROGRAM_STOP slot {slot} is not emulated"));
                    }
                }
                op::UI_READ => {
                    let p = c.param()?;
                    let subcode = mem.value(&p, 1)?;
                    match subcode as u8 {
                        sub::GET_VBATT => {
                            let d = c.param()?;
                            mem.write(&d, &self.battery_voltage.to_le_bytes())?;
                        }
                        sub::GET_IBATT => {
                            let d = c.param()?;
                            mem.write(&d, &0.15f32.to_le_bytes())?;
                        }
                        sub::GET_TBATT => {
                            let d = c.param()?;
                            mem.write(&d, &2.5f32.to_le_bytes())?;
                        }
                        sub::GET_IMOTOR => {
                            let d = c.param()?;
                            mem.write(&d, &0.0f32.to_le_bytes())?;
                        }
                        sub::GET_SDCARD => {
                            let d = c.param()?;
                            mem.write(&d, &[0])?;
                            let d = c.param()?;
                            mem.write(&d, &0i32.to_le_bytes())?;
                            let d = c.param()?;
                            mem.write(&d, &0i32.to_le_bytes())?;
                        }
                        sub::GET_LBATT => {
                            let d = c.param()?;
                            mem.write(&d, &[self.battery_level])?;
                        }
                        sub::GET_FW_VERS
                        | sub::GET_HW_VERS
                        | sub::GET_FW_BUILD
                        | sub::GET_OS_VERS => {
                            let p = c.param()?;
                            let len = mem.value(&p, 1)?;
                            let d = c.param()?;
                            let text = match subcode as u8 {
                                sub::GET_FW_VERS => self.firmware_version.clone(),
                                sub::GET_HW_VERS => self.hardware_version.clone(),
                                sub::GET_FW_BUILD => "1803051258".to_string(),
                                _ => "Linux 2.6.33-rc4".to_string(),
                            };
                            mem.write_string(&d, len, &text)?;
                        }
                        other => return Err(format!("opUI_READ sub-code {other} is not emulated")),
                    }
                }
                op::INPUT_DEVICE => {
                    let p = c.param()?;
                    let subcode = mem.value(&p, 1)?;
                    if subcode != sub::GET_TYPEMODE as i32 {
                        return Err(format!("opINPUT_DEVICE sub-code {subcode} is not emulated"));
                    }
                    let p = c.param()?;
                    let layer = mem.value(&p, 1)?;
                    let p = c.param()?;
                    let no = mem.value(&p, 1)?;
                    // c_input.c: inputs 0..3, outputs 16..19; anything else reads TYPE_NONE
                    let (t, m) = match (layer, no) {
                        (0, 0..=3) => (self.sensors[no as usize].0, self.sensors[no as usize].1),
                        (0, 16..=19) => (self.motors[no as usize - 16].0, 0),
                        _ => (126, 0),
                    };
                    let d = c.param()?;
                    mem.write(&d, &[t])?;
                    let d = c.param()?;
                    mem.write(&d, &[m])?;
                }
                op::INPUT_READSI => {
                    let p = c.param()?;
                    let layer = mem.value(&p, 1)?;
                    let p = c.param()?;
                    let no = mem.value(&p, 1)?;
                    let p = c.param()?;
                    let ty = mem.value(&p, 1)?;
                    let p = c.param()?;
                    let mode = mem.value(&p, 1)?;
                    if ty != 0 || !(-1..8).contains(&mode) {
                        return Err(format!("opINPUT_READSI with type {ty} / mode {mode} is not emulated"));
                    }
                    // c_input.c cInputSetType: a mode other than MODE_KEEP switches the sensor
                    if mode >= 0 && layer == 0 && (0..4).contains(&no) && self.sensors[no as usize].0 < 100 {
                        self.sensors[no as usize].1 = mode as u8;
                    }
                    let v = if layer == 0 && (0..4).contains(&no) && self.sensors[no as usize].0 < 100 { self.sensors[no as usize].2 } else { f32::NAN };
                    let d = c.param()?;
                    mem.write(&d, &v.to_le_bytes())?;
                }
                op::OUTPUT_READ | op::OUTPUT_GET_COUNT => {
                    let p = c.param()?;
                    let layer = mem.value(&p, 1)?;
                    let p = c.param()?;
                    let no = mem.value(&p, 1)?;
                    let (speed, count) = if layer == 0 && (0..4).contains(&no) { (self.motors[no as usize].1, self.motors[no as usize].2) } else { (0, 0) };
                    if opcode == op::OUTPUT_READ {
                        let d = c.param()?;
                        mem.write(&d, &[speed as u8])?;
                    }
                    let d = c.param()?;
                    mem.write(&d, &count.to_le_bytes())?;
                }
                op::UI_BUTTON => {
                    let p = c.param()?;
                    let subcode = mem.value(&p, 1)?;
                    if subcode != sub::PRESSED as i32 {
                        return Err(format!("opUI_BUTTON sub-code {subcode} is not emulated"));
                    }
                    let p = c.param()?;
                    let n = mem.value(&p, 1)?;
                    let d = c.param()?;
                    let held = (1..=6).contains(&n) && self.buttons[n as usize - 1];
                    mem.write(&d, &[u8::from(held)])?;
                }
                op::PROGRAM_INFO => {
                    let p = c.param()?;
                    let subcode = mem.value(&p, 1)?;
                    if subcode != sub::GET_STATUS as i32 {
                        return Err(format!("opPROGRAM_INFO sub-code {subcode} is not emulated"));
                    }
                    let p = c.param()?;
                    let slot = mem.value(&p, 2)?;
                    let d = c.param()?;
                    // OBJSTAT: RUNNING 0x10, STOPPED 0x40
                    let st = if slot == USER_SLOT && self.running.is_some() { 0x10 } else { 0x40 };
                    mem.write(&d, &[st])?;
                }
                op::MEMORY_READ => {
                    let p = c.param()?;
                    let slot = mem.value(&p, 2)?;
                    let p = c.param()?;
                    let obj = mem.value(&p, 2)?;
                    let p = c.param()?;
                    let offset = mem.value(&p, 4)?;
                    let p = c.param()?;
                    let size = mem.value(&p, 4)?;
                    let d = c.param()?;
                    // lms2012.c MemoryRead: only for a program that is not stopped; bytes past
                    // the globals read as 0
                    if slot == USER_SLOT && obj == 0 && self.running.is_some() && offset >= 0 && size >= 0 {
                        let bytes: Vec<u8> = (0..size as usize).map(|i| self.program_memory.get(offset as usize + i).copied().unwrap_or(0)).collect();
                        mem.write(&d, &bytes)?;
                    }
                }
                op::ARRAY => {
                    let p = c.param()?;
                    let subcode = mem.value(&p, 1)? as u8;
                    let p = c.param()?;
                    let slot = mem.value(&p, 2)?;
                    let p = c.param()?;
                    let handle = mem.value(&p, 2)?;
                    // c_memory.c: no such array = FAILBREAK (the direct command fails)
                    let array = if slot == USER_SLOT && self.running.is_some() { self.program_arrays.get(&(handle as u16)) } else { None };
                    let bytes: Option<Vec<u8>> = array.map(|a| a.iter().flat_map(|v| v.to_le_bytes()).collect());
                    match subcode {
                        sub::READ_SIZE => {
                            let d = c.param()?;
                            let Some(bytes) = bytes else { return Err(format!("{REFUSED} opARRAY READ_SIZE: no such array")) };
                            mem.write(&d, &(bytes.len() as i32).to_le_bytes())?;
                        }
                        sub::READ_CONTENT => {
                            let p = c.param()?;
                            let index = mem.value(&p, 4)?;
                            let p = c.param()?;
                            let n = mem.value(&p, 4)?;
                            let d = c.param()?;
                            let Some(bytes) = bytes else { return Err(format!("{REFUSED} opARRAY READ_CONTENT: no such array")) };
                            if index < 0 || n < 0 {
                                return Err("opARRAY READ_CONTENT: negative index".into());
                            }
                            let out: Vec<u8> = (0..n as usize).map(|i| bytes.get(index as usize + i).copied().unwrap_or(0)).collect();
                            mem.write(&d, &out)?;
                        }
                        other => return Err(format!("opARRAY sub-code {other} is not emulated")),
                    }
                }
                op::MEMORY_USAGE => {
                    let total = self.flash_kb as i32;
                    let d = c.param()?;
                    mem.write(&d, &total.to_le_bytes())?;
                    let d = c.param()?;
                    mem.write(&d, &(total - 300).max(0).to_le_bytes())?;
                }
                op::INFO => {
                    let p = c.param()?;
                    let subcode = mem.value(&p, 1)?;
                    let d = c.param()?;
                    match subcode as u8 {
                        sub::GET_VOLUME => mem.write(&d, &[80])?,
                        sub::GET_MINUTES => mem.write(&d, &[30])?,
                        other => return Err(format!("opINFO sub-code {other} is not emulated")),
                    }
                }
                op::COM_GET => {
                    let p = c.param()?;
                    let subcode = mem.value(&p, 1)?;
                    if subcode != sub::GET_BRICKNAME as i32 {
                        return Err(format!("opCOM_GET sub-code {subcode} is not emulated"));
                    }
                    let p = c.param()?;
                    let mut len = mem.value(&p, 1)?;
                    if len == -1 {
                        len = 120;
                    }
                    let d = c.param()?;
                    let name = self.brick_name.clone();
                    mem.write_string(&d, len, &name)?;
                }
                op::SOUND => {
                    let p = c.param()?;
                    let subcode = mem.value(&p, 1)?;
                    match subcode as u8 {
                        sub::SOUND_BREAK => {}
                        sub::TONE => {
                            let p = c.param()?;
                            let volume = mem.value(&p, 1)?;
                            let p = c.param()?;
                            let freq = mem.value(&p, 2)?;
                            let p = c.param()?;
                            let dur = mem.value(&p, 2)?;
                            self.last_tone = Some(Tone {
                                volume: volume.clamp(0, 100) as u8,
                                frequency_hz: freq as u16,
                                duration_ms: dur as u16,
                            });
                        }
                        other => return Err(format!("opSOUND sub-code {other} is not emulated")),
                    }
                }
                other => return Err(format!("opcode 0x{other:02X} is not emulated")),
            }
        }
        Ok(())
    }

    /// c_memory.c `LOAD_IMAGE`: never fails the command.
    fn load_image(
        &mut self,
        slot: i32,
        name: &str,
        size_dst: &Param,
        ip_dst: &Param,
        mem: &mut Mem,
    ) -> Result<(), String> {
        let slot_stopped = slot != USER_SLOT || self.running.is_none();
        if !slot_stopped || !super::firmware_filename_ok(name) {
            return Ok(()); // parameters skipped, globals untouched
        }
        // Default folder "ui/" and extension ".rbf" when missing.
        let (dir, file) = match name.rfind('/') {
            Some(i) => (name[..=i].to_string(), &name[i + 1..]),
            None => ("ui/".to_string(), name),
        };
        let file = if file.contains('.') {
            file.to_string()
        } else {
            format!("{file}.rbf")
        };
        let abs = resolve(&format!("{dir}{file}"));
        let (size, ip) = match self.fs.read(&abs) {
            Some(data) if !data.is_empty() => {
                let ip = self.next_image;
                self.next_image += 0x1_0000;
                self.images.insert(ip, abs);
                (data.len() as i32, ip)
            }
            _ => (0, 0),
        };
        mem.write(size_dst, &size.to_le_bytes())?;
        mem.write(ip_dst, &ip.to_le_bytes())?;
        Ok(())
    }
}
