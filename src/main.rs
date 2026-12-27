use accel_verify::checker::check;
use accel_verify::diagnostic::{Diagnostic, Severity};
use accel_verify::parser::parse;
use std::fmt::Write as _;
use std::io::{ErrorKind, Write as _};
use std::process::ExitCode;

const USAGE: &str = "\
Finds races and bad accesses in accelerator programs before they run.

usage: accel-verify <file>...

  -h, --help     show this text
  -V, --version  show the version

exit code: 0 no errors, 1 errors found, 2 a file can't be read";

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let (text, code) = match arguments.first().map(String::as_str) {
        Some("-h" | "--help") => (format!("{USAGE}\n"), 0),
        Some("-V" | "--version") => (format!("accel-verify {}\n", env!("CARGO_PKG_VERSION")), 0),
        Some(option) if option.starts_with('-') => {
            eprintln!("accel-verify: unknown option {option}, try --help");
            return ExitCode::from(2);
        }
        Some(_) => check_files(&arguments),
        None => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    match std::io::stdout().write_all(text.as_bytes()) {
        // Whoever reads the output may stop early, as `head` does.
        Err(e) if e.kind() != ErrorKind::BrokenPipe => {
            eprintln!("accel-verify: can't write the output: {e}");
            ExitCode::from(2)
        }
        _ => ExitCode::from(code),
    }
}

/// Everything to print, and the exit code.
fn check_files(files: &[String]) -> (String, u8) {
    let mut text = String::new();
    let (mut checked, mut errors, mut warnings) = (0, 0, 0);
    for file in files {
        let source = match std::fs::read_to_string(file) {
            Ok(source) => source,
            Err(e) => {
                eprintln!("accel-verify: can't read {file}: {e}");
                continue;
            }
        };
        checked += 1;
        for d in diagnose(&source) {
            // Writing to a String can't fail, so the result is ignored.
            let _ = writeln!(text, "{}", d.render(file, &source));
            match d.severity {
                Severity::Error => errors += 1,
                Severity::Warning => warnings += 1,
            }
        }
    }
    let _ = writeln!(
        text,
        "{}, {}, {}",
        count(checked, "file"),
        count(errors, "error"),
        count(warnings, "warning")
    );
    let code = if checked < files.len() {
        2
    } else {
        u8::from(errors > 0)
    };
    (text, code)
}

fn count(n: usize, word: &str) -> String {
    format!("{n} {word}{}", if n == 1 { "" } else { "s" })
}

fn diagnose(source: &str) -> Vec<Diagnostic> {
    match parse(source) {
        Ok(program) => check(&program),
        Err(errors) => errors,
    }
}
