# Parity Scoreboard — ansible-rs

Upstream target: `ansible/ansible (`ansible-playbook`, Python)`  
Oracle command: `ansible-playbook -i inventory.ini playbook.yml --check --diff`  
Live oracle status: active (ansible-playbook [core 2.22.1])

**Recorded Corpus Score:** `66/66` (100.0%) — `2919/2919` individual behavioral assertions passed  
**Live Upstream Oracle Diff:** `63` cases verified live — total Rust `8083.8 ms` vs Python `ansible-playbook` `749135 ms` (**`92.7x` speedup**)

| Case | Category | Status | Assertions | Rust (ms) | Oracle (ms) | Speedup | Detail |
|---|---|---|---:|---:|---:|---:|---|
| `01_inventory_and_vars` | inventory | PASS | 35/35 | 5.72 | 1771 | 309.8x | 35/35 checks (2 hosts, 2 tasks, idempotent (run2=0), live-oracle 309.8x (5.7ms vs 1771ms)) |
| `02_conditionals_and_loops` | playbook | PASS | 25/25 | 3.98 | 1824 | 458.0x | 25/25 checks (2 hosts, 6 tasks, live-oracle 458.0x (4.0ms vs 1824ms)) |
| `03_ini_host_ranges` | inventory | PASS | 45/45 | 2.69 | 547 | 203.3x | 45/45 checks (18 hosts) |
| `04_yaml_inventory_hierarchy` | inventory | PASS | 30/30 | 1.87 | 524 | 280.4x | 30/30 checks (4 hosts) |
| `05_variable_precedence` | precedence | PASS | 9/9 | 3.26 | 740 | 226.7x | 9/9 checks (1 hosts, 1 tasks, live-oracle 226.7x (3.3ms vs 740ms)) |
| `06_host_pattern_algebra` | patterns | PASS | 23/23 | 2.84 | 804 | 283.3x | 23/23 checks (5 hosts, 2 tasks, live-oracle 283.3x (2.8ms vs 804ms)) |
| `07_jinja2_ansible_filters` | templates | PASS | 13/13 | 1.05 | - | - | 13/13 checks (1 hosts) |
| `08_set_fact_and_register` | playbook | PASS | 11/11 | 3.36 | 717 | 213.3x | 11/11 checks (1 hosts, 3 tasks, live-oracle 213.3x (3.4ms vs 717ms)) |
| `09_handlers_dedup_and_order` | handlers | PASS | 14/14 | 3.33 | 2321 | 697.9x | 14/14 checks (1 hosts, 3 tasks, 3 handlers, idempotent (run2=0), live-oracle 697.9x (3.3ms vs 2321ms)) |
| `10_tags_and_skip_tags` | playbook | PASS | 13/13 | 3.16 | 960 | 304.2x | 13/13 checks (1 hosts, 2 tasks, live-oracle 304.2x (3.2ms vs 960ms)) |
| `11_block_rescue_always` | playbook | PASS | 12/12 | 3.40 | 1009 | 296.9x | 12/12 checks (1 hosts, 6 tasks, live-oracle 296.9x (3.4ms vs 1009ms)) |
| `12_module_file_states` | modules | PASS | 21/21 | 2.83 | 3712 | 1312.4x | 21/21 checks (1 hosts, 5 tasks, idempotent (run2=0), live-oracle 1312.4x (2.8ms vs 3712ms)) |
| `13_module_copy_check_diff` | modules | PASS | 32/32 | 9.83 | 3294 | 335.1x | 32/32 checks (1 hosts, check+diff clean, 2 tasks, idempotent (run2=0), live-oracle 335.1x (9.8ms vs 3294ms)) |
| `14_module_template_check_diff` | modules | PASS | 29/29 | 2.68 | 3141 | 1172.0x | 29/29 checks (1 hosts, check+diff clean, 1 tasks, idempotent (run2=0), live-oracle 1172.0x (2.7ms vs 3141ms)) |
| `15_module_lineinfile_idempotent` | modules | PASS | 27/27 | 3.40 | 2183 | 641.5x | 27/27 checks (1 hosts, check+diff clean, 4 tasks, idempotent (run2=0), live-oracle 641.5x (3.4ms vs 2183ms)) |
| `16_module_stat_command_e2e` | idempotency | PASS | 21/21 | 4.54 | 4301 | 946.6x | 21/21 checks (1 hosts, 7 tasks, 1 handlers, idempotent (run2=0), live-oracle 946.6x (4.5ms vs 4301ms)) |
| `17_vault_aes256_cross_interop` | vault | PASS | 20/20 | 192.27 | 3988 | 20.7x | 20/20 checks (1 hosts, vault cross-interop OK) |
| `18_vault_inline_yaml_playbook` | vault | PASS | 23/23 | 45.32 | 2181 | 48.1x | 23/23 checks (1 hosts, 1 tasks, idempotent (run2=0), live-oracle 48.1x (45.3ms vs 2181ms)) |
| `19_roles_precedence_and_templates` | roles | PASS | 23/23 | 4.61 | 3283 | 712.7x | 23/23 checks (1 hosts, 2 tasks, 1 handlers, idempotent (run2=0), live-oracle 712.7x (4.6ms vs 3283ms)) |
| `20_include_and_import_tasks` | includes | PASS | 23/23 | 3.87 | 4196 | 1083.3x | 23/23 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 1083.3x (3.9ms vs 4196ms)) |
| `21_block_rescue_always_fail` | playbook | PASS | 22/22 | 3.99 | 5637 | 1411.4x | 22/22 checks (1 hosts, 5 tasks, live-oracle 1411.4x (4.0ms vs 5637ms)) |
| `22_ansible_facts_gathering` | facts | PASS | 21/21 | 4.88 | 5085 | 1042.2x | 21/21 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 1042.2x (4.9ms vs 5085ms)) |
| `23_module_blockinfile_idempotent` | modules | PASS | 25/25 | 8.46 | 1858 | 219.7x | 25/25 checks (1 hosts, check+diff clean, 2 tasks, idempotent (run2=0), live-oracle 219.7x (8.5ms vs 1858ms)) |
| `24_module_replace_check_diff` | modules | PASS | 23/23 | 167.44 | 1377 | 8.2x | 23/23 checks (1 hosts, check+diff clean, 1 tasks, idempotent (run2=0), live-oracle 8.2x (167.4ms vs 1377ms)) |
| `25_module_ini_file_idempotent` | modules | PASS | 12/12 | 1589.90 | - | - | 12/12 checks (1 hosts, check+diff clean, 3 tasks, idempotent (run2=0)) |
| `26_module_tempfile_and_cleanup` | modules | PASS | 8/8 | 3.99 | 2813 | 705.4x | 8/8 checks (1 hosts, 5 tasks, live-oracle 705.4x (4.0ms vs 2813ms)) |
| `27_meta_flush_handlers_multi_phase` | handlers | PASS | 20/20 | 3.11 | 2868 | 921.0x | 20/20 checks (1 hosts, 3 tasks, 1 handlers, idempotent (run2=0), live-oracle 921.0x (3.1ms vs 2868ms)) |
| `28_module_uri_mock_http` | modules | PASS | 16/16 | 10.76 | 2962 | 275.4x | 16/16 checks (1 hosts, 4 tasks, idempotent (run2=0), live-oracle 275.4x (10.8ms vs 2962ms)) |
| `29_inventory_json_complex_diff` | inventory | PASS | 38/38 | 27.22 | 628 | 23.1x | 38/38 checks (6 hosts) |
| `30_fleet_500_hosts_50_tasks_scale` | scale | PASS | 507/507 | 2487.26 | 404496 | 162.6x | 507/507 checks (500 hosts, 25000 tasks, live-oracle 162.6x (2487.3ms vs 404496ms)) |
| `31_lookup_env_file_template` | templates | PASS | 16/16 | 12.70 | 2592 | 204.1x | 16/16 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 204.1x (12.7ms vs 2592ms)) |
| `32_delegate_to_and_run_once` | playbook | PASS | 33/33 | 6.63 | 4997 | 753.9x | 33/33 checks (3 hosts, 8 tasks, idempotent (run2=0), live-oracle 753.9x (6.6ms vs 4997ms)) |
| `33_until_retries_polling` | playbook | PASS | 11/11 | 12.07 | 3780 | 313.1x | 11/11 checks (1 hosts, 3 tasks, live-oracle 313.1x (12.1ms vs 3780ms)) |
| `34_loop_control_and_ansible_loop` | playbook | PASS | 22/22 | 2.93 | 3350 | 1142.9x | 22/22 checks (1 hosts, 2 tasks, idempotent (run2=0), live-oracle 1142.9x (2.9ms vs 3350ms)) |
| `35_vars_files_and_encrypted_vault_vars` | vault | PASS | 16/16 | 39.60 | 1705 | 43.1x | 16/16 checks (1 hosts, 2 tasks, idempotent (run2=0), live-oracle 43.1x (39.6ms vs 1705ms)) |
| `36_import_playbook_multi_play` | includes | PASS | 29/29 | 3.84 | 2479 | 645.3x | 29/29 checks (2 hosts, 4 tasks, idempotent (run2=0), live-oracle 645.3x (3.8ms vs 2479ms)) |
| `37_changed_and_failed_when_expressions` | playbook | PASS | 18/18 | 11.12 | 2228 | 200.4x | 18/18 checks (1 hosts, 6 tasks, live-oracle 200.4x (11.1ms vs 2228ms)) |
| `38_module_shell_vs_command` | modules | PASS | 15/15 | 11.60 | 3863 | 333.0x | 15/15 checks (1 hosts, 5 tasks, idempotent (run2=0), live-oracle 333.0x (11.6ms vs 3863ms)) |
| `39_module_find_and_register` | modules | PASS | 16/16 | 5.12 | 3264 | 638.0x | 16/16 checks (1 hosts, 5 tasks, idempotent (run2=0), live-oracle 638.0x (5.1ms vs 3264ms)) |
| `40_module_slurp_and_b64decode` | modules | PASS | 16/16 | 2.69 | 2642 | 983.6x | 16/16 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 983.6x (2.7ms vs 2642ms)) |
| `41_module_fetch_and_unarchive` | modules | PASS | 19/19 | 11.37 | 2807 | 246.9x | 19/19 checks (1 hosts, 4 tasks, idempotent (run2=0), live-oracle 246.9x (11.4ms vs 2807ms)) |
| `42_module_get_url_checksum_idempotent` | modules | PASS | 18/18 | 12.21 | 1662 | 136.1x | 18/18 checks (1 hosts, 4 tasks, idempotent (run2=0), live-oracle 136.1x (12.2ms vs 1662ms)) |
| `43_nested_role_dependencies_meta` | roles | PASS | 16/16 | 7.86 | 1655 | 210.7x | 16/16 checks (1 hosts, 5 tasks, idempotent (run2=0), live-oracle 210.7x (7.9ms vs 1655ms)) |
| `44_live_ssh_container_multi_task` | ssh | PASS | 12/12 | 614.56 | 7871 | 12.8x | 12/12 checks (LIVE Docker OpenSSH parity, 12 tasks, idempotent (run2=0), live-oracle 12.8x (614.6ms vs 7871ms)) |
| `45_stress_1000_hosts_template_fleet` | scale | PASS | 1007/1007 | 1735.37 | 154746 | 89.2x | 1007/1007 checks (1000 hosts, 10000 tasks, live-oracle 89.2x (1735.4ms vs 154746ms)) |
| `46_no_log_vault_secret_redaction` | vault | PASS | 35/35 | 77.37 | 4460 | 57.6x | 35/35 checks (1 hosts, check+diff clean, 5 tasks, idempotent (run2=0), live-oracle 57.6x (77.4ms vs 4460ms)) |
| `47_variable_precedence_set_fact_and_extra_vars` | precedence | PASS | 16/16 | 3.02 | 1903 | 629.8x | 16/16 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 629.8x (3.0ms vs 1903ms)) |
| `48_when_truthiness_and_defined_semantics` | playbook | PASS | 33/33 | 3.97 | 3717 | 935.9x | 33/33 checks (1 hosts, 17 tasks, idempotent (run2=0), live-oracle 935.9x (4.0ms vs 3717ms)) |
| `49_lineinfile_blockinfile_adversarial_edges` | modules | PASS | 37/37 | 7.72 | 3727 | 482.9x | 37/37 checks (1 hosts, check+diff clean, 9 tasks, idempotent (run2=0), live-oracle 482.9x (7.7ms vs 3727ms)) |
| `50_copy_template_symlinks_binary_modes` | modules | PASS | 52/52 | 3.25 | 6229 | 1918.7x | 52/52 checks (1 hosts, check+diff clean, 7 tasks, idempotent (run2=0), live-oracle 1918.7x (3.2ms vs 6229ms)) |
| `51_block_rescue_always_include_and_any_errors_fatal` | playbook | PASS | 36/36 | 10.42 | 4582 | 439.7x | 36/36 checks (2 hosts, 10 tasks, live-oracle 439.7x (10.4ms vs 4582ms)) |
| `52_ssh_adversarial_quoting_and_filenames` | ssh | PASS | 12/12 | 599.97 | 7229 | 12.0x | 12/12 checks (LIVE Docker OpenSSH parity, 9 tasks, idempotent (run2=0), live-oracle 12.0x (600.0ms vs 7229ms)) |
| `53_module_replace_backup_and_scoping` | modules | PASS | 23/23 | 3.29 | 2275 | 690.8x | 23/23 checks (1 hosts, check+diff clean, 4 tasks, idempotent (run2=0), live-oracle 690.8x (3.3ms vs 2275ms)) |
| `54_module_unarchive_zip_and_creates` | modules | PASS | 20/20 | 15.50 | 2967 | 191.4x | 20/20 checks (1 hosts, 4 tasks, idempotent (run2=0), live-oracle 191.4x (15.5ms vs 2967ms)) |
| `55_module_unarchive_zip_slip_rejection` | security | PASS | 8/8 | 11.96 | - | - | 8/8 checks (1 hosts, 4 tasks) |
| `56_module_get_url_guards_and_force_skip` | modules | PASS | 21/21 | 15.76 | 3022 | 191.7x | 21/21 checks (1 hosts, 5 tasks, idempotent (run2=0), live-oracle 191.7x (15.8ms vs 3022ms)) |
| `57_module_uri_rest_methods_and_changed_when` | modules | PASS | 10/10 | 20.94 | 3089 | 147.5x | 10/10 checks (1 hosts, 6 tasks, live-oracle 147.5x (20.9ms vs 3089ms)) |
| `58_module_wait_for_port_file_regex` | modules | PASS | 16/16 | 1005.68 | 5391 | 5.4x | 16/16 checks (1 hosts, 7 tasks, idempotent (run2=0), live-oracle 5.4x (1005.7ms vs 5391ms)) |
| `59_module_cron_idempotent_lifecycle` | modules | PASS | 23/23 | 4.55 | 2131 | 468.1x | 23/23 checks (1 hosts, check+diff clean, 3 tasks, idempotent (run2=0), live-oracle 468.1x (4.6ms vs 2131ms)) |
| `60_jinja2_complete_filter_pipeline` | templates | PASS | 30/30 | 6.75 | 1858 | 275.4x | 30/30 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 275.4x (6.7ms vs 1858ms)) |
| `61_serial_rolling_batches_and_percentages` | playbook | PASS | 36/36 | 4.68 | 9541 | 2038.4x | 36/36 checks (4 hosts, 7 tasks, 4 handlers, idempotent (run2=0), live-oracle 2038.4x (4.7ms vs 9541ms)) |
| `62_serial_max_fail_percentage_abort` | playbook | PASS | 18/18 | 3.44 | 885 | 257.1x | 18/18 checks (4 hosts, 2 tasks, live-oracle 257.1x (3.4ms vs 885ms)) |
| `63_serial_max_fail_percentage_within_limit` | playbook | PASS | 31/31 | 4.45 | 2915 | 654.4x | 31/31 checks (4 hosts, 7 tasks, live-oracle 654.4x (4.5ms vs 2915ms)) |
| `64_delegate_to_run_once_advanced` | playbook | PASS | 23/23 | 4.24 | 2049 | 482.7x | 23/23 checks (4 hosts, 5 tasks, idempotent (run2=0), live-oracle 482.7x (4.2ms vs 2049ms)) |
| `65_cli_limit_tags_skip_tags_start_at_task` | playbook | PASS | 22/22 | 2.84 | 2724 | 957.9x | 22/22 checks (3 hosts, 2 tasks, idempotent (run2=0), live-oracle 957.9x (2.8ms vs 2724ms)) |
| `66_ssh_become_and_production_modules_live` | ssh | PASS | 12/12 | 776.20 | 9581 | 12.3x | 12/12 checks (LIVE Docker OpenSSH parity, 12 tasks, idempotent (run2=0), live-oracle 12.3x (776.2ms vs 9581ms)) |

## Running with Live Upstream Oracle

To diff `ansible-rs` live against upstream `ansible/ansible` (`ansible-playbook`, `ansible-inventory`, `ansible-vault`):

```bash
# Option 1: with local oracle/.venv or host ansible-core installed
cargo run -p ansible_rs-parity -- verify --strict --live-oracle

# Option 2: with a local Docker image containing ansible-core
ANSIBLE_ORACLE_IMAGE=cytopia/ansible:latest cargo run -p ansible_rs-parity -- verify --live-oracle
```
