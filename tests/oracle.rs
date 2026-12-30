//! Compares the checker with a simulator that tries every order.

use accel_verify::checker::check;
use accel_verify::parser::parse;
use accel_verify::program::{Engine, Op, Program};
use std::collections::BTreeSet;

const BYTES: usize = 6;

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct World {
    memory: Vec<[usize; BYTES]>, // who wrote each byte last (0 = nobody)
    seen: Vec<Vec<usize>>,       // what each instruction read
}

fn execute(world: &mut World, op: &Op, id: usize) {
    for a in op.reads() {
        let bytes = a.range.start as usize..a.range.end as usize;
        world.seen[id].extend_from_slice(&world.memory[a.buffer][bytes]);
    }
    if let Some(a) = op.write() {
        let bytes = a.range.start as usize..a.range.end as usize;
        world.memory[a.buffer][bytes].fill(id + 1);
    }
}

/// Runs two in-order queues in every possible interleaving.
fn explore(
    world: World,
    dma: &[(usize, &Op)],
    compute: &[(usize, &Op)],
    out: &mut BTreeSet<World>,
) {
    if dma.is_empty() && compute.is_empty() {
        out.insert(world);
        return;
    }
    if let Some(((id, op), rest)) = dma.split_first() {
        let mut next = world.clone();
        execute(&mut next, op, *id);
        explore(next, rest, compute, out);
    }
    if let Some(((id, op), rest)) = compute.split_first() {
        let mut next = world;
        execute(&mut next, op, *id);
        explore(next, dma, rest, out);
    }
}

/// How the program ends, or `None` if that depends on the order.
fn only_result(program: &Program) -> Option<World> {
    let mut world = World {
        memory: vec![[0; BYTES]; program.buffers.len()],
        seen: vec![vec![]; program.ops.len()],
    };
    let ops: Vec<(usize, &Op)> = program.ops.iter().enumerate().collect();
    for phase in ops.split(|(_, op)| matches!(op, Op::Sync(_))) {
        let on = |engine| -> Vec<(usize, &Op)> {
            phase
                .iter()
                .copied()
                .filter(|(_, op)| op.engine() == Some(engine))
                .collect()
        };
        let mut results = BTreeSet::new();
        explore(world, &on(Engine::Dma), &on(Engine::Compute), &mut results);
        if results.len() > 1 {
            return None;
        }
        world = results.pop_first().expect("at least one order");
    }
    Some(world)
}

fn without(program: &Program, unwanted: impl Fn(&Op) -> bool) -> Program {
    Program {
        buffers: program.buffers.clone(),
        ops: program
            .ops
            .iter()
            .filter(|op| !unwanted(op))
            .cloned()
            .collect(),
    }
}

/// Removing every sync with a warning is safe, and removing one more is not.
/// Returns how many syncs had a warning, and how many are needed.
fn try_without_syncs(program: &Program, source: &str) -> (usize, usize) {
    let extra: Vec<_> = check(program)
        .into_iter()
        .filter(|d| d.code == "W202")
        .map(|d| d.span)
        .collect();
    let short = without(
        program,
        |op| matches!(op, Op::Sync(span) if extra.contains(span)),
    );
    assert!(
        only_result(&short).is_some(),
        "a sync with a warning was needed in:\n{source}"
    );

    // A sync on the last line waits for the end of the program, so it has no warning.
    let before_last = &short.ops[..short.ops.len().saturating_sub(1)];
    let mut needed = 0;
    for op in before_last.iter().filter(|op| matches!(op, Op::Sync(_))) {
        assert!(
            only_result(&without(&short, |other| other == op)).is_none(),
            "a sync that does nothing has no warning in:\n{source}"
        );
        needed += 1;
    }
    (extra.len(), needed)
}

#[test]
fn checker_and_oracle_agree() {
    let mut state = 99u64;
    let mut random = |limit: u64| {
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (state >> 33) % limit
    };
    let (mut races, mut clean, mut empty) = (0, 0, 0);
    let (mut extra_syncs, mut needed_syncs) = (0, 0);
    for _ in 0..40_000 {
        let mut source = String::from("buffer a 6\nbuffer b 6\n");
        for _ in 0..7 {
            let mut access = || {
                let start = random(6);
                let end = start + 1 + random(6 - start);
                format!("{}[{start}..{end}]", ["a", "b"][random(2) as usize])
            };
            let (x, y) = (access(), access());
            source += &match random(4) {
                0 => format!("load {x}\n"),
                1 => format!("store {x}\n"),
                2 => format!("compute {x} = {y}\n"),
                _ => "sync\n".to_string(),
            };
        }
        let program = parse(&source).expect("generated programs are valid");
        let found = check(&program);
        let reports = |code| found.iter().any(|d| d.code == code);
        let result = only_result(&program);
        assert_eq!(
            reports("E103"),
            result.is_none(),
            "they disagree about a race in:\n{source}"
        );
        let Some(world) = result else {
            races += 1;
            continue;
        };
        clean += 1;
        let (extra, needed) = try_without_syncs(&program, &source);
        extra_syncs += extra;
        needed_syncs += needed;
        let read_nothing = world.seen.iter().flatten().any(|&writer| writer == 0);
        assert_eq!(
            reports("E102"),
            read_nothing,
            "they disagree about an empty read in:\n{source}"
        );
        if read_nothing {
            empty += 1;
        }
    }
    // Make sure that the test saw plenty of every kind.
    let written = clean - empty;
    assert!(
        races > 2_000 && empty > 500 && written > 500,
        "{races} races, {empty} with empty reads, {written} fully correct"
    );
    assert!(
        extra_syncs > 2_000 && needed_syncs > 500,
        "{extra_syncs} extra syncs, {needed_syncs} needed"
    );
}
