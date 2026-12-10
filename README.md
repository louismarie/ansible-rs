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

- **Live Upstream Oracle Parity (`ansible-core 2.22.1` + Docker OpenSSH):** **`109/109` cases (100.0%)** — **`3,881/3,881` individual behavioral assertions passing** (`101` cases diffed live against `ansible-playbook`, `ansible` ad-hoc, `ansible-inventory`, and `ansible-vault`, see [PARITY.md](./PARITY.md))
- **End-to-End Speedup vs Python `ansible-core 2.22.1`:**
  - **Overall live suite (`101` cases):** **12.84 s vs 954.25 s** (**`74.3x` speedup**)
  - **1,000-host Jinja2 template fleet (`45_stress_1000_hosts_template_fleet`):** **1.66 s vs 206.93 s** (**`124.6x` speedup**; standalone release CLI = **575.3 ms vs 169.11 s**, **`294.0x` speedup**)
  - **500-host × 50-task fleet (`30_fleet_500_hosts_50_tasks_scale`):** **3.32 s vs 405.59 s** (**`122.2x` speedup**; standalone release CLI = **1.53 s vs 296.07 s**, **`193.4x` speedup**)
  - **Rolling `serial` deploy (`61`, `107`):** **4.37–24.41 ms vs 6.32–10.36 s** (**`424.5x–1,446.8x` speedup**)
  - **Ad-hoc CLI (`83`–`86`, `103` — host patterns, `ping`/`command`/`shell`/`raw`/`copy`/`file`/`stat`/`setup`):** **7.15–17.41 ms vs 1.77–9.86 s** (**`182.9x–566.2x` speedup**)
  - **`setup` fact gathering & `ansible_local` (`87`–`89`, `104`):** **5.15–12.83 ms vs 3.54–6.05 s** (**`361.0x–692.8x` speedup**)
  - **Role `meta/main.yml` DAG dependencies & `raw`/`assert`/`ping` (`90`, `91`, `95`–`97`, `101`, `102`, `105`, `106`, `109`):** **2.96–21.08 ms vs 0.83–10.04 s** (**`170.9x–845.1x` speedup**)
  - **`assemble` / `find` / `slurp` / `tempfile` / `fetch` / `meta` (`67`–`72`, `81`):** **2.71–9.35 ms vs 2.30–4.30 s** (**`245.7x–1,058.6x` speedup**)
  - **`ansible-inventory` (`--list`/`--graph`/`--host`) & dynamic scripts (`73`, `74`):** **2.41–27.25 ms vs 615–1,743 ms** (**`64.0x–254.6x` speedup**)
  - **Live Docker OpenSSH (`44`, `52`, `66`, `78`, `79`, `99`, `100`, `108` — 8 containers):** **358.5–948.5 ms vs 3.61–11.25 s** (**`9.4x–15.8x` speedup**)
  - **Release corpus throughput (`./scripts/bench.sh`):** **10 full 109-fixture iterations (1,090 runs) in 65.05 s** (**6.51 s/iter**; 500-host × 50-task fleet CLI = **1.53 s**; 1,000-host template fleet CLI = **575.3 ms**)
- **Unit, Property & CLI Stability Suite:** **84 tests** (74 core unit & `proptest` fuzz/idempotency/quoting/vault/archive/serial/patch/galaxy/lint invariants + 10 CLI end-to-end tests), `#![forbid(unsafe_code)]`, zero `.unwrap()`/`.expect()` in `ansible_rs-core`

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

# Run ad-hoc modules across host patterns (`ansible <pattern> -m <mod> -a "<args>"`)
ansible-rs adhoc "web:&prod:!canary" -i inventory.ini -m ping
ansible-rs adhoc all -i inventory.ini -m setup -a "filter=ansible_os_family fact_path=/etc/ansible/facts.d"
ansible-rs adhoc all -i inventory.ini -m copy -a "content='hello\n' dest=/tmp/hello.txt" --check --diff

