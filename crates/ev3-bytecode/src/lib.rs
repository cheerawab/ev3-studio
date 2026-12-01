//! lms2012 bytecode for the LEGO MINDSTORMS EV3 brick.
//!
//! * [`opcodes`] – opcode / sub-code / enum tables (re-expressed from the firmware headers)
//! * [`encode`] – parameter encoding and a [`encode::Code`] builder with labels
//! * [`image`] – `.rbf` image writer and header parser
//! * [`disasm`] – operand decoder and disassembler
//! * [`lms`] – `.lms` assembler compatible with LEGO's `assembler.jar` (golden tests)

pub mod disasm;
pub mod encode;
pub mod image;
pub mod lms;
pub mod opcodes;
mod optable;

pub use encode::{Code, Label, Operand, StrPrefix};
pub use image::{Image, Object, ObjectKind};
pub use opcodes::{op, sub};
