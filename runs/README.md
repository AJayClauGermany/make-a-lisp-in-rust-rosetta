# Measurement runs

One directory per run, written by `cargo xtask bench` (run time) or `cargo
xtask measure` (every other metric) and committed
so the published tables can be reproduced and compared:

```text
runs/<yyyymmdd>-<hhmmss>-<host>/results.json
```

Ids sort chronologically. `cargo xtask report` generates `results.md`,
`scorecards.md` and `explorer.md` under `docs/src/` from the newest runs that
measured each thing, and `cargo xtask compare <a> <b>` prints the change in run
time between any two. The file records the host, toolchain, commit and
exact command alongside the numbers, so a run
from a different machine is still useful as long as it is read as such. The
layout is described on the
[benchmarking page](../docs/src/benchmarking.md#the-run-file).

Do not edit a run after the fact; record a new one.
