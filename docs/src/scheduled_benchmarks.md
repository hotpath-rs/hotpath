# Scheduled benchmarks in GitHub Actions

Run benchmarks on a schedule and get notified about performance regressions through GitHub issues.

`hotpath-cloud` compares each scheduled run with the previous one and reports regressions according to your [performance policy](#configuring-regression-policies). Scheduled benchmarks run independently of pull request checks, so they add no overhead to your pull request CI pipeline.

Use them to:

- run benchmarks that are too slow or expensive for every pull request
- monitor the performance of the default branch continuously
- detect changes caused by dependency, compiler or infrastructure upgrades
- start monitoring performance without changing how pull requests are reviewed

<!-- TODO: screenshot of a recurring regression issue, docs/src/images/cloud-regression-issue.webp -->

## Scheduled benchmarks vs. pull request benchmarks

| | Scheduled | [Pull request](ci_integration.md) |
|---|---|---|
| Trigger | A cron schedule, or a manual run | Every push to a pull request |
| Baseline | The previous scheduled run | The base branch |
| Notification | A GitHub issue per branch | A comment on the pull request |
| Can block merging | No | Yes, with a [required check](ci_integration.md#failing-the-job) |
| [Performance budgets](performance_budgets.md) | Yes | Yes |
| Best for | Slow benchmarks, monitoring the default branch, upgrades | Catching a regression before it is merged |

Use either one alone, or both. They keep separate baselines, even for the same benchmark name.

## Setup

Install the GitHub App, add the `hotpath-cloud` feature and commit a policy file, as described in the [CI integration setup](ci_integration.md#setup). Then add the workflow below.

### GitHub Actions workflow

Save it as its own file, such as `.github/workflows/scheduled-benchmark.yml`. It requires `hotpath` `0.34.0` or newer.

```yaml
name: Scheduled benchmark

on:
  schedule:
    - cron: "23 4 * * *" # every day at 04:23 UTC
  workflow_dispatch:

# Avoid overlapping benchmark runs on the same branch.
concurrency:
  group: ${{ github.workflow }}-${{ github.ref }}
  cancel-in-progress: false

jobs:
  benchmark:
    name: scheduled benchmark
    # Instruction counts depend on the Valgrind build, the Rust toolchain and
    # the OS, so all three are pinned.
    runs-on: ubuntu-26.04
    timeout-minutes: 30
    permissions:
      contents: read
      id-token: write # the upload authenticates with the job's OIDC token
    env:
      HOTPATH_SCHEDULED: "true" # manual runs join the scheduled runs
      HOTPATH_BENCHMARK: my_benchmark
      HOTPATH_USER_METADATA: runner=Linux-X64,toolchain=1.99.0,profile=release,valgrind=3.26.0
      HOTPATH_OUTPUT_FORMAT: json
    steps:
      - uses: actions/checkout@v4
      - uses: dtolnay/rust-toolchain@master
        with:
          toolchain: "1.99.0"
      - uses: Swatinem/rust-cache@v2
      - name: Install valgrind
        run: |
          sudo apt-get update
          sudo apt-get install -y valgrind=1:3.26.0-0ubuntu1
          valgrind --version
      - name: Build benchmark
        run: |
          cargo build -q --release --example my_benchmark \
            --features hotpath-alloc,hotpath-cloud,hotpath-callgrind
      - name: Run benchmark natively
        env:
          HOTPATH_OUTPUT_PATH: ${{ runner.temp }}/native.json
        run: target/release/examples/my_benchmark
      - name: Run benchmark under Callgrind and upload the merged report
        env:
          HOTPATH_UPLOAD: fail-on-error
          HOTPATH_UPLOAD_RESPONSE_PATH: ${{ github.workspace }}/upload.json
          HOTPATH_OUTPUT_PATH: ${{ runner.temp }}/merged.json
          HOTPATH_MERGE_REPORT: ${{ runner.temp }}/native.json
          HOTPATH_CALLGRIND_OUT_FILE: ${{ runner.temp }}/callgrind.out.%p
        run: |
          valgrind -q --tool=callgrind --instr-atstart=no \
            --callgrind-out-file="$HOTPATH_CALLGRIND_OUT_FILE" \
            target/release/examples/my_benchmark
          test -s "$HOTPATH_UPLOAD_RESPONSE_PATH"
          jq -e '.meta.run == "merged" and (.functions_icount.data | length > 0) and (.functions_timing.data | length > 0)' \
            "$HOTPATH_OUTPUT_PATH" > /dev/null
```

The steps are the same as in the pull request workflow; [CI integration](ci_integration.md#pull-requests-from-the-same-repository) explains each of them. What is specific to scheduled runs:

- **A separate workflow file.** Adding `schedule:` to the pull request workflow is not enough: the `if:` condition of its job skips scheduled runs.
- **Several scheduled benchmarks.** Give each workflow its own `name:` and `HOTPATH_BENCHMARK` value. Workflows with the same name share a concurrency group, where GitHub can cancel a pending run even with `cancel-in-progress: false`.
- **No `issues: write`.** The hotpath-rs GitHub App creates the issues, not the workflow.
- **The default branch.** GitHub runs scheduled workflows only from the default branch, so merge the file first.
- **The time.** GitHub can delay or drop scheduled runs under high load, mostly at the start of an hour, so pick another minute. In a public repository, it disables them after 60 days without repository activity.
- **Compiler upgrades.** The toolchain is pinned, so a new compiler is measured when you change the version. An unpinned toolchain picks it up by itself. Either way, instruction counts from two compilers are compared with an [environment mismatch](callgrind.md#comparing-runs) alert.

### Testing the workflow

1. Merge the workflow, then start it with **Run workflow** in the repository's Actions tab.
2. Wait until the first run has uploaded its report. It has nothing to compare with, but it can already open an issue if it breaks a [performance budget](performance_budgets.md).
3. Start it again, and open the comparison on the [dashboard](https://hotpath.rs/app).

`HOTPATH_SCHEDULED: "true"` makes these manual runs part of the scheduled series. Each one is compared with the run before it and becomes the baseline of the next scheduled run. Without the variable, the report of a manual run is stored but not compared with anything, and it never becomes a baseline or opens an issue.

## How comparisons work

### Baselines and re-runs

A run is compared with the previous run of its series: the same benchmark name, branch and workflow file.

- The first run has no baseline. Its budgets are still checked.
- Renaming the workflow file or the repository starts a new series.
- A re-run is compared with the run before it, not with its own earlier attempt.
- A run that uploaded no report is skipped.
- Two runs of the same commit are compared too, which shows changes that do not come from your code.

### Gradual performance degradation

Each run is compared with the one before it, not with a fixed reference. With a threshold of 10% on instruction counts and no budgets:

| Run | Instructions | Change | Result |
|---|---|---|---|
| Monday | 1,000,000 | - | no baseline |
| Tuesday | 1,200,000 | +20% | issue opened |
| Wednesday | 1,200,000 | 0% | no notification |
| Thursday | 1,400,000 | +16.7% | comment added |
| Friday | 1,000,000 | -28.6% | no notification |

Wednesday reports no new regression, but it still executes 20% more instructions than Monday. Small changes can also add up: ten increases of 5% each stay below the threshold, and together they add 63%.

To catch this, set a [performance budget](performance_budgets.md). It is an absolute limit, so it is reported once the value crosses it, however small the last step was.

## Recurring regression issues

### Notification settings

Choose what opens an issue with **Recurring regression issues** on the repository's page on the [dashboard](https://hotpath.rs/app). Anyone with push access can change it.

| Setting | What is posted |
|---|---|
| Disabled | Nothing. Reports and comparisons stay on the dashboard. |
| All regressions (default) | Regressions in judged sections, and [newly broken budgets](performance_budgets.md#budgets-in-scheduled-runs). |
| Failures only | The same, but only from rules with `fail_check = true`. |

"Failures" refers to `fail_check` in your policy, not to failed GitHub Actions jobs. A regression in a scheduled run never fails the job, and `pr_check` has no effect on scheduled runs. A failed upload can still fail the job, depending on [`HOTPATH_UPLOAD`](ci_integration.md#failing-the-job).

### Configuring regression policies

Scheduled runs use the same [policy file](regression_policy.md) as pull requests. Judge what your environment measures reliably:

- **GitHub-hosted runners:** judge instruction counts and allocations, and keep timing informational.
- **Dedicated runners:** timing may be stable enough to judge too.

```toml
[functions.icount]
judged = true
fail_check = true
min_percent_change = 5

[functions.alloc]
judged = true
fail_check = true
min_percent_change = 20

# Shown next to the other results, never reported as a regression.
[functions.timing]
judged = false
```

`fail_check` is off by default for these sections and requires `judged = true`. It is on by default for budgets. With this policy, both All regressions and Failures only report the two judged sections. The thresholds are examples: [measure how much your benchmark varies](regression_policy.md#functions-instructions) between runs of one commit first.

Failures only does not filter noise by itself: a noisy section with `fail_check = true` still opens issues. Fix that in the policy, with a higher threshold or `judged = false`.

### Issue lifecycle

- All benchmarks on a branch share one issue, and each run with a new regression adds a comment. Each benchmark keeps its own history and baseline.
- Issues and comments are posted asynchronously, after the workflow has uploaded the report, usually within a minute.
- Runs without a new regression post nothing and do not close the issue.
- Close the issue once the regressions are fixed or accepted. The next regression opens a new one.
- Closing an issue does not reset the comparison baseline. A budget that remains broken does not trigger another notification as long as the previous scheduled report records the same breach, see [Budgets in scheduled runs](performance_budgets.md#budgets-in-scheduled-runs).

## Viewing benchmark history

On the benchmark's history page, set **Scope** to **Scheduled** to see these runs separately from pushes and pull requests. With the [CLI](agents_cli.md#cli-commands):

```bash
hotpath cloud reports --repo OWNER/NAME --benchmark my_benchmark --event schedule
```

## Troubleshooting

| What you see | Cause |
|---|---|
| No issue after a regression | The setting is Disabled, the section is not `judged`, or the setting is Failures only and the rule has no `fail_check = true`. |
| No issue for an instruction count regression under Failures only | The two runs differ in Valgrind version, `rustc` or OS. Such a regression never counts as a failure, see [Comparing runs](callgrind.md#comparing-runs). |
| No issue for a broken budget | The previous run already broke it, see [Budgets in scheduled runs](performance_budgets.md#budgets-in-scheduled-runs). |
| A message about recurring regression issues on the repository's page | GitHub refused the issue. Approve the Issues permission in the App's installation settings, enable issues in the repository, or unlock or close the locked issue. Pending comments are retried for 3 days. |
| The comparison reads "no baseline yet" | It is the first run of the series, the workflow file was renamed, or the previous report was deleted by the [reports history limit](terms.md#limits). In a busy repository, give an infrequent scheduled benchmark its own `HOTPATH_BENCHMARK` name: the latest report of every benchmark is always kept. |
| A manual run is not compared | `HOTPATH_SCHEDULED` is not set to `true`, or `hotpath` is older than `0.34.0`. |
| `upload failed: meta.git.ref is ... but the token was issued to ...` | The job checked out another branch than the one it was started for. |
| The workflow does not start | It is not on the default branch, or GitHub delayed, dropped or disabled it. |
