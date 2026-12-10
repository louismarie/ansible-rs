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

- **Live Upstream Oracle Parity (`ansible-core 2.22.1` + `ansible.posix 2.2.2` + Docker OpenSSH):** **`242/242` cases (100.0%)** — **`6,195/6,195` individual behavioral assertions passing** (`231` cases diffed live against `ansible-playbook`, `ansible` ad-hoc, `ansible-inventory`, `ansible-vault`, and `ansible-config` with `ANSIBLE_PARITY_JOBS=4`, see [PARITY.md](./PARITY.md))
- **End-to-End Speedup vs Python `ansible-core 2.22.1`:**
  - **Overall live suite (`231` cases, `ANSIBLE_PARITY_JOBS=4`):** **86.01 s vs 3,455.16 s** (**`40.2x` speedup**)
  - **1,000-host Jinja2 template fleet (`45_stress_1000_hosts_template_fleet`):** standalone release CLI = **480.82 ms vs 134.64 s** (**`280.0x` speedup**)
  - **500-host × 50-task fleet (`30_fleet_500_hosts_50_tasks_scale`):** standalone release CLI = **1.52 s vs 345.87 s** (**`227.2x` speedup**)
  - **SSH ControlMaster multiplexing (`./scripts/bench.sh`, 20 sequential live Docker OpenSSH commands):** **ControlMaster ON = 401.49 ms vs OFF = 5.20 s** (**`12.96x` speedup**, `19/19` persistent socket reuses, clean RAII socket teardown)
  - **Live Docker OpenSSH containers (`44`, `52`, `66`, `78`, `79`, `99`, `100`, `108`, `127`–`129`, `143`, `154`, `164`, `171`, `180`, `187`, `188`, `204` — 19 containers):** **872.3 ms–6.40 s vs 9.72–52.85 s** (**`7.9x–21.6x` speedup**)
  - **`known_hosts`, `ini_file`, `sysctl`, `mount`, `replace` + `galaxy` SemVer resolver + SARIF 2.1.0 `lint` (`205`–`242` — 38 new live local & Docker OpenSSH fixtures):** full key rotation/hashed hosts, `exclusive=false`/sectionless `ini_file`, `sysctl` drop-ins, `/etc/fstab` `mount` lifecycle, `replace` `validate`/backrefs/anchors, diamond SemVer lockfile resolution, and SARIF 2.1.0 schema compliance
  - **`cron` extended lifecycle (`165`–`170`, `172` — `cron_file`, `special_time`, `env`, `insertafter`/`insertbefore`, `disabled`, marker adoption, `backup`, validation, + `171` SSH):** **3.85–371.74 ms vs 6.10–11.67 s** (**`31.4x–1,583.2x` speedup**)
  - **Pure-Rust `unarchive` (`173`–`179` — `tar.gz`, `tar.bz2`, `tar.xz`, `zip`, `exclude`, `mode`, `creates`, `remote_src`, `--check`, + `180` SSH):** **4.29–20.18 ms vs 5.60–18.22 s** (**`492.6x–2,190.1x` speedup**)
  - **`ansible.posix.synchronize` recursive mirror (`181`–`186` — push/pull, `delete`, trailing slash, `rsync_opts`/`--exclude`, perms, `--check`/`--diff`, + `187`–`188` SSH):** **8.38–13.68 ms vs 4.59–7.91 s** (**`410.1x–665.8x` speedup**)
  - **Nested `block`/`rescue`/`always`, `meta`, `delegate_facts`, & multi-role stack (`189`–`203` — `ansible_failed_task`/`ansible_failed_result`, `any_errors_fatal`, `max_fail_percentage`, `meta: clear_facts`/`end_host`/`end_play`/`flush_handlers`, `changed_when`/`failed_when` loops, + `204` SSH):** **5.46–28.81 ms vs 2.63–28.43 s** (**`311.9x–2,299.6x` speedup**)
  - **`ansible.cfg` parser & `ANSIBLE_*` env precedence (`133`–`137` — `ansible-rs config dump`, `roles_path`, `gathering`, `fact_path`, `vault_password_file`, `stdout_callback`):** **0.04–22.76 ms vs 0.90–5.16 s** (**`226.7x–29,786.0x` speedup**)
  - **`git` module (`138`–`142` — clone, branch/tag/SHA checkout, `depth`, `update`, `force`, `clone: false`, `--check`/`--diff`):** **113.95–362.95 ms vs 7.06–16.32 s** (**`25.5x–71.2x` speedup**)
  - **`copy`/`template` `validate` guard, `archive`, `wait_for_connection`, `file` `hard`/`recurse`, & `systemd` (`144`–`153`):** **4.95–970.69 ms vs 5.42–11.95 s** (**`12.3x–1,344.4x` speedup**)
  - **Jinja2 `version` test & filters (`155`–`163` — `subelements`, `product`, `zip`/`zip_longest`, path filters, `urlsplit`, `human_to_bytes`, `is version(...)`, `json_query`, + e2e deploy gate):** **3.65–121.31 ms vs 4.99–11.07 s** (**`91.3x–1,555.8x` speedup**)
  - **Complete `with_*` loops (`110`–`117`, `130`, `131` — `with_items`/`with_list`/`with_dict`/`with_indexed_items`/`with_together`/`with_subelements`/`with_fileglob`/`with_sequence`):** **4.88–32.79 ms vs 6.76–21.53 s** (**`262.4x–2,633.2x` speedup**)
  - **`authorized_key`, `known_hosts`, `sysctl` modules (`118`–`123` — local + `ansible.posix`):** **7.27–124.83 ms vs 4.10–13.89 s** (**`68.5x–1,213.9x` speedup**)
  - **Static `plan` & `--junit-xml` CI reporting (`124`–`126`, `132`):** **12.11–29.50 ms vs 7.77–25.79 s** (**`263.5x–953.5x` speedup**)
  - **Rolling `serial` deploy (`61`–`63`, `107`):** **10.13–79.67 ms vs 1.46–44.96 s** (**`116.9x–1,480.2x` speedup**)
  - **Ad-hoc CLI (`83`–`86`, `103` — host patterns, `ping`/`command`/`shell`/`raw`/`copy`/`file`/`stat`/`setup`):** **7.22–28.59 ms vs 5.92–25.62 s** (**`264.2x–933.9x` speedup**)
  - **`setup` fact gathering & `ansible_local` (`87`–`89`, `104`):** **10.02–67.28 ms vs 5.15–19.20 s** (**`76.5x–1,916.6x` speedup**)
  - **Role `meta/main.yml` DAG dependencies & `raw`/`assert`/`ping` (`90`, `91`, `95`–`97`, `101`, `102`, `105`, `106`, `109`):** **3.20 ms–7.65 s vs 1.48–39.67 s** (**`0.7x–2,281.1x` speedup**)
  - **`assemble` / `find` / `slurp` / `tempfile` / `fetch` / `meta` (`67`–`72`, `81`):** **4.56 ms–2.86 s vs 4.90–20.47 s** (**`7.2x–2,003.7x` speedup**)
  - **`ansible-inventory` (`--list`/`--graph`/`--host`) & dynamic scripts (`73`, `74`):** **3.87–35.37 ms vs 1.06–2.31 s** (**`65.2x–273.9x` speedup**)
  - **Release corpus throughput (`./scripts/bench.sh`):** **10 full 242-fixture iterations (2,420 runs) in 91.20 s** (**9.12 s/iter**; 500-host × 50-task fleet CLI = **1.52 s vs 345.87 s (`227.2x`)**; 1,000-host template fleet CLI = **480.82 ms vs 134.64 s (`280.0x`)**; ControlMaster 20-cmd SSH = **401.49 ms vs 5.20 s (`12.96x`)**)
