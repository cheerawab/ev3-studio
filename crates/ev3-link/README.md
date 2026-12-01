# ev3-link

Talks to a LEGO MINDSTORMS EV3 brick: put `.rbf` programs on it, list/delete files,
start/stop programs, read battery / firmware version / brick name. No other workspace
crate is used. Specs: LEGO *EV3 Communication Developer Kit* (CDK) and the lms2012
firmware source (`c_com.c/h`, `c_wifi.c`, `c_memory.c`, `lms2012.c`, `bytecodes.h`);
only small facts (numbers, formats) are re-expressed here.

## Implemented

| Module | Content |
|---|---|
| `protocol` | Packet framing, message counter, system commands (BEGIN/CONTINUE_DOWNLOAD, BEGIN/CONTINUE_UPLOAD, CLOSE_FILEHANDLE, LIST_FILES, CONTINUE_LIST_FILES, CREATE_DIR, DELETE_FILE, raw `Other`), system replies + status codes, direct commands (global/local header), direct replies, download chunking (≤ 1024-byte packets) |
| `bytecode` | LC0/LC1/LC2/LC4/LCS, GV0/GV1/GV2, LV0/LV1 encoder + decoder; opcode numbers used here |
| `direct` | `run_program` (CDK §4.2.1 sequence), `run_program_checked`, `stop_program`, `battery`, `firmware_version`, `brick_name`, `play_tone` + reply parsers |
| `transport` | `Transport` trait; `usb` (feature `usb`, hidapi, 0x0694:0x0005, 1024-byte reports, report ID 0x00 prefix on write); `wifi` (beacon listener on UDP 3015, UDP reply byte, TCP 5555, handshake); `serial` (Bluetooth SPP device path or any byte stream, reader thread for timeouts) |
| `Brick<T>` | `upload_program`, `download_file`, `read_file`, `list_files`, `delete_file`, `create_dir`, `run_program`, `stop_program`, `battery`, `firmware_version`, `brick_name`, `play_tone`, raw `system`/`direct` |
| `names` | name rules (1-31 chars of `A-Z a-z 0-9 space - _`, no reserved folders, brick path ≤ 59 bytes), `save_to_sd_folder` |
| `mock` | `MockBrick` (firmware-like system/direct command handling, in-memory `/home/root/lms2012`), `MockTransport` |

Discovery (`list_usb_bricks`, `discover_wifi_bricks`) only runs when called.

## Tested by unit tests (`cargo test -p ev3-link`)

- Byte-for-byte CDK examples: §4.2.1–§4.2.6 direct commands; §3.3.1/3.3.2/3.3.4–3.3.7
  system commands and replies (wildcards where the CDK prints `xxxx`); c_com.h examples
  (PROGRAM_STOP, INPUT_READ, test case 1 MOVE32_32 incl. the reply).
- Round trips of every system command, header packing, limits, MD5 (RFC 1321 vectors),
  listing parser, beacon parser, handshake text, HID report split/reassembly, serial
  framing and pending-read-after-timeout, stale-reply skipping in `Brick`.
- Full flows against `MockBrick`: 5 KB upload in 6 chunks, list, run, stop, re-run while
  busy, info commands, long listings (CONTINUE_LIST_FILES), small-packet chunking,
  read-back, error statuses, out-of-space, name rejection, SD-folder save in a temp dir.

The mock follows the firmware source, but it is our reading of that source, not the brick.

## UNTESTED on real hardware / real software

- **USB HID**: report-ID handling and padding per OS (macOS / Windows / Linux), replies
  spanning several reports, timing. `cargo check --features usb` builds on macOS.
- **WiFi**: discovery, the one-byte UDP answer, TCP connect timing, and our handshake
  text `GET /target?sn=<serial> VMTP1.0\r\nProtocol: EV3\r\n\r\n`. The firmware only
  searches the first ≤100 bytes for `ET /target?sn=` and answers `Accept:EV340\r\n\r\n`.
  Binding UDP 3015 fails while LEGO's software holds the port.
- **Bluetooth/serial**: opening `/dev/cu.*` or `\\.\COMx`, `stty raw -echo` on Unix,
  Windows synchronous-I/O behaviour after a timeout.
- That an uploaded `../prjs/<project>/<program>.rbf` shows in the brick menu and runs;
  real LIST_FILES ordering; real battery/version values; transfer speed.

## Deviations from the CDK (deliberate)

- Packets never exceed 1024 bytes (firmware buffer/HID report); the CDK allows 65534.
- CONTINUE_DOWNLOAD and all `Brick` commands ask for a reply (CDK examples use 0x81/0x80).
- CLOSE_FILEHANDLE sends no hash (firmware ignores it); the firmware's reply carries an
  extra handle byte; both reply forms decode.
- CREATE_DIR on an existing folder and DELETE_FILE on a missing file return
  NO_PERMISSION in the firmware (not FILE_EXITS); `upload_program` ignores both
  NO_PERMISSION and FILE_EXITS from CREATE_DIR.
- CDK §4.2.1 text says `LC2(USER_SLOT)` is "single byte" — we follow the printed hex
  (`82 01 00`).
- `Brick::run_program` uses `run_program_checked`: two `opMOVE32_32 LC0(0)` zero the
  reply globals first, because LOAD_IMAGE never fails the command and the reply buffer
  keeps old values; image size 0 → `LinkError::ProgramNotLoaded`.
- System-command paths are limited to 59 bytes (c_com.c copies them into 60-byte
  buffers); names exclude non-ASCII (the firmware charset check rejects it).
