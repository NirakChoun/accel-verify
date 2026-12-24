//! What went wrong, where, and how to show it.

use std::fmt::Write;
use std::ops::Range;

/// A range of bytes in the source text.
pub type Span = Range<usize>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    pub severity: Severity,
    pub code: &'static str,
    pub message: String,
    /// The main place, and a short note for it.
    pub span: Span,
    pub label: String,
    /// A second place that explains the problem.
    pub related: Option<(Span, String)>,
    pub help: Option<String>,
}

impl Diagnostic {
    pub fn error(code: &'static str, span: Span, message: impl Into<String>) -> Self {
        Diagnostic {
            severity: Severity::Error,
            code,
            message: message.into(),
            span,
            label: String::new(),
            related: None,
            help: None,
        }
    }

    pub fn warning(code: &'static str, span: Span, message: impl Into<String>) -> Self {
        Diagnostic {
            severity: Severity::Warning,
            ..Self::error(code, span, message)
        }
    }

    pub fn label(mut self, text: impl Into<String>) -> Self {
        self.label = text.into();
        self
    }

    pub fn related(mut self, span: Span, text: impl Into<String>) -> Self {
        self.related = Some((span, text.into()));
        self
    }

    pub fn help(mut self, text: impl Into<String>) -> Self {
        self.help = Some(text.into());
        self
    }

    /// The full message, in the style of the Rust compiler.
    pub fn render(&self, file: &str, source: &str) -> String {
        let main = Location::find(source, &self.span);
        let second = self
            .related
            .as_ref()
            .map(|(span, text)| (Location::find(source, span), text));
        let widest = second.as_ref().map_or(0, |(l, _)| l.line).max(main.line);
        let width = widest.to_string().len();
        let blank = " ".repeat(width);

        let kind = match self.severity {
            Severity::Error => "error",
            Severity::Warning => "warning",
        };
        let mut out = String::new();
        // Writing to a String can't fail, so the results are ignored.
        let _ = writeln!(out, "{kind}[{}]: {}", self.code, self.message);
        let _ = writeln!(out, "{blank}--> {file}:{}:{}", main.line, main.column);
        let _ = writeln!(out, "{blank} |");
        main.draw(&mut out, width, '^', &self.label);
        if let Some((location, text)) = second {
            let _ = writeln!(out, "{blank} |");
            location.draw(&mut out, width, '-', text);
        }
        if let Some(help) = &self.help {
            let _ = writeln!(out, "{blank} = help: {help}");
        }
        out
    }
}

struct Location<'a> {
    line: usize,
    column: usize,
    text: &'a str,
    length: usize,
}

impl<'a> Location<'a> {
    fn find(source: &'a str, span: &Span) -> Self {
        let start = span.start.min(source.len());
        let line_start = source[..start].rfind('\n').map_or(0, |i| i + 1);
        let line_end = source[start..]
            .find('\n')
            .map_or(source.len(), |i| start + i);
        let end = span.end.clamp(start, line_end);
        Location {
            line: source[..start].matches('\n').count() + 1,
            column: source[line_start..start].chars().count() + 1,
            text: &source[line_start..line_end],
            length: source[start..end].chars().count().max(1),
        }
    }

    fn draw(&self, out: &mut String, width: usize, mark: char, label: &str) {
        let _ = writeln!(out, "{:>width$} | {}", self.line, self.text);
        let pad = " ".repeat(self.column - 1);
        let marks = mark.to_string().repeat(self.length);
        let line = format!("{:width$} | {pad}{marks} {label}", "");
        let _ = writeln!(out, "{}", line.trim_end());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn points_at_the_right_characters() {
        let source = "buffer x 64\nload x[0..99]\n";
        let shown = Diagnostic::error("E101", 17..25, "too far")
            .label("here")
            .render("a.acc", source);
        assert_eq!(
            shown,
            "error[E101]: too far\n --> a.acc:2:6\n  |\n2 | load x[0..99]\n  |      ^^^^^^^^ here\n"
        );
    }

    #[test]
    fn survives_the_end_of_the_file() {
        let shown = Diagnostic::error("E001", 5..5, "nothing here").render("a.acc", "load ");
        assert!(shown.contains("a.acc:1:6"));
    }
}
