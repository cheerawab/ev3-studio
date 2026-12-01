//! Diagnostics with i18n keys. Messages are looked up in [`crate::i18n`] so the GUI and CLI can
//! show them in Traditional Chinese (default) or English.

use crate::ast::Span;
use crate::i18n::{tr, Lang};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Severity {
    Error,
    Warning,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Diagnostic {
    pub severity: Severity,
    /// i18n key, e.g. `check.undefined_var`.
    pub key: String,
    /// Named arguments substituted into `{name}` placeholders.
    pub args: Vec<(String, String)>,
    pub span: Span,
}

impl Diagnostic {
    pub fn error(key: &str, span: Span) -> Self {
        Diagnostic { severity: Severity::Error, key: key.to_string(), args: vec![], span }
    }
    pub fn warning(key: &str, span: Span) -> Self {
        Diagnostic { severity: Severity::Warning, key: key.to_string(), args: vec![], span }
    }
    pub fn arg(mut self, name: &str, value: impl ToString) -> Self {
        self.args.push((name.to_string(), value.to_string()));
        self
    }
    pub fn is_error(&self) -> bool {
        self.severity == Severity::Error
    }
    /// Message text (without location).
    pub fn message(&self, lang: Lang) -> String {
        let mut s = tr(lang, &self.key).unwrap_or(&self.key).to_string();
        for (k, v) in &self.args {
            // Arguments that are themselves i18n keys (e.g. type names) are translated.
            let v = tr(lang, v).map(|t| t.to_string()).unwrap_or_else(|| v.clone());
            s = s.replace(&format!("{{{k}}}"), &v);
        }
        s
    }
    /// `line:col: message` (or just the message when there is no location).
    pub fn render(&self, lang: Lang) -> String {
        let label = match (self.severity, lang) {
            (Severity::Error, Lang::ZhHant) => "錯誤",
            (Severity::Error, Lang::En) => "error",
            (Severity::Warning, Lang::ZhHant) => "警告",
            (Severity::Warning, Lang::En) => "warning",
        };
        if self.span.line > 0 {
            match lang {
                Lang::ZhHant => format!("第 {} 行第 {} 欄：{}：{}", self.span.line, self.span.col, label, self.message(lang)),
                Lang::En => format!("{}:{}: {}: {}", self.span.line, self.span.col, label, self.message(lang)),
            }
        } else {
            format!("{}: {}", label, self.message(lang))
        }
    }
}

pub fn has_errors(d: &[Diagnostic]) -> bool {
    d.iter().any(|d| d.is_error())
}
