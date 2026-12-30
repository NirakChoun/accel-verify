//! Tokens to a `Program`.

use crate::diagnostic::{Diagnostic, Span};
use crate::lexer::{Token, TokenKind, lex};
use crate::program::{Access, Buffer, Op, Program};
use std::collections::{HashMap, HashSet};

/// Returns the program, or every syntax error found.
pub fn parse(source: &str) -> Result<Program, Vec<Diagnostic>> {
    let (tokens, mut errors) = lex(source);
    let mut parser = Parser {
        buffers: Vec::new(),
        by_name: HashMap::new(),
        ops: Vec::new(),
    };
    let bad_text: Vec<usize> = errors.iter().map(|e| e.span.start).collect();
    // Buffers whose own declaration is wrong. Their uses aren't a second mistake.
    let mut broken: HashSet<&str> = HashSet::new();
    let mut line_start = 0;
    for line in tokens.split_inclusive(|t| t.kind == TokenKind::EndOfLine) {
        let line_end = line.last().map_or(line_start, |t| t.span.end);
        // The lexer already explained this line, so the parser stays quiet.
        let explained = bad_text
            .iter()
            .any(|at| (line_start..line_end).contains(at));
        line_start = line_end;

        // A mistake ends this line, and the next line starts fresh.
        let result = if explained {
            Err(None)
        } else {
            parser.line(&mut Cursor { rest: line }).map_err(Some)
        };
        let Err(error) = result else { continue };
        broken.extend(declared_name(line));
        errors.extend(
            error.filter(|e| !(e.code == "E005" && broken.contains(&source[e.span.clone()]))),
        );
    }
    if errors.is_empty() {
        Ok(Program {
            buffers: parser.buffers,
            ops: parser.ops,
        })
    } else {
        errors.sort_by_key(|e| e.span.start);
        Err(errors)
    }
}

/// The name in `buffer <name> ...`, even if the rest of the line is wrong.
fn declared_name(line: &[Token]) -> Option<&str> {
    let mut kinds = line.iter().map(|t| &t.kind);
    match (kinds.next()?, kinds.next()?) {
        (TokenKind::Word(word), TokenKind::Word(name)) if word == "buffer" => Some(name),
        _ => None,
    }
}

struct Parser {
    buffers: Vec<Buffer>,
    by_name: HashMap<String, usize>,
    ops: Vec<Op>,
}

impl Parser {
    fn line(&mut self, line: &mut Cursor) -> Result<(), Diagnostic> {
        if line.at_end() {
            return Ok(()); // empty, or only a comment
        }
        let (word, span) = line.word("an instruction")?;
        match word {
            "buffer" => {
                let (name, name_span) = line.word("a buffer name")?;
                let (size, size_span) = line.number("a size in bytes")?;
                line.end()?;
                if size == 0 {
                    return Err(Diagnostic::error(
                        "E003",
                        size_span,
                        "a buffer can't be empty",
                    ));
                }
                self.declare(name, size, name_span)?;
            }
            "load" => {
                let access = self.access(line)?;
                line.end()?;
                self.ops.push(Op::Load(access));
            }
            "store" => {
                let access = self.access(line)?;
                line.end()?;
                self.ops.push(Op::Store(access));
            }
            "compute" => {
                let output = self.access(line)?;
                line.expect(&TokenKind::Equals, "`=`")?;
                let mut inputs = vec![self.access(line)?];
                while !line.at_end() {
                    inputs.push(self.access(line)?);
                }
                self.ops.push(Op::Compute { output, inputs });
            }
            "sync" => {
                line.end()?;
                self.ops.push(Op::Sync(span));
            }
            other => {
                return Err(Diagnostic::error(
                    "E002",
                    span,
                    format!("unknown instruction `{other}`"),
                )
                .help("use buffer, load, store, compute or sync"));
            }
        }
        Ok(())
    }

    fn declare(&mut self, name: &str, size: u64, span: Span) -> Result<(), Diagnostic> {
        if let Some(&first) = self.by_name.get(name) {
            return Err(
                Diagnostic::error("E004", span, format!("`{name}` is declared twice"))
                    .related(self.buffers[first].span.clone(), "first declared here"),
            );
        }
        self.by_name.insert(name.to_string(), self.buffers.len());
        self.buffers.push(Buffer {
            name: name.to_string(),
            size,
            span,
        });
        Ok(())
    }

