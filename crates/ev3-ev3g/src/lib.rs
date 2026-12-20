//! EV3-G (LEGO MINDSTORMS EV3 Lab / EV3-G 1.4.5) project export and import.
//!
//! * [`export_ev3`] – [`ev3_ir::Program`] → `.ev3` zip that EV3-G can open (no Activity files,
//!   block XML recipes copied from real saved programs, see `README.md`).
//! * [`import_ev3`] / [`import_ev3p`] – EV3-G project / program → IR (blocks without an IR
//!   equivalent become `StmtKind::Unsupported` keeping their XML).
//! * [`validate_ev3p`] / [`validate_ev3`] – structural checker (port of `check.py`).
//! * [`probes::write_probe_set`] – tiny one-construct projects for testing in real EV3-G.

pub mod equation;
pub mod probes;
pub mod recipes;

mod diagram;
mod export;
mod import;
mod project;
mod validate;
mod xmlw;

#[cfg(test)]
mod tests;

pub use import::{import_ev3, import_ev3p};
pub use validate::{validate_ev3, validate_ev3p, ValidationReport};

use ev3_ir::{Lang, Program, Type};
use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ExportOptions {
    /// Content of `___ProjectTitle`.
    pub project_title: String,
    /// Content of `___CopyrightYear`.
    pub copyright_year: String,
    /// Use sensor Compare blocks directly as wait / switch / loop-stop when a condition is a
    /// single sensor comparison with a constant (fewer blocks). `false` = always compute the
    /// condition with Measure + Compare blocks and a Logic switch / StopIfTrue.
    pub sensor_compare_modes: bool,
    /// Warn when the program has more blocks than this (EV3-G 1.4.5 opened ~74-104-block
    /// generated files, crashed/hung on 224+).
    pub max_blocks: usize,
    /// Warn when Program.ev3p is larger than this many bytes.
    pub max_program_bytes: usize,
}

impl Default for ExportOptions {
    fn default() -> Self {
        ExportOptions {
            project_title: "Project".into(),
            copyright_year: "2018".into(),
            sensor_compare_modes: true,
            max_blocks: 100,
            max_program_bytes: 200_000,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Export {
    /// The `.ev3` file (zip).
    pub bytes: Vec<u8>,
    /// Program.ev3p text (UTF-8 with BOM, CRLF).
    pub program_xml: String,
    /// Project.lvprojx text.
    pub project_xml: String,
    /// File name of the program inside the zip (`Program.ev3p`).
    pub program_file: String,
    /// `code: message` lines (codes start with `ev3g.`).
    pub warnings: Vec<String>,
    /// User-visible blocks (start blocks, blocks, loops, switches).
    pub block_count: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ExportError {
    /// The program has check errors (rendered messages).
    Invalid(Vec<String>),
    /// A construct that cannot be expressed in EV3-G.
    Unsupported(String),
    /// The generated XML failed our own validator (bug in this crate).
    Internal(Vec<String>),
    Zip(String),
}

impl fmt::Display for ExportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ExportError::Invalid(m) => write!(f, "program has errors: {}", m.join("; ")),
            ExportError::Unsupported(m) => write!(f, "cannot export to EV3-G: {m}"),
            ExportError::Internal(m) => write!(
                f,
                "internal error, generated XML is invalid: {}",
                m.join("; ")
            ),
            ExportError::Zip(m) => write!(f, "zip error: {m}"),
        }
    }
}

impl std::error::Error for ExportError {}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Import {
    pub program: Program,
    /// `code: message` lines (codes start with `ev3g.`).
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ImportError {
    Zip(String),
    Xml(String),
    /// No `.ev3p` program in the project.
    NoProgram,
}

impl fmt::Display for ImportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ImportError::Zip(m) => write!(f, "not a valid .ev3 file: {m}"),
            ImportError::Xml(m) => write!(f, "invalid EV3-G XML: {m}"),
            ImportError::NoProgram => write!(f, "the project contains no program (.ev3p)"),
        }
    }
}

impl std::error::Error for ImportError {}

