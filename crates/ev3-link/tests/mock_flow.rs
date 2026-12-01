//! End-to-end tests of the high-level `Brick` API against the in-process mock brick.

use std::time::Duration;

use ev3_link::direct;
use ev3_link::mock::{MockBrick, MockTransport};
use ev3_link::protocol::{sys, SystemCommand, SystemStatus, MAX_PACKET_SIZE};
use ev3_link::{save_to_sd_folder, Brick, LinkError, NameError, Transport};

fn rbf(len: usize) -> Vec<u8> {
    let mut v = b"LEGO".to_vec();
    v.extend((4..len).map(|i| (i * 7 % 251) as u8));
    v
}

fn brick() -> Brick<MockTransport> {
    Brick::new(MockTransport::default())
}

fn assert_clean(b: &Brick<MockTransport>) {
    let mock = b.transport().brick();
    assert!(
        mock.violations().is_empty(),
        "violations: {:?}",
        mock.violations()
    );
    assert_eq!(mock.open_handles(), 0, "leaked handles");
}

#[test]
fn upload_list_run_stop() {
    let mut b = brick();
    let program = rbf(5 * 1024);
    let path = b.upload_program("Demo", "hello", &program).unwrap();
    assert_eq!(path, "../prjs/Demo/hello.rbf");

    let mock = b.transport().brick();
    assert_eq!(mock.file("../prjs/Demo/hello.rbf").unwrap(), &program[..]);
    assert_eq!(
        mock.file("/home/root/lms2012/prjs/Demo/hello.rbf").unwrap(),
        &program[..]
    );
    // Every packet fits one firmware buffer / HID report; 5120 bytes -> 6 CONTINUE_DOWNLOADs.
    assert!(mock.packets().iter().all(|p| p.len() <= MAX_PACKET_SIZE));
    let continues: Vec<usize> = mock
        .packets()
        .iter()
        .filter(|p| p[5] == sys::CONTINUE_DOWNLOAD)
        .map(|p| p.len() - 7)
        .collect();
    assert_eq!(continues, vec![1017, 1017, 1017, 1017, 1017, 35]);

    let entries = b.list_files("../prjs/Demo").unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].name, "hello.rbf");
    assert_eq!(entries[0].size, 5120);
    assert!(!entries[0].is_dir);
    assert_eq!(entries[0].md5.as_ref().unwrap().len(), 32);

    let top = b.list_files("../prjs/").unwrap();
    assert!(top.iter().any(|e| e.name == "Demo" && e.is_dir));

    b.run_program(&path).unwrap();
    let mock = b.transport().brick();
    assert_eq!(
        mock.running_program(),
        Some("/home/root/lms2012/prjs/Demo/hello.rbf")
    );
    assert_eq!(
        mock.last_started_program(),
        Some("/home/root/lms2012/prjs/Demo/hello.rbf")
    );

    // The user slot is busy: LOAD_IMAGE skips silently, run_program reports it.
    assert!(matches!(
        b.run_program(&path),
        Err(LinkError::ProgramNotLoaded { .. })
    ));

    b.stop_program().unwrap();
    let mock = b.transport().brick();
    assert_eq!(mock.running_program(), None);
    assert_eq!(
        mock.last_started_program(),
        Some("/home/root/lms2012/prjs/Demo/hello.rbf")
    );
    assert_eq!(mock.started_programs().len(), 1);
    assert_clean(&b);
}

#[test]
fn listing_md5_matches_firmware_format() {
    let mut b = brick();
    b.transport_mut()
        .brick_mut()
        .put_file("../prjs/P/abc.rbf", b"abc");
    let e = b.list_files("../prjs/P/").unwrap();
    assert_eq!(
        e[0].md5.as_deref(),
        Some("900150983CD24FB0D6963F7D28E17F72")
    );
    assert_eq!(e[0].size, 3);
    assert_clean(&b);
}

#[test]
fn info_commands() {
    let mut b = brick();
    b.transport_mut().brick_mut().set_battery(7.25, 63);
    let bat = b.battery().unwrap();
    assert_eq!(bat.voltage, 7.25);
    assert_eq!(bat.level_percent, 63);
    assert_eq!(b.firmware_version().unwrap(), "V1.10E");
    b.transport_mut().brick_mut().set_brick_name("Robo");
    assert_eq!(b.brick_name().unwrap(), "Robo");
    b.play_tone(2, 1000, 200).unwrap();
    let tone = b.transport().brick().last_tone().unwrap();
    assert_eq!(
        (tone.volume, tone.frequency_hz, tone.duration_ms),
        (2, 1000, 200)
    );
    assert_clean(&b);
}