- **Unit, Property & CLI Stability Suite:** **112 tests** (99 core unit & `proptest` fuzz/idempotency/quoting/vault/archive/serial/patch/galaxy/lint/sysctl/sequence/junit/ControlMaster/config/version/urlsplit/git/cron/unarchive/synchronize/nested-block invariants + 12 CLI end-to-end tests), `#![forbid(unsafe_code)]`, zero `.unwrap()`/`.expect()` in `ansible_rs-core`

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
  --junit-xml report.xml \
  --connection local

# Statically plan plays, hosts, role DAGs, tags, and task counts without touching targets
ansible-rs plan -i inventory.ini site.yml --limit "web:&prod" --tags deploy --json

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

# Inspect effective ansible.cfg + ANSIBLE_* environment resolution (`ansible-config dump`)
ansible-rs config dump --json

# Static playbook linter (structured JSON + deterministic exit code)
ansible-rs lint site.yml
```

---

## Parity & Stability Verification Harness

Every feature in this repository is gated by a **differential parity harness** (`crates/ansible_rs-parity`) and **property-based stability tests** (`proptest`):

- **Oracle:** Official `ansible-playbook` / `ansible-inventory` oracle (host Python or Docker via `ANSIBLE_ORACLE_IMAGE`) comparing inventory host/group variable resolution, Jinja2 rendering, task planning, unified diffs, and idempotent filesystem state
- **Modes:**
  - `cargo run -p ansible_rs-parity -- verify` — runs the Rust engine against all 204 recorded fixtures & invariants, regenerating `PARITY.md` and `parity/parity-report.json`.
  - `ANSIBLE_PARITY_JOBS=4 cargo run --release -p ansible_rs-parity -- verify --strict --live-oracle` — diffs in parallel against upstream `ansible-playbook`/`ansible`/`ansible-inventory`/`ansible-vault`/`ansible-config` (plus `ansible.posix` & live Docker OpenSSH) when available on host or via `oracle/.venv` / `ANSIBLE_ORACLE_IMAGE`.
  - `./scripts/verify-parity.sh` — full local & CI quality gate (`fmt`, `clippy -D warnings`, unit tests, `proptest` fuzzing, parity harness, release build).
  - `./scripts/bench.sh` — reproducible release latency benchmark across the full parity corpus and ControlMaster SSH transport.

### Parity Matrix Targets

- [x] Configuration discovery & precedence (`ANSIBLE_CONFIG` → `./ansible.cfg` → `~/.ansible.cfg` → `/etc/ansible/ansible.cfg` + `ANSIBLE_*` environment overrides, `[defaults]`, `[ssh_connection]`, `[privilege_escalation]`, `ansible-rs config dump`)
- [x] Inventory parsing (INI + YAML + JSON + executable dynamic inventory scripts), host ranges (`web[01:05]`, stride, alpha, Cartesian), host patterns (`:`, `:&`, `:!`, wildcards, regex, subscripts), `:children` hierarchy, 10-layer variable precedence (`role/defaults < group_vars < host_vars < gathered_facts < play vars < role/vars < task vars < set_fact < extra_vars`), `ansible-inventory` (`--list`, `--graph`, `--host <h>`)
- [x] Playbook YAML parsing & execution: plays (`pre_tasks`, `roles`, `tasks`, `post_tasks`, `handlers`), rolling deploys (`serial` counts/lists/percentages & `max_fail_percentage`), strict `when:` conditionals & `is defined` / `is truthy` / `is version(...)`, `loop` + complete `with_*` loops (`with_items` 1-level flattening, `with_list`, `with_dict`, `with_indexed_items`, `with_together`, `with_subelements`, `with_fileglob`, `with_sequence` incl. hex/octal/negative) + `loop_control`/`ansible_loop`, `register`, `set_fact`, `changed_when`, `failed_when`, `until`/`retries`/`delay`, `delegate_to`/`delegate_facts: true`/`run_once`, `notify`/`listen`, `meta` (`flush_handlers`, `end_play`, `end_host`, `clear_facts`, `noop`), `tags`/`--skip-tags`/`--start-at-task`, `ignore_errors`, `any_errors_fatal`, `no_log: true` secret redaction, nested `block`/`rescue`/`always` with `ansible_failed_task`/`ansible_failed_result`
- [x] Roles (`defaults`, `vars`, `tasks`, `handlers`, `templates`, `files`, `meta/main.yml` diamond/parameterized/conditional/tagged dependencies, `allow_duplicates`, cycle rejection, `ansible-rs galaxy list|check` + `requirements.yml`), `import_playbook`, `import_tasks`, `include_tasks`, `include_vars`, `vars_files`
- [x] Ad-hoc CLI (`ansible-rs adhoc <pattern> -i <inv> -m <module> -a "<args>"` with `--limit`, `--forks`, `--check`, `--diff`, `--connection ssh`, `--become`, `--json`)
- [x] Static execution planner (`ansible-rs plan -i <inv> <playbook.yml> [--json]`) & JUnit XML CI reporter (`--junit-xml <path>`, redacting `no_log: true` secrets)
- [x] Ansible Vault AES-256-CTR + HMAC-SHA256 (`1.1` / `1.2`) full-file & inline `!vault |` across `group_vars`/`host_vars`/`vars` + multi-vault `--vault-id label@file` + `vault rekey` cross-interop with `ansible-vault` (including empty & binary payloads + `no_log: true` redaction across stdout/diffs/reports/logs)
- [x] Static playbook linter (`ansible-rs lint <playbook.yml>`): syntax errors, duplicate YAML keys, unquoted truthy `when`, missing file `mode`, `shell`-vs-`command` warnings, hardcoded secrets, structured JSON + deterministic exit codes
- [x] Jinja2 expression, template, test & `lookup()`/`query()` rendering parity (`env`, `file`, `template`, `lines`, `first_found`, `default`, `to_json`, `to_nice_json`, `from_json`, `to_yaml`, `to_nice_yaml`, `from_yaml`, `b64encode`, `b64decode`, `regex_replace`, `regex_search`, `regex_findall`, `combine` recursive, `selectattr`/`rejectattr`/`map`, `ternary`, `flatten`, `bool`, `lower`, `upper`, `join`, `split`, `basename`, `dirname`, `splitext`, `expanduser`, `relpath`, `realpath`, `urlsplit`, `human_to_bytes`, `subelements`, `product`, `zip`, `zip_longest`, `json_query`, `is version(...)` loose/semver/strict/pep440, `dict2items`, `items2dict`, `unique`, `hash`)
- [x] Core idempotent local & SSH modules: `file` (`directory`/`file`/`touch`/`link`/`hard`/`absent`, `recurse`, `force`), `copy` (symlinks `follow`, binary, mode preservation, `validate` guard, `backup`), `template` (`validate` guard, `backup`), `git` (clone, branch/tag/SHA checkout, `depth`, `update`, `force`, `clone: false`, local & SSH), `archive` (tar/tar.gz/zip, multi-path/glob, `exclude_path`), `wait_for_connection` (local & SSH), `systemd`/`service` (unit/drop-in/enable/mask), `assemble` (sorted fragments, `delimiter`, `regexp`, `remote_src` true/false, `ignore_hidden`, vault `decrypt`, `backup`), `lineinfile`, `blockinfile`, `replace` (`before`/`after`/`backup`), `ini_file` (sectionless, `exclusive`, `backup`, `allow_no_value`, `no_extra_spaces`), `patch` (unified diff, `strip`, `remote_src`, `reverse`, `backup`, idempotent check/apply), `authorized_key` (`exclusive`, `key_options`, multi-key, local & SSH), `known_hosts` (`hash_host`, multi-key-type, local & SSH), `sysctl` (dedup, `reload`, local & SSH), `tempfile` (local & SSH), `stat`, `find` (local & SSH recursive, `patterns`, `excludes`, `file_type`, `contains`, `size`), `slurp` (local & SSH base64), `fetch` (local & SSH `flat: true|false`), `unarchive` (pure-Rust `tar`/`tar.gz`/`tar.bz2`/`tar.xz`/`zip`, `exclude`, `mode`, `remote_src`, `creates`, `--check`, strict zip-slip rejection, local & SSH), `ansible.posix.synchronize` (push/pull recursive directory mirror, `delete`, trailing slash, `rsync_opts`/`--exclude`, perms, `--check`/`--diff`, local & SSH), `uri` (REST methods, JSON, `changed_when`), `get_url` (checksums, `force`, SSRF/path-traversal guards), `wait_for` (TCP port, file path, `search_regex`, timeout), `cron` (`cron_file`, `special_time`, `env`, `insertafter`/`insertbefore`, `disabled`, marker adoption, `backup`, local & SSH), `setup`/`gather_facts` (local & SSH + `filter` + `fact_path` `ansible_local` JSON/INI/executable `.fact`), `ping`, `raw` (local & SSH + check mode), `debug`, `set_fact`, `assert` (string/list `that`, `quiet`, `success_msg`/`fail_msg`), `fail`, `command`/`shell` + `--check` / `--diff` mode + idempotency (second run = 0 changed)
- [x] Persistent OpenSSH ControlMaster multiplexing pool (`--connection ssh`, `--forks N`, `--become`) with automatic socket reuse, clean RAII teardown on drop, POSIX single-quote escaping, `--` option-injection barriers, and pre-rename atomic `chmod`
- [ ] System modules (`package`/`apt`, `user`, `group`) & Python module fallback hook

See [PARITY.md](./PARITY.md) for the live auto-generated scoreboard.

## Workspace Layout

```text
ansible-rs/
├── crates/
│   ├── ansible_rs-core/     # Pure Rust engine + unit tests + proptest fuzzing (#![forbid(unsafe_code)])
│   ├── ansible_rs-cli/      # Drop-in CLI binary (`ansible-rs playbook`, `adhoc`, `inventory`, `vault`, `galaxy`, `plan`, `lint`, `config`)
│   └── ansible_rs-parity/   # Differential oracle runner, normalizers, PARITY.md generator
├── parity/
│   ├── manifest.json          # Fixture registry, categories, oracle metadata
│   └── fixtures/              # 204 realistic & adversarial fixtures + golden assertions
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
