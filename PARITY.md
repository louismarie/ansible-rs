# Parity Scoreboard — ansible-rs

Upstream target: `ansible/ansible (`ansible-playbook`, Python)`  
Oracle command: `ansible-playbook -i inventory.ini playbook.yml --check --diff`  
Live oracle status: not requested (active (ansible-playbook [core 2.22.1]))

**Recorded Corpus Score:** `30/30` (100.0%) — `426/426` individual behavioral assertions passed

| Case | Category | Status | Assertions | Rust (ms) | Oracle (ms) | Speedup | Detail |
|---|---|---|---:|---:|---:|---:|---|
| `01_inventory_and_vars` | inventory | PASS | 21/21 | 1.02 | - | - | 21/21 checks (2 hosts, 2 tasks, idempotent (run2=0)) |
| `02_conditionals_and_loops` | playbook | PASS | 19/19 | 1.64 | - | - | 19/19 checks (2 hosts, 6 tasks) |
| `03_ini_host_ranges` | inventory | PASS | 37/37 | 1.94 | - | - | 37/37 checks (18 hosts) |
| `04_yaml_inventory_hierarchy` | inventory | PASS | 24/24 | 0.58 | - | - | 24/24 checks (4 hosts) |
| `05_variable_precedence` | precedence | PASS | 4/4 | 0.51 | - | - | 4/4 checks (1 hosts, 1 tasks) |
| `06_host_pattern_algebra` | patterns | PASS | 17/17 | 0.53 | - | - | 17/17 checks (5 hosts, 2 tasks) |
| `07_jinja2_ansible_filters` | templates | PASS | 13/13 | 1.95 | - | - | 13/13 checks (1 hosts) |
| `08_set_fact_and_register` | playbook | PASS | 6/6 | 0.84 | - | - | 6/6 checks (1 hosts, 3 tasks) |
| `09_handlers_dedup_and_order` | handlers | PASS | 7/7 | 0.38 | - | - | 7/7 checks (1 hosts, 3 tasks, 3 handlers, idempotent (run2=0)) |
| `10_tags_and_skip_tags` | playbook | PASS | 8/8 | 0.17 | - | - | 8/8 checks (1 hosts, 2 tasks) |
| `11_block_rescue_always` | playbook | PASS | 7/7 | 0.48 | - | - | 7/7 checks (1 hosts, 6 tasks) |
| `12_module_file_states` | modules | PASS | 14/14 | 0.46 | - | - | 14/14 checks (1 hosts, 5 tasks, idempotent (run2=0)) |
| `13_module_copy_check_diff` | modules | PASS | 21/21 | 0.55 | - | - | 21/21 checks (1 hosts, check+diff clean, 2 tasks, idempotent (run2=0)) |
| `14_module_template_check_diff` | modules | PASS | 18/18 | 0.47 | - | - | 18/18 checks (1 hosts, check+diff clean, 1 tasks, idempotent (run2=0)) |
| `15_module_lineinfile_idempotent` | modules | PASS | 16/16 | 1.45 | - | - | 16/16 checks (1 hosts, check+diff clean, 4 tasks, idempotent (run2=0)) |
| `16_module_stat_command_e2e` | idempotency | PASS | 14/14 | 2.34 | - | - | 14/14 checks (1 hosts, 7 tasks, 1 handlers, idempotent (run2=0)) |
| `17_vault_aes256_cross_interop` | vault | PASS | 8/8 | 3965.65 | - | - | 8/8 checks (1 hosts, vault AES256 OK) |
| `18_vault_inline_yaml_playbook` | vault | PASS | 12/12 | 0.37 | - | - | 12/12 checks (1 hosts, 1 tasks, idempotent (run2=0)) |
| `19_roles_precedence_and_templates` | roles | PASS | 16/16 | 1.02 | - | - | 16/16 checks (1 hosts, 2 tasks, 1 handlers, idempotent (run2=0)) |
| `20_include_and_import_tasks` | includes | PASS | 16/16 | 1.06 | - | - | 16/16 checks (1 hosts, 3 tasks, idempotent (run2=0)) |
| `21_block_rescue_always_fail` | playbook | PASS | 17/17 | 0.50 | - | - | 17/17 checks (1 hosts, 5 tasks) |
| `22_ansible_facts_gathering` | facts | PASS | 14/14 | 1.86 | - | - | 14/14 checks (1 hosts, 3 tasks, idempotent (run2=0)) |
| `23_module_blockinfile_idempotent` | modules | PASS | 14/14 | 8.04 | - | - | 14/14 checks (1 hosts, check+diff clean, 2 tasks, idempotent (run2=0)) |
| `24_module_replace_check_diff` | modules | PASS | 12/12 | 3.52 | - | - | 12/12 checks (1 hosts, check+diff clean, 1 tasks, idempotent (run2=0)) |
| `25_module_ini_file_idempotent` | modules | PASS | 12/12 | 3.15 | - | - | 12/12 checks (1 hosts, check+diff clean, 3 tasks, idempotent (run2=0)) |
| `26_module_tempfile_and_cleanup` | modules | PASS | 3/3 | 0.86 | - | - | 3/3 checks (1 hosts, 5 tasks) |
| `27_meta_flush_handlers_multi_phase` | handlers | PASS | 13/13 | 0.80 | - | - | 13/13 checks (1 hosts, 3 tasks, 1 handlers, idempotent (run2=0)) |
| `28_module_uri_mock_http` | modules | PASS | 9/9 | 10.65 | - | - | 9/9 checks (1 hosts, 4 tasks, idempotent (run2=0)) |
| `29_inventory_json_complex_diff` | inventory | PASS | 31/31 | 416.86 | - | - | 31/31 checks (6 hosts) |
| `30_fleet_500_hosts_50_tasks_scale` | scale | PASS | 3/3 | 6621.06 | - | - | 3/3 checks (500 hosts, 25000 tasks) |

## Running with Live Upstream Oracle

To diff `ansible-rs` live against upstream `ansible/ansible` (`ansible-playbook`, `ansible-inventory`, `ansible-vault`):

```bash
# Option 1: with local oracle/.venv or host ansible-core installed
cargo run -p ansible_rs-parity -- verify --strict --live-oracle

# Option 2: with a local Docker image containing ansible-core
ANSIBLE_ORACLE_IMAGE=cytopia/ansible:latest cargo run -p ansible_rs-parity -- verify --live-oracle
```
