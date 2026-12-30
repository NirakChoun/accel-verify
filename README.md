# accel-verify

A static checker for small accelerator programs. It finds data races, reads of unwritten memory and out-of-bounds accesses before the program runs, and explains them like the Rust compiler does.

```text
error[E103]: `x` is read while the dma engine may still write it
 --> examples/bad.acc:4:20
  |
4 | compute y[0..64] = x[0..64]
  |                    ^^^^^^^^ compute reads here
  |
3 | load x[0..64]
  |      -------- dma writes here, and nothing waits for it
  = help: put a `sync` between the two lines
```

I built it from a guided project to practice Rust: enums and exhaustive matching, errors as values, borrowing, and property testing.

## Quick Start

You need Rust 1.85 or newer. There are no dependencies.

```sh
cargo install --path .
accel-verify examples/good.acc
accel-verify examples/bad.acc
```

The exit code is 0 for no errors, 1 for errors in the program, and 2 if a file can't be read. The other files are still checked. That makes it easy to use in CI.

## The Language

An accelerator has a DMA engine that moves data and a compute engine that does math. They run at the same time, and only `sync` makes them wait for each other.

| Instruction | Engine | Meaning |
| --- | --- | --- |
| `buffer x 64` | none | Declare a buffer of 64 bytes |
| `load x[0..64]` | DMA | Write bytes 0 to 63 of `x` |
| `store x[0..64]` | DMA | Read bytes 0 to 63 of `x` |
| `compute y[0..64] = x[0..64]` | compute | Read `x`, write `y` |
| `sync` | both | Wait for everything before it |

## What It Checks

| Code | Problem |
| --- | --- |
| `E101` | An access goes past the end of its buffer |
| `E102` | A buffer is read before it is written |
| `E103` | Two engines use the same bytes at the same time, and at least one writes |
| `W201` | A buffer is never used |
| `W202` | A `sync` isn't needed, because no two engines conflict across it |

You can remove every `sync` with a `W202` warning at once without adding a race. A `sync` after the last instruction gets no warning, because it can wait for the whole program to finish.

`E001` to `E005` are syntax errors. One bad line doesn't hide the others, so you see all syntax errors in one run.

## What's Inside

| File | What it does |
| --- | --- |
| `lexer.rs` | Text to tokens, each with its byte position |
| `parser.rs` | Tokens to a valid program, or a list of errors |
| `program.rs` | The program, with every name resolved |
| `intervals.rs` | Set of byte ranges that joins neighbors |
| `checker.rs` | The rules |
| `diagnostic.rs` | Error messages with source lines and arrows |

## Testing

`cargo test` runs the unit tests, runs the real program to check its output and exit codes, and compares the checker with a brute-force simulator. The simulator runs 40,000 random programs in every possible order of the two engines. If the order changes a result, there is a race, and the checker must agree. If there is no race, both must also agree on whether a read finds unwritten bytes. The simulator also checks `W202`: without the extra `sync` lines there is still no race, and removing one more adds a race.

These programs are small: two buffers of 6 bytes and 7 instructions. Agreement is strong evidence, not a proof.

GitHub Actions runs the formatter, Clippy and all tests on every pull request.

## Limits

- No loops, and every range must be a plain number
- Two engines, each running its own instructions in order
- Each access is compared with all others since the last `sync` that is needed, so very long programs without one get slow
