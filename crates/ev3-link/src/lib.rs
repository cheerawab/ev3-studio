//! # ev3-link
//!
//! Talk to a LEGO MINDSTORMS EV3 brick: put compiled `.rbf` programs on it, list and
//! delete files, start/stop programs, read battery / firmware version / brick name.
//!
//! Layers (bottom to top):
//! - [`protocol`]: packet layout of system commands, direct commands and their replies;
//! - [`bytecode`]: the few byte-code parameter encodings direct commands need;
//! - [`direct`]: ready-made direct commands (run, stop, battery, ...);
//! - [`transport`]: the [`Transport`] trait and USB (feature `usb`), WiFi and
//!   Bluetooth/serial implementations;
//! - [`Brick`]: high-level API on any transport;
//! - [`mock`]: an in-process brick that answers like the firmware, for tests and
//!   `--mock` modes;
//! - [`names`]: name validation and [`save_to_sd_folder`].
//!
//! Sources: LEGO "EV3 Communication Developer Kit" and the lms2012 firmware source
//! (numbers re-expressed, nothing vendored). See the crate README for what has and has
//! not been verified on real hardware.
//!
//! ```
//! use ev3_link::{Brick, mock::MockTransport};
//! let mut brick = Brick::new(MockTransport::default());
//! let rbf = b"LEGO\x00\x00\x00\x00 compiled program";
//! let path = brick.upload_program("Demo", "hello", rbf).unwrap();
//! assert_eq!(path, "../prjs/Demo/hello.rbf");
//! brick.run_program(&path).unwrap();
//! brick.stop_program().unwrap();
//! ```

#![warn(missing_docs)]

pub mod brick;
pub mod bytecode;
pub mod direct;
pub mod error;
pub mod files;
mod md5;
pub mod mock;
pub mod names;
pub mod protocol;
pub mod transport;

pub use brick::Brick;
pub use direct::{Battery, MotorReading, PortsSnapshot, SensorReading};
pub use error::{LinkError, Result};
pub use files::FileEntry;
pub use names::{save_to_sd_folder, validate_name, NameError};
pub use protocol::{DirectCommand, DirectReply, SystemCommand, SystemReply, SystemStatus};
pub use transport::serial::SerialTransport;
#[cfg(feature = "usb")]
pub use transport::usb::{list_usb_bricks, UsbBrickInfo, UsbTransport};
pub use transport::wifi::{discover_wifi_bricks, DiscoveredBrick, WifiBeacon, WifiTransport};
pub use transport::Transport;
