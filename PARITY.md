# Parity Scoreboard — ansible-rs

Upstream target: `ansible/ansible (`ansible-playbook`, Python)`  
Oracle command: `ansible-playbook -i inventory.ini playbook.yml --check --diff`  
Live oracle status: not requested (unavailable (host `ansible-playbook` not installed; Docker available (set ANSIBLE_ORACLE_IMAGE=<image> with ansible-core to enable live comparison)))

**Recorded Corpus Score:** `16/16` (100.0%) — `255/255` individual behavioral assertions passed

| Case | Category | Status | Assertions | Time (us) | Detail |
|---|---|---|---:|---:|---|
| `01_inventory_and_vars` | inventory | PASS | 21/21 | 5254 | 21/21 checks (2 hosts, 2 tasks, idempotent (run2=0 changed)) |
| `02_conditionals_and_loops` | playbook | PASS | 19/19 | 4379 | 19/19 checks (2 hosts, 6 tasks) |
| `03_ini_host_ranges` | inventory | PASS | 46/46 | 1405 | 46/46 checks (18 hosts) |
| `04_yaml_inventory_hierarchy` | inventory | PASS | 24/24 | 892 | 24/24 checks (4 hosts) |
| `05_variable_precedence` | precedence | PASS | 4/4 | 3117 | 4/4 checks (1 hosts, 1 tasks) |
| `06_host_pattern_algebra` | patterns | PASS | 17/17 | 4216 | 17/17 checks (5 hosts, 2 tasks) |
| `07_jinja2_ansible_filters` | templates | PASS | 13/13 | 3473 | 13/13 checks (1 hosts) |
| `08_set_fact_and_register` | playbook | PASS | 6/6 | 1885 | 6/6 checks (1 hosts, 3 tasks) |
| `09_handlers_dedup_and_order` | handlers | PASS | 7/7 | 2696 | 7/7 checks (1 hosts, 3 tasks, 3 handlers, idempotent (run2=0 changed)) |
| `10_tags_and_skip_tags` | playbook | PASS | 8/8 | 2527 | 8/8 checks (1 hosts, 2 tasks) |
| `11_block_rescue_always` | playbook | PASS | 7/7 | 2841 | 7/7 checks (1 hosts, 6 tasks) |
| `12_module_file_states` | modules | PASS | 14/14 | 3697 | 14/14 checks (1 hosts, 5 tasks, idempotent (run2=0 changed)) |
| `13_module_copy_check_diff` | modules | PASS | 21/21 | 10545 | 21/21 checks (1 hosts, check+diff clean, 2 tasks, idempotent (run2=0 changed)) |
| `14_module_template_check_diff` | modules | PASS | 18/18 | 3686 | 18/18 checks (1 hosts, check+diff clean, 1 tasks, idempotent (run2=0 changed)) |
| `15_module_lineinfile_idempotent` | modules | PASS | 16/16 | 15021 | 16/16 checks (1 hosts, check+diff clean, 4 tasks, idempotent (run2=0 changed)) |
| `16_module_stat_command_e2e` | idempotency | PASS | 14/14 | 15845 | 14/14 checks (1 hosts, 7 tasks, 1 handlers, idempotent (run2=0 changed)) |

## Running with Live Upstream Oracle

To diff `ansible-rs` live against upstream `ansible/ansible`:

```bash
# Option 1: with host ansible-core installed
cargo run -p ansible_rs-parity -- verify --live-oracle

# Option 2: with a local Docker image containing ansible-core
ANSIBLE_ORACLE_IMAGE=cytopia/ansible:latest cargo run -p ansible_rs-parity -- verify --live-oracle
```
