//! IR → lms2012 `.rbf` compiler.
//!
//! Layout and conventions are documented in `docs/ARCHITECTURE.md` ("Bytecode conventions" and
//! "Display rule"). Every opcode emitted here was checked against the firmware source in
//! `reference/lms2012` (parameter kinds from the generated opcode table).

mod codegen;

use ev3_bytecode::{Image, StrPrefix};
use ev3_ir::{Diagnostic, Program, Type};
use serde::{Deserialize, Serialize};

/// Size of every text buffer (variables, parameters, temporaries), including the terminating 0.
pub const TEXT_SIZE: u32 = 64;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct CompileOptions {
    /// String constant prefix (default LCS 0x84; `Old` reproduces LEGO's assembler).
    pub str_prefix: StrPrefix,
}

/// A global variable in the compiled image (for tests, the simulator UI and debugging).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Symbol {
    pub name: String,
    pub ty: Type,
    pub offset: u32,
    pub size: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Compiled {
    pub image: Image,
    /// `.rbf` file contents.
    pub bytes: Vec<u8>,
    /// User variables (arrays: the offset of the DATA16 handle).
    pub globals: Vec<Symbol>,
    /// Object names in image order (object id = index + 1).
    pub objects: Vec<String>,
    pub warnings: Vec<Diagnostic>,
}

impl Compiled {
    pub fn global(&self, name: &str) -> Option<&Symbol> {
        self.globals.iter().find(|s| s.name == name)
    }
}

/// Checks and compiles a program.
pub fn compile(p: &Program, opts: &CompileOptions) -> Result<Compiled, Vec<Diagnostic>> {
    let mut diags = ev3_ir::check(p);
    if ev3_ir::has_errors(&diags) {
        return Err(diags);
    }
    // pictures of the drawing pad become filled rectangles
    let mut lowered = p.clone();
    ev3_ir::lower_images(&mut lowered);
    match codegen::generate(&lowered, opts) {
        Ok(mut c) => {
            diags.append(&mut c.warnings);
            c.warnings = diags;
            Ok(c)
        }
        Err(e) => {
            diags.push(Diagnostic::error("compile.internal", Default::default()).arg("msg", e));
            Err(diags)
        }
    }
}

#[cfg(test)]
mod tests;
