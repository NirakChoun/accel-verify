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

fn order_matters(program: &Program) -> bool {
    let mut world = World {
        memory: vec![[0; BYTES]; program.buffers.len()],
        seen: vec![vec![]; program.ops.len()],
    };
    let ops: Vec<(usize, &Op)> = program.ops.iter().enumerate().collect();
    for phase in ops.split(|(_, op)| matches!(op, Op::Sync)) {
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
            return true;
        }
        world = results.pop_first().expect("at least one order");
    }
    false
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
    let (mut races, mut clean) = (0, 0);
    for _ in 0..20_000 {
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
        let reported = check(&program).iter().any(|d| d.code == "E103");
        let real = order_matters(&program);
        assert_eq!(reported, real, "they disagree about:\n{source}");
        if real { races += 1 } else { clean += 1 }
    }
    // Make sure that the test saw plenty of both kinds.
    assert!(
        races > 2_000 && clean > 2_000,
        "{races} races, {clean} clean"
    );
}
