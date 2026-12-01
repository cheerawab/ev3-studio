//! Byte-for-byte checks against the hex examples printed in LEGO's
//! "EV3 Communication Developer Kit" (CDK, page numbers of the PDF) and in the firmware
//! header `lms2012/c_com/c_com.h`. In the printed patterns `x` marks bytes the document
//! leaves open (message counter, sizes, handles); every other nibble must match.

use ev3_link::bytecode::{op, sub, Bytecode};
use ev3_link::direct;
use ev3_link::mock::MockBrick;
use ev3_link::protocol::{DirectCommand, DirectReply, SystemCommand, SystemReply, SystemStatus};

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02X}")).collect()
}

/// Whole packet must match `pattern` (`x` = any nibble).
fn assert_pattern(actual: &[u8], pattern: &str) {
    let h = hex(actual);
    assert_eq!(
        h.len(),
        pattern.len(),
        "length differs:\n got {h}\nwant {pattern}"
    );
    for (i, (a, p)) in h.chars().zip(pattern.chars()).enumerate() {
        assert!(
            p == 'x' || a == p,
            "nibble {i} differs:\n got {h}\nwant {pattern}"
        );
    }
}

/// Packet must start with `pattern` (for patterns the document ends with "...").
fn assert_prefix(actual: &[u8], pattern: &str) {
    let h = hex(actual);
    assert!(
        h.len() >= pattern.len(),
        "too short:\n got {h}\nwant {pattern}..."
    );
    assert_pattern(&actual[..pattern.len() / 2], pattern);
}

/// Bytes of a printed reply, with `x` read as 0.
fn bytes_of(pattern: &str) -> Vec<u8> {
    let p = pattern.replace('x', "0");
    (0..p.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&p[i..i + 2], 16).unwrap())
        .collect()
}

fn ascii_hex(s: &str) -> String {
    hex(s.as_bytes())
}

// ------------------------------------------------------------------ direct commands

/// CDK §4.2.1 p.26 "Start program Demo on EV3 brick" (counter printed as 0000).
#[test]
fn cdk_4_2_1_start_program_demo() {
    let cmd = direct::run_program("../prjs/BrkProg_SAVE/Demo.rpf").unwrap();
    assert_pattern(
        &cmd.encode(0, false).unwrap(),
        "30000000800800C008820100842E2E2F70726A732F42726B50726F675F534156452F44656D6F2E72706600\
         60640301606400",
    );
}

/// CDK §4.2.2 p.27 "Start motor B & C forward at power 50 for 3 rotation and braking".
#[test]
fn cdk_4_2_2_motor_step_speed() {
    let mut b = Bytecode::new();
    b.op(op::OUTPUT_STEP_SPEED)
        .lc0(0)
        .lc0(0x06)
        .lc1(50)
        .lc0(0)
        .lc2(900)
        .lc2(180)
        .lc0(1);
    let cmd = DirectCommand::new(0, 0, b.into_bytes());
    assert_pattern(
        &cmd.encode(0x1234, false).unwrap(),
        "1200xxxx800000AE000681320082840382B40001",
    );
}

fn input_device_ready_si(port: i8, mode: i8) -> DirectCommand {
    let mut b = Bytecode::new();
    b.op(op::INPUT_DEVICE)
        .lc0(sub::READY_SI as i8)
        .lc0(0)
        .lc0(port)
        .lc0(0)
        .lc0(mode)
        .lc0(1)
        .gv0(0);
    DirectCommand::new(4, 0, b.into_bytes())
}

/// CDK §4.2.3 p.28 "Read light sensor value on sensor port 3".
#[test]
fn cdk_4_2_3_read_light_sensor_port_3() {
    let cmd = input_device_ready_si(2, 0);
    assert_pattern(
        &cmd.encode(7, true).unwrap(),
        "0D00xxxx000400991D000200000160",
    );
}

