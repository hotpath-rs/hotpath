# Instruction count profiling with Callgrind

`hotpath-rs` can report how many instructions each measured function executed, using [Valgrind's Callgrind](https://valgrind.org/docs/manual/cl-manual.html). For a deterministic workload the counts repeat almost exactly from run to run, so small changes stay visible where wall-clock timing is lost in noise. Use them to [optimize code locally](#local-performance-optimization) and to [catch regressions in CI](#hotpath-cloud-ci): in [100 runs of an unchanged benchmark on GitHub Actions](/blog/rust-performance-benchmarking#why-benchmarks-are-noisy-on-github-actions-runners), wall-clock time varied almost 3x, while instruction counts varied by about 0.13%.

Instruction counts measure the userspace instructions the program executed, not CPU cycles, memory latency, kernel work or time spent waiting on I/O or locks. They complement timing and [allocation profiling](memory_profiling.md): fewer instructions usually means less work, but not necessarily a proportionally faster program.

**Platform support:** x86_64 and ARM64 Linux, and Apple Silicon macOS through an ARM64 Linux container. On other platforms the feature compiles and falls back to the standard timing report.

## Installing Valgrind

### x86_64 Linux

Install your distribution's package. Pin its version where you compare counts over time, for example on Ubuntu 26.04 (the `ubuntu-26.04` GitHub runner):

```bash
sudo apt-get install -y valgrind=1:3.26.0-0ubuntu1
```

### ARM64 Linux

ARM64 needs the patched Valgrind build from [hotpath-rs/valgrind](https://github.com/hotpath-rs/valgrind), maintained by the hotpath-rs project: upstream Valgrind attributes inclusive counts incorrectly on ARM64 ([details](https://github.com/hotpath-rs/valgrind/blob/VALGRIND_3_28_0_HOTPATH_RS_2/README.hotpath)). Install it to `/opt/valgrind`:

```bash
sudo apt-get install -y zstd
curl -fsSL https://github.com/hotpath-rs/valgrind/releases/download/VALGRIND_3_28_0_HOTPATH_RS_2/valgrind-3.28.0.hotpath-rs-2-linux-arm64.tar.zst \
  | sudo tar --zstd -xf - -C /opt
export PATH=/opt/valgrind/bin:$PATH
```

In GitHub Actions, use [hotpath-rs/setup-valgrind](https://github.com/hotpath-rs/setup-valgrind) instead, as shown in [ARM64 runners](./ci_integration.md#arm64-runners). ARM64 needs hotpath `0.31.0` or newer.

> **Note:** ARM64 support is experimental. We use the patched build ourselves and keep improving it; if you notice counts that look wrong or inconsistent, please [open an issue](https://github.com/hotpath-rs/hotpath/issues).

### Running locally on macOS

Valgrind does not run on macOS, so run the program in an ARM64 Linux container (Docker Desktop, OrbStack or similar) with the patched build. Use an ARM64 image: an x86_64 (`linux/amd64`) image runs under binary translation, which on an Apple M2 Pro made the same Callgrind runs 2.7 to 9 times slower.

`Dockerfile.callgrind`
```dockerfile
FROM rust:1-trixie
RUN apt-get update && apt-get install -y zstd && rm -rf /var/lib/apt/lists/*
RUN curl -fsSL https://github.com/hotpath-rs/valgrind/releases/download/VALGRIND_3_28_0_HOTPATH_RS_2/valgrind-3.28.0.hotpath-rs-2-linux-arm64.tar.zst \
    | tar --zstd -xf - -C /opt
ENV PATH=/opt/valgrind/bin:$PATH
ENV CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_RUNNER="valgrind -q --tool=callgrind --instr-atstart=no"
```

Build the image once, then run the program from the project directory:

```bash
docker build --platform linux/arm64 -t hotpath-callgrind - < Dockerfile.callgrind

docker run --rm --platform linux/arm64 \
  -v "$PWD":/project -w /project \
  -v hotpath-cargo-registry:/usr/local/cargo/registry \
  -e CARGO_TARGET_DIR=target/linux-arm64 \
  hotpath-callgrind \
  cargo run --release --features=hotpath-callgrind
```

`CARGO_TARGET_DIR` keeps the Linux build apart from the macOS one, and the named volume caches downloaded crates.

## Running under Callgrind

Enable the `hotpath-callgrind` feature:

`Cargo.toml`
```toml
[features]
hotpath = ["hotpath/hotpath"]
hotpath-alloc = ["hotpath", "hotpath/hotpath-alloc"]
hotpath-callgrind = ["hotpath", "hotpath/hotpath-callgrind"]
```

and run the program under Callgrind through Cargo's target runner:

```bash
CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUNNER="valgrind -q --tool=callgrind --instr-atstart=no" \
  cargo run --release --features=hotpath-callgrind
```

On ARM64 Linux, the variable is `CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_RUNNER`. The same build run natively prints the usual timing report.

Under Callgrind, the `icount` (instruction count) report replaces the timing report:

```
icount - Inclusive instructions executed per function (Callgrind Ir).
Total: 39,730,412
+------------------------------+-------+-----------+------------+---------+
| Function                     | Calls | Avg       | Total      | % Total |
+------------------------------+-------+-----------+------------+---------+
| instructions::recursive      | 4     | 4,500,564 | 18,002,258 | 45.31%  |
+------------------------------+-------+-----------+------------+---------+
| instructions::async_fn       | 2     | 7,200,797 | 14,401,595 | 36.25%  |
+------------------------------+-------+-----------+------------+---------+
| instructions::free_fn        | 2     | 1,800,012 | 3,600,024  | 9.06%   |
+------------------------------+-------+-----------+------------+---------+
```

In the JSON report this is the `functions_icount` section; select it with `HOTPATH_REPORT=functions-icount` and judge it in a [policy file](./regression_policy.md) under `[functions.icount]`. Callgrind writes `callgrind.out.<pid>` files to the working directory; if you pass a custom `--callgrind-out-file`, set `HOTPATH_CALLGRIND_OUT_FILE` to the same value. Do not pass `--collect-atstart=no` or `--toggle-collect`: hotpath manages collection itself.

## Local performance optimization

Nanosecond-scale performance improvements can be difficult to detect reliably with wall-clock timing. Instruction counts provide a more reproducible metric, making them particularly useful for optimizing small, fast functions and measuring incremental changes in computational work.

## What is counted

- **Scope**: only what runs between guard creation and drop, on application threads. Program startup, report building and hotpath's background threads are excluded.
- **Inclusive**: a function's count includes the functions it calls, like timing totals, so nested measured functions make `% Total` add up to more than 100%. A recursive function's `Total` counts the same instructions once per nesting level and can exceed the program total.
- **Async functions** count the instructions executed while their body is polled. Work in tasks spawned with `tokio::spawn` is not part of the caller's count.
- **`Avg`** is `Total` divided by calls, shown to two decimals below 1,000.
- **Instrumentation**: each measured body runs inside a small non-inlined marker function, once per call (per poll for async functions). Its few instructions are part of each count, and it can change how the compiler optimizes the body. For very small functions, compare builds instrumented the same way rather than reading the count as the cost of uninstrumented code. Natively, the marker costs one extra call.
- **Not counted**: `measure_block!` blocks, measured functions a `macro_rules!` generates from one source position (a warning names them), and sync `#[track_caller]` functions.

Counts are reproducible for deterministic workloads, closely but not guaranteed identical. Randomized hashing (`HashMap` with the default `RandomState`), concurrent workloads and allocator state can move them slightly between runs. Valgrind runs threads one at a time, so counts from multi-threaded code may not reflect native scheduling.

## Timing and instruction counts in one report

Under Callgrind hotpath measures no timing, and a native run has no instruction counts. **Merged** mode runs the same build twice and combines the two: natively with a JSON report first, then under Callgrind with `HOTPATH_MERGE_REPORT` naming that report:

```bash
cargo build --release --example my_benchmark --features hotpath-alloc,hotpath-cloud,hotpath-callgrind

HOTPATH_OUTPUT_FORMAT=json HOTPATH_OUTPUT_PATH=native.json \
  target/release/examples/my_benchmark

HOTPATH_OUTPUT_FORMAT=json HOTPATH_OUTPUT_PATH=merged.json \
  HOTPATH_MERGE_REPORT=native.json \
  valgrind -q --tool=callgrind --instr-atstart=no \
  target/release/examples/my_benchmark
```

`merged.json` is the native report (timing, allocations and every other section) with the Callgrind run's instruction counts added, and `meta.run` set to `"merged"`. Both runs must do the same work: the same binary, arguments, environment, inputs and working directory, with fixed inputs and seeds, and nothing the first run leaves behind changing the second.

Merging needs the `hotpath-callgrind` and `hotpath-cloud` features (`hotpath` `0.30.0` or newer). If the native report comes from a different build, checkout, benchmark or CI run, or has no timing, the Callgrind run prints `merge failed: ...` with the reason, exits with status 1 and writes no report.

## Comparing runs

Counts depend on the Valgrind version, the Rust toolchain and the target, so compare counts produced by the same three, and pin them in CI. x86_64 and ARM64 counts are never comparable, and local counts may differ from CI's even for the same commit. The JSON report records the Valgrind build in the section's `tool` field (e.g. `callgrind-3.26.0` or `callgrind-3.28.0.hotpath-rs-2`) and the toolchain and OS in `meta`.

When two reports differ in any of them, hotpath.rs still compares them, but their regressions cannot fail the pull request check. The comment carries the alert `functions_icount: environment mismatch (<reason>); potential regressions won't be judged for this run`. A benchmark moved between architectures is compared with its old baseline under that alert until the default branch uploads a new one.

## hotpath-cloud CI

[hotpath-cloud](cloud_docs.md) judges instruction counts on shared GitHub runners, where timing is too noisy to judge small changes. The recommended setup is [merged mode](#timing-and-instruction-counts-in-one-report) in a pinned environment: its instruction counts and allocations are judged under `[functions.icount]` and `[functions.alloc]` of the [policy file](./regression_policy.md#functions-instructions), and its native timing is shown next to them. [CI integration](./ci_integration.md#profiling-modes) has the workflows, including [ARM64 runners](./ci_integration.md#arm64-runners); hotpath.rs accepts ARM64 instruction counts only from the patched Valgrind build. The [AI setup](./cloud_docs.md#ai-setup-recommended) picks merged mode for suitable new benchmarks on its own.

## Build requirements

hotpath reads function symbols from Callgrind's output, so the binary must keep its symbol table: release builds work by default, but not with `strip = "symbols"` (or `strip = true`) in the profile.
