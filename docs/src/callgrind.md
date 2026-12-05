# Instruction count profiling with Callgrind

`hotpath-rs` can report how many instructions each measured function executed, using [Valgrind's Callgrind](https://valgrind.org/docs/manual/cl-manual.html). For a deterministic workload the counts repeat almost exactly from run to run, so a change of a few instructions per call stays visible where wall-clock timing is lost in noise. That makes them useful in two places:

- **Local optimization**: compare a function before and after a change, including functions that run in a few nanoseconds, where timer resolution and system noise hide the difference. See [Local performance optimization](#local-performance-optimization).
- **CI regression detection**: counts need no hardware performance counters and stay stable on shared GitHub-hosted runners. In [100 runs of an unchanged benchmark on GitHub Actions](/blog/rust-performance-benchmarking#why-benchmarks-are-noisy-on-github-actions-runners), wall-clock time varied almost 3x, while instruction counts varied by about 0.13%. See [hotpath-cloud CI](#hotpath-cloud-ci).

Instruction counts measure the userspace instructions the program executed. They are not CPU cycles, and they do not capture memory latency, kernel work, or time spent waiting on I/O or locks. They complement timing and [allocation profiling](memory_profiling.md) rather than replace them: fewer instructions usually means less work, but not necessarily a proportionally faster program.

**Platform support:** x86_64 and ARM64 Linux, ARM64 with the [patched Valgrind build](#arm64-linux). On macOS, use an [ARM64 Linux container](#running-locally-on-macos). On other platforms the feature compiles and falls back to the standard timing report. Counts are comparable only within one architecture: the same code executes a different number of instructions on x86_64 and ARM64.

## Running under Callgrind

Install Valgrind for your platform ([x86_64 Linux](#x86_64-linux), [ARM64 Linux](#arm64-linux), [macOS](#running-locally-on-macos)), then enable the `hotpath-callgrind` feature:

`Cargo.toml`
```toml
[features]
hotpath = ["hotpath/hotpath"]
hotpath-callgrind = ["hotpath", "hotpath/hotpath-callgrind"]
```

and run the program under Callgrind, for example through Cargo's target runner:

```bash
CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUNNER="valgrind -q --tool=callgrind --instr-atstart=no" \
  cargo run --release --features=hotpath-callgrind
```

On ARM64 Linux, the variable is `CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_RUNNER`. [`--instr-atstart=no`](#callgrind-options) skips Callgrind's simulation of program startup, which hotpath does not count anyway.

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

`Avg` is instructions per call, shown to two decimals below 1,000. In the JSON report this is the `functions_icount` section; select it with `HOTPATH_REPORT=functions-icount` and judge it in a [policy file](./regression_policy.md) under `[functions.icount]`.

The same build run natively prints the usual timing report, so one binary serves both runs. Callgrind slows the program down by tens of times or more, so under Valgrind hotpath measures no durations at all (every time sampling rate is forced to `0.0`, even with an explicit `HOTPATH_REPORT=functions-timing`). To get timing and instruction counts in one report, [merge](#timing-and-instruction-counts-in-one-report) a native run's report into the Callgrind run's.

## Local performance optimization

Timing a function that runs in a few nanoseconds is hard: the clock's resolution, CPU frequency changes and other processes are all larger than the change you want to see. The instruction counts of a deterministic workload barely move between runs, so a difference of a few instructions per call is a reliable signal. Change the code, rerun, compare `Avg`: this short loop suits iterative optimization, by hand or with an AI coding agent.

For example, this function counts the decimal digits of a number with a loop:

```rust
#[hotpath::measure]
fn decimal_len(mut n: u64) -> u32 {
    let mut len = 1;
    while n >= 10 {
        n /= 10;
        len += 1;
    }
    len
}

#[hotpath::main]
fn main() {
    let mut total = 0;
    for i in 0..100_000u64 {
        total += decimal_len(std::hint::black_box(i * 7_919));
    }
    std::hint::black_box(total);
}
```

and this version uses `checked_ilog10` instead:

```rust
#[hotpath::measure]
fn decimal_len(n: u64) -> u32 {
    n.checked_ilog10().map_or(1, |log| log + 1)
}
```

Run in an [ARM64 Linux container](#running-locally-on-macos) on an Apple M2 Pro, natively and under Callgrind:

| Version | Instructions per call | Native time per call |
|---|---|---|
| Loop | 56.30 | 7 ns |
| `checked_ilog10` | 47 | 6 ns |

The per-function counts were identical across runs. Native timing pointed the same way (`Total` about 750 µs vs 650 µs over three runs each), but at whole-nanosecond resolution per call, with a P95 of 42 ns for both versions. On x86_64 the same change goes from 67.02 to 35 instructions per call.

Two caveats apply:

- **Instructions are not time.** Instructions differ in cost, and memory access patterns matter more than instruction counts for many workloads. A 16% drop in instructions does not mean a 16% faster function; confirm a change that matters with a native timing run or a [merged report](#timing-and-instruction-counts-in-one-report).
- **Counts include instrumentation.** Each measured body runs inside a non-inlined marker function (see [What is counted](#what-is-counted)), which adds a few instructions per call and can change how the compiler optimizes the body. For very small functions, compare builds instrumented the same way, and do not read the count as the exact cost of the uninstrumented function.

## Platform setup

### x86_64 Linux

Ubuntu's own Valgrind package counts correctly; pin its version so counts stay comparable between runs, for example `sudo apt-get install -y valgrind=1:3.26.0-0ubuntu1` on Ubuntu 26.04 (the `ubuntu-26.04` GitHub runner).

### ARM64 Linux

Upstream Valgrind attributes inclusive instruction counts incorrectly on ARM64: it treats unconditional branches as calls and leaves some frames open after a return, so the inclusive counts hotpath reports come out wrong. Use the patched build from [hotpath-rs/valgrind](https://github.com/hotpath-rs/valgrind), a fork maintained by the hotpath-rs project (not affiliated with the Valgrind project) that fixes these issues. Its [README.hotpath](https://github.com/hotpath-rs/valgrind/blob/VALGRIND_3_28_0_HOTPATH_RS_2/README.hotpath) lists every change.

> **Note:** ARM64 support is a work in progress. We use the patched build ourselves and keep improving it; if you notice counts that look wrong or inconsistent, please [open an issue](https://github.com/hotpath-rs/hotpath/issues).

The [releases](https://github.com/hotpath-rs/valgrind/releases) carry Linux x86_64 and ARM64 archives built for `/opt/valgrind`. Install one with `sudo tar --zstd -xf valgrind-3.28.0.hotpath-rs-2-linux-arm64.tar.zst -C /opt` and add `/opt/valgrind/bin` to `PATH`. In GitHub Actions, [hotpath-rs/setup-valgrind](https://github.com/hotpath-rs/setup-valgrind) installs it; pin the action and the version:

```yaml
    runs-on: ubuntu-26.04-arm
    steps:
      - uses: hotpath-rs/setup-valgrind@v1.1.0
        with:
          version: 3.28.0.hotpath-rs-2
```

ARM64 needs hotpath `0.31.0` or newer. hotpath.rs accepts ARM64 instruction counts only from the patched builds (a `functions_icount.tool` such as `callgrind-3.28.0.hotpath-rs-2`) and refuses others at upload. [CI integration](./ci_integration.md#arm64-runners) has the full workflow changes for ARM64 runners.

### Running locally on macOS

Valgrind does not run on Apple Silicon, and hotpath counts instructions only on Linux. On a Mac, run the program in an ARM64 Linux container (Docker Desktop, OrbStack, or another runtime built on Apple's virtualization) with the [patched build](#arm64-linux). The container runs ARM64 code directly on the Mac's CPU, without the cross-architecture binary translation an x86_64 (`linux/amd64`) image needs. On an Apple M2 Pro with Docker Desktop, the same Callgrind run took:

| Workload | ARM64 container | x86_64 container | Slowdown |
|---|---|---|---|
| Small (36M instructions) | 0.4 s | 3.3 s | ~9x |
| Large (50x more work) | 3.9 s | 10.6 s | ~2.7x |

Translation adds about 3 seconds of startup to every run and roughly doubles the time Callgrind needs for the same work, so use an ARM64 image.

Build an image with the toolchain and the patched Valgrind:

`Dockerfile.callgrind`
```dockerfile
FROM rust:1-trixie
RUN apt-get update && apt-get install -y zstd && rm -rf /var/lib/apt/lists/*
RUN curl -fsSL https://github.com/hotpath-rs/valgrind/releases/download/VALGRIND_3_28_0_HOTPATH_RS_2/valgrind-3.28.0.hotpath-rs-2-linux-arm64.tar.zst \
    | tar --zstd -xf - -C /opt
ENV PATH=/opt/valgrind/bin:$PATH
ENV CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_RUNNER="valgrind -q --tool=callgrind --instr-atstart=no"
```

```bash
docker build --platform linux/arm64 -t hotpath-callgrind - < Dockerfile.callgrind
```

Then run the program from the project directory:

```bash
docker run --rm --platform linux/arm64 \
  -v "$PWD":/project -w /project \
  -v hotpath-cargo-registry:/usr/local/cargo/registry \
  -e CARGO_TARGET_DIR=target/linux-arm64 \
  hotpath-callgrind \
  cargo run --release --features=hotpath-callgrind
```

`CARGO_TARGET_DIR` keeps the Linux build apart from the macOS one in `target/`, and the named volume keeps downloaded crates between runs. Counts from the container are ARM64 counts: compare them with each other, not with x86_64 counts from CI, and pin the image's Rust version (for example `rust:1.99-trixie`) to the toolchain you compare against.

## What is counted

- **Instructions**: Callgrind's `Ir` event, the userspace instructions the program executed. Code running in the kernel (system calls) is not simulated and not counted.
- **Inclusive**: a function's count includes the instructions of the functions it calls, like timing totals. Nested measured functions are counted in each enclosing function, so the `% Total` column can add up to more than 100%. A recursive function's `Total` sums the inclusive counts of all its invocations, so it counts the same instructions once per nesting level and can exceed the program total.
- **Async functions** count the instructions executed while their body is polled. Work in tasks spawned with `tokio::spawn` runs elsewhere and is not part of the caller's count.
- **Calls** come from hotpath's own counters; `Avg` is `Total` divided by calls.
- **`% Total`** is relative to all instructions application threads executed between guard creation and drop. hotpath's background threads (collectors and samplers) are excluded.
- **Instrumentation**: every measured body runs inside a small `#[inline(never)]` marker function that Callgrind attributes the instructions to. Its call is part of each count, and the boundary can change how the compiler optimizes the body. hotpath's own recording runs outside the marker, so it is not in the function's own count, but it is in the counts of measured callers and in the total. In native runs of the same build the marker costs one extra call per measured invocation.
- **Not counted**: `measure_block!` blocks, measured functions that a `macro_rules!` generates from one source position (a warning names them), and sync `#[track_caller]` functions (a marker would break `Location::caller()`).

Counts are reproducible for deterministic workloads, closely but not guaranteed identical. Randomized hashing (`HashMap` with the default `RandomState`) and concurrent workloads can produce different counts between runs. Valgrind serializes thread execution, so counts from multi-threaded code may not represent native scheduling behavior. hotpath's background threads share the allocator with the measured code, so allocator state can move the counts of allocation-heavy functions slightly between runs.

## Timing and instruction counts in one report

A Callgrind run has no timing, and a native run has no instruction counts. **Merged** mode (native timing + Callgrind instruction counts in one report) runs the same build twice and combines the two: run it natively with a JSON report first, then under Callgrind with `HOTPATH_MERGE_REPORT` naming that report:

```bash
cargo build --release --example my_benchmark --features hotpath-alloc,hotpath-cloud,hotpath-callgrind

HOTPATH_OUTPUT_FORMAT=json HOTPATH_OUTPUT_PATH=native.json \
  target/release/examples/my_benchmark

HOTPATH_OUTPUT_FORMAT=json HOTPATH_OUTPUT_PATH=merged.json \
  HOTPATH_MERGE_REPORT=native.json \
  valgrind -q --tool=callgrind --instr-atstart=no \
  target/release/examples/my_benchmark
```

`merged.json` is the native report with the Callgrind run's instruction counts added, and `meta.run` set to `"merged"`:

- **Native sections**: timing, allocations, threads, channels, locks and every other section come from the native run. Both runs measure allocations; the native run's are kept.
- **Instruction counts** come from the Callgrind run, with its own call counts, which can differ slightly from the timing section's for a workload that is not deterministic.
- **Elapsed time** is the native run's on the timing and allocation sections, and never shown for the instruction counts, which were measured under Valgrind.

Both runs must do the same work: the same binary, arguments, environment, inputs and working directory, a fixed workload (fixed inputs and seeds, no network), and nothing the first run leaves behind (a database it fills, files it creates) changing the second. Merging needs the `hotpath-callgrind` and `hotpath-cloud` features (`hotpath` `0.30.0` or newer). The Callgrind run refuses a native report from a different run with `merge failed: ...`, see [Merge checks](#merge-checks).

## Comparing runs

Counts depend on the Valgrind version, the Rust toolchain and the target, so compare counts produced by the same three. The JSON report records the Valgrind build in the section's `tool` field (e.g. `callgrind-3.26.0`, or `callgrind-3.28.0.hotpath-rs-2` for the patched build) and the toolchain and OS in `meta`. When two reports differ in any of them, hotpath.rs still compares them: differences are reported and regressions are still calculated, but they cannot fail the pull request check, since they may come from the environment rather than the code. The comment carries the alert `functions_icount: environment mismatch (<reason>); potential regressions won't be judged for this run`. Pin all three in CI, as the [CI integration](./ci_integration.md#profiling-modes) workflows do. x86_64 and ARM64 counts are never comparable: a benchmark moved between architectures is compared with its old baseline under that alert until the default branch uploads a new one. Pin the rest of the runtime environment and dependencies too: libc versions, compiler flags and CPU-specific code paths can all change counts. Counts may differ between local and CI environments, even for the same commit.

## hotpath-cloud CI

Reproducible counts let [hotpath-cloud](cloud_docs.md) judge changes in CPU work on shared GitHub runners, where timing is too noisy to judge small changes. The recommended setup is [merged mode](#timing-and-instruction-counts-in-one-report): build the benchmark with `hotpath-alloc,hotpath-cloud,hotpath-callgrind`, run it natively, then under Callgrind in a pinned environment, which uploads one merged report. Its instruction counts and allocations are judged under `[functions.icount]` and `[functions.alloc]` of the [policy file](./regression_policy.md#functions-instructions), and its native timing is shown next to them. [CI integration](./ci_integration.md#profiling-modes) has the workflows; the [AI setup](./cloud_docs.md#ai-setup-recommended) picks merged mode for suitable new benchmarks on its own.

## Advanced configuration and troubleshooting

### Callgrind options

Callgrind has two separate switches, and two similarly named options set where they start:

- **Instrumentation** (`--instr-atstart`, default `yes`) decides whether Callgrind simulates the program at all. It is what makes Callgrind slow. hotpath turns it on at guard creation and off at guard drop.
- **Collection** (`--collect-atstart`, default `yes`) is a per-thread flag that decides whether a thread's instructions are added to the counts while instrumentation is on. Whenever instrumentation is switched on or off, Callgrind resets every thread's flag to the `--collect-atstart` value.

hotpath counts only what runs between guard creation and drop. At guard creation it discards everything counted so far (program startup, dynamic loading, guard setup). At guard drop it writes its dump and stops instrumenting, so report building and uploading are not counted either. `--instr-atstart=no` is optional and recommended: the program runs uninstrumented, at a fraction of Callgrind's cost, until the guard turns instrumentation on.

Do not pass these options:

- **`--collect-atstart=no` and `--toggle-collect`.** hotpath relies on application threads collecting by default, and turns collection off only for its own background threads by flipping their flag once per session. With `--collect-atstart=no`, application threads never collect, so measured functions get no instructions, and the flip turns hotpath's background threads on instead, leaving a total made of profiler overhead. `--toggle-collect=<function>` flips the same per-thread flags on entry to and exit from matching functions, which breaks the counts in the same way.
- **Extra dumps: `--dump-before`, `--dump-after`, `--dump-every-bb`**, and dump requests from the program (`CALLGRIND_DUMP_STATS`) or from `callgrind_control --dump`. Callgrind numbers its dumps in order, and hotpath reads its own by number, so an extra dump makes the report unavailable with `Callgrind dump ... was not written by hotpath`.
- **`--separate-threads=yes`**: it writes one file per thread, so hotpath finds no dump to read.

### Output files

Callgrind writes `callgrind.out.<pid>` at exit, and each hotpath session's dump as `callgrind.out.<pid>.<n>` next to it, in the working directory. With a custom `--callgrind-out-file`, set `HOTPATH_CALLGRIND_OUT_FILE` to the same value (`%p` and `%q{VAR}` are expanded like Valgrind does). If hotpath cannot find its dump, the report says `icount - report unavailable: failed to read Callgrind dump ...`.

### Merge checks

The Callgrind run refuses a native report that does not belong to it: a different `hotpath` version, benchmark, `rustc`, OS, working directory, git commit or branch, policy file or CI run, a report that is not from a native run, or one without timing (a sampling rate of `0`). It also refuses when it did not count any instructions itself. A refused merge prints `merge failed: ...` with the reason and exits with status 1, whatever `HOTPATH_UPLOAD` says; it writes no report, uploads nothing and leaves an existing output file untouched. A program that panics skips the merge.

### Build requirements

Attribution reads function symbols from Callgrind's output, so the binary must keep its symbol table: release builds work by default, but not with `strip = "symbols"` (or `strip = true`) in the profile.
