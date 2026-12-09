# Parity Scoreboard — ansible-rs

Upstream target: `ansible/ansible (`ansible-playbook`, Python)`  
Oracle command: `ansible-playbook -i inventory.ini playbook.yml --check --diff`  
Live oracle status: not requested (active (ansible-playbook [core 2.22.1]))

**Recorded Corpus Score:** `45/45` (100.0%) — `598/598` individual behavioral assertions passed

| Case | Category | Status | Assertions | Rust (ms) | Oracle (ms) | Speedup | Detail |
|---|---|---|---:|---:|---:|---:|---|
| `01_inventory_and_vars` | inventory | PASS | 21/21 | 1.35 | - | - | 21/21 checks (2 hosts, 2 tasks, idempotent (run2=0)) |
| `02_conditionals_and_loops` | playbook | PASS | 19/19 | 3.55 | - | - | 19/19 checks (2 hosts, 6 tasks) |
| `03_ini_host_ranges` | inventory | PASS | 37/37 | 1.36 | - | - | 37/37 checks (18 hosts) |
| `04_yaml_inventory_hierarchy` | inventory | PASS | 24/24 | 0.74 | - | - | 24/24 checks (4 hosts) |
| `05_variable_precedence` | precedence | PASS | 4/4 | 1.19 | - | - | 4/4 checks (1 hosts, 1 tasks) |
| `06_host_pattern_algebra` | patterns | PASS | 17/17 | 1.24 | - | - | 17/17 checks (5 hosts, 2 tasks) |
| `07_jinja2_ansible_filters` | templates | PASS | 13/13 | 1.99 | - | - | 13/13 checks (1 hosts) |
| `08_set_fact_and_register` | playbook | PASS | 6/6 | 0.98 | - | - | 6/6 checks (1 hosts, 3 tasks) |
| `09_handlers_dedup_and_order` | handlers | PASS | 7/7 | 0.68 | - | - | 7/7 checks (1 hosts, 3 tasks, 3 handlers, idempotent (run2=0)) |
| `10_tags_and_skip_tags` | playbook | PASS | 8/8 | 0.39 | - | - | 8/8 checks (1 hosts, 2 tasks) |
| `11_block_rescue_always` | playbook | PASS | 7/7 | 1.22 | - | - | 7/7 checks (1 hosts, 6 tasks) |
| `12_module_file_states` | modules | PASS | 14/14 | 0.68 | - | - | 14/14 checks (1 hosts, 5 tasks, idempotent (run2=0)) |
| `13_module_copy_check_diff` | modules | PASS | 21/21 | 0.45 | - | - | 21/21 checks (1 hosts, check+diff clean, 2 tasks, idempotent (run2=0)) |
| `14_module_template_check_diff` | modules | PASS | 18/18 | 0.45 | - | - | 18/18 checks (1 hosts, check+diff clean, 1 tasks, idempotent (run2=0)) |
| `15_module_lineinfile_idempotent` | modules | PASS | 16/16 | 1.74 | - | - | 16/16 checks (1 hosts, check+diff clean, 4 tasks, idempotent (run2=0)) |
| `16_module_stat_command_e2e` | idempotency | PASS | 14/14 | 3.60 | - | - | 14/14 checks (1 hosts, 7 tasks, 1 handlers, idempotent (run2=0)) |
| `17_vault_aes256_cross_interop` | vault | PASS | 8/8 | 3639.61 | - | - | 8/8 checks (1 hosts, vault AES256 OK) |
| `18_vault_inline_yaml_playbook` | vault | PASS | 12/12 | 0.50 | - | - | 12/12 checks (1 hosts, 1 tasks, idempotent (run2=0)) |
| `19_roles_precedence_and_templates` | roles | PASS | 16/16 | 1.11 | - | - | 16/16 checks (1 hosts, 2 tasks, 1 handlers, idempotent (run2=0)) |
| `20_include_and_import_tasks` | includes | PASS | 16/16 | 1.32 | - | - | 16/16 checks (1 hosts, 3 tasks, idempotent (run2=0)) |
| `21_block_rescue_always_fail` | playbook | PASS | 17/17 | 0.87 | - | - | 17/17 checks (1 hosts, 5 tasks) |
| `22_ansible_facts_gathering` | facts | PASS | 14/14 | 4.30 | - | - | 14/14 checks (1 hosts, 3 tasks, idempotent (run2=0)) |
| `23_module_blockinfile_idempotent` | modules | PASS | 14/14 | 0.75 | - | - | 14/14 checks (1 hosts, check+diff clean, 2 tasks, idempotent (run2=0)) |
| `24_module_replace_check_diff` | modules | PASS | 12/12 | 1.87 | - | - | 12/12 checks (1 hosts, check+diff clean, 1 tasks, idempotent (run2=0)) |
| `25_module_ini_file_idempotent` | modules | PASS | 12/12 | 0.95 | - | - | 12/12 checks (1 hosts, check+diff clean, 3 tasks, idempotent (run2=0)) |
| `26_module_tempfile_and_cleanup` | modules | PASS | 3/3 | 1.14 | - | - | 3/3 checks (1 hosts, 5 tasks) |
| `27_meta_flush_handlers_multi_phase` | handlers | PASS | 13/13 | 0.66 | - | - | 13/13 checks (1 hosts, 3 tasks, 1 handlers, idempotent (run2=0)) |
| `28_module_uri_mock_http` | modules | PASS | 9/9 | 10.90 | - | - | 9/9 checks (1 hosts, 4 tasks, idempotent (run2=0)) |
| `29_inventory_json_complex_diff` | inventory | PASS | 31/31 | 398.93 | - | - | 31/31 checks (6 hosts) |
| `30_fleet_500_hosts_50_tasks_scale` | scale | PASS | 3/3 | 3271.69 | - | - | 3/3 checks (500 hosts, 25000 tasks) |
| `31_lookup_env_file_template` | templates | PASS | 9/9 | 4.10 | - | - | 9/9 checks (1 hosts, 3 tasks, idempotent (run2=0)) |
| `32_delegate_to_and_run_once` | playbook | PASS | 24/24 | 2.70 | - | - | 24/24 checks (3 hosts, 8 tasks, idempotent (run2=0)) |
| `33_until_retries_polling` | playbook | PASS | 6/6 | 2668.49 | - | - | 6/6 checks (1 hosts, 3 tasks) |
| `34_loop_control_and_ansible_loop` | playbook | PASS | 15/15 | 3.16 | - | - | 15/15 checks (1 hosts, 2 tasks, idempotent (run2=0)) |
| `35_vars_files_and_encrypted_vault_vars` | vault | PASS | 9/9 | 1039.39 | - | - | 9/9 checks (1 hosts, 2 tasks, idempotent (run2=0)) |
| `36_import_playbook_multi_play` | includes | PASS | 21/21 | 1.71 | - | - | 21/21 checks (2 hosts, 4 tasks, idempotent (run2=0)) |
| `37_changed_and_failed_when_expressions` | playbook | PASS | 13/13 | 8.26 | - | - | 13/13 checks (1 hosts, 6 tasks) |
| `38_module_shell_vs_command` | modules | PASS | 8/8 | 6.96 | - | - | 8/8 checks (1 hosts, 5 tasks, idempotent (run2=0)) |
| `39_module_find_and_register` | modules | PASS | 9/9 | 4.95 | - | - | 9/9 checks (1 hosts, 5 tasks, idempotent (run2=0)) |
| `40_module_slurp_and_b64decode` | modules | PASS | 9/9 | 0.67 | - | - | 9/9 checks (1 hosts, 3 tasks, idempotent (run2=0)) |
| `41_module_fetch_and_unarchive` | modules | PASS | 12/12 | 4.34 | - | - | 12/12 checks (1 hosts, 4 tasks, idempotent (run2=0)) |
| `42_module_get_url_checksum_idempotent` | modules | PASS | 11/11 | 10.44 | - | - | 11/11 checks (1 hosts, 4 tasks, idempotent (run2=0)) |
| `43_nested_role_dependencies_meta` | roles | PASS | 9/9 | 2.35 | - | - | 9/9 checks (1 hosts, 5 tasks, idempotent (run2=0)) |
| `44_live_ssh_container_multi_task` | ssh | PASS | 14/14 | 4.09 | - | - | 14/14 checks (mock-ssh transport, 12 tasks, 9 remote cmds, idempotent (run2=0)) |
| `45_stress_1000_hosts_template_fleet` | scale | PASS | 3/3 | 865.61 | - | - | 3/3 checks (1000 hosts, 10000 tasks) |

## Running with Live Upstream Oracle

To diff `ansible-rs` live against upstream `ansible/ansible` (`ansible-playbook`, `ansible-inventory`, `ansible-vault`):

```bash
# Option 1: with local oracle/.venv or host ansible-core installed
cargo run -p ansible_rs-parity -- verify --strict --live-oracle

# Option 2: with a local Docker image containing ansible-core
ANSIBLE_ORACLE_IMAGE=cytopia/ansible:latest cargo run -p ansible_rs-parity -- verify --live-oracle
```
