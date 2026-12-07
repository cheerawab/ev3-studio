//! Text on the screen: which characters need glyphs and how a `screen.text` value is drawn.
//!
//! The brick fonts only have ASCII. Other characters (Chinese ...) are drawn from the glyph
//! table of `ev3-glyphs`. A text value is split into its pieces (`"分數 " + score` = the fixed
//! piece `"分數 "` and the changing piece `score`):
//!
//! - **fixed pieces** are laid out by the compiler: ASCII runs with the brick font, every other
//!   character with a call of its glyph;
//! - **changing pieces** that are numbers or true/false are always ASCII;
//! - a changing piece that is text (a text variable or parameter) may hold any character that
//!   some text of the program put there. Such a value is drawn by a small routine that reads
//!   the text on the brick, character by character.
//!
//! [`TextPlan`] tells which of the two ways a program needs.

use crate::ast::*;
use crate::check::{infer, Scope};
use crate::visit::{stmt_exprs, walk_expr, walk_stmts};
use std::collections::BTreeSet;

/// One piece of a text value.
#[derive(Clone, Copy, Debug)]
pub enum TextPart<'a> {
    /// Text written in the program.
    Fixed(&'a str, Span),
    /// A value known only when the program runs, with its type (if it has no type error).
    Changing(&'a Expr, Option<Type>),
}

/// Splits a value into the pieces joined by `+`.
pub fn text_parts<'a>(e: &'a Expr, scope: &Scope) -> Vec<TextPart<'a>> {
    fn go<'a>(e: &'a Expr, scope: &Scope, out: &mut Vec<TextPart<'a>>) {
        match &e.kind {
            ExprKind::Text(s) => out.push(TextPart::Fixed(s, e.span)),
            ExprKind::Binary { op: BinOp::Add, lhs, rhs } if infer(e, scope) == Some(Type::Text) => {
                go(lhs, scope, out);
                go(rhs, scope, out);
            }
            _ => out.push(TextPart::Changing(e, infer(e, scope))),
        }
    }
    let mut out = vec![];
    go(e, scope, &mut out);
    out
}

/// True when every changing piece is a number or true/false, so the compiler knows all
/// characters of the value.
pub fn is_laid_out_by_compiler(parts: &[TextPart]) -> bool {
    parts.iter().all(|p| !matches!(p, TextPart::Changing(_, t) if *t != Some(Type::Number) && *t != Some(Type::Bool)))
}

/// Does a fixed piece contain a character the brick fonts do not have?
pub fn has_glyph_chars(parts: &[TextPart]) -> bool {
    parts.iter().any(|p| matches!(p, TextPart::Fixed(s, _) if !s.is_ascii()))
}

fn non_ascii(s: &str, out: &mut BTreeSet<char>) {
    out.extend(s.chars().filter(|c| !c.is_ascii()));
}

fn expr_texts(e: &Expr, out: &mut BTreeSet<char>) {
    walk_expr(e, &mut |x| {
        if let ExprKind::Text(s) = &x.kind {
            non_ascii(s, out);
        }
    });
}

/// Non-ASCII characters of a program's texts, by where they can end up.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TextPlan {
    /// Characters that can be inside a text variable or parameter while the program runs
    /// (from every text that is not a fixed piece of a `screen.text` value).
    pub in_variables: BTreeSet<char>,
    /// Characters the on-brick text routine must be able to draw: `in_variables` plus the
    /// fixed pieces of the values drawn by that routine.
    pub drawn_at_run_time: BTreeSet<char>,
}

impl TextPlan {
    /// Is this value drawn by the on-brick routine (instead of being laid out by the compiler)?
    pub fn at_run_time(&self, parts: &[TextPart]) -> bool {
        !self.in_variables.is_empty() && !is_laid_out_by_compiler(parts)
    }
}

/// Every statement of the program with the scope it is checked in.
fn bodies<'a>(p: &'a Program) -> Vec<(&'a [Stmt], Scope<'a>)> {
    let mut v: Vec<(&'a [Stmt], Scope<'a>)> = p.functions.iter().map(|f| (f.body.as_slice(), Scope::with_params(p, f))).collect();
    v.extend(p.threads.iter().map(|t| (t.body.as_slice(), Scope::new(p))));
    v
}

pub fn text_plan(p: &Program) -> TextPlan {
    let mut plan = TextPlan::default();
    for v in &p.vars {
        if let Literal::Text(s) = &v.init {
            non_ascii(s, &mut plan.in_variables);
        }
    }
    let bodies = bodies(p);
    // the fixed pieces of screen texts go straight to the screen; every other text can be stored
    for (body, scope) in &bodies {
        walk_stmts(body, &mut |s| {
            let exprs = stmt_exprs(&s.kind);
            let skip = if let StmtKind::Screen(ScreenCmd::Text { value, .. }) = &s.kind {
                for part in text_parts(value, scope) {
                    if let TextPart::Changing(e, _) = part {
                        expr_texts(e, &mut plan.in_variables);
                    }
                }
                1
            } else {
                0
            };
            for e in exprs.into_iter().skip(skip) {
                expr_texts(e, &mut plan.in_variables);
            }
        });
    }
    plan.drawn_at_run_time = plan.in_variables.clone();
    if !plan.in_variables.is_empty() {
        for (body, scope) in &bodies {
            walk_stmts(body, &mut |s| {
                if let StmtKind::Screen(ScreenCmd::Text { value, .. }) = &s.kind {
                    let parts = text_parts(value, scope);
                    if !is_laid_out_by_compiler(&parts) {
                        for part in parts {
                            if let TextPart::Fixed(t, _) = part {
                                non_ascii(t, &mut plan.drawn_at_run_time);
                            }
                        }
                    }
                }
            });
        }
    }
    plan
}

/// Every non-ASCII character in the program's texts.
pub fn glyph_chars(p: &Program) -> BTreeSet<char> {
    let mut out = BTreeSet::new();
    for v in &p.vars {
        if let Literal::Text(s) = &v.init {
            non_ascii(s, &mut out);
        }
    }
    for (body, _) in bodies(p) {
        walk_stmts(body, &mut |s| {
            for e in stmt_exprs(&s.kind) {
                expr_texts(e, &mut out);
            }
        });
    }
    out
}

/// Characters of `s` that neither the brick fonts nor the glyph table have, each once.
pub fn chars_without_glyph(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if !c.is_ascii() && !ev3_glyphs::has_glyph(c) && !out.contains(c) {
            out.push(c);
        }
    }
    out
}
