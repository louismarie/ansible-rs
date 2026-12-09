# Parity Scoreboard — ansible-rs

Upstream target: `ansible/ansible (`ansible-playbook`, Python)`  
Oracle command: `ansible-playbook -i inventory.ini playbook.yml --check --diff`  
Live oracle status: active (ansible-playbook [core 2.22.1])

**Recorded Corpus Score:** `52/52` (100.0%) — `2626/2626` individual behavioral assertions passed  
**Live Upstream Oracle Diff:** `50` cases verified live — total Rust `7930.3 ms` vs Python `ansible-playbook` `582410 ms` (**`73.4x` speedup**)

| Case | Category | Status | Assertions | Rust (ms) | Oracle (ms) | Speedup | Detail |
|---|---|---|---:|---:|---:|---:|---|
| `01_inventory_and_vars` | inventory | PASS | 35/35 | 8.79 | 2543 | 289.4x | 35/35 checks (2 hosts, 2 tasks, idempotent (run2=0), live-oracle 289.4x (8.8ms vs 2543ms)) |
| `02_conditionals_and_loops` | playbook | PASS | 25/25 | 7.53 | 2375 | 315.4x | 25/25 checks (2 hosts, 6 tasks, live-oracle 315.4x (7.5ms vs 2375ms)) |
| `03_ini_host_ranges` | inventory | PASS | 45/45 | 2.85 | 762 | 267.4x | 45/45 checks (18 hosts) |
| `04_yaml_inventory_hierarchy` | inventory | PASS | 30/30 | 7.68 | 840 | 109.4x | 30/30 checks (4 hosts) |
| `05_variable_precedence` | precedence | PASS | 9/9 | 3.35 | 998 | 297.9x | 9/9 checks (1 hosts, 1 tasks, live-oracle 297.9x (3.3ms vs 998ms)) |
| `06_host_pattern_algebra` | patterns | PASS | 23/23 | 4.22 | 910 | 215.9x | 23/23 checks (5 hosts, 2 tasks, live-oracle 215.9x (4.2ms vs 910ms)) |
| `07_jinja2_ansible_filters` | templates | PASS | 13/13 | 2.75 | - | - | 13/13 checks (1 hosts) |
| `08_set_fact_and_register` | playbook | PASS | 11/11 | 3.65 | 1034 | 283.7x | 11/11 checks (1 hosts, 3 tasks, live-oracle 283.7x (3.6ms vs 1034ms)) |
| `09_handlers_dedup_and_order` | handlers | PASS | 14/14 | 3.66 | 3089 | 844.6x | 14/14 checks (1 hosts, 3 tasks, 3 handlers, idempotent (run2=0), live-oracle 844.6x (3.7ms vs 3089ms)) |
| `10_tags_and_skip_tags` | playbook | PASS | 13/13 | 3.04 | 1077 | 353.7x | 13/13 checks (1 hosts, 2 tasks, live-oracle 353.7x (3.0ms vs 1077ms)) |
| `11_block_rescue_always` | playbook | PASS | 12/12 | 8.06 | 1250 | 155.2x | 12/12 checks (1 hosts, 6 tasks, live-oracle 155.2x (8.1ms vs 1250ms)) |
| `12_module_file_states` | modules | PASS | 21/21 | 4.06 | 5143 | 1265.6x | 21/21 checks (1 hosts, 5 tasks, idempotent (run2=0), live-oracle 1265.6x (4.1ms vs 5143ms)) |
| `13_module_copy_check_diff` | modules | PASS | 32/32 | 135.15 | 4713 | 34.9x | 32/32 checks (1 hosts, check+diff clean, 2 tasks, idempotent (run2=0), live-oracle 34.9x (135.2ms vs 4713ms)) |
| `14_module_template_check_diff` | modules | PASS | 29/29 | 8.70 | 3153 | 362.3x | 29/29 checks (1 hosts, check+diff clean, 1 tasks, idempotent (run2=0), live-oracle 362.3x (8.7ms vs 3153ms)) |
| `15_module_lineinfile_idempotent` | modules | PASS | 27/27 | 4233.76 | 2958 | 0.7x | 27/27 checks (1 hosts, check+diff clean, 4 tasks, idempotent (run2=0), live-oracle 0.7x (4233.8ms vs 2958ms)) |
| `16_module_stat_command_e2e` | idempotency | PASS | 21/21 | 5.14 | 5400 | 1050.3x | 21/21 checks (1 hosts, 7 tasks, 1 handlers, idempotent (run2=0), live-oracle 1050.3x (5.1ms vs 5400ms)) |
| `17_vault_aes256_cross_interop` | vault | PASS | 20/20 | 235.24 | 7111 | 30.2x | 20/20 checks (1 hosts, vault cross-interop OK) |
| `18_vault_inline_yaml_playbook` | vault | PASS | 23/23 | 49.16 | 1410 | 28.7x | 23/23 checks (1 hosts, 1 tasks, idempotent (run2=0), live-oracle 28.7x (49.2ms vs 1410ms)) |
| `19_roles_precedence_and_templates` | roles | PASS | 23/23 | 3.07 | 6339 | 2061.4x | 23/23 checks (1 hosts, 2 tasks, 1 handlers, idempotent (run2=0), live-oracle 2061.4x (3.1ms vs 6339ms)) |
| `20_include_and_import_tasks` | includes | PASS | 23/23 | 3.22 | 3662 | 1136.6x | 23/23 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 1136.6x (3.2ms vs 3662ms)) |
| `21_block_rescue_always_fail` | playbook | PASS | 22/22 | 3.63 | 4469 | 1231.8x | 22/22 checks (1 hosts, 5 tasks, live-oracle 1231.8x (3.6ms vs 4469ms)) |
| `22_ansible_facts_gathering` | facts | PASS | 21/21 | 7.05 | 5375 | 762.7x | 21/21 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 762.7x (7.0ms vs 5375ms)) |
| `23_module_blockinfile_idempotent` | modules | PASS | 25/25 | 2.75 | 1687 | 612.9x | 25/25 checks (1 hosts, check+diff clean, 2 tasks, idempotent (run2=0), live-oracle 612.9x (2.8ms vs 1687ms)) |
| `24_module_replace_check_diff` | modules | PASS | 23/23 | 4.04 | 1175 | 291.1x | 23/23 checks (1 hosts, check+diff clean, 1 tasks, idempotent (run2=0), live-oracle 291.1x (4.0ms vs 1175ms)) |
| `25_module_ini_file_idempotent` | modules | PASS | 12/12 | 1.64 | - | - | 12/12 checks (1 hosts, check+diff clean, 3 tasks, idempotent (run2=0)) |
| `26_module_tempfile_and_cleanup` | modules | PASS | 8/8 | 3.40 | 3096 | 909.9x | 8/8 checks (1 hosts, 5 tasks, live-oracle 909.9x (3.4ms vs 3096ms)) |
| `27_meta_flush_handlers_multi_phase` | handlers | PASS | 20/20 | 2.52 | 2922 | 1161.8x | 20/20 checks (1 hosts, 3 tasks, 1 handlers, idempotent (run2=0), live-oracle 1161.8x (2.5ms vs 2922ms)) |
| `28_module_uri_mock_http` | modules | PASS | 16/16 | 10.74 | 2844 | 264.8x | 16/16 checks (1 hosts, 4 tasks, idempotent (run2=0), live-oracle 264.8x (10.7ms vs 2844ms)) |
| `29_inventory_json_complex_diff` | inventory | PASS | 38/38 | 24.33 | 613 | 25.2x | 38/38 checks (6 hosts) |
| `30_fleet_500_hosts_50_tasks_scale` | scale | PASS | 507/507 | 1264.56 | 301873 | 238.7x | 507/507 checks (500 hosts, 25000 tasks, live-oracle 238.7x (1264.6ms vs 301873ms)) |
| `31_lookup_env_file_template` | templates | PASS | 16/16 | 4.98 | 1612 | 323.9x | 16/16 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 323.9x (5.0ms vs 1612ms)) |
| `32_delegate_to_and_run_once` | playbook | PASS | 33/33 | 6.01 | 2391 | 397.7x | 33/33 checks (3 hosts, 8 tasks, idempotent (run2=0), live-oracle 397.7x (6.0ms vs 2391ms)) |
| `33_until_retries_polling` | playbook | PASS | 11/11 | 25.26 | 3480 | 137.7x | 11/11 checks (1 hosts, 3 tasks, live-oracle 137.7x (25.3ms vs 3480ms)) |
| `34_loop_control_and_ansible_loop` | playbook | PASS | 22/22 | 4.56 | 3423 | 750.0x | 22/22 checks (1 hosts, 2 tasks, idempotent (run2=0), live-oracle 750.0x (4.6ms vs 3423ms)) |
| `35_vars_files_and_encrypted_vault_vars` | vault | PASS | 16/16 | 59.61 | 2281 | 38.3x | 16/16 checks (1 hosts, 2 tasks, idempotent (run2=0), live-oracle 38.3x (59.6ms vs 2281ms)) |
| `36_import_playbook_multi_play` | includes | PASS | 29/29 | 3.19 | 3378 | 1059.5x | 29/29 checks (2 hosts, 4 tasks, idempotent (run2=0), live-oracle 1059.5x (3.2ms vs 3378ms)) |
| `37_changed_and_failed_when_expressions` | playbook | PASS | 18/18 | 9.04 | 3470 | 383.7x | 18/18 checks (1 hosts, 6 tasks, live-oracle 383.7x (9.0ms vs 3470ms)) |
| `38_module_shell_vs_command` | modules | PASS | 15/15 | 11.71 | 2045 | 174.6x | 15/15 checks (1 hosts, 5 tasks, idempotent (run2=0), live-oracle 174.6x (11.7ms vs 2045ms)) |
| `39_module_find_and_register` | modules | PASS | 16/16 | 3.67 | 2498 | 679.9x | 16/16 checks (1 hosts, 5 tasks, idempotent (run2=0), live-oracle 679.9x (3.7ms vs 2498ms)) |
| `40_module_slurp_and_b64decode` | modules | PASS | 16/16 | 2.86 | 2016 | 704.6x | 16/16 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 704.6x (2.9ms vs 2016ms)) |
| `41_module_fetch_and_unarchive` | modules | PASS | 19/19 | 6.27 | 2417 | 385.4x | 19/19 checks (1 hosts, 4 tasks, idempotent (run2=0), live-oracle 385.4x (6.3ms vs 2417ms)) |
| `42_module_get_url_checksum_idempotent` | modules | PASS | 18/18 | 10.37 | 2096 | 202.1x | 18/18 checks (1 hosts, 4 tasks, idempotent (run2=0), live-oracle 202.1x (10.4ms vs 2096ms)) |
| `43_nested_role_dependencies_meta` | roles | PASS | 16/16 | 13.29 | 1793 | 135.0x | 16/16 checks (1 hosts, 5 tasks, idempotent (run2=0), live-oracle 135.0x (13.3ms vs 1793ms)) |
| `44_live_ssh_container_multi_task` | ssh | PASS | 12/12 | 623.84 | 8165 | 13.1x | 12/12 checks (LIVE Docker OpenSSH parity, 12 tasks, idempotent (run2=0), live-oracle 13.1x (623.8ms vs 8165ms)) |
| `45_stress_1000_hosts_template_fleet` | scale | PASS | 1007/1007 | 453.53 | 134568 | 296.7x | 1007/1007 checks (1000 hosts, 10000 tasks, live-oracle 296.7x (453.5ms vs 134568ms)) |
| `46_no_log_vault_secret_redaction` | vault | PASS | 35/35 | 40.66 | 2771 | 68.2x | 35/35 checks (1 hosts, check+diff clean, 5 tasks, idempotent (run2=0), live-oracle 68.2x (40.7ms vs 2771ms)) |
| `47_variable_precedence_set_fact_and_extra_vars` | precedence | PASS | 16/16 | 3.11 | 1445 | 464.4x | 16/16 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 464.4x (3.1ms vs 1445ms)) |
| `48_when_truthiness_and_defined_semantics` | playbook | PASS | 33/33 | 3.28 | 3252 | 991.9x | 33/33 checks (1 hosts, 17 tasks, idempotent (run2=0), live-oracle 991.9x (3.3ms vs 3252ms)) |
| `49_lineinfile_blockinfile_adversarial_edges` | modules | PASS | 37/37 | 11.38 | 4074 | 357.9x | 37/37 checks (1 hosts, check+diff clean, 9 tasks, idempotent (run2=0), live-oracle 357.9x (11.4ms vs 4074ms)) |
| `50_copy_template_symlinks_binary_modes` | modules | PASS | 52/52 | 10.84 | 4936 | 455.5x | 52/52 checks (1 hosts, check+diff clean, 7 tasks, idempotent (run2=0), live-oracle 455.5x (10.8ms vs 4936ms)) |
| `51_block_rescue_always_include_and_any_errors_fatal` | playbook | PASS | 36/36 | 8.13 | 3914 | 481.7x | 36/36 checks (2 hosts, 10 tasks, live-oracle 481.7x (8.1ms vs 3914ms)) |
| `52_ssh_adversarial_quoting_and_filenames` | ssh | PASS | 12/12 | 561.39 | 7563 | 13.5x | 12/12 checks (LIVE Docker OpenSSH parity, 9 tasks, idempotent (run2=0), live-oracle 13.5x (561.4ms vs 7563ms)) |

## Running with Live Upstream Oracle

To diff `ansible-rs` live against upstream `ansible/ansible` (`ansible-playbook`, `ansible-inventory`, `ansible-vault`):

```bash
# Option 1: with local oracle/.venv or host ansible-core installed
cargo run -p ansible_rs-parity -- verify --strict --live-oracle

# Option 2: with a local Docker image containing ansible-core
ANSIBLE_ORACLE_IMAGE=cytopia/ansible:latest cargo run -p ansible_rs-parity -- verify --live-oracle
```
