# Parity Scoreboard — ansible-rs

Upstream target: `ansible/ansible (`ansible-playbook`, Python)`  
Oracle command: `ansible-playbook -i inventory.ini playbook.yml --check --diff`  
Live oracle status: active (ansible-playbook [core 2.22.1])

**Recorded Corpus Score:** `82/82` (100.0%) — `3348/3348` individual behavioral assertions passed  
**Live Upstream Oracle Diff:** `78` cases verified live — total Rust `9597.5 ms` vs Python `ansible-playbook` `878165 ms` (**`91.5x` speedup**)

| Case | Category | Status | Assertions | Rust (ms) | Oracle (ms) | Speedup | Detail |
|---|---|---|---:|---:|---:|---:|---|
| `01_inventory_and_vars` | inventory | PASS | 35/35 | 3.22 | 2522 | 783.9x | 35/35 checks (2 hosts, 2 tasks, idempotent (run2=0), live-oracle 783.9x (3.2ms vs 2522ms)) |
| `02_conditionals_and_loops` | playbook | PASS | 25/25 | 5.00 | 1801 | 360.1x | 25/25 checks (2 hosts, 6 tasks, live-oracle 360.1x (5.0ms vs 1801ms)) |
| `03_ini_host_ranges` | inventory | PASS | 45/45 | 2.54 | 723 | 284.3x | 45/45 checks (18 hosts) |
| `04_yaml_inventory_hierarchy` | inventory | PASS | 30/30 | 2.74 | 714 | 260.9x | 30/30 checks (4 hosts) |
| `05_variable_precedence` | precedence | PASS | 9/9 | 3.44 | 772 | 224.5x | 9/9 checks (1 hosts, 1 tasks, live-oracle 224.5x (3.4ms vs 772ms)) |
| `06_host_pattern_algebra` | patterns | PASS | 23/23 | 2.72 | 814 | 299.3x | 23/23 checks (5 hosts, 2 tasks, live-oracle 299.3x (2.7ms vs 814ms)) |
| `07_jinja2_ansible_filters` | templates | PASS | 13/13 | 0.41 | - | - | 13/13 checks (1 hosts) |
| `08_set_fact_and_register` | playbook | PASS | 11/11 | 3.15 | 882 | 280.1x | 11/11 checks (1 hosts, 3 tasks, live-oracle 280.1x (3.1ms vs 882ms)) |
| `09_handlers_dedup_and_order` | handlers | PASS | 14/14 | 3.32 | 2889 | 869.5x | 14/14 checks (1 hosts, 3 tasks, 3 handlers, idempotent (run2=0), live-oracle 869.5x (3.3ms vs 2889ms)) |
| `10_tags_and_skip_tags` | playbook | PASS | 13/13 | 2.81 | 778 | 277.4x | 13/13 checks (1 hosts, 2 tasks, live-oracle 277.4x (2.8ms vs 778ms)) |
| `11_block_rescue_always` | playbook | PASS | 12/12 | 2.78 | 841 | 302.9x | 12/12 checks (1 hosts, 6 tasks, live-oracle 302.9x (2.8ms vs 841ms)) |
| `12_module_file_states` | modules | PASS | 21/21 | 4.28 | 3849 | 898.3x | 21/21 checks (1 hosts, 5 tasks, idempotent (run2=0), live-oracle 898.3x (4.3ms vs 3849ms)) |
| `13_module_copy_check_diff` | modules | PASS | 32/32 | 2.55 | 4532 | 1776.9x | 32/32 checks (1 hosts, check+diff clean, 2 tasks, idempotent (run2=0), live-oracle 1776.9x (2.6ms vs 4532ms)) |
| `14_module_template_check_diff` | modules | PASS | 29/29 | 3.56 | 3269 | 917.6x | 29/29 checks (1 hosts, check+diff clean, 1 tasks, idempotent (run2=0), live-oracle 917.6x (3.6ms vs 3269ms)) |
| `15_module_lineinfile_idempotent` | modules | PASS | 27/27 | 3.62 | 2458 | 678.7x | 27/27 checks (1 hosts, check+diff clean, 4 tasks, idempotent (run2=0), live-oracle 678.7x (3.6ms vs 2458ms)) |
| `16_module_stat_command_e2e` | idempotency | PASS | 21/21 | 4.85 | 5283 | 1088.7x | 21/21 checks (1 hosts, 7 tasks, 1 handlers, idempotent (run2=0), live-oracle 1088.7x (4.9ms vs 5283ms)) |
| `17_vault_aes256_cross_interop` | vault | PASS | 20/20 | 183.43 | 4130 | 22.5x | 20/20 checks (1 hosts, vault cross-interop OK) |
| `18_vault_inline_yaml_playbook` | vault | PASS | 23/23 | 44.13 | 1526 | 34.6x | 23/23 checks (1 hosts, 1 tasks, idempotent (run2=0), live-oracle 34.6x (44.1ms vs 1526ms)) |
| `19_roles_precedence_and_templates` | roles | PASS | 23/23 | 3.24 | 2379 | 734.7x | 23/23 checks (1 hosts, 2 tasks, 1 handlers, idempotent (run2=0), live-oracle 734.7x (3.2ms vs 2379ms)) |
| `20_include_and_import_tasks` | includes | PASS | 23/23 | 3.29 | 2534 | 770.2x | 23/23 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 770.2x (3.3ms vs 2534ms)) |
| `21_block_rescue_always_fail` | playbook | PASS | 22/22 | 3.58 | 4110 | 1149.5x | 22/22 checks (1 hosts, 5 tasks, live-oracle 1149.5x (3.6ms vs 4110ms)) |
| `22_ansible_facts_gathering` | facts | PASS | 21/21 | 10.37 | 4735 | 456.5x | 21/21 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 456.5x (10.4ms vs 4735ms)) |
| `23_module_blockinfile_idempotent` | modules | PASS | 25/25 | 3.81 | 1650 | 433.0x | 25/25 checks (1 hosts, check+diff clean, 2 tasks, idempotent (run2=0), live-oracle 433.0x (3.8ms vs 1650ms)) |
| `24_module_replace_check_diff` | modules | PASS | 23/23 | 6.54 | 1324 | 202.6x | 23/23 checks (1 hosts, check+diff clean, 1 tasks, idempotent (run2=0), live-oracle 202.6x (6.5ms vs 1324ms)) |
| `25_module_ini_file_idempotent` | modules | PASS | 12/12 | 0.75 | - | - | 12/12 checks (1 hosts, check+diff clean, 3 tasks, idempotent (run2=0)) |
| `26_module_tempfile_and_cleanup` | modules | PASS | 8/8 | 3.43 | 2908 | 848.9x | 8/8 checks (1 hosts, 5 tasks, live-oracle 848.9x (3.4ms vs 2908ms)) |
| `27_meta_flush_handlers_multi_phase` | handlers | PASS | 20/20 | 6.34 | 3226 | 509.1x | 20/20 checks (1 hosts, 3 tasks, 1 handlers, idempotent (run2=0), live-oracle 509.1x (6.3ms vs 3226ms)) |
| `28_module_uri_mock_http` | modules | PASS | 16/16 | 11.82 | 3994 | 338.0x | 16/16 checks (1 hosts, 4 tasks, idempotent (run2=0), live-oracle 338.0x (11.8ms vs 3994ms)) |
| `29_inventory_json_complex_diff` | inventory | PASS | 38/38 | 24.91 | 618 | 24.8x | 38/38 checks (6 hosts) |
| `30_fleet_500_hosts_50_tasks_scale` | scale | PASS | 507/507 | 2538.49 | 383529 | 151.1x | 507/507 checks (500 hosts, 25000 tasks, live-oracle 151.1x (2538.5ms vs 383529ms)) |
| `31_lookup_env_file_template` | templates | PASS | 16/16 | 5.56 | 1962 | 353.1x | 16/16 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 353.1x (5.6ms vs 1962ms)) |
| `32_delegate_to_and_run_once` | playbook | PASS | 33/33 | 4.59 | 2876 | 626.7x | 33/33 checks (3 hosts, 8 tasks, idempotent (run2=0), live-oracle 626.7x (4.6ms vs 2876ms)) |
| `33_until_retries_polling` | playbook | PASS | 11/11 | 18.27 | 2957 | 161.8x | 11/11 checks (1 hosts, 3 tasks, live-oracle 161.8x (18.3ms vs 2957ms)) |
| `34_loop_control_and_ansible_loop` | playbook | PASS | 22/22 | 4.17 | 4004 | 960.5x | 22/22 checks (1 hosts, 2 tasks, idempotent (run2=0), live-oracle 960.5x (4.2ms vs 4004ms)) |
| `35_vars_files_and_encrypted_vault_vars` | vault | PASS | 16/16 | 53.62 | 2215 | 41.3x | 16/16 checks (1 hosts, 2 tasks, idempotent (run2=0), live-oracle 41.3x (53.6ms vs 2215ms)) |
| `36_import_playbook_multi_play` | includes | PASS | 29/29 | 5.02 | 4072 | 811.7x | 29/29 checks (2 hosts, 4 tasks, idempotent (run2=0), live-oracle 811.7x (5.0ms vs 4072ms)) |
| `37_changed_and_failed_when_expressions` | playbook | PASS | 18/18 | 13.44 | 3390 | 252.1x | 18/18 checks (1 hosts, 6 tasks, live-oracle 252.1x (13.4ms vs 3390ms)) |
| `38_module_shell_vs_command` | modules | PASS | 15/15 | 13.66 | 3060 | 224.1x | 15/15 checks (1 hosts, 5 tasks, idempotent (run2=0), live-oracle 224.1x (13.7ms vs 3060ms)) |
| `39_module_find_and_register` | modules | PASS | 16/16 | 5.82 | 3565 | 613.1x | 16/16 checks (1 hosts, 5 tasks, idempotent (run2=0), live-oracle 613.1x (5.8ms vs 3565ms)) |
| `40_module_slurp_and_b64decode` | modules | PASS | 16/16 | 3.19 | 2885 | 903.7x | 16/16 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 903.7x (3.2ms vs 2885ms)) |
| `41_module_fetch_and_unarchive` | modules | PASS | 19/19 | 21.82 | 3443 | 157.8x | 19/19 checks (1 hosts, 4 tasks, idempotent (run2=0), live-oracle 157.8x (21.8ms vs 3443ms)) |
| `42_module_get_url_checksum_idempotent` | modules | PASS | 18/18 | 10.86 | 2631 | 242.3x | 18/18 checks (1 hosts, 4 tasks, idempotent (run2=0), live-oracle 242.3x (10.9ms vs 2631ms)) |
| `43_nested_role_dependencies_meta` | roles | PASS | 16/16 | 5.90 | 2531 | 428.8x | 16/16 checks (1 hosts, 5 tasks, idempotent (run2=0), live-oracle 428.8x (5.9ms vs 2531ms)) |
| `44_live_ssh_container_multi_task` | ssh | PASS | 12/12 | 615.06 | 13034 | 21.2x | 12/12 checks (LIVE Docker OpenSSH parity, 12 tasks, idempotent (run2=0), live-oracle 21.2x (615.1ms vs 13034ms)) |
| `45_stress_1000_hosts_template_fleet` | scale | PASS | 1007/1007 | 668.35 | 231386 | 346.2x | 1007/1007 checks (1000 hosts, 10000 tasks, live-oracle 346.2x (668.3ms vs 231386ms)) |
| `46_no_log_vault_secret_redaction` | vault | PASS | 35/35 | 45.78 | 3905 | 85.3x | 35/35 checks (1 hosts, check+diff clean, 5 tasks, idempotent (run2=0), live-oracle 85.3x (45.8ms vs 3905ms)) |
| `47_variable_precedence_set_fact_and_extra_vars` | precedence | PASS | 16/16 | 3.29 | 3033 | 920.7x | 16/16 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 920.7x (3.3ms vs 3033ms)) |
| `48_when_truthiness_and_defined_semantics` | playbook | PASS | 33/33 | 4.38 | 4627 | 1056.9x | 33/33 checks (1 hosts, 17 tasks, idempotent (run2=0), live-oracle 1056.9x (4.4ms vs 4627ms)) |
| `49_lineinfile_blockinfile_adversarial_edges` | modules | PASS | 37/37 | 4.02 | 5228 | 1299.5x | 37/37 checks (1 hosts, check+diff clean, 9 tasks, idempotent (run2=0), live-oracle 1299.5x (4.0ms vs 5228ms)) |
| `50_copy_template_symlinks_binary_modes` | modules | PASS | 52/52 | 3.49 | 7320 | 2096.7x | 52/52 checks (1 hosts, check+diff clean, 7 tasks, idempotent (run2=0), live-oracle 2096.7x (3.5ms vs 7320ms)) |
| `51_block_rescue_always_include_and_any_errors_fatal` | playbook | PASS | 36/36 | 10.58 | 5498 | 519.8x | 36/36 checks (2 hosts, 10 tasks, live-oracle 519.8x (10.6ms vs 5498ms)) |
| `52_ssh_adversarial_quoting_and_filenames` | ssh | PASS | 12/12 | 985.40 | 12389 | 12.6x | 12/12 checks (LIVE Docker OpenSSH parity, 9 tasks, idempotent (run2=0), live-oracle 12.6x (985.4ms vs 12389ms)) |
| `53_module_replace_backup_and_scoping` | modules | PASS | 23/23 | 5.25 | 2738 | 521.1x | 23/23 checks (1 hosts, check+diff clean, 4 tasks, idempotent (run2=0), live-oracle 521.1x (5.3ms vs 2738ms)) |
| `54_module_unarchive_zip_and_creates` | modules | PASS | 20/20 | 16.96 | 2966 | 174.9x | 20/20 checks (1 hosts, 4 tasks, idempotent (run2=0), live-oracle 174.9x (17.0ms vs 2966ms)) |
| `55_module_unarchive_zip_slip_rejection` | security | PASS | 8/8 | 6.55 | - | - | 8/8 checks (1 hosts, 4 tasks) |
| `56_module_get_url_guards_and_force_skip` | modules | PASS | 21/21 | 16.61 | 2979 | 179.3x | 21/21 checks (1 hosts, 5 tasks, idempotent (run2=0), live-oracle 179.3x (16.6ms vs 2979ms)) |
| `57_module_uri_rest_methods_and_changed_when` | modules | PASS | 10/10 | 23.20 | 4476 | 193.0x | 10/10 checks (1 hosts, 6 tasks, live-oracle 193.0x (23.2ms vs 4476ms)) |
| `58_module_wait_for_port_file_regex` | modules | PASS | 16/16 | 1006.92 | 5256 | 5.2x | 16/16 checks (1 hosts, 7 tasks, idempotent (run2=0), live-oracle 5.2x (1006.9ms vs 5256ms)) |
| `59_module_cron_idempotent_lifecycle` | modules | PASS | 23/23 | 3.11 | 2850 | 916.3x | 23/23 checks (1 hosts, check+diff clean, 3 tasks, idempotent (run2=0), live-oracle 916.3x (3.1ms vs 2850ms)) |
| `60_jinja2_complete_filter_pipeline` | templates | PASS | 30/30 | 10.74 | 1882 | 175.2x | 30/30 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 175.2x (10.7ms vs 1882ms)) |
| `61_serial_rolling_batches_and_percentages` | playbook | PASS | 36/36 | 6.82 | 6959 | 1019.8x | 36/36 checks (4 hosts, 7 tasks, 4 handlers, idempotent (run2=0), live-oracle 1019.8x (6.8ms vs 6959ms)) |
| `62_serial_max_fail_percentage_abort` | playbook | PASS | 18/18 | 4.37 | 1095 | 250.5x | 18/18 checks (4 hosts, 2 tasks, live-oracle 250.5x (4.4ms vs 1095ms)) |
| `63_serial_max_fail_percentage_within_limit` | playbook | PASS | 31/31 | 3.95 | 2623 | 664.7x | 31/31 checks (4 hosts, 7 tasks, live-oracle 664.7x (3.9ms vs 2623ms)) |
| `64_delegate_to_run_once_advanced` | playbook | PASS | 23/23 | 3.00 | 2129 | 710.0x | 23/23 checks (4 hosts, 5 tasks, idempotent (run2=0), live-oracle 710.0x (3.0ms vs 2129ms)) |
| `65_cli_limit_tags_skip_tags_start_at_task` | playbook | PASS | 22/22 | 2.58 | 2429 | 940.5x | 22/22 checks (3 hosts, 2 tasks, idempotent (run2=0), live-oracle 940.5x (2.6ms vs 2429ms)) |
| `66_ssh_become_and_production_modules_live` | ssh | PASS | 12/12 | 777.38 | 12105 | 15.6x | 12/12 checks (LIVE Docker OpenSSH parity, 12 tasks, idempotent (run2=0), live-oracle 15.6x (777.4ms vs 12105ms)) |
| `67_module_assemble_fragments_and_delimiter` | modules | PASS | 30/30 | 4.37 | 2798 | 639.9x | 30/30 checks (1 hosts, check+diff clean, 3 tasks, idempotent (run2=0), live-oracle 639.9x (4.4ms vs 2798ms)) |
| `68_module_find_recursive_contains_size` | modules | PASS | 16/16 | 5.68 | 2399 | 422.6x | 16/16 checks (1 hosts, 5 tasks, idempotent (run2=0), live-oracle 422.6x (5.7ms vs 2399ms)) |
| `69_module_slurp_and_binary_base64` | modules | PASS | 12/12 | 2.89 | 2589 | 895.6x | 12/12 checks (1 hosts, 5 tasks, live-oracle 895.6x (2.9ms vs 2589ms)) |
| `70_module_tempfile_file_and_dir_modes` | modules | PASS | 11/11 | 17.63 | 5355 | 303.7x | 11/11 checks (1 hosts, 8 tasks, live-oracle 303.7x (17.6ms vs 5355ms)) |
| `71_module_fetch_flat_and_nested_local` | modules | PASS | 16/16 | 3.33 | 2898 | 869.4x | 16/16 checks (1 hosts, 5 tasks, idempotent (run2=0), live-oracle 869.4x (3.3ms vs 2898ms)) |
| `72_meta_end_host_end_play_noop_flush` | playbook | PASS | 23/23 | 3.66 | 2918 | 797.6x | 23/23 checks (1 hosts, 2 tasks, 1 handlers, idempotent (run2=0), live-oracle 797.6x (3.7ms vs 2918ms)) |
| `73_inventory_cli_list_graph_host_static` | inventory | PASS | 37/37 | 2.26 | 582 | 257.7x | 37/37 checks (3 hosts) |
| `74_inventory_dynamic_executable_script` | inventory | PASS | 59/59 | 40.25 | 1630 | 40.5x | 59/59 checks (3 hosts, 2 tasks, idempotent (run2=0), live-oracle 40.5x (40.3ms vs 1630ms)) |
| `75_vault_multi_id_and_rekey_live_interop` | vault | PASS | 24/24 | 222.41 | 5019 | 22.6x | 24/24 checks (1 hosts, vault-id + rekey cross-interop OK) |
| `76_vault_inline_group_host_vars_multi_id` | vault | PASS | 54/54 | 98.59 | 1820 | 18.5x | 54/54 checks (1 hosts, check+diff clean, 2 tasks, idempotent (run2=0), live-oracle 18.5x (98.6ms vs 1820ms)) |
| `77_lint_playbook_static_analysis_rules` | lint | PASS | 24/24 | 8.81 | - | - | 24/24 checks (1 hosts, 3 lint checks) |
| `78_ssh_live_fetch_slurp_find_tempfile` | ssh | PASS | 13/13 | 906.36 | 9756 | 10.8x | 13/13 checks (LIVE Docker OpenSSH parity, 12 tasks, idempotent (run2=0), live-oracle 10.8x (906.4ms vs 9756ms)) |
| `79_ssh_live_assemble_remote_and_controller` | ssh | PASS | 12/12 | 932.93 | 9012 | 9.7x | 12/12 checks (LIVE Docker OpenSSH parity, 8 tasks, idempotent (run2=0), live-oracle 9.7x (932.9ms vs 9012ms)) |
| `80_module_assemble_vault_decrypt_and_backup` | modules | PASS | 26/26 | 24.54 | 994 | 40.5x | 26/26 checks (1 hosts, check+diff clean, 2 tasks, live-oracle 40.5x (24.5ms vs 994ms)) |
| `81_meta_end_host_multi_host_selective` | playbook | PASS | 41/41 | 4.03 | 2460 | 610.3x | 41/41 checks (3 hosts, 5 tasks, 2 handlers, idempotent (run2=0), live-oracle 610.3x (4.0ms vs 2460ms)) |
| `82_cli_playbook_multi_vault_id_end_to_end` | vault | PASS | 31/31 | 47.45 | 2646 | 55.8x | 31/31 checks (1 hosts, 5 tasks, idempotent (run2=0), live-oracle 55.8x (47.5ms vs 2646ms)) |

## Running with Live Upstream Oracle

To diff `ansible-rs` live against upstream `ansible/ansible` (`ansible-playbook`, `ansible-inventory`, `ansible-vault`):

```bash
# Option 1: with local oracle/.venv or host ansible-core installed
cargo run -p ansible_rs-parity -- verify --strict --live-oracle

# Option 2: with a local Docker image containing ansible-core
ANSIBLE_ORACLE_IMAGE=cytopia/ansible:latest cargo run -p ansible_rs-parity -- verify --live-oracle
```
