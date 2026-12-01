//! Opcode / sub-code tables (data generated into `optable.rs`).

pub use crate::optable::{op, sub, BYTECODE_VERSION, ENUM_CONSTS, OPCODES, SUBCODES, VM_DEFINES, VM_STR_DEFINES};

/// Parameter kinds as in the firmware tables (`PAR8`, `PAR16`, ..., `PARNO`, `PARVALUES`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Par {
    P8,
    P16,
    P32,
    PF,
    PS,
    PV,
    /// Number of following parameters (the value of this parameter).
    PNo,
    /// Label number (old style).
    PLab,
    /// Previous parameter defines number of values to follow (of the next listed kind).
    PValues,
    /// Unused slot inside a template.
    PNone,
}

#[derive(Debug)]
pub struct OpDef {
    pub code: u8,
    pub name: &'static str,
    /// Parameters before the sub-code table (for sub-code ops this is the sub code itself).
    pub pars: &'static [Par],
    /// Sub-parameter table number when the first parameter is a sub code.
    pub subp: Option<u8>,
}

#[derive(Debug)]
pub struct SubDef {
    pub subp: u8,
    pub code: u8,
    pub name: &'static str,
    pub pars: &'static [Par],
}

pub fn op_def(code: u8) -> Option<&'static OpDef> {
    OPCODES.iter().find(|o| o.code == code)
}

pub fn op_by_name(name: &str) -> Option<&'static OpDef> {
    OPCODES.iter().find(|o| o.name == name)
}

pub fn sub_def(subp: u8, code: u8) -> Option<&'static SubDef> {
    SUBCODES.iter().find(|s| s.subp == subp && s.code == code)
}

pub fn sub_by_name(subp: u8, name: &str) -> Option<&'static SubDef> {
    SUBCODES.iter().find(|s| s.subp == subp && s.name == name)
}

/// Value of an enum constant from the bytecode headers (e.g. `TEXT`, `FG_COLOR`, `RIGHT_BUTTON`).
pub fn enum_value(name: &str) -> Option<i32> {
    ENUM_CONSTS.iter().find(|e| e.0 == name).map(|e| e.1).or_else(|| VM_DEFINES.iter().find(|e| e.0 == name).map(|e| e.1))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn known_values() {
        assert_eq!(op::UI_DRAW, 0x84);
        assert_eq!(op::OBJECT_END, 0x0A);
        assert_eq!(op::JR, 0x40);
        assert_eq!(sub::ui_draw::UPDATE, 0);
        assert_eq!(sub::ui_draw::TEXT, 5);
        assert_eq!(op_def(0x84).unwrap().subp, Some(2));
        assert_eq!(sub_by_name(2, "FILLRECT").unwrap().code, 9);
        assert_eq!(enum_value("FG_COLOR"), Some(1));
        assert_eq!(BYTECODE_VERSION, 104);
    }
}
