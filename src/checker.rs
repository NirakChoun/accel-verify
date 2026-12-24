//! The rules.

use crate::diagnostic::Diagnostic;
use crate::intervals::IntervalSet;
use crate::program::{Access, Engine, Op, Program};

/// Every problem in the program, in the order of the text.
pub fn check(program: &Program) -> Vec<Diagnostic> {
    let mut found = Vec::new();
    let mut written = vec![IntervalSet::default(); program.buffers.len()];
    let mut used = vec![false; program.buffers.len()];
    let mut phase: Vec<InFlight> = Vec::new();

    for op in &program.ops {
        let Some(engine) = op.engine() else {
            phase.clear();
            continue;
        };
        for access in op.reads() {
            used[access.buffer] = true;
            check_bounds(program, access, &mut found);
            check_initialized(program, access, &written, &mut found);
            check_race(program, &phase, access, engine, false, &mut found);
        }
        if let Some(access) = op.write() {
            used[access.buffer] = true;
            check_bounds(program, access, &mut found);
            check_race(program, &phase, access, engine, true, &mut found);
            written[access.buffer].insert(access.range.clone());
        }
        remember(&mut phase, op, engine);
    }

    for (buffer, used) in program.buffers.iter().zip(used) {
        if !used {
            found.push(Diagnostic::warning(
                "W201",
                buffer.span.clone(),
                format!("buffer `{}` is never used", buffer.name),
            ));
        }
    }
    found.sort_by_key(|d| d.span.start);
    found
}

/// An access that may still be running.
struct InFlight<'a> {
    access: &'a Access,
    engine: Engine,
    writes: bool,
}

fn remember<'a>(phase: &mut Vec<InFlight<'a>>, op: &'a Op, engine: Engine) {
    phase.extend(op.reads().iter().map(|access| InFlight {
        access,
        engine,
        writes: false,
    }));
    phase.extend(op.write().map(|access| InFlight {
        access,
        engine,
        writes: true,
    }));
}

fn check_bounds(program: &Program, access: &Access, found: &mut Vec<Diagnostic>) {
    let buffer = &program.buffers[access.buffer];
    if access.range.end > buffer.size {
        found.push(
            Diagnostic::error(
                "E101",
                access.span.clone(),
                format!("access goes past the end of `{}`", buffer.name),
            )
            .label(format!("ends at byte {}", access.range.end))
            .related(buffer.span.clone(), format!("has {} bytes", buffer.size)),
        );
    }
}

fn check_initialized(
    program: &Program,
    access: &Access,
    written: &[IntervalSet],
    found: &mut Vec<Diagnostic>,
) {
    let buffer = &program.buffers[access.buffer];
    let inside = access.range.start..access.range.end.min(buffer.size);
    if let Some(gap) = written[access.buffer].first_gap(inside) {
        found.push(
            Diagnostic::error(
                "E102",
                access.span.clone(),
                format!("`{}` is read before it is written", buffer.name),
            )
            .label(format!("bytes {}..{} hold no data yet", gap.start, gap.end)),
        );
    }
}

fn check_race(
    program: &Program,
    phase: &[InFlight],
    access: &Access,
    engine: Engine,
    writes: bool,
    found: &mut Vec<Diagnostic>,
) {
    let conflict = phase.iter().find(|other| {
        other.engine != engine
            && other.access.buffer == access.buffer
            && (writes || other.writes)
            && overlap(other.access, access)
    });
    let Some(other) = conflict else { return };

    let verb = |writes| if writes { "writes" } else { "reads" };
    let done = if writes { "written" } else { "read" };
    let still = if other.writes { "write" } else { "read" };
    let name = &program.buffers[access.buffer].name;
    found.push(
        Diagnostic::error(
            "E103",
            access.span.clone(),
            format!(
                "`{name}` is {done} while the {} engine may still {still} it",
                other.engine.name()
            ),
        )
        .label(format!("{} {} here", engine.name(), verb(writes)))
        .related(
            other.access.span.clone(),
            format!(
                "{} {} here, and nothing waits for it",
                other.engine.name(),
                verb(other.writes)
            ),
        )
        .help("put a `sync` between the two lines"),
    );
}

fn overlap(a: &Access, b: &Access) -> bool {
    a.range.start < b.range.end && b.range.start < a.range.end
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::parse;

    fn codes(source: &str) -> Vec<&'static str> {
        let program = parse(source).expect("test programs must parse");
        check(&program).iter().map(|d| d.code).collect()
    }

    const TWO: &str = "buffer x 64\nbuffer y 64\n";

    fn two(rest: &str) -> Vec<&'static str> {
        codes(&format!("{TWO}{rest}"))
    }

    #[test]
    fn accepts_a_correct_program() {
        assert!(
            two("load x[0..64]\nsync\ncompute y[0..64] = x[0..64]\nsync\nstore y[0..64]")
                .is_empty()
        );
    }

    #[test]
    fn finds_a_missing_sync() {
        assert_eq!(two("load x[0..64]\ncompute y[0..64] = x[0..64]"), ["E103"]);
        assert_eq!(
            two("load x[0..64]\nsync\ncompute y[0..64] = x[0..64]\nstore y[0..8]"),
            ["E103"]
        );
        assert_eq!(
            two("load x[0..64]\nsync\ncompute y[0..8] = x[0..8]\nload x[4..6]"),
            ["E103"]
        );
    }

    #[test]
    fn different_bytes_never_race() {
        assert!(two("load x[0..32]\nsync\nload x[32..64]\ncompute y[0..8] = x[0..32]").is_empty());
    }

    #[test]
    fn one_engine_never_races_with_itself() {
        assert_eq!(two("load x[0..64]\nstore x[0..64]"), ["W201"]);
    }

    #[test]
    fn finds_reads_of_empty_bytes() {
        assert_eq!(
            two("load x[0..32]\nsync\ncompute y[0..64] = x[0..64]"),
            ["E102"]
        );
    }

    #[test]
    fn finds_access_past_the_end() {
        assert_eq!(
            two("load x[0..65]\nsync\ncompute y[0..64] = x[0..64]"),
            ["E101"]
        );
    }
}