# Inspect static or executable dynamic inventory (`--list`, `--graph`, `--host`)
ansible-rs inventory -i inventory.ini --list
ansible-rs inventory -i ./dynamic_inventory.py --graph
ansible-rs inventory -i inventory.ini --host web01

# Encrypt, decrypt, view, or rekey Ansible Vault AES-256 files (`--vault-id` & `--vault-password-file`)
ansible-rs vault encrypt --vault-id dev@dev.pass --encrypt-vault-id dev secrets.yml
ansible-rs vault view --vault-id dev@dev.pass secrets.yml
ansible-rs vault rekey --vault-id dev@dev.pass --new-vault-id prod@prod.pass secrets.yml
ansible-rs vault decrypt --vault-id prod@prod.pass secrets.yml

# Inspect installed roles, parse requirements.yml, and check meta/main.yml DAGs
ansible-rs galaxy list -p ./roles -r requirements.yml --json
ansible-rs galaxy check -p ./roles -r requirements.yml --json

# Static playbook linter (structured JSON + deterministic exit code)
ansible-rs lint site.yml
```

---

## Parity & Stability Verification Harness

Every feature in this repository is gated by a **differential parity harness** (`crates/ansible_rs-parity`) and **property-based stability tests** (`proptest`):

- **Oracle:** Official `ansible-playbook` / `ansible-inventory` oracle (host Python or Docker via `ANSIBLE_ORACLE_IMAGE`) comparing inventory host/group variable resolution, Jinja2 rendering, task planning, unified diffs, and idempotent filesystem state
- **Modes:**
  - `cargo run -p ansible_rs-parity -- verify` — runs the Rust engine against all 109 recorded fixtures & invariants, regenerating `PARITY.md` and `parity/parity-report.json`.
  - `cargo run -p ansible_rs-parity -- verify --strict --live-oracle` — diffs against upstream `ansible-playbook`/`ansible`/`ansible-inventory`/`ansible-vault` (plus live Docker OpenSSH) when available on host or via `oracle/.venv` / `ANSIBLE_ORACLE_IMAGE`.
  - `./scripts/verify-parity.sh` — full local & CI quality gate (`fmt`, `clippy -D warnings`, unit tests, `proptest` fuzzing, parity harness, release build).
  - `./scripts/bench.sh` — reproducible release latency benchmark across the full parity corpus.

### Parity Matrix Targets

- [x] Inventory parsing (INI + YAML + JSON + executable dynamic inventory scripts), host ranges (`web[01:05]`, stride, alpha, Cartesian), host patterns (`:`, `:&`, `:!`, wildcards, regex, subscripts), `:children` hierarchy, 10-layer variable precedence (`role/defaults < group_vars < host_vars < gathered_facts < play vars < role/vars < task vars < set_fact < extra_vars`), `ansible-inventory` (`--list`, `--graph`, `--host <h>`)
- [x] Playbook YAML parsing & execution: plays (`pre_tasks`, `roles`, `tasks`, `post_tasks`, `handlers`), rolling deploys (`serial` counts/lists/percentages & `max_fail_percentage`), strict `when:` conditionals & `is defined` / `is truthy`, `loop`/`with_items` + `loop_control`/`ansible_loop`, `register`, `set_fact`, `changed_when`, `failed_when`, `until`/`retries`/`delay`, `delegate_to`/`delegate_facts`/`run_once`, `notify`/`listen`, `meta` (`flush_handlers`, `end_play`, `end_host`, `noop`), `tags`/`--skip-tags`/`--start-at-task`, `ignore_errors`, `any_errors_fatal`, `no_log: true` secret redaction, `block`/`rescue`/`always`
- [x] Roles (`defaults`, `vars`, `tasks`, `handlers`, `templates`, `files`, `meta/main.yml` diamond/parameterized/conditional/tagged dependencies, `allow_duplicates`, cycle rejection, `ansible-rs galaxy list|check` + `requirements.yml`), `import_playbook`, `import_tasks`, `include_tasks`, `include_vars`, `vars_files`
- [x] Ad-hoc CLI (`ansible-rs adhoc <pattern> -i <inv> -m <module> -a "<args>"` with `--limit`, `--forks`, `--check`, `--diff`, `--connection ssh`, `--become`, `--json`)
- [x] Ansible Vault AES-256-CTR + HMAC-SHA256 (`1.1` / `1.2`) full-file & inline `!vault |` across `group_vars`/`host_vars`/`vars` + multi-vault `--vault-id label@file` + `vault rekey` cross-interop with `ansible-vault` (including empty & binary payloads + `no_log: true` redaction across stdout/diffs/reports/logs)
- [x] Static playbook linter (`ansible-rs lint <playbook.yml>`): syntax errors, duplicate YAML keys, unquoted truthy `when`, missing file `mode`, `shell`-vs-`command` warnings, hardcoded secrets, structured JSON + deterministic exit codes
- [x] Jinja2 expression, template & `lookup()`/`query()` rendering parity (`env`, `file`, `template`, `lines`, `first_found`, `default`, `to_json`, `to_nice_json`, `from_json`, `to_yaml`, `to_nice_yaml`, `from_yaml`, `b64encode`, `b64decode`, `regex_replace`, `regex_search`, `regex_findall`, `combine` recursive, `selectattr`/`rejectattr`/`map`, `ternary`, `flatten`, `bool`, `lower`, `upper`, `join`, `split`, `basename`, `dirname`, `dict2items`, `items2dict`, `unique`, `hash`)
- [x] Core idempotent local & SSH modules: `file`, `copy` (symlinks `follow`, binary, mode preservation), `template`, `assemble` (sorted fragments, `delimiter`, `regexp`, `remote_src` true/false, `ignore_hidden`, vault `decrypt`, `backup`), `lineinfile`, `blockinfile`, `replace` (`before`/`after`/`backup`), `ini_file` (sectionless, `exclusive`, `backup`, `allow_no_value`, `no_extra_spaces`), `patch` (unified diff, `strip`, `remote_src`, `reverse`, `backup`, idempotent check/apply), `tempfile` (local & SSH), `stat`, `find` (local & SSH recursive, `patterns`, `excludes`, `file_type`, `contains`, `size`), `slurp` (local & SSH base64), `fetch` (local & SSH `flat: true|false`), `unarchive` (tar/tar.gz/zip + `creates` + strict zip-slip rejection), `uri` (REST methods, JSON, `changed_when`), `get_url` (checksums, `force`, SSRF/path-traversal guards), `wait_for` (TCP port, file path, `search_regex`, timeout), `cron` (idempotent managed lifecycle), `setup`/`gather_facts` (local & SSH + `filter` + `fact_path` `ansible_local` JSON/INI/executable `.fact`), `ping`, `raw` (local & SSH + check mode), `debug`, `set_fact`, `assert` (string/list `that`, `quiet`, `success_msg`/`fail_msg`), `fail`, `command`/`shell` + `--check` / `--diff` mode + idempotency (second run = 0 changed)
- [x] Multiplexed OpenSSH ControlMaster transport (`--connection ssh`, `--forks N`, `--become`) hardened with POSIX single-quote escaping, `--` option-injection barriers, and pre-rename atomic `chmod`
- [ ] System modules (`package`/`apt`, `service`/`systemd`, `user`, `group`) & Python module fallback hook

See [PARITY.md](./PARITY.md) for the live auto-generated scoreboard.

## Workspace Layout

```text
ansible-rs/
├── crates/
│   ├── ansible_rs-core/     # Pure Rust engine + unit tests + proptest fuzzing (#![forbid(unsafe_code)])
│   ├── ansible_rs-cli/      # Drop-in CLI binary (`ansible-rs playbook`, `adhoc`, `inventory`, `vault`, `galaxy`, `lint`)
│   └── ansible_rs-parity/   # Differential oracle runner, normalizers, PARITY.md generator
├── parity/
│   ├── manifest.json          # Fixture registry, categories, oracle metadata
│   └── fixtures/              # 109 realistic & adversarial fixtures + golden assertions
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
