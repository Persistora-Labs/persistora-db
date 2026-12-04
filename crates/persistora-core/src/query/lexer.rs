//! Tokenizer for the Persistora SQL subset. Rejects anything it does not know (dollar
//! quoting, escape strings, unterminated literals or comments, stray characters)
//! instead of guessing.

use super::{MAX_SQL_BYTES, MAX_TOKENS, QueryError};

#[derive(Debug, Clone, PartialEq)]
pub enum Tok {
    /// Identifier or keyword. Unquoted identifiers are lower-cased; `quoted` keeps the
    /// exact text and never matches a keyword.
    Ident {
        name: String,
        quoted: bool,
    },
    /// Single-quoted string literal (`''` is an escaped quote).
    Str(String),
    /// Unsigned numeric literal, as written.
    Num(String),
    /// Positional parameter `$n` (1-based).
    Param(u32),
    LParen,
    RParen,
    Comma,
    Star,
    Semicolon,
    Dot,
    Minus,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

/// A token and the byte offset where it starts.
#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    pub tok: Tok,
    pub pos: usize,
}

pub fn tokenize(sql: &str) -> Result<Vec<Token>, QueryError> {
    if sql.len() > MAX_SQL_BYTES {
        return Err(QueryError::too_complex(format!(
            "query is longer than {MAX_SQL_BYTES} bytes"
        )));
    }
    let b = sql.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        let start = i;
        match c {
            b' ' | b'\t' | b'\n' | b'\r' => {
                i += 1;
                continue;
            }
            b'-' if b.get(i + 1) == Some(&b'-') => {
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            b'/' if b.get(i + 1) == Some(&b'*') => {
                let Some(end) = sql[i + 2..].find("*/") else {
                    return Err(QueryError::syntax("unterminated comment", start));
                };
                i += 2 + end + 2;
                continue;
            }
            b'(' => push(&mut out, Tok::LParen, start, &mut i, 1),
            b')' => push(&mut out, Tok::RParen, start, &mut i, 1),
            b',' => push(&mut out, Tok::Comma, start, &mut i, 1),
            b'*' => push(&mut out, Tok::Star, start, &mut i, 1),
            b';' => push(&mut out, Tok::Semicolon, start, &mut i, 1),
            b'-' => push(&mut out, Tok::Minus, start, &mut i, 1),
            b'=' => push(&mut out, Tok::Eq, start, &mut i, 1),
            b'.' if !b.get(i + 1).is_some_and(u8::is_ascii_digit) => {
                push(&mut out, Tok::Dot, start, &mut i, 1)
            }
            b'<' => match b.get(i + 1) {
                Some(b'=') => push(&mut out, Tok::Le, start, &mut i, 2),
                Some(b'>') => push(&mut out, Tok::Ne, start, &mut i, 2),
                _ => push(&mut out, Tok::Lt, start, &mut i, 1),
            },
            b'>' => match b.get(i + 1) {
                Some(b'=') => push(&mut out, Tok::Ge, start, &mut i, 2),
                _ => push(&mut out, Tok::Gt, start, &mut i, 1),
            },
            b'!' if b.get(i + 1) == Some(&b'=') => push(&mut out, Tok::Ne, start, &mut i, 2),
            b'\'' => {
                i += 1;
                let mut s = String::new();
                loop {
                    let Some(rel) = sql[i..].find('\'') else {
                        return Err(QueryError::syntax("unterminated string literal", start));
                    };
                    s.push_str(&sql[i..i + rel]);
                    i += rel + 1;
                    if b.get(i) == Some(&b'\'') {
                        s.push('\'');
                        i += 1;
                    } else {
                        break;
                    }
                }
                out.push(Token {
                    tok: Tok::Str(s),
                    pos: start,
                });
            }
            b'"' => {
                i += 1;
                let Some(rel) = sql[i..].find('"') else {
                    return Err(QueryError::syntax("unterminated quoted identifier", start));
                };
                let name = sql[i..i + rel].to_string();
                if name.is_empty() {
                    return Err(QueryError::syntax("empty quoted identifier", start));
                }
                i += rel + 1;
                out.push(Token {
                    tok: Tok::Ident { name, quoted: true },
                    pos: start,
                });
            }
            b'$' => {
                i += 1;
                let d = i;
                while i < b.len() && b[i].is_ascii_digit() {
                    i += 1;
                }
                if d == i {
                    return Err(QueryError::syntax(
                        "`$` must start a parameter like $1 (dollar quoting is not supported)",
                        start,
                    ));
                }
                let n: u32 = sql[d..i]
                    .parse()
                    .ok()
                    .filter(|n| *n >= 1)
                    .ok_or_else(|| QueryError::syntax("invalid parameter number", start))?;
                out.push(Token {
                    tok: Tok::Param(n),
                    pos: start,
                });
            }
            b'0'..=b'9' | b'.' => {
                while i < b.len() && (b[i].is_ascii_digit() || b[i] == b'.') {
                    i += 1;
                }
                if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
                    let save = i;
                    i += 1;
                    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
                        i += 1;
                    }
                    let d = i;
                    while i < b.len() && b[i].is_ascii_digit() {
                        i += 1;
                    }
                    if d == i {
                        i = save;
                    }
                }
                if i < b.len() && (b[i].is_ascii_alphabetic() || b[i] == b'_') {
                    return Err(QueryError::syntax("invalid number", start));
                }
                out.push(Token {
                    tok: Tok::Num(sql[start..i].to_string()),
                    pos: start,
                });
            }
            c if c.is_ascii_alphabetic() || c == b'_' => {
                while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                    i += 1;
                }
                let word = &sql[start..i];
                // `E'…'`, `U&'…'`, `B'…'`, `X'…'`: escape / bit strings are not supported.
                if b.get(i) == Some(&b'\'') || b.get(i) == Some(&b'&') {
                    return Err(QueryError::syntax(
                        "prefixed string literals (E'', U&'', B'', X'') are not supported",
                        start,
                    ));
                }
                out.push(Token {
                    tok: Tok::Ident {
                        name: word.to_ascii_lowercase(),
                        quoted: false,
                    },
                    pos: start,
                });
            }
            _ => {
                let ch = sql[i..].chars().next().unwrap_or('?');
                return Err(QueryError::syntax(
                    format!("unexpected character {ch:?}"),
                    start,
                ));
            }
        }
        if out.len() > MAX_TOKENS {
            return Err(QueryError::too_complex(format!(
                "query has more than {MAX_TOKENS} tokens"
            )));
        }
    }
    Ok(out)
}

