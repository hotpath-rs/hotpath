# hotpath-cloud FAQ

## What data can the GitHub App access?

The hotpath GitHub App has **no access to your code**. It requests only three permissions:

- **Pull requests: write** - to post the performance comment on a pull request.
- **Checks: write** - to optionally report the result of each benchmark as a `hotpath / <benchmark>` check.
- **Issues: write** - to open an issue when a [scheduled benchmark](scheduled_benchmarks.md) regresses. You can [disable these issues](scheduled_benchmarks.md#notification-settings).

The only data hotpath-cloud receives from your CI is the benchmark reports that your workflow uploads. See [CI integration](ci_integration.md#setup) for details.

## Which hotpath version does hotpath-cloud need?

`hotpath` `0.30.0` or newer. Upgrade the dependency before setting up the [CI integration](ci_integration.md).

## Can I use hotpath-rs without hotpath-cloud?

Yes. The core `hotpath-rs` library remains open source, and hotpath-cloud is an optional integration built on top of it. Everything the profiler does locally works without an account.

## Is it free? Will it stay free for open source?

Yes. Public repositories are free, and there will always be a free plan for them. Private repositories get a 30-day free trial and then need a paid plan: Private at $49 or Pro at $99 per repository per month. See [Pricing](/cloud#pricing).

## How long are benchmark reports kept?

Each repository keeps its 1,000 most recent benchmark reports, or 10,000 on the Pro plan; older ones are deleted. See [Limits](terms.md#limits).

## What happens to my CI if the hotpath-cloud backend is down?

Your CI keeps working, and you decide how strict it should be. With `HOTPATH_UPLOAD=enabled`, a failed upload only logs a warning and the job still passes, so a backend outage never blocks your pipeline. With `HOTPATH_UPLOAD=fail-on-error`, a failed upload fails the job.

Regressions and broken budgets never fail the job either. They are reported in the pull request comment, and they fail the pull request check only if your [regression policy](regression_policy.md#pull-request-check) says so. See [Failing the job](ci_integration.md#failing-the-job) for details.
