//! Lexer: tokens with spans, Python-style INDENT/DEDENT, comments as tokens.

use ev3_ir::{Diagnostic, Span};

#[derive(Clone, Debug, PartialEq)]
pub enum Tok {
    Name(String),
    Number(f64, String),
    Str(String),
    /// Operator / punctuation: ( ) [ ] , : . = == != < <= > >= + - * / % **
    Op(&'static str),
    Newline,
    Indent,
    Dedent,
    Comment(String),
    Eof,
}

#[derive(Clone, Debug)]
pub struct Token {
    pub tok: Tok,
    pub span: Span,
}

const OPS: &[&str] = &["**", "==", "!=", "<=", ">=", "(", ")", "[", "]", ",", ":", ".", "=", "<", ">", "+", "-", "*", "/", "%"];

struct Line {
    indent: usize,
    tokens: Vec<Token>,
    /// trailing comment
    comment: Option<Token>,
    /// whole-line comment
    only_comment: bool,
    end: Span,
}

fn line_col_span(start: usize, end: usize, line: usize, col: usize) -> Span {
    Span::new(start as u32, end as u32, line as u32, col as u32)
}

pub fn lex(src: &str) -> (Vec<Token>, Vec<Diagnostic>) {
    let mut diags = vec![];
    let mut lines: Vec<Line> = vec![];
    let mut offset = 0usize;
    // Explicit line joining inside brackets is supported: count bracket depth across lines.
    let mut depth = 0i32;
    for (ln0, raw) in src.split('\n').enumerate() {
        let ln = ln0 + 1;
        let line_start = offset;
        offset += raw.len() + 1;
        let text = raw.strip_suffix('\r').unwrap_or(raw);
        let chars: Vec<(usize, char)> = text.char_indices().collect();
        let mut i = 0;
        let mut indent = 0;
        if depth == 0 {
            while i < chars.len() && (chars[i].1 == ' ' || chars[i].1 == '\t') {
                if chars[i].1 == '\t' {
                    diags.push(Diagnostic::error("lex.tab", line_col_span(line_start + chars[i].0, line_start + chars[i].0 + 1, ln, i + 1)));
                    indent += 4;
                } else {
                    indent += 1;
                }
                i += 1;
            }
        }
        let mut toks = vec![];
        let mut comment = None;
        while i < chars.len() {
            let (bpos, c) = chars[i];
            let col = text[..bpos].chars().count() + 1;
            let abs = line_start + bpos;
            if c == ' ' || c == '\t' {
                i += 1;
                continue;
            }
            if c == '#' {
                let body = text[bpos + 1..].strip_prefix(' ').unwrap_or(&text[bpos + 1..]).trim_end().to_string();
                comment = Some(Token { tok: Tok::Comment(body), span: line_col_span(abs, line_start + text.len(), ln, col) });
                break;
            }
            if c.is_ascii_digit() || (c == '.' && chars.get(i + 1).map(|x| x.1.is_ascii_digit()).unwrap_or(false)) {
                let mut j = i;
                while j < chars.len() && (chars[j].1.is_ascii_digit() || chars[j].1 == '.' || chars[j].1 == '_') {
                    j += 1;
                }
                // exponent
                if j < chars.len() && (chars[j].1 == 'e' || chars[j].1 == 'E') {
                    let mut k = j + 1;
                    if k < chars.len() && (chars[k].1 == '+' || chars[k].1 == '-') {
                        k += 1;
                    }
                    if k < chars.len() && chars[k].1.is_ascii_digit() {
                        j = k;
                        while j < chars.len() && chars[j].1.is_ascii_digit() {
                            j += 1;
                        }
                    }
                }
                let end_b = chars.get(j).map(|x| x.0).unwrap_or(text.len());
                let s = &text[bpos..end_b];
                let clean: String = s.chars().filter(|&c| c != '_').collect();
                let span = line_col_span(abs, line_start + end_b, ln, col);
                match clean.parse::<f64>() {
                    Ok(v) if v.is_finite() => toks.push(Token { tok: Tok::Number(v, s.to_string()), span }),
                    _ => diags.push(Diagnostic::error("lex.bad_number", span).arg("text", s)),
                }
                i = j;
                continue;
            }
            if c.is_alphabetic() || c == '_' {
                let mut j = i;
                while j < chars.len() && (chars[j].1.is_alphanumeric() || chars[j].1 == '_') {
                    j += 1;
                }
                let end_b = chars.get(j).map(|x| x.0).unwrap_or(text.len());
                toks.push(Token { tok: Tok::Name(text[bpos..end_b].to_string()), span: line_col_span(abs, line_start + end_b, ln, col) });
                i = j;
                continue;
            }
            if c == '"' || c == '\'' {
                let q = c;
                let mut j = i + 1;
                let mut s = String::new();
                let mut closed = false;
                while j < chars.len() {
                    let ch = chars[j].1;
                    if ch == '\\' && j + 1 < chars.len() {
                        let n = chars[j + 1].1;
                        s.push(match n {
                            'n' => '\n',
                            't' => '\t',
                            other => other,
                        });
                        j += 2;
                        continue;
                    }
                    if ch == q {
                        closed = true;
                        j += 1;
                        break;
                    }
                    s.push(ch);
                    j += 1;
                }
                let end_b = chars.get(j).map(|x| x.0).unwrap_or(text.len());
                let span = line_col_span(abs, line_start + end_b, ln, col);
                if !closed {
                    diags.push(Diagnostic::error("lex.unterminated_string", span));
                }
                toks.push(Token { tok: Tok::Str(s), span });
                i = j;
                continue;
            }
            let rest = &text[bpos..];
            if let Some(op) = OPS.iter().find(|o| rest.starts_with(**o)) {
                match *op {
                    "(" | "[" => depth += 1,
                    ")" | "]" => depth -= 1,
                    _ => {}
                }
                toks.push(Token { tok: Tok::Op(op), span: line_col_span(abs, abs + op.len(), ln, col) });
                i += op.chars().count();
                continue;
            }
            diags.push(Diagnostic::error("lex.bad_char", line_col_span(abs, abs + c.len_utf8(), ln, col)).arg("ch", c));
            i += 1;
        }
        let end = line_col_span(line_start + text.len(), line_start + text.len(), ln, text.chars().count() + 1);
        let only_comment = toks.is_empty() && comment.is_some();
        if toks.is_empty() && comment.is_none() {
            continue;
        }
        // continuation line inside brackets: append to the previous logical line
        let continuing = lines.last().map(|l: &Line| l.tokens.iter().fold(0i32, |d, t| match t.tok {
            Tok::Op("(") | Tok::Op("[") => d + 1,
            Tok::Op(")") | Tok::Op("]") => d - 1,
            _ => d,
        }) > 0).unwrap_or(false);
        if continuing && !toks.is_empty() {
            let last = lines.last_mut().unwrap();
            last.tokens.extend(toks);
            if comment.is_some() {
                last.comment = comment;
            }
            last.end = end;
            continue;
        }
        if depth < 0 {
            depth = 0;
        }
        lines.push(Line { indent, tokens: toks, comment, only_comment, end });
    }

    // Build the token stream with INDENT/DEDENT and comment placement.
    let mut out: Vec<Token> = vec![];
    let mut stack: Vec<usize> = vec![0];
    let mut pending: Vec<(usize, Token)> = vec![];
    for l in lines {
        if l.only_comment {
            pending.push((l.indent, l.comment.unwrap()));
            continue;
        }
        let first_span = l.tokens[0].span;
        let top = *stack.last().unwrap();
        if l.indent > top {
            stack.push(l.indent);
            out.push(Token { tok: Tok::Indent, span: first_span });
            out.extend(pending.drain(..).map(|p| p.1));
        } else if l.indent == top {
            out.extend(pending.drain(..).map(|p| p.1));
        } else {
            let inner: Vec<Token> = pending.iter().filter(|p| p.0 > l.indent).map(|p| p.1.clone()).collect();
            let outer: Vec<Token> = pending.iter().filter(|p| p.0 <= l.indent).map(|p| p.1.clone()).collect();
            pending.clear();
            out.extend(inner);
            while *stack.last().unwrap() > l.indent {
                stack.pop();
                out.push(Token { tok: Tok::Dedent, span: first_span });
            }
            if *stack.last().unwrap() != l.indent {
                diags.push(Diagnostic::error("lex.bad_indent", first_span));
                stack.push(l.indent);
            }
            out.extend(outer);
        }
        out.extend(l.tokens);
        out.push(Token { tok: Tok::Newline, span: l.end });
        if let Some(c) = l.comment {
            // trailing comment: becomes a comment line after this one, at this line's level
            pending.push((l.indent, c));
        }
    }
    let eof_span = Span::new(src.len() as u32, src.len() as u32, src.split('\n').count() as u32, 1);
    let inner: Vec<Token> = pending.iter().filter(|p| p.0 > 0).map(|p| p.1.clone()).collect();
    let outer: Vec<Token> = pending.iter().filter(|p| p.0 == 0).map(|p| p.1.clone()).collect();
    if stack.len() > 1 {
        out.extend(inner);
    } else {
        out.extend(inner);
    }
    while stack.len() > 1 {
        stack.pop();
        out.push(Token { tok: Tok::Dedent, span: eof_span });
    }
    out.extend(outer);
    out.push(Token { tok: Tok::Eof, span: eof_span });
    (out, diags)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn kinds(src: &str) -> Vec<String> {
        lex(src)
            .0
            .into_iter()
            .map(|t| match t.tok {
                Tok::Name(n) => n,
                Tok::Number(_, s) => s,
                Tok::Str(s) => format!("{s:?}"),
                Tok::Op(o) => o.to_string(),
                Tok::Newline => "NL".into(),
                Tok::Indent => "IN".into(),
                Tok::Dedent => "DE".into(),
                Tok::Comment(c) => format!("#{c}"),
                Tok::Eof => "EOF".into(),
            })
            .collect()
    }
    #[test]
    fn indentation_and_comments() {
        let k = kinds("forever:\n    x = 1  # one\n    # two\ny = 2\n# end\n");
        assert_eq!(k.join(" "), "forever : NL IN x = 1 NL #one #two DE y = 2 NL #end EOF");
    }
    #[test]
    fn brackets_join_lines() {
        let k = kinds("x = [1,\n  2]\n");
        assert_eq!(k.join(" "), "x = [ 1 , 2 ] NL EOF");
    }
    #[test]
    fn strings_and_numbers() {
        let k = kinds("s = \"a\\\"b\" + 'c'\nn = 1.5e3 ** 2\n");
        assert_eq!(k.join(" "), "s = \"a\\\"b\" + \"c\" NL n = 1.5e3 ** 2 NL EOF");
    }
}
