//! EV3 Studio program model.
//!
//! A [`Program`] is a structured, typed program: global variables, user blocks ("My Blocks",
//! [`Function`]) and threads (start blocks). Statements and expressions carry a stable
//! [`BlockId`] (for the block editor) and a [`Span`] (for the text editor).
//!
//! The same model is produced by the text parser (`ev3-lang`), the block editor (GUI) and
//! the EV3-G importer (`ev3-ev3g`), and consumed by the compiler and the exporters.

pub mod ast;
pub mod check;
pub mod diag;
pub mod i18n;
pub mod lower;
pub mod text;
pub mod visit;

pub use ast::*;
pub use check::{check, infer, Scope};
pub use diag::{has_errors, Diagnostic, Severity};
pub use i18n::Lang;
pub use lower::lower_images;

#[cfg(test)]
mod tests {
    use super::*;

    fn var(name: &str, init: Literal) -> VarDecl {
        VarDecl { id: BlockId(0), span: Span::default(), name: name.into(), init, comments: vec![] }
    }

    fn sample() -> Program {
        let mut p = Program::default();
        p.vars.push(var("score", Literal::Number(0.0)));
        p.vars.push(var("xs", Literal::NumberArray(vec![1.0, 2.0])));
        p.threads[0].body = vec![
            Stmt::new(StmtKind::Set {
                var: "score".into(),
                value: Expr::new(ExprKind::Binary {
                    op: BinOp::Add,
                    lhs: Box::new(Expr::new(ExprKind::Var("score".into()))),
                    rhs: Box::new(Expr::num(1.0)),
                }),
            }),
            Stmt::new(StmtKind::Forever {
                body: vec![Stmt::new(StmtKind::If {
                    cond: Expr::new(ExprKind::Sensor(SensorRead::Touch(1))),
                    then_body: vec![Stmt::new(StmtKind::Break)],
                    else_body: vec![],
                })],
            }),
        ];
        p.renumber();
        p
    }

    #[test]
    fn renumber_is_preorder_and_unique() {
        let p = sample();
        assert_eq!(p.vars[0].id, BlockId(1));
        assert_eq!(p.max_id(), BlockId(11));
        let s = p.find_stmt(BlockId(4)).unwrap();
        assert!(matches!(s.kind, StmtKind::Set { .. }));
    }

    #[test]
    fn check_ok_and_errors() {
        let p = sample();
        assert!(check(&p).is_empty(), "{:?}", check(&p));
        let mut bad = p.clone();
        bad.threads[0].body.push(Stmt::new(StmtKind::Break));
        bad.threads[0].body.push(Stmt::new(StmtKind::Set { var: "nope".into(), value: Expr::num(1.0) }));
        bad.threads[0].body.push(Stmt::new(StmtKind::Wait(Wait::Until(Expr::num(1.0)))));
        let d = check(&bad);
        let keys: Vec<_> = d.iter().map(|d| d.key.as_str()).collect();
        assert_eq!(keys, vec!["check.break_outside_loop", "check.undefined_var", "check.type_mismatch"]);
        let msg = d[2].message(Lang::ZhHant);
        assert!(msg.contains("真假值"), "{msg}");
        let en = d[2].message(Lang::En);
        assert!(en.contains("true/false"), "{en}");
    }

    #[test]
    fn recursion_detected() {
        let mut p = Program::default();
        p.functions.push(Function {
            id: BlockId(0),
            span: Span::default(),
            name: "a".into(),
            params: vec![],
            body: vec![Stmt::new(StmtKind::Call { name: "b".into(), args: vec![] })],
            comments: vec![],
        });
        p.functions.push(Function {
            id: BlockId(0),
            span: Span::default(),
            name: "b".into(),
            params: vec![],
            body: vec![Stmt::new(StmtKind::Call { name: "a".into(), args: vec![] })],
            comments: vec![],
        });
        let d = check(&p);
        assert_eq!(d.iter().filter(|d| d.key == "check.recursion").count(), 2);
    }

    #[test]
    fn serde_roundtrip() {
        let p = sample();
        let j = serde_json::to_string(&p).unwrap();
        let q: Program = serde_json::from_str(&j).unwrap();
        assert_eq!(p, q);
    }

    #[test]
    fn every_message_has_both_languages() {
        for (k, zh, en) in i18n::MESSAGES {
            assert!(!zh.is_empty() && !en.is_empty(), "{k}");
        }
    }

    #[test]
    fn messages_are_plain_text_without_emoji() {
        for (k, zh, en) in i18n::MESSAGES {
            for s in [zh, en] {
                assert_eq!(i18n::find_emoji(s), None, "{k}: {s}");
            }
        }
    }

    #[test]
    fn find_emoji_detects_symbols_but_not_text() {
        // play, stop, undo, gear + VS16, package, thumbs up, right arrow, down arrow, check, T-rex
        for s in [
            "\u{25B6} 模擬",
            "\u{25A0}",
            "\u{21B6}",
            "\u{2699}\u{FE0F}",
            "\u{1F4E6}",
            "沒有問題 \u{1F44D}",
            "a \u{2192} b",
            "\u{2B07}",
            "\u{2713}",
            "\u{1F996}",
        ] {
            assert!(i18n::find_emoji(s).is_some(), "{s}");
        }
        for s in ["馬達 B 以 50 % 功率轉 1 圈", "8×9 · 1°", "「模擬」（停止）…", "a - b", "Ctrl+Z"] {
            assert_eq!(i18n::find_emoji(s), None, "{s}");
        }
    }
}
