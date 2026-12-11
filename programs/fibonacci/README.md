# fibonacci

A small SP1 program (computes the n-th Fibonacci number) used to test Orcyn end to end with a single proof request. It started from the SP1 project template.

| Path | What it is |
|---|---|
| `program/` | The guest program that runs inside the zkVM |
| `lib/` | The Fibonacci function, shared by guest and host |
| `script/` | Host tools: execute or prove locally (`main`), write an input file (`stdin`), print the verifying key (`vkey`), EVM proofs (`evm`) |

Needs [Rust](https://rustup.rs/) and the [SP1 toolchain](https://docs.succinct.xyz/docs/sp1/getting-started/install).

```bash
cd script
cargo run --release -- --execute                          # run without proving, print cycles
cargo run --release --bin stdin -- --n 1000 --out stdin.bin
orcyn prove --elf ../target/elf-compilation/riscv64im-succinct-zkvm-elf/release/fibonacci-program \
            --stdin stdin.bin --watch                     # prove it on Orcyn
```
