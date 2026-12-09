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

## Live Parity Score & Benchmarks (v0.3.0)

- **Live Upstream Oracle Parity (`ansible-core 2.22.1` + Docker OpenSSH):** **`66/66` cases (100.0%)** — **`2,919/2,919` individual behavioral assertions passing** (`63` cases diffed live against `ansible-playbook`, `ansible-inventory`, and `ansible-vault`, see [PARITY.md](./PARITY.md))
- **End-to-End Speedup vs Python `ansible-core 2.22.1`:**
  - **Overall live suite (`63` cases):** **8.08 s vs 749.14 s** (**`92.7x` speedup**)
  - **1,000-host Jinja2 template fleet (`./scripts/bench.sh` / `45_stress_1000_hosts_template_fleet`):** **939.8 ms vs 226.00 s** (**`240.5x` speedup** in `./scripts/bench.sh`; **1.74 s vs 154.75 s** / **`89.2x`** in live parity harness)
  - **500-host × 50-task fleet (`30_fleet_500_hosts_50_tasks_scale` / `./scripts/bench.sh`):** **2.49 s vs 404.50 s** (**`162.6x` speedup** in live parity; **2.76 s vs 386.03 s** / **`139.8x`** in `./scripts/bench.sh`)
  - **Rolling `serial` deploy (`61_serial_rolling_batches_and_percentages`):** **4.68 ms vs 9.54 s** (**`2,038.4x` speedup**)
  - **Live Docker OpenSSH multi-task, adversarial quoting & `become` (`44`, `52`, `66`):** **600–776 ms vs 7.23–9.58 s** (**`12.0x–12.8x` speedup**)
  - **Release corpus throughput (`./scripts/bench.sh`):** **10 full 66-fixture iterations (660 runs) in 64.71 s** (**6.47 s/iter**)
- **Unit, Property & CLI Stability Suite:** **64 tests** (59 core unit & `proptest` fuzz/idempotency/quoting/vault/archive/serial invariants + 5 CLI end-to-end tests), `#![forbid(unsafe_code)]`, zero `.unwrap()`/`.expect()` in `ansible_rs-core`

---

## CLI Usage

```bash
# Run a playbook locally with check mode, unified diffs, host limit, tags, and extra vars
ansible-rs playbook -i inventory.ini site.yml \
  --check --diff \
  --limit "web:&prod:!canary" \
  --tags deploy \
  --skip-tags slow \
  --start-at-task "Deploy config" \
  -e env=prod \
  --connection local

# Emit Ansible-compatible JSON inventory (`_meta.hostvars` + groups)
ansible-rs inventory -i inventory.ini --list

# Encrypt, decrypt, or view Ansible Vault AES-256 files (cross-compatible with `ansible-vault`)
ansible-rs vault encrypt --vault-password-file vault.pass secrets.yml
ansible-rs vault view --vault-password-file vault.pass secrets.yml
ansible-rs vault decrypt --vault-password-file vault.pass secrets.yml
```

---

## Parity & Stability Verification Harness

Every feature in this repository is gated by a **differential parity harness** (`crates/ansible_rs-parity`) and **property-based stability tests** (`proptest`):

- **Oracle:** Official `ansible-playbook` / `ansible-inventory` oracle (host Python or Docker via `ANSIBLE_ORACLE_IMAGE`) comparing inventory host/group variable resolution, Jinja2 rendering, task planning, unified diffs, and idempotent filesystem state
- **Modes:**
  - `cargo run -p ansible_rs-parity -- verify` — runs the Rust engine against all 66 recorded fixtures & invariants, regenerating `PARITY.md` and `parity/parity-report.json`.
  - `cargo run -p ansible_rs-parity -- verify --strict --live-oracle` — diffs against upstream `ansible-playbook`/`ansible-inventory`/`ansible-vault` (plus live Docker OpenSSH) when available on host or via `oracle/.venv` / `ANSIBLE_ORACLE_IMAGE`.
  - `./scripts/verify-parity.sh` — full local & CI quality gate (`fmt`, `clippy -D warnings`, unit tests, `proptest` fuzzing, parity harness, release build).
  - `./scripts/bench.sh` — reproducible release latency benchmark across the full parity corpus.