/// CDK §4.2.4 p.29 "Read the light sensor connected to port 1 as COLOR".
#[test]
fn cdk_4_2_4_read_color_port_1() {
    let cmd = input_device_ready_si(0, 2);
    assert_pattern(
        &cmd.encode(7, true).unwrap(),
        "0D00xxxx000400991D000000020160",
    );
}

/// CDK §4.2.5 p.30 "Play a 1Kz tone at level 2 for 1 sec."
#[test]
fn cdk_4_2_5_play_tone() {
    let cmd = direct::play_tone(2, 1000, 1000);
    assert_pattern(
        &cmd.encode(0xBEEF, false).unwrap(),
        "0F00xxxx8000009401810282E80382E803",
    );
}

/// CDK §4.2.6 p.31 "Show a picture in the display" (counter printed as 0000).
#[test]
fn cdk_4_2_6_show_picture() {
    let mut b = Bytecode::new();
    b.op(op::UI_DRAW)
        .lc0(sub::FILLWINDOW as i8)
        .lc0(0)
        .lc2(0)
        .lc2(0);
    b.op(op::UI_DRAW)
        .lc0(sub::BMPFILE as i8)
        .lc0(1)
        .lc2(0)
        .lc2(50);
    b.lcs("ui/mindstorms.rgf").unwrap();
    b.op(op::UI_DRAW).lc0(sub::UPDATE as i8);
    let cmd = DirectCommand::new(0, 0, b.into_bytes());
    assert_pattern(
        &cmd.encode(0, false).unwrap(),
        "2C000000800000841300820000820000841C018200008232008475692F6D696E6473746F726D7\
         32E726766008400",
    );
}

/// c_com.h "opPROGRAM_STOP Example".
#[test]
fn c_com_h_program_stop() {
    assert_pattern(
        &direct::stop_program().encode(3, false).unwrap(),
        "0700xxxx8000000201",
    );
}

/// c_com.h "Case 1": opMOVE32_32 LC4(1) GV0(0), and the reply the brick sends.
#[test]
fn c_com_h_test_case_1_move32_and_reply() {
    let mut b = Bytecode::new();
    b.op(op::MOVE32_32).lc4(1).gv0(0);
    let cmd = DirectCommand::new(4, 0, b.into_bytes());
    let packet = cmd.encode(0x0102, true).unwrap();
    assert_pattern(&packet, "0C00xxxx0004003A830100000060");
    let reply = MockBrick::new().handle_packet(&packet).unwrap();
    assert_pattern(&reply, "0700xxxx0201000000");
    assert_eq!(DirectReply::decode(&reply).unwrap().counter, 0x0102);
}

/// c_com.h "opINPUT_READ Example" (header with 1 global byte).
#[test]
fn c_com_h_input_read() {
    let mut b = Bytecode::new();
    b.op(0x9A).lc0(0).lc0(0).lc0(0).lc0(0).gv0(0);
    let cmd = DirectCommand::new(1, 0, b.into_bytes());
    assert_pattern(&cmd.encode(0, true).unwrap(), "0B00xxxx0001009A0000000060");
}

// ------------------------------------------------------------------ system commands

/// CDK §3.3.1 p.9 BEGIN_DOWNLOAD of "../apps/tst/tst.rbf" and its reply.
#[test]
fn cdk_3_3_1_begin_download() {
    let cmd = SystemCommand::BeginDownload {
        size: 0x0000_0123,
        path: "../apps/tst/tst.rbf".into(),
        data: vec![],
    };
    let p = cmd.encode(9, true).unwrap();
    assert_pattern(
        &p,
        "1C00xxxx0192xxxxxxxx2E2E2F617070732F7473742F7473742E72626600",
    );
    assert_eq!(
        &p[6..10],
        &[0x23, 0x01, 0x00, 0x00],
        "file length, little endian"
    );

    let r = SystemReply::decode(&bytes_of("0600xxxx03920000")).unwrap();
    assert_eq!(
        (r.error, r.command, r.status),
        (false, 0x92, SystemStatus::Success)
    );
    assert_eq!(r.handle().unwrap(), 0);
}

