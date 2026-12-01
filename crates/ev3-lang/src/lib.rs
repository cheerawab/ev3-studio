//! EV3 Studio text language (see `docs/LANGUAGE.md`).
//!
//! * [`parse`] – text → [`ev3_ir::Program`] (syntax errors only)
//! * [`parse_and_check`] – parse + `ev3_ir::check` (type/name errors)
//! * [`print`] – canonical text of a program
//!
//! Round trip guarantees (tested): `parse(print(p)).normalized() == p.normalized()` for every
//! program `p`, and `print(parse(t)) == t` for canonically formatted text `t`.

pub mod lexer;
pub mod parser;
pub mod printer;

use ev3_ir::{Diagnostic, Program};

/// Best-effort parse: always returns a program (statements with errors are skipped) plus
/// all syntax diagnostics. Useful for editors.
pub fn parse_lenient(src: &str) -> (Program, Vec<Diagnostic>) {
    let (toks, mut diags) = lexer::lex(src);
    let mut p = parser::Parser::new(toks);
    let prog = p.program();
    diags.extend(p.diags);
    diags.sort_by_key(|d| (d.span.line, d.span.col));
    (prog, diags)
}

/// Parses text; fails with syntax diagnostics.
pub fn parse(src: &str) -> Result<Program, Vec<Diagnostic>> {
    let (p, d) = parse_lenient(src);
    if ev3_ir::has_errors(&d) {
        Err(d)
    } else {
        Ok(p)
    }
}

/// Parses and type-checks. Returns the program if there are no errors (warnings may be present).
pub fn parse_and_check(src: &str) -> (Option<Program>, Vec<Diagnostic>) {
    let (p, mut d) = parse_lenient(src);
    if ev3_ir::has_errors(&d) {
        return (None, d);
    }
    d.extend(ev3_ir::check(&p));
    if ev3_ir::has_errors(&d) {
        (None, d)
    } else {
        (Some(p), d)
    }
}

/// Canonical text of a program.
pub fn print(p: &Program) -> String {
    printer::print_program(p)
}

/// Re-formats source text canonically.
pub fn format(src: &str) -> Result<String, Vec<Diagnostic>> {
    parse(src).map(|p| print(&p))
}

#[cfg(test)]
mod tests;
