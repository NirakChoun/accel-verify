//! Runs the real program, the way a user or a CI job does.

use std::process::{Command, Output, Stdio};

fn tool(arguments: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_accel-verify"));
    command.args(arguments);
    command
}

fn run(arguments: &[&str]) -> (Option<i32>, String, String) {
    let Output {
        status,
        stdout,
        stderr,
    } = tool(arguments).output().expect("the program starts");
    let text = |bytes| String::from_utf8(bytes).expect("the output is text");
    (status.code(), text(stdout), text(stderr))
}

#[test]
fn exit_codes_tell_the_result() {
    let (code, out, _) = run(&["examples/good.acc"]);
    assert_eq!(
        (code, out.as_str()),
        (Some(0), "1 file, 0 errors, 0 warnings\n")
    );

    let (code, out, _) = run(&["examples/bad.acc", "examples/good.acc"]);
    assert_eq!(code, Some(1));
    assert!(out.ends_with("2 files, 2 errors, 0 warnings\n"));
}

#[test]
fn one_missing_file_does_not_hide_the_others() {
    let (code, out, err) = run(&["missing.acc", "examples/bad.acc"]);
    assert_eq!(code, Some(2));
    assert!(err.contains("can't read missing.acc"));
    assert!(out.contains("error[E103]"));
}

#[test]
fn knows_its_options() {
    let (code, out, _) = run(&["--help"]);
    assert!(code == Some(0) && out.contains("usage: accel-verify"));
    let (code, out, _) = run(&["--version"]);
    assert!(code == Some(0) && out.starts_with("accel-verify "));
    let (code, _, err) = run(&["--nope"]);
    assert!(code == Some(2) && err.contains("unknown option --nope"));
    assert_eq!(run(&[]).0, Some(2));
}

#[test]
fn survives_a_reader_that_stops_early() {
    // Much more output than a pipe can hold, so the write must notice.
    let file = format!("{}/long.acc", env!("CARGO_TARGET_TMPDIR"));
    std::fs::write(&file, "laod x\n".repeat(3_000)).expect("the temporary folder is writable");

    let mut child = tool(&[&file])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the program starts");
    drop(child.stdout.take());
    let done = child.wait_with_output().expect("the program ends");
    assert_eq!(done.status.code(), Some(1));
    assert!(done.stderr.is_empty(), "it must not panic");
}
