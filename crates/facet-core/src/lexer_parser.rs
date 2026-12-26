use crate::ast::{Atom, RawStmt, Span};
use crate::diag::{Diagnostic, Patch};

pub fn parse_source(file: &str, source: &str) -> Result<Vec<RawStmt>, Vec<Diagnostic>> {
    let mut stmts = Vec::new();
    let mut diags = Vec::new();
    let mut byte_off = 0usize;
    let mut tok_off = 0usize;

    let raw_lines: Vec<&str> = source.split('\n').collect();
    let last_idx = raw_lines.len().saturating_sub(1);

    for (idx, line_raw) in raw_lines.iter().enumerate() {
        let line_no = idx + 1;
        let line = line_raw.strip_suffix('\r').unwrap_or(line_raw);
        let line_byte = byte_off;
        byte_off += line_raw.len() + 1;

        // Permit trailing empty segment caused by POSIX final newline
        if idx == last_idx && line.is_empty() && source.ends_with('\n') {
            continue;
        }

        if line.is_empty() {
            diags.push(Diagnostic {
                err: "E_FORMAT".into(),
                sev: "error".into(),
                file: file.into(),
                line: line_no,
                col: 1,
                tok: tok_off,
                byte: line_byte,
                op: "".into(),
                id_kv: vec![],
                got: "blank_line".into(),
                want: "canonical_stmt".into(),
                patch: Some(Patch {
                    kind: "delete_line".into(),
                    line: line_no,
                    old: "".into(),
                    new: "".into(),
                    why: "remove blank line per canonical grammar".into(),
                }),
            });
            continue;
        }

        // Reject comment lines before quote scanning so lone quotes inside comments auto-delete cleanly
        let trim_start = line.trim_start();
        if trim_start.starts_with("//") || trim_start.starts_with('#') || trim_start.starts_with(';') {
            let op = trim_start.split_whitespace().next().unwrap_or("//").to_string();
            diags.push(Diagnostic {
                err: "E_FORMAT".into(),
                sev: "error".into(),
                file: file.into(),
                line: line_no,
                col: 1,
                tok: tok_off,
                byte: line_byte,
                op,
                id_kv: vec![],
                got: "comment".into(),
                want: "zero_comments_in_gpp".into(),
                patch: Some(Patch {
                    kind: "delete_line".into(),
                    line: line_no,
                    old: line.into(),
                    new: "".into(),
                    why: "comments are forbidden in Facet++ source".into(),
                }),
            });
            tok_off += 1;
            continue;
        }

        // Check canonical single-space separation, no tabs, no leading/trailing spaces
        let mut canonical_issue = false;
        if line.starts_with(' ') || line.ends_with(' ') || line.contains('\t') {
            canonical_issue = true;
        }
        // Check double spaces outside quotes
        let mut in_q = false;
        let mut prev_sp = false;
        let mut esc = false;
        for ch in line.chars() {
            if esc {
                esc = false;
                prev_sp = false;
                continue;
            }
            if in_q {
                if ch == '\\' {
                    esc = true;
                } else if ch == '"' {
                    in_q = false;
                }
                prev_sp = false;
            } else if ch == '"' {
                in_q = true;
                prev_sp = false;
            } else if ch == ' ' {
                if prev_sp {
                    canonical_issue = true;
                }
                prev_sp = true;
            } else {
                prev_sp = false;
            }
        }
        if in_q {
            diags.push(Diagnostic {
                err: "E_SYNTAX".into(),
                sev: "error".into(),
                file: file.into(),
                line: line_no,
                col: 1,
                tok: tok_off,
                byte: line_byte,
                op: "".into(),
                id_kv: vec![],
                got: "unterminated_string".into(),
                want: "closing_quote".into(),
                patch: Some(Patch {
                    kind: "replace_line".into(),
                    line: line_no,
                    old: line.into(),
                    new: format!("{}\"", line),
                    why: "close string literal".into(),
                }),
            });
            continue;
        }

        let tokens = tokenize_line(line);
        if tokens.is_empty() {
            continue;
        }
        let normalized = tokens.join(" ");
        if canonical_issue {
            diags.push(Diagnostic {
                err: "E_FORMAT".into(),
                sev: "error".into(),
                file: file.into(),
                line: line_no,
                col: 1,
                tok: tok_off,
                byte: line_byte,
                op: tokens[0].clone(),
                id_kv: vec![],
                got: "non_canonical_ws".into(),
                want: "single_space_no_tabs".into(),
                patch: Some(Patch {
                    kind: "replace_line".into(),
                    line: line_no,
                    old: line.into(),
                    new: normalized,
                    why: "normalize whitespace to canonical single spaces".into(),
                }),
            });
        }

        let op = tokens[0].clone();
        let mut args = Vec::with_capacity(tokens.len().saturating_sub(1));
        for t in &tokens[1..] {
            args.push(parse_atom(t));
        }

        stmts.push(RawStmt {
            op,
            args,
            span: Span {
                line: line_no,
                col: 1,
                tok: tok_off,
                byte: line_byte,
                raw_line: line.to_string(),
            },
        });
        tok_off += tokens.len();
    }

    if diags.is_empty() {
        Ok(stmts)
    } else {
        Err(diags)
    }
}

