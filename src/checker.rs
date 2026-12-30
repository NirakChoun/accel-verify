//! The rules.

use crate::diagnostic::{Diagnostic, Span};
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
    for span in unneeded_syncs(program) {
        found.push(
            Diagnostic::warning("W202", span.clone(), "this `sync` isn't needed")
                .label("no engine has to wait here")
                .help("remove it, so the engines can keep working at the same time"),
        );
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

impl InFlight<'_> {
    /// Can the order of the two change a result?
    fn conflicts_with(&self, access: &Access, engine: Engine, writes: bool) -> bool {
        self.engine != engine
            && self.access.buffer == access.buffer
            && (writes || self.writes)
            && overlap(self.access, access)
    }
}

/// Syncs that can all be removed together without adding a race.
///
/// Walks forward and keeps a sync only when an instruction conflicts with something
/// before it. The latest sync that separates the two is kept, because it can also
/// separate the most later conflicts.
fn unneeded_syncs(program: &Program) -> Vec<&Span> {
    let mut unneeded = Vec::new();
    // Accesses since the last sync that we keep.
    let mut running: Vec<InFlight> = Vec::new();
    // Undecided syncs, and how many of the accesses above come before each.
    let mut undecided: Vec<(usize, &Span)> = Vec::new();
    let mut work_since_sync = false;

    for op in &program.ops {
        if let Op::Sync(span) = op {
            if work_since_sync {
                undecided.push((running.len(), span));
            } else {
                unneeded.push(span); // nothing new to wait for
            }
            work_since_sync = false;
            continue;
        }
        work_since_sync = true;

        let mut new = Vec::new();
        if let Some(engine) = op.engine() {
            remember(&mut new, op, engine);
        }
        if let Some(&(before, _)) = undecided.last() {
            let needed = running[..before].iter().any(|old| {
                new.iter()
                    .any(|n| old.conflicts_with(n.access, n.engine, n.writes))
            });
            if needed {
                undecided.pop();
                unneeded.extend(undecided.drain(..).map(|(_, span)| span));
                running.drain(..before);
            }
        }
        running.append(&mut new);
    }
    if !work_since_sync {
        undecided.pop(); // the last line may wait for the whole program to finish
    }
    unneeded.extend(undecided.into_iter().map(|(_, span)| span));
    unneeded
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
    let conflict = phase
        .iter()
        .find(|other| other.conflicts_with(access, engine, writes));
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
    fn finds_syncs_that_do_nothing() {
        // Nothing before it, and twice in a row.
        assert_eq!(two("sync\nload x[0..8]\nload y[0..8]"), ["W202"]);
        assert_eq!(
            two("load x[0..8]\nsync\nsync\ncompute y[0..8] = x[0..8]"),
            ["W202"]
        );
        // One engine already works in order.
        assert_eq!(
            codes("buffer x 8\nload x[0..8]\nsync\nstore x[0..8]"),
            ["W202"]
        );
        // Either sync would be enough, so only one is extra.
        assert_eq!(
            two("load x[0..8]\nsync\nload x[8..16]\nsync\ncompute y[0..8] = x[0..8]"),
            ["W202"]
        );
    }

    #[test]
    fn allows_a_sync_at_the_end() {
        assert!(codes("buffer x 8\nload x[0..8]\nsync").is_empty());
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
