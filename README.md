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

    ## Parity & Stability Verification Harness

    Every feature in this repository is gated by a **differential parity harness** (`crates/ansible_rs-parity`) and **property-based stability tests** (`proptest`):

    - **Oracle:** Official `ansible-playbook` oracle (Python/Docker) comparing inventory host/group variable resolution, Jinja2 rendering, task plan, and filesystem state on ephemeral Docker SSH targets
    - **Modes:**
      - `cargo run -p ansible_rs-parity -- verify` — runs the Rust engine against all recorded fixtures & invariants, regenerates `PARITY.md` and `parity/parity-report.json`.
      - `cargo run -p ansible_rs-parity -- verify --live-oracle` — runs both the upstream oracle and the Rust binary side-by-side and diffs outputs/side-effects directly.
      - `./scripts/verify-parity.sh` — full local & CI quality gate (`fmt`, `clippy -D warnings`, unit tests, `proptest` fuzzing, parity harness).
      - `./scripts/bench.sh` — reproducible latency and peak-RSS comparison against upstream.

    ### Parity Matrix Targets

    - [ ] Inventory parsing (INI + YAML), host patterns, group hierarchy, `group_vars`/`host_vars` precedence
- [ ] Playbook YAML parsing: plays, roles, tasks, handlers, `when`, `loop`/`with_items`, `register`, `changed_when`, `failed_when`, `tags`, `block/rescue/always`
- [ ] Jinja2 expression and template rendering parity (`default`, `combine`, `to_json`, `to_yaml`, `regex_replace`, `lookup`)
- [ ] Core modules parity: `command`, `shell`, `copy`, `template`, `file`, `lineinfile`, `stat`, `package`/`apt`, `service`/`systemd`, `user`, `group`
- [ ] Native async parallel SSH execution + `--check` / `--diff` mode + idempotency (second run = 0 changed)
- [ ] Fallback hook to Python modules for rare community collections

    See [PARITY.md](./PARITY.md) for the live auto-generated scoreboard.

    ## Workspace Layout

    ```text
    ansible-rs/
    ├── crates/
    │   ├── ansible_rs-core/     # Pure Rust engine + unit tests + proptest fuzzing
    │   ├── ansible_rs-cli/      # Drop-in CLI binary (`ansible-rs`)
    │   └── ansible_rs-parity/   # Differential oracle runner, normalizers, PARITY.md generator
    ├── parity/
    │   ├── manifest.json          # Fixture registry, categories, tolerances
    │   └── fixtures/              # Real inputs & golden oracle outputs
    ├── scripts/
    │   ├── verify-parity.sh       # Complete verification gate (used by CI & agents)
    │   └── bench.sh               # Upstream vs Rust performance & RSS benchmark
    ├── AGENTS.md                  # Rules & workflow for AI coding agents
    ├── PARITY.md                  # Auto-generated parity scoreboard
    └── .github/workflows/ci.yml   # Automated CI gate
    ```

    ## Quickstart

    ```bash
    cargo test --workspace
    ./scripts/verify-parity.sh
    ```

    ## License

    [MIT](./LICENSE)