fn push(out: &mut Vec<Token>, tok: Tok, pos: usize, i: &mut usize, n: usize) {
    out.push(Token { tok, pos });
    *i += n;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn toks(s: &str) -> Vec<Tok> {
        tokenize(s)
            .expect("tokenize")
            .into_iter()
            .map(|t| t.tok)
            .collect()
    }

    #[test]
    fn basic_tokens_and_case() {
        assert_eq!(
            toks("SELECT \"Mixed\", 'it''s' FROM t WHERE a <> 1.5e3 -- c\n/* x */ AND b != $2"),
            vec![
                Tok::Ident {
                    name: "select".into(),
                    quoted: false
                },
                Tok::Ident {
                    name: "Mixed".into(),
                    quoted: true
                },
                Tok::Comma,
                Tok::Str("it's".into()),
                Tok::Ident {
                    name: "from".into(),
                    quoted: false
                },
                Tok::Ident {
                    name: "t".into(),
                    quoted: false
                },
                Tok::Ident {
                    name: "where".into(),
                    quoted: false
                },
                Tok::Ident {
                    name: "a".into(),
                    quoted: false
                },
                Tok::Ne,
                Tok::Num("1.5e3".into()),
                Tok::Ident {
                    name: "and".into(),
                    quoted: false
                },
                Tok::Ident {
                    name: "b".into(),
                    quoted: false
                },
                Tok::Ne,
                Tok::Param(2),
            ]
        );
    }

    #[test]
    fn rejects_unsupported_lexemes() {
        for bad in [
            "SELECT $$x$$",
            "SELECT E'\\x'",
            "SELECT 'open",
            "SELECT /* open",
            "SELECT \"open",
            "SELECT a::text",
            "SELECT a || b",
            "SELECT 1abc",
            "SELECT $0",
            "SELECT @x",
        ] {
            assert!(tokenize(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn length_limit() {
        let s = "a ".repeat(MAX_SQL_BYTES);
        assert!(tokenize(&s).is_err());
    }
}
