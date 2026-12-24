use accel_verify::checker::check;
use accel_verify::diagnostic::{Diagnostic, Severity};
use accel_verify::parser::parse;
use std::process::ExitCode;

fn main() -> ExitCode {
    let files: Vec<String> = std::env::args().skip(1).collect();
    if files.is_empty() {
        eprintln!("usage: accel-verify <file>...");
        return ExitCode::from(2);
    }
    let (mut errors, mut warnings) = (0, 0);
    for file in &files {
        let source = match std::fs::read_to_string(file) {
            Ok(text) => text,
            Err(e) => {
                eprintln!("accel-verify: can't read {file}: {e}");
                return ExitCode::from(2);
            }
        };
        for d in diagnose(&source) {
            println!("{}", d.render(file, &source));
            match d.severity {
                Severity::Error => errors += 1,
                Severity::Warning => warnings += 1,
            }
        }
    }
    println!(
        "{} files, {errors} errors, {warnings} warnings",
        files.len()
    );
    if errors > 0 {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    }
}

fn diagnose(source: &str) -> Vec<Diagnostic> {
    match parse(source) {
        Ok(program) => check(&program),
        Err(errors) => errors,
    }
}