pub(crate) fn x3_type(t: Type) -> &'static str {
    match t {
        Type::Number => "X3Numeric",
        Type::Bool => "X3Boolean",
        Type::Text => "X3String",
        Type::NumberArray => "X3NumericArray",
    }
}

/// `Program.ev3p` file stem from a program name (ASCII letters, digits, `_`).
pub(crate) fn program_stem(name: &str) -> String {
    let s: String = name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
        .take(40)
        .collect();
    if s.is_empty() {
        "Program".into()
    } else {
        s
    }
}

/// Exports a program as an EV3-G 1.4.5 project (`.ev3`).
pub fn export_ev3(p: &Program, opts: &ExportOptions) -> Result<Export, ExportError> {
    let errs: Vec<String> = ev3_ir::check(p)
        .iter()
        .filter(|d| d.is_error())
        .map(|d| d.render(Lang::En))
        .collect();
    if !errs.is_empty() {
        return Err(ExportError::Invalid(errs));
    }
    let mut warnings = vec![];
    let mut lowered = p.clone();
    ev3_ir::lower_images(&mut lowered);
    let mut q = export::inline_calls(&lowered, &mut warnings);
    let renamed = export::plain_var_names(&mut q);
    if !renamed.is_empty() {
        let list: Vec<String> = renamed.iter().map(|(old, new)| format!("{old} -> {new}")).collect();
        warnings.push(format!(
            "ev3g.var_names: EV3-G variable names can only have English letters, digits, space, _ and -; {} variable(s) were renamed in the export: {}",
            renamed.len(),
            list.join(", ")
        ));
    }
    let (mut threads, mut c) = export::compile(&q, opts)?;
    warnings.append(&mut c.warnings);
    let lines = diagram::render_root(&mut threads, &mut c.ids);
    let block_count = threads
        .iter()
        .map(|t| 1 + t.chain.block_count())
        .sum::<usize>();
    let program_xml = project::program_file(lines);
    let program_file = format!("{}.ev3p", program_stem(&p.name));
    let mut vars: Vec<(String, String)> = q
        .vars
        .iter()
        .map(|v| (v.name.clone(), x3_type(v.ty()).to_string()))
        .collect();
    vars.extend(
        c.extra_vars
            .iter()
            .map(|(n, t)| (n.clone(), x3_type(*t).to_string())),
    );
    let project_xml = project::project_file(std::slice::from_ref(&program_file), &vars);
    let rep = validate_ev3p(&program_xml);
    if !rep.is_ok() {
        return Err(ExportError::Internal(rep.problems));
    }
    let glyphs = ev3_ir::text::glyph_chars(p);
    if !glyphs.is_empty() {
        // EV3-G's Display block passes the text to the firmware, whose fonts only have ASCII:
        // other characters are left out (dLcdDrawChar), each of their bytes takes an empty cell.
        warnings.push(format!(
            "ev3g.text_glyphs: EV3-G programs cannot show the {} character(s) outside ASCII used here ({}): they stay blank on the brick. Compile to .rbf to see them",
            glyphs.len(),
            glyphs.iter().take(12).collect::<String>()
        ));
    }
    if block_count > opts.max_blocks {
        warnings.push(format!(
            "ev3g.size_blocks: {block_count} blocks (EV3-G 1.4.5 opened ~100-block generated programs but crashed on 224+)"
        ));
    }
    if program_xml.len() > opts.max_program_bytes {
        warnings.push(format!(
            "ev3g.size_bytes: Program.ev3p is {} KB (keep it under ~{} KB)",
            program_xml.len() / 1024,
            opts.max_program_bytes / 1000
        ));
    }
    let files = vec![
        (
            "___CopyrightYear".to_string(),
            opts.copyright_year.as_bytes().to_vec(),
        ),
        (
            "___ProjectTitle".to_string(),
            opts.project_title.as_bytes().to_vec(),
        ),
        (program_file.clone(), program_xml.as_bytes().to_vec()),
        (
            "Project.lvprojx".to_string(),
            project_xml.as_bytes().to_vec(),
        ),
    ];
    let bytes = project::write_zip(&files).map_err(ExportError::Zip)?;
    Ok(Export {
        bytes,
        program_xml,
        project_xml,
        program_file,
        warnings,
        block_count,
    })
}