    /// name [ start .. end ]
    fn access(&self, line: &mut Cursor) -> Result<Access, Diagnostic> {
        let (name, name_span) = line.word("a buffer name")?;
        let Some(&buffer) = self.by_name.get(name) else {
            return Err(
                Diagnostic::error("E005", name_span, format!("`{name}` isn't declared"))
                    .help(format!("add `buffer {name} <size>` above this line")),
            );
        };
        line.expect(&TokenKind::LeftBracket, "`[`")?;
        let (start, start_span) = line.number("the first byte")?;
        line.expect(&TokenKind::DotDot, "`..`")?;
        let (end, end_span) = line.number("the end of the range")?;
        let close = line.expect(&TokenKind::RightBracket, "`]`")?;
        if start >= end {
            return Err(Diagnostic::error(
                "E003",
                start_span.start..end_span.end,
                "this range is empty",
            )
            .help("the end must be larger than the start"));
        }
        Ok(Access {
            buffer,
            range: start..end,
            span: name_span.start..close.end,
        })
    }
}

/// Walks over the tokens of one line.
struct Cursor<'a> {
    rest: &'a [Token],
}

impl<'a> Cursor<'a> {
    fn at_end(&self) -> bool {
        matches!(
            self.rest,
            [] | [
                Token {
                    kind: TokenKind::EndOfLine,
                    ..
                },
                ..
            ]
        )
    }

    /// Takes the next token if `read` accepts it.
    fn take<T>(
        &mut self,
        wanted: &str,
        read: impl Fn(&'a TokenKind) -> Option<T>,
    ) -> Result<(T, Span), Diagnostic> {
        let (first, rest) = match self.rest.split_first() {
            Some(pair) => pair,
            None => {
                return Err(Diagnostic::error(
                    "E002",
                    0..0,
                    format!("expected {wanted}"),
                ));
            }
        };
        match read(&first.kind) {
            Some(value) => {
                self.rest = rest;
                Ok((value, first.span.clone()))
            }
            None => Err(Diagnostic::error(
                "E002",
                first.span.clone(),
                format!("expected {wanted}"),
            )),
        }
    }

    fn word(&mut self, wanted: &str) -> Result<(&'a str, Span), Diagnostic> {
        self.take(wanted, |k| match k {
            TokenKind::Word(w) => Some(w.as_str()),
            _ => None,
        })
    }

    fn number(&mut self, wanted: &str) -> Result<(u64, Span), Diagnostic> {
        self.take(wanted, |k| match k {
            TokenKind::Number(n) => Some(*n),
            _ => None,
        })
    }

    fn expect(&mut self, kind: &TokenKind, wanted: &str) -> Result<Span, Diagnostic> {
        self.take(wanted, |k| (k == kind).then_some(()))
            .map(|(_, span)| span)
    }

    fn end(&mut self) -> Result<(), Diagnostic> {
        self.expect(&TokenKind::EndOfLine, "the end of the line")
            .map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn codes(source: &str) -> Vec<&'static str> {
        match parse(source) {
            Ok(_) => vec![],
            Err(errors) => errors.iter().map(|e| e.code).collect(),
        }
    }

    #[test]
    fn accepts_a_full_program() {
        let p = parse("buffer x 8\nbuffer y 8\nload x[0..8]\nsync\n\ncompute y[0..8] = x[0..8] x[0..4]\nstore y[0..8]")
            .expect("valid program");
        assert_eq!(p.buffers.len(), 2);
        assert_eq!(p.ops.len(), 4);
        assert_eq!(p.ops[2].reads().len(), 2);
    }

    #[test]
    fn reports_every_bad_line() {
        let source = "buffer x 0\nbuffer x 8\nbuffer x 9\nlaod x[0..1]\nload y[0..1]\nload x[3..3]\nload x[0..1] 5\nload x[0";
        assert_eq!(
            codes(source),
            ["E003", "E004", "E002", "E005", "E003", "E002", "E002"]
        );
    }

    #[test]
    fn one_mistake_gives_one_error() {
        assert_eq!(codes("buffer x 12ab"), ["E001"]);
        assert_eq!(codes("buffer x 0\nload x[0..4]\nstore x[0..4]"), ["E003"]);
        assert_eq!(codes("buffer x 12ab\nload x[0..4]"), ["E001"]);
        // Mistakes that have nothing to do with it are still reported.
        assert_eq!(
            codes("buffer x 0\nload y[0..4]\nload x[4..4]\nlaod"),
            ["E003", "E005", "E002"]
        );
        // The declaration must come first, so this use is a mistake of its own.
        assert_eq!(codes("load x[0..4]\nbuffer x 0"), ["E005", "E003"]);
    }

    #[test]
    fn random_text_never_panics() {
        let pieces = [
            "load ", "x", "[", "]", "..", "0", "9", "\n", "é", "compute ", "=", "buffer ", "#", " ",
        ];
        let mut state = 7u64;
        for _ in 0..20_000 {
            let mut source = String::new();
            for _ in 0..12 {
                state = state
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                source.push_str(pieces[(state >> 33) as usize % pieces.len()]);
            }
            if let Err(errors) = parse(&source) {
                for e in errors {
                    e.render("random", &source);
                }
            }
        }
    }
}
