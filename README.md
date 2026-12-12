# ansible-rs — Ansible playbook runner in Rust

[![CI and parity checks](https://github.com/louismarie/ansible-rs/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/louismarie/ansible-rs/actions/workflows/ci.yml) · [CLI reference](REFERENCE.md) · [Compatibility report](PARITY.md) · [MIT license](LICENSE)

Preview which hosts and tasks an Ansible playbook will touch. Run YAML plays with INI or YAML inventories, Jinja2 templates, tags, check mode and file diffs.

**Plan a deployment across 10,000 hosts in 18.87 ms** on a GitHub Actions runner. Median of nine runs with the release binary.

[![Playbook planning benchmark. 100 hosts in 1.21 ms, 1,000 hosts in 2.63 ms, 10,000 hosts in 18.87 ms.](benchmarks/latency.svg)](benchmarks/samples.json)

## Preview a playbook

With stable Rust and Cargo installed, run these commands in a POSIX shell.

```sh
git clone https://github.com/louismarie/ansible-rs.git
cd ansible-rs
cargo build --locked --release --bin ansible-rs
./target/release/ansible-rs plan -i examples/inventory.ini examples/site.yml --json
```

Both web hosts should match. The plan reports two host-task executions and makes no changes.

[Example inputs](examples/) · [More commands and examples](REFERENCE.md)

## Ansible vs ansible-rs on 1,000 hosts

[![ansible-rs 4.23 ms compared with ansible-playbook 580.33 ms.](benchmarks/comparison.svg)](benchmarks/comparison.json)

Both commands read the same inventory and [playbook](examples/site.yml). The Rust JSON plan and `ansible-playbook --list-hosts --list-tasks` returned the same 1,000 host names and task name. The output formats differ. Neither command executes the play.

The median was **4.23 ms** for `ansible-rs` and **580.33 ms** for ansible-playbook [core 2.22.1]. Each command ran once to warm up, then ten times in alternating order on the same Linux runner (AMD EPYC 7763 64-Core Processor). These times include process startup. A long-running service can behave differently.

[View the run](https://github.com/louismarie/ansible-rs/actions/runs/49001664175) · [Raw samples](benchmarks/comparison.json) · [Comparison script](scripts/compare.py)

To repeat the comparison, install `ansible-core==2.22.1`, build the release binary and run `python3 scripts/compare.py`.

## Performance benchmark

The planner reads an INI inventory, matches the `web` group and counts one task per host. This measures local planning only. It opens no SSH connections.

| Input | Median | Min–max |
|:---|---:|---:|
| 100 hosts | 1.21 ms | 1.18–1.30 ms |
| 1,000 hosts | 2.63 ms | 2.60–2.76 ms |
| 10,000 hosts | 18.87 ms | 18.61–19.33 ms |

[GitHub Actions run](https://github.com/louismarie/ansible-rs/actions/runs/49000206244) · [Raw timings](benchmarks/samples.json) · [Benchmark script](scripts/benchmark.py) · [Source at measurement](https://github.com/louismarie/ansible-rs/tree/0d095e61b7429426699b57fe1c772097484e174e)

Measured on 2026-12-12 with Intel(R) Xeon(R) 6975P-C, Linux x86_64 and Rust 1.100.1. Each size gets one warm-up and nine timed processes. Elapsed time includes CLI startup, file I/O and output. Compilation, input generation and result checks happen outside the timer. Runner load and filesystem caching can affect results.

To repeat after building, use Python 3.9+ or [run the workflow](https://github.com/louismarie/ansible-rs/actions/workflows/benchmark.yml).

```sh
python3 scripts/benchmark.py
```

The script saves `samples.json` and `latency.svg` under `target/benchmark/`.

## Compatibility and limits

242 cases cover inventory resolution, playbooks, roles, modules and reruns. The [earlier Ansible comparison](https://github.com/louismarie/ansible-rs/blob/bf670bdc54c6bbd550c8bbcd9d4ac77937a4eb5a/PARITY.md) ran 231 cases against `ansible-playbook`. Check third-party collections, dynamic inventories and remote hosts separately.

[Browse test cases](parity/manifest.json) · [Read the results](PARITY.md) · [Verification script](scripts/verify-parity.sh)

This independent project has no affiliation with the upstream developers or trademark owners.
