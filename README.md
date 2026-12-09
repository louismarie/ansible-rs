# ansible-rs

> **Independent clean-room Rust reimplementation targeting compatibility with ansible/ansible (`ansible-playbook`, Python).**
> Not affiliated with or endorsed by the upstream project or trademark holders.

Drop-in Rust playbook runner compatible with Ansible inventory, YAML playbooks, Jinja2 templates, and core modules.
**Why:** Python/Paramiko serialization and fork overhead make Ansible playbooks slow across fleets of 50+ servers.

---

## Copy-Paste Prompt to Accelerate Development (Claude Code / Codex / Gemini CLI / Antigravity / Cursor)

Paste this prompt directly into your coding agent after cloning the repo to implement the next highest-impact feature and prove 100% parity automatically:

```text
Clone and work on https://github.com/louismarie/ansible-rs.

1. Read AGENTS.md, PARITY.md, and parity/manifest.json first.
2. Run `./scripts/verify-parity.sh` to see the current parity score, failing/unimplemented cases, and stability checks.
3. Pick the highest-priority unimplemented parity category from PARITY.md (or add real edge-case fixtures recorded from the upstream oracle: `ansible-playbook -i inventory.ini playbook.yml --check --diff`).
4. Implement the missing behavior in pure, idiomatic Rust inside `crates/ansible_rs-core` and wire it into `crates/ansible_rs-cli`:
   - Zero `unsafe` code, zero `.unwrap()`/`.expect()` in library code, deterministic outputs.
   - Add unit tests, proptest fuzz/property tests, and differential parity cases proving exact behavioral equivalence.
5. Run `./scripts/verify-parity.sh` (which runs `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, the differential parity harness, and updates `PARITY.md`).
6. Do not mark the task done until every gate passes with zero regressions. Open a PR with the before/after PARITY.md diff and benchmark numbers (`./scripts/bench.sh`).
```

---

## Live Parity Score & Benchmarks (v0.2.0)

- **Recorded Parity Corpus:** **`16/16` cases (100.0%)** — **`255/255` behavioral assertions passing** (see [PARITY.md](./PARITY.md))
- **Unit & Property Stability Suite:** **35 tests** (26 core unit tests + 7 `proptest` fuzz & idempotency invariant tests + 2 CLI end-to-end tests), zero `unsafe`, zero `.unwrap()`/`.expect()` in `ansible_rs-core`
- **Release Benchmark (`./scripts/bench.sh`):**
  - `25` full parity iterations (`16` fixtures/iter = `400` full inventory + playbook + local sandbox/idempotency runs) in **~1.15 s** (**~45.9 ms/iter**, **~2.9 ms/fixture**)
  - Zero-overhead native binary (`ansible-rs --version` startup < 5 ms)

---

## CLI Usage

```bash
# Run a playbook locally with check mode, unified diffs, host limit, tags, and extra vars
ansible-rs playbook -i inventory.ini site.yml \
  --check --diff \
  --limit "web:&prod:!canary" \
  --tags deploy \
  --skip-tags slow \
  -e env=prod \
  --connection local

# Emit Ansible-compatible JSON inventory (`_meta.hostvars` + groups)
ansible-rs inventory -i inventory.ini --list

# Inspect a single host's resolved variables or group hierarchy graph
ansible-rs inventory -i inventory.yml --host web01.prod
ansible-rs inventory -i inventory.yml --graph
```

---

## Parity & Stability Verification Harness

Every feature in this repository is gated by a **differential parity harness** (`crates/ansible_rs-parity`) and **property-based stability tests** (`proptest`):

- **Oracle:** Official `ansible-playbook` / `ansible-inventory` oracle (host Python or Docker via `ANSIBLE_ORACLE_IMAGE`) comparing inventory host/group variable resolution, Jinja2 rendering, task planning, unified diffs, and idempotent filesystem state
- **Modes:**
  - `cargo run -p ansible_rs-parity -- verify` — runs the Rust engine against all 16 recorded fixtures & invariants, regenerating `PARITY.md` and `parity/parity-report.json`.
  - `cargo run -p ansible_rs-parity -- verify --live-oracle` — diffs against upstream `ansible-playbook`/`ansible-inventory` when available on host or via `ANSIBLE_ORACLE_IMAGE`.
  - `./scripts/verify-parity.sh` — full local & CI quality gate (`fmt`, `clippy -D warnings`, unit tests, `proptest` fuzzing, parity harness, release build).
  - `./scripts/bench.sh` — reproducible release latency benchmark across the full parity corpus.

### Parity Matrix Targets

- [x] Inventory parsing (INI + YAML), host ranges (`web[01:05]`, stride, alpha, Cartesian), host patterns (`:`, `:&`, `:!`, wildcards, regex, subscripts), `:children` hierarchy, `group_vars`/`host_vars` precedence, `ansible-inventory --list` JSON
- [x] Playbook YAML parsing & execution: plays (`pre_tasks`, `tasks`, `post_tasks`, `handlers`), `when`, `loop`/`with_items`, `register`, `set_fact`, `changed_when`, `failed_when`, `notify`/`listen`, `meta: flush_handlers`, `tags`/`--skip-tags`, `ignore_errors`, `block`/`rescue`/`always`
- [x] Jinja2 expression & template rendering parity (`default`, `to_json`, `to_nice_json`, `to_yaml`, `b64encode`, `b64decode`, `regex_replace`, `combine`, `bool`, `lower`, `upper`, `join`, `split`, `basename`, `dirname`)
- [x] Core local idempotent modules: `file`, `copy`, `template`, `lineinfile`, `stat`, `debug`, `set_fact`, `assert`, `command`/`shell` + `--check` / `--diff` mode + idempotency (second run = 0 changed)
- [ ] Roles & `import_tasks` / `include_tasks` loader + `lookup` plugins
- [ ] Native async parallel SSH execution + system modules (`package`/`apt`, `service`/`systemd`, `user`, `group`)
- [ ] Fallback hook to Python modules for rare community collections

See [PARITY.md](./PARITY.md) for the live auto-generated scoreboard.

## Workspace Layout

```text
ansible-rs/
├── crates/
│   ├── ansible_rs-core/     # Pure Rust engine + unit tests + proptest fuzzing (#![forbid(unsafe_code)])
│   ├── ansible_rs-cli/      # Drop-in CLI binary (`ansible-rs playbook`, `ansible-rs inventory`)
│   └── ansible_rs-parity/   # Differential oracle runner, normalizers, PARITY.md generator
├── parity/
│   ├── manifest.json          # Fixture registry, categories, oracle metadata
│   └── fixtures/              # 16 realistic inputs & golden assertions
├── scripts/
│   ├── verify-parity.sh       # Complete verification gate (used by CI & agents)
│   └── bench.sh               # Release performance benchmark
├── AGENTS.md                  # Rules & workflow for AI coding agents
├── PARITY.md                  # Auto-generated parity scoreboard
└── .github/workflows/ci.yml   # Automated CI gate
```

## Quickstart

```bash
cargo test --workspace
./scripts/verify-parity.sh
./scripts/bench.sh
```

## License

[MIT](./LICENSE)
