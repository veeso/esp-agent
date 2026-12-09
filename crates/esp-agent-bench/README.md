# esp-agent-bench

Host benchmarks for [`esp-agent`](https://crates.io/crates/esp-agent), measured
with criterion on regular computers. The crate is not published. Run every group
with `just bench_all`, or one with `just bench <group>`. `just baseline_host` also scores the frozen quality cases
and counts allocations; see the [baseline](https://esp-agent.veeso.dev/baseline.html).