fn tokenize_line(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut chars = line.chars().peekable();
    while let Some(&c) = chars.peek() {
        if c == ' ' || c == '\t' {
            chars.next();
            continue;
        }
        if c == '"' {
            let mut s = String::from("\"");
            chars.next();
            let mut esc = false;
            for nc in chars.by_ref() {
                if esc {
                    s.push('\\');
                    s.push(nc);
                    esc = false;
                } else if nc == '\\' {
                    esc = true;
                } else if nc == '"' {
                    s.push('"');
                    break;
                } else {
                    s.push(nc);
                }
            }
            out.push(s);
        } else {
            let mut tok = String::new();
            while let Some(&nc) = chars.peek() {
                if nc == ' ' || nc == '\t' {
                    break;
                }
                tok.push(nc);
                chars.next();
            }
            out.push(tok);
        }
    }
    out
}

fn parse_atom(t: &str) -> Atom {
    if t.starts_with('"') && t.ends_with('"') && t.len() >= 2 {
        let inner = &t[1..t.len() - 1];
        let mut unesc = String::with_capacity(inner.len());
        let mut chars = inner.chars();
        while let Some(c) = chars.next() {
            if c == '\\' {
                match chars.next() {
                    Some('n') => unesc.push('\n'),
                    Some('r') => unesc.push('\r'),
                    Some('t') => unesc.push('\t'),
                    Some('"') => unesc.push('"'),
                    Some('\\') => unesc.push('\\'),
                    Some(x) => unesc.push(x),
                    None => {}
                }
            } else {
                unesc.push(c);
            }
        }
        return Atom::Str(unesc);
    }
    if let Ok(v) = t.parse::<i64>() {
        return Atom::Int(v);
    }
    let is_nonfinite_lit = t.eq_ignore_ascii_case("nan")
        || t.eq_ignore_ascii_case("+nan")
        || t.eq_ignore_ascii_case("-nan")
        || t.eq_ignore_ascii_case("inf")
        || t.eq_ignore_ascii_case("+inf")
        || t.eq_ignore_ascii_case("-inf")
        || t.eq_ignore_ascii_case("infinity")
        || t.eq_ignore_ascii_case("+infinity")
        || t.eq_ignore_ascii_case("-infinity");
    if (t.contains('.') || t.contains('e') || t.contains('E') || is_nonfinite_lit)
        && !t.starts_with('e')
        && !t.starts_with('E')
    {
        if let Ok(v) = t.parse::<f64>() {
            return Atom::Float(v);
        }
    }
    Atom::Ident(t.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_lexer_comment_with_quote_semicolon_and_neg_inf() {
        let errs = parse_source("c", "; it's \"unclosed\n").unwrap_err();
        assert_eq!(errs.len(), 1);
        assert_eq!(errs[0].err, "E_FORMAT");
        assert_eq!(errs[0].got, "comment");

        let stmts = parse_source("f", "k 0 f -inf\nk 1 f +inf\nk 2 f -nan\nk 3 f +infinity\nS 0 \"a\\rb\"\n").unwrap();
        assert!(matches!(stmts[0].args[2], Atom::Float(v) if v.is_infinite() && v.is_sign_negative()));
        assert!(matches!(stmts[1].args[2], Atom::Float(v) if v.is_infinite() && v.is_sign_positive()));
        assert!(matches!(stmts[2].args[2], Atom::Float(v) if v.is_nan()));
        assert!(matches!(stmts[3].args[2], Atom::Float(v) if v.is_infinite() && v.is_sign_positive()));
        assert!(matches!(&stmts[4].args[1], Atom::Str(s) if s == "a\rb"));
    }
}