#[test]
fn second_upload_into_existing_project_folder() {
    let mut b = brick();
    b.upload_program("Demo", "one", &rbf(100)).unwrap();
    b.upload_program("Demo", "two", &rbf(200)).unwrap();
    // Overwrite keeps working too.
    b.upload_program("Demo", "two", &rbf(50)).unwrap();
    let mut names: Vec<_> = b
        .list_files("../prjs/Demo")
        .unwrap()
        .into_iter()
        .map(|e| e.name)
        .collect();
    names.sort();
    assert_eq!(names, vec!["one.rbf", "two.rbf"]);
    assert_eq!(
        b.transport()
            .brick()
            .file("../prjs/Demo/two.rbf")
            .unwrap()
            .len(),
        50
    );
    // CREATE_DIR on an existing folder is NO_PERMISSION on the firmware.
    let err = b.create_dir("../prjs/Demo").unwrap_err();
    assert!(matches!(
        err,
        LinkError::System {
            status: SystemStatus::NoPermission,
            ..
        }
    ));
    assert_clean(&b);
}

#[test]
fn small_packets_and_long_listing() {
    let mut t = MockTransport::default();
    t.set_max_packet_size(64);
    let mut b = Brick::new(t);
    let program = rbf(3000);
    b.upload_program("Tiny", "prog", &program).unwrap();
    assert_eq!(
        b.transport().brick().file("../prjs/Tiny/prog.rbf").unwrap(),
        &program[..]
    );
    assert!(b
        .transport()
        .brick()
        .packets()
        .iter()
        .all(|p| p.len() <= 64));

    // Listing longer than one reply -> CONTINUE_LIST_FILES.
    let mut b = brick();
    for i in 0..40 {
        b.transport_mut()
            .brick_mut()
            .put_file(&format!("../prjs/Many/file_number_{i:02}.rbf"), b"x");
    }
    let entries = b.list_files("../prjs/Many").unwrap();
    assert_eq!(entries.len(), 40);
    let continues = b
        .transport()
        .brick()
        .packets()
        .iter()
        .filter(|p| p[5] == sys::CONTINUE_LIST_FILES)
        .count();
    assert!(
        continues >= 2,
        "expected CONTINUE_LIST_FILES, got {continues}"
    );
    assert_clean(&b);
}

#[test]
fn read_file_round_trip() {
    let mut b = brick();
    let data = rbf(4321);
    b.download_file("../prjs/X/data.rbf", &data, |_, _| {})
        .unwrap();
    assert_eq!(b.read_file("../prjs/X/data.rbf").unwrap(), data);
    b.download_file("../prjs/X/empty.rtf", &[], |_, _| {})
        .unwrap();
    assert_eq!(
        b.read_file("../prjs/X/empty.rtf").unwrap(),
        Vec::<u8>::new()
    );
    assert_clean(&b);
}

#[test]
fn progress_is_reported() {
    let mut b = brick();
    let mut seen = Vec::new();
    b.upload_program_with_progress("Demo", "p", &rbf(2500), |s, t| seen.push((s, t)))
        .unwrap();
    assert_eq!(seen.first(), Some(&(0, 2500)));
    assert_eq!(seen.last(), Some(&(2500, 2500)));
}

#[test]
fn error_paths() {
    let mut b = brick();
    // CONTINUE_DOWNLOAD with a handle nobody opened.
    let r = b
        .system(&SystemCommand::ContinueDownload {
            handle: 7,
            data: vec![1, 2, 3],
        })
        .unwrap();
    assert!(r.error);
    assert_eq!(r.status, SystemStatus::UnknownHandle);
    assert!(matches!(
        r.ensure(&[SystemStatus::Success]),
        Err(LinkError::System {
            command: 0x93,
            status: SystemStatus::UnknownHandle
        })
    ));
    // CLOSE_FILEHANDLE of an unknown handle.
    let r = b
        .system(&SystemCommand::CloseFileHandle { handle: 5 })
        .unwrap();
    assert_eq!((r.error, r.status), (true, SystemStatus::UnknownHandle));
    // Delete a missing file: firmware answers NO_PERMISSION.
    let err = b.delete_file("../prjs/Nope/x.rbf").unwrap_err();
    assert!(matches!(
        err,
        LinkError::System {
            command: 0x9C,
            status: SystemStatus::NoPermission
        }
    ));
    // List a missing folder.
    let err = b.list_files("../prjs/Nope").unwrap_err();
    assert!(matches!(
        err,
        LinkError::System {
            status: SystemStatus::UnknownError,
            ..
        }
    ));
    // Read a missing file.
    let err = b.read_file("../prjs/Nope/x.rbf").unwrap_err();
    assert!(matches!(
        err,
        LinkError::System {
            status: SystemStatus::UnknownHandle,
            ..
        }
    ));
    // Run a missing program: LOAD_IMAGE gives size 0, the direct reply itself is OK.
    let err = b.run_program("../prjs/Nope/x.rbf").unwrap_err();
    assert!(matches!(err, LinkError::ProgramNotLoaded { .. }));
    // Delete an existing file, then the empty folder.
    b.upload_program("Del", "p", &rbf(10)).unwrap();
    b.delete_file("../prjs/Del/p.rbf").unwrap();
    b.delete_file("../prjs/Del").unwrap();
    assert!(!b.transport().brick().is_dir("../prjs/Del"));
    assert_clean(&b);
}

