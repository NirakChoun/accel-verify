//! Text to tokens.

use crate::diagnostic::{Diagnostic, Span};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TokenKind {
    Word(String),
    Number(u64),
    LeftBracket,
    RightBracket,
    DotDot,
    Equals,
    EndOfLine,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
}

/// Every line ends with an `EndOfLine` token, including the last one.
pub fn lex(source: &str) -> (Vec<Token>, Vec<Diagnostic>) {
    let mut tokens = Vec::new();
    let mut errors = Vec::new();
    let mut at = 0;

    while let Some(c) = source[at..].chars().next() {
        let start = at;
        at += c.len_utf8();
        let kind = match c {
            '\n' => TokenKind::EndOfLine,
            c if c.is_whitespace() => continue,
            '#' => {
                at += length_while(&source[at..], |c| c != '\n');
                continue;
            }
            '[' => TokenKind::LeftBracket,
            ']' => TokenKind::RightBracket,
            '=' => TokenKind::Equals,
            '.' if source[at..].starts_with('.') => {
                at += 1;
                TokenKind::DotDot
            }
            '0'..='9' => {
                at += length_while(&source[at..], |c| c.is_ascii_alphanumeric());
                match source[start..at].parse() {
                    Ok(n) => TokenKind::Number(n),
                    Err(_) => {
                        errors.push(
                            Diagnostic::error("E001", start..at, "this isn't a valid number")
                                .help("write a whole number that fits in 64 bits"),
                        );
                        continue;
                    }
                }
            }
            c if c.is_ascii_alphabetic() || c == '_' => {
                at += length_while(&source[at..], |c| c.is_ascii_alphanumeric() || c == '_');
                TokenKind::Word(source[start..at].to_string())
            }
            c => {
                errors.push(Diagnostic::error(
                    "E001",
                    start..at,
                    format!("unexpected character `{c}`"),
                ));
                continue;
            }
        };
        tokens.push(Token {
            kind,
            span: start..at,
        });
    }
    if tokens.last().is_none_or(|t| t.kind != TokenKind::EndOfLine) {
        tokens.push(Token {
            kind: TokenKind::EndOfLine,
            span: source.len()..source.len(),
        });
    }
    (tokens, errors)
}

/// Bytes at the start of `text` whose characters all pass the test.
fn length_while(text: &str, test: impl Fn(char) -> bool) -> usize {
    text.find(|c| !test(c)).unwrap_or(text.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use TokenKind::*;

    fn kinds(source: &str) -> Vec<TokenKind> {
        lex(source).0.into_iter().map(|t| t.kind).collect()
    }

    #[test]
    fn splits_a_line() {
        assert_eq!(
            kinds("load x[0..64] # note"),
            [
                Word("load".into()),
                Word("x".into()),
                LeftBracket,
                Number(0),
                DotDot,
                Number(64),
                RightBracket,
                EndOfLine
            ]
        );
    }

    #[test]
    fn spans_match_the_text() {
        let source = "load  big_1";
        let (tokens, _) = lex(source);
        assert_eq!(&source[tokens[1].span.clone()], "big_1");
    }

    #[test]
    fn reports_and_continues() {
        let (tokens, errors) = lex("load $ é 12ab 99999999999999999999999 x");
        assert_eq!(errors.len(), 4);
        assert_eq!(tokens.len(), 3); // load, x, end of line
    }
}