### Parity Matrix Targets

- [x] Inventory parsing (INI + YAML), host ranges (`web[01:05]`, stride, alpha, Cartesian), host patterns (`:`, `:&`, `:!`, wildcards, regex, subscripts), `:children` hierarchy, 10-layer variable precedence (`role/defaults < group_vars < host_vars < gathered_facts < play vars < role/vars < task vars < set_fact < extra_vars`), `ansible-inventory --list` JSON
- [x] Playbook YAML parsing & execution: plays (`pre_tasks`, `roles`, `tasks`, `post_tasks`, `handlers`), rolling deploys (`serial` counts/lists/percentages & `max_fail_percentage`), strict `when:` conditionals & `is defined` / `is truthy`, `loop`/`with_items` + `loop_control`/`ansible_loop`, `register`, `set_fact`, `changed_when`, `failed_when`, `until`/`retries`/`delay`, `delegate_to`/`delegate_facts`/`run_once`, `notify`/`listen`, `meta: flush_handlers`, `tags`/`--skip-tags`/`--start-at-task`, `ignore_errors`, `any_errors_fatal`, `no_log: true` secret redaction, `block`/`rescue`/`always`
- [x] Roles (`defaults`, `vars`, `tasks`, `handlers`, `templates`, `files`, `meta/main.yml` nested dependencies), `import_playbook`, `import_tasks`, `include_tasks`, `include_vars`, `vars_files`
- [x] Ansible Vault AES-256-CTR + HMAC-SHA256 (`1.1` / `1.2`) full-file & inline `!vault` cross-interop with `ansible-vault` (including empty & binary payloads + `no_log: true` redaction across stdout/diffs/reports/logs)
- [x] Jinja2 expression, template & `lookup()`/`query()` rendering parity (`env`, `file`, `template`, `lines`, `first_found`, `default`, `to_json`, `to_nice_json`, `from_json`, `to_yaml`, `to_nice_yaml`, `from_yaml`, `b64encode`, `b64decode`, `regex_replace`, `regex_search`, `regex_findall`, `combine` recursive, `selectattr`/`rejectattr`/`map`, `ternary`, `flatten`, `bool`, `lower`, `upper`, `join`, `split`, `basename`, `dirname`, `dict2items`, `items2dict`, `unique`, `hash`)
- [x] Core idempotent local & SSH modules: `file`, `copy` (symlinks `follow`, binary, mode preservation), `template`, `lineinfile`, `blockinfile`, `replace` (`before`/`after`/`backup`), `ini_file`, `tempfile`, `stat`, `find`, `slurp`, `fetch`, `unarchive` (tar/tar.gz/zip + `creates` + strict zip-slip rejection), `uri` (REST methods, JSON, `changed_when`), `get_url` (checksums, `force`, SSRF/path-traversal guards), `wait_for` (TCP port, file path, `search_regex`, timeout), `cron` (idempotent managed lifecycle), `setup`/`gather_facts`, `debug`, `set_fact`, `assert`, `fail`, `command`/`shell` + `--check` / `--diff` mode + idempotency (second run = 0 changed)
- [x] Multiplexed OpenSSH ControlMaster transport (`--connection ssh`, `--forks N`, `--become`) hardened with POSIX single-quote escaping, `--` option-injection barriers, and pre-rename atomic `chmod`
- [ ] System modules (`package`/`apt`, `service`/`systemd`, `user`, `group`) & Python module fallback hook

See [PARITY.md](./PARITY.md) for the live auto-generated scoreboard.

## Workspace Layout

```text
ansible-rs/
├── crates/
│   ├── ansible_rs-core/     # Pure Rust engine + unit tests + proptest fuzzing (#![forbid(unsafe_code)])
│   ├── ansible_rs-cli/      # Drop-in CLI binary (`ansible-rs playbook`, `inventory`, `vault`)
│   └── ansible_rs-parity/   # Differential oracle runner, normalizers, PARITY.md generator
├── parity/
│   ├── manifest.json          # Fixture registry, categories, oracle metadata
│   └── fixtures/              # 66 realistic & adversarial fixtures + golden assertions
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