#[test]
fn not_enough_space() {
    let mut b = brick();
    b.transport_mut().brick_mut().set_flash_capacity_kb(310);
    let err = b.upload_program("Big", "p", &rbf(20 * 1024)).unwrap_err();
    assert!(matches!(
        err,
        LinkError::System {
            status: SystemStatus::SizeError,
            ..
        }
    ));
    assert_clean(&b);
}

#[test]
fn names_are_validated_before_sending() {
    let mut b = brick();
    let err = b.upload_program("../evil", "p", &rbf(10)).unwrap_err();
    assert!(matches!(
        err,
        LinkError::InvalidName(NameError::InvalidChar('.'))
    ));
    let err = b.upload_program("Demo", "機器人", &rbf(10)).unwrap_err();
    assert!(matches!(
        err,
        LinkError::InvalidName(NameError::InvalidChar(_))
    ));
    let err = b.upload_program("SD_Card", "p", &rbf(10)).unwrap_err();
    assert!(matches!(
        err,
        LinkError::InvalidName(NameError::Reserved(_))
    ));
    let err = b.upload_program("Demo", "p", b"not an rbf").unwrap_err();
    assert!(matches!(err, LinkError::Protocol(_)));
    assert!(
        b.transport().brick().packets().is_empty(),
        "nothing may be sent"
    );
}

#[test]
fn raw_devkit_run_sequence_sees_stale_globals() {
    // Why Brick::run_program zeroes the globals first: the firmware's reply buffer keeps
    // old values and LOAD_IMAGE does not write it when the user slot is busy.
    let mut b = brick();
    let path = b.upload_program("Demo", "hello", &rbf(64)).unwrap();
    b.run_program(&path).unwrap();
    let raw = b.direct(&direct::run_program(&path).unwrap()).unwrap();
    assert!(!raw.error);
    assert_eq!(
        direct::parse_run_result(&raw.globals).unwrap(),
        64,
        "stale size from the first run"
    );
    let checked = b
        .direct(&direct::run_program_checked(&path).unwrap())
        .unwrap();
    assert_eq!(direct::parse_run_result(&checked.globals).unwrap(), 0);
    assert_eq!(b.transport().brick().started_programs().len(), 1);
}

#[test]
fn no_reply_commands_produce_no_reply() {
    let mut b = brick();
    let path = b.upload_program("Demo", "hello", &rbf(64)).unwrap();
    b.run_program(&path).unwrap();
    b.direct_no_reply(&direct::stop_program()).unwrap();
    assert_eq!(b.transport().brick().running_program(), None);
    assert!(matches!(
        b.transport_mut().receive(Duration::from_millis(1)),
        Err(LinkError::Timeout)
    ));
}

#[test]
fn mock_brick_is_usable_without_transport() {
    let mut m = MockBrick::new();
    let p = SystemCommand::CreateDir {
        path: "../prjs/A".into(),
    }
    .encode(42, true)
    .unwrap();
    let reply = m.handle_packet(&p).unwrap();
    assert_eq!(reply, vec![0x05, 0x00, 42, 0x00, 0x03, 0x9B, 0x00]);
    assert!(m.is_dir("../prjs/A"));
    assert_eq!(m.entries("../prjs/A").unwrap(), vec![]);
}

#[test]
fn sd_card_folder_save() {
    let root = std::env::temp_dir().join(format!(
        "ev3-link-sd-test-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&root).unwrap();
    let data = rbf(123);
    let written = save_to_sd_folder(&root, "Robot", "Main", &data).unwrap();
    assert_eq!(written, root.join("Robot").join("Main.rbf"));
    assert_eq!(std::fs::read(&written).unwrap(), data);
    // Saving again into the existing project folder works.
    save_to_sd_folder(&root, "Robot", "Other", &data).unwrap();
    // Nothing at the root of the chosen folder except the project folder.
    let top: Vec<_> = std::fs::read_dir(&root)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(top, vec![std::ffi::OsString::from("Robot")]);
    // Bad names and a missing target folder are rejected.
    assert!(save_to_sd_folder(&root, "a/b", "Main", &data).is_err());
    assert!(save_to_sd_folder(&root, "Robot", "", &data).is_err());
    assert!(save_to_sd_folder(&root.join("missing"), "Robot", "Main", &data).is_err());
    std::fs::remove_dir_all(&root).unwrap();
}