/// CDK §3.3.1 p.10 CONTINUE_DOWNLOAD (the document uses type 0x81, no reply).
#[test]
fn cdk_3_3_1_continue_download() {
    let cmd = SystemCommand::ContinueDownload {
        handle: 0,
        data: b"payload".to_vec(),
    };
    let p = cmd.encode(10, false).unwrap();
    assert_prefix(&p, "xxxxxxxx819300");
    assert_eq!(&p[7..], b"payload");
    assert_eq!(u16::from_le_bytes([p[0], p[1]]) as usize, p.len() - 2);

    let r = SystemReply::decode(&bytes_of("0600xxxx03930000")).unwrap();
    assert_eq!(
        (r.command, r.status, r.handle().unwrap()),
        (0x93, SystemStatus::Success, 0)
    );
}

/// CDK §3.3.2 p.11-12 BEGIN_UPLOAD / CONTINUE_UPLOAD.
#[test]
fn cdk_3_3_2_upload() {
    let begin = SystemCommand::BeginUpload {
        max_bytes: 0x0100,
        path: "../prjs/a.rbf".into(),
    };
    let p = begin.encode(1, true).unwrap();
    assert_pattern(
        &p,
        &format!("xxxxxxxx0194{}{}00", "0001", ascii_hex("../prjs/a.rbf")),
    );
    let cont = SystemCommand::ContinueUpload {
        handle: 0,
        max_bytes: 0x0200,
    };
    assert_pattern(&cont.encode(2, true).unwrap(), "0700xxxx019500xxxx");
}

/// CDK §3.3.4 p.15-16 LIST_FILES / CONTINUE_LIST_FILES.
#[test]
fn cdk_3_3_4_list_files() {
    let list = SystemCommand::ListFiles {
        max_bytes: 1012,
        path: "../prjs/".into(),
    };
    let p = list.encode(1, true).unwrap();
    assert_pattern(&p, &format!("xxxxxxxx0199F403{}00", ascii_hex("../prjs/")));
    let cont = SystemCommand::ContinueListFiles {
        handle: 1,
        max_bytes: 1016,
    };
    assert_pattern(&cont.encode(2, true).unwrap(), "0700xxxx019Axxxxxx");
}

/// CDK §3.3.5 p.17 CLOSE_FILEHANDLE. The document appends a hash the firmware ignores
/// ("hash is not working", c_com.h); we send only the handle.
#[test]
fn cdk_3_3_5_close_handle() {
    let p = SystemCommand::CloseFileHandle { handle: 0 }
        .encode(4, true)
        .unwrap();
    assert_prefix(&p, "xxxxxxxx019800");
    assert_eq!(p.len(), 7);
    // Reply as printed (5 bytes after size) and as c_com.c sends it (+ handle byte).
    let doc = SystemReply::decode(&bytes_of("0500xxxx039800")).unwrap();
    assert_eq!((doc.command, doc.status), (0x98, SystemStatus::Success));
    let fw = SystemReply::decode(&bytes_of("0600xxxx03980003")).unwrap();
    assert_eq!(fw.handle().unwrap(), 3);
}

/// CDK §3.3.6 p.18 CREATE_DIR and §3.3.7 p.19 DELETE_FILE.
#[test]
fn cdk_3_3_6_and_3_3_7_create_and_delete() {
    let mk = SystemCommand::CreateDir {
        path: "../prjs/Demo".into(),
    }
    .encode(5, true)
    .unwrap();
    assert_pattern(&mk, &format!("xxxxxxxx019B{}00", ascii_hex("../prjs/Demo")));
    let rm = SystemCommand::DeleteFile {
        path: "../prjs/Demo/a.rbf".into(),
    }
    .encode(6, true)
    .unwrap();
    assert_pattern(
        &rm,
        &format!("xxxxxxxx019C{}00", ascii_hex("../prjs/Demo/a.rbf")),
    );
    let r = SystemReply::decode(&bytes_of("0500xxxx039B05")).unwrap();
    assert_eq!(r.status, SystemStatus::NoPermission);
}
