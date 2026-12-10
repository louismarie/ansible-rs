# Parity Scoreboard — ansible-rs

Upstream target: `ansible/ansible (`ansible-playbook`, Python)`  
Oracle command: `ansible-playbook -i inventory.ini playbook.yml --check --diff`  
Live oracle status: active (ansible-playbook [core 2.22.1])

**Recorded Corpus Score:** `204/204` (100.0%) — `5439/5439` individual behavioral assertions passed  
**Live Upstream Oracle Diff:** `195` cases verified live — total Rust `89010.1 ms` vs Python `ansible-playbook` `3474125 ms` (**`39.0x` speedup**)

| Case | Category | Status | Assertions | Rust (ms) | Oracle (ms) | Speedup | Detail |
|---|---|---|---:|---:|---:|---:|---|
| `01_inventory_and_vars` | inventory | PASS | 35/35 | 19.63 | 7200 | 366.8x | 35/35 checks (2 hosts, 2 tasks, idempotent (run2=0), live-oracle 366.8x (19.6ms vs 7200ms)) |
| `02_conditionals_and_loops` | playbook | PASS | 25/25 | 23.12 | 7270 | 314.4x | 25/25 checks (2 hosts, 6 tasks, live-oracle 314.4x (23.1ms vs 7270ms)) |
| `03_ini_host_ranges` | inventory | PASS | 45/45 | 7.07 | 2498 | 353.1x | 45/45 checks (18 hosts) |
| `04_yaml_inventory_hierarchy` | inventory | PASS | 30/30 | 7.52 | 2116 | 281.3x | 30/30 checks (4 hosts) |
| `05_variable_precedence` | precedence | PASS | 9/9 | 13.33 | 2436 | 182.7x | 9/9 checks (1 hosts, 1 tasks, live-oracle 182.7x (13.3ms vs 2436ms)) |
| `06_host_pattern_algebra` | patterns | PASS | 23/23 | 64.76 | 2868 | 44.3x | 23/23 checks (5 hosts, 2 tasks, live-oracle 44.3x (64.8ms vs 2868ms)) |
| `07_jinja2_ansible_filters` | templates | PASS | 13/13 | 0.49 | - | - | 13/13 checks (1 hosts) |
| `08_set_fact_and_register` | playbook | PASS | 11/11 | 19.19 | 4436 | 231.1x | 11/11 checks (1 hosts, 3 tasks, live-oracle 231.1x (19.2ms vs 4436ms)) |
| `09_handlers_dedup_and_order` | handlers | PASS | 14/14 | 17.06 | 12274 | 719.4x | 14/14 checks (1 hosts, 3 tasks, 3 handlers, idempotent (run2=0), live-oracle 719.4x (17.1ms vs 12274ms)) |
| `10_tags_and_skip_tags` | playbook | PASS | 13/13 | 46.95 | 3526 | 75.1x | 13/13 checks (1 hosts, 2 tasks, live-oracle 75.1x (46.9ms vs 3526ms)) |
| `11_block_rescue_always` | playbook | PASS | 12/12 | 27.86 | 4307 | 154.6x | 12/12 checks (1 hosts, 6 tasks, live-oracle 154.6x (27.9ms vs 4307ms)) |
| `12_module_file_states` | modules | PASS | 21/21 | 28.43 | 16397 | 576.8x | 21/21 checks (1 hosts, 5 tasks, idempotent (run2=0), live-oracle 576.8x (28.4ms vs 16397ms)) |
| `13_module_copy_check_diff` | modules | PASS | 32/32 | 29.98 | 13077 | 436.2x | 32/32 checks (1 hosts, check+diff clean, 2 tasks, idempotent (run2=0), live-oracle 436.2x (30.0ms vs 13077ms)) |
| `14_module_template_check_diff` | modules | PASS | 29/29 | 31.42 | 9180 | 292.2x | 29/29 checks (1 hosts, check+diff clean, 1 tasks, idempotent (run2=0), live-oracle 292.2x (31.4ms vs 9180ms)) |
| `15_module_lineinfile_idempotent` | modules | PASS | 27/27 | 24.22 | 7340 | 303.1x | 27/27 checks (1 hosts, check+diff clean, 4 tasks, idempotent (run2=0), live-oracle 303.1x (24.2ms vs 7340ms)) |
| `16_module_stat_command_e2e` | idempotency | PASS | 21/21 | 34.57 | 15492 | 448.2x | 21/21 checks (1 hosts, 7 tasks, 1 handlers, idempotent (run2=0), live-oracle 448.2x (34.6ms vs 15492ms)) |
| `17_vault_aes256_cross_interop` | vault | PASS | 20/20 | 2808.34 | 12507 | 4.5x | 20/20 checks (1 hosts, vault cross-interop OK) |
| `18_vault_inline_yaml_playbook` | vault | PASS | 23/23 | 72.97 | 4315 | 59.1x | 23/23 checks (1 hosts, 1 tasks, idempotent (run2=0), live-oracle 59.1x (73.0ms vs 4315ms)) |
| `19_roles_precedence_and_templates` | roles | PASS | 23/23 | 14.39 | 10548 | 732.8x | 23/23 checks (1 hosts, 2 tasks, 1 handlers, idempotent (run2=0), live-oracle 732.8x (14.4ms vs 10548ms)) |
| `20_include_and_import_tasks` | includes | PASS | 23/23 | 8.23 | 9558 | 1160.8x | 23/23 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 1160.8x (8.2ms vs 9558ms)) |
| `21_block_rescue_always_fail` | playbook | PASS | 22/22 | 8.21 | 12626 | 1537.5x | 22/22 checks (1 hosts, 5 tasks, live-oracle 1537.5x (8.2ms vs 12626ms)) |
| `22_ansible_facts_gathering` | facts | PASS | 21/21 | 7.92 | 11098 | 1400.9x | 21/21 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 1400.9x (7.9ms vs 11098ms)) |
| `23_module_blockinfile_idempotent` | modules | PASS | 25/25 | 228.48 | 5053 | 22.1x | 25/25 checks (1 hosts, check+diff clean, 2 tasks, idempotent (run2=0), live-oracle 22.1x (228.5ms vs 5053ms)) |
| `24_module_replace_check_diff` | modules | PASS | 23/23 | 195.16 | 4490 | 23.0x | 23/23 checks (1 hosts, check+diff clean, 1 tasks, idempotent (run2=0), live-oracle 23.0x (195.2ms vs 4490ms)) |
| `25_module_ini_file_idempotent` | modules | PASS | 12/12 | 4486.30 | - | - | 12/12 checks (1 hosts, check+diff clean, 3 tasks, idempotent (run2=0)) |
| `26_module_tempfile_and_cleanup` | modules | PASS | 8/8 | 4.50 | 4970 | 1103.5x | 8/8 checks (1 hosts, 5 tasks, live-oracle 1103.5x (4.5ms vs 4970ms)) |
| `27_meta_flush_handlers_multi_phase` | handlers | PASS | 20/20 | 3.95 | 6067 | 1536.7x | 20/20 checks (1 hosts, 3 tasks, 1 handlers, idempotent (run2=0), live-oracle 1536.7x (3.9ms vs 6067ms)) |
| `28_module_uri_mock_http` | modules | PASS | 16/16 | 23.84 | 6185 | 259.5x | 16/16 checks (1 hosts, 4 tasks, idempotent (run2=0), live-oracle 259.5x (23.8ms vs 6185ms)) |
| `29_inventory_json_complex_diff` | inventory | PASS | 38/38 | 95.79 | 1731 | 18.1x | 38/38 checks (6 hosts) |
| `30_fleet_500_hosts_50_tasks_scale` | scale | PASS | 507/507 | 7465.84 | 882200 | 118.2x | 507/507 checks (500 hosts, 25000 tasks, live-oracle 118.2x (7465.8ms vs 882200ms)) |
| `31_lookup_env_file_template` | templates | PASS | 16/16 | 7.25 | 1660 | 228.9x | 16/16 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 228.9x (7.3ms vs 1660ms)) |
| `32_delegate_to_and_run_once` | playbook | PASS | 33/33 | 14.88 | 6020 | 404.5x | 33/33 checks (3 hosts, 8 tasks, idempotent (run2=0), live-oracle 404.5x (14.9ms vs 6020ms)) |
| `33_until_retries_polling` | playbook | PASS | 11/11 | 16.28 | 7255 | 445.7x | 11/11 checks (1 hosts, 3 tasks, live-oracle 445.7x (16.3ms vs 7255ms)) |
| `34_loop_control_and_ansible_loop` | playbook | PASS | 22/22 | 6.81 | 7276 | 1068.5x | 22/22 checks (1 hosts, 2 tasks, idempotent (run2=0), live-oracle 1068.5x (6.8ms vs 7276ms)) |
| `35_vars_files_and_encrypted_vault_vars` | vault | PASS | 16/16 | 84.54 | 3977 | 47.0x | 16/16 checks (1 hosts, 2 tasks, idempotent (run2=0), live-oracle 47.0x (84.5ms vs 3977ms)) |
| `36_import_playbook_multi_play` | includes | PASS | 29/29 | 14.43 | 6043 | 418.9x | 29/29 checks (2 hosts, 4 tasks, idempotent (run2=0), live-oracle 418.9x (14.4ms vs 6043ms)) |
| `37_changed_and_failed_when_expressions` | playbook | PASS | 18/18 | 9.70 | 4599 | 474.3x | 18/18 checks (1 hosts, 6 tasks, live-oracle 474.3x (9.7ms vs 4599ms)) |
| `38_module_shell_vs_command` | modules | PASS | 15/15 | 32.37 | 3342 | 103.3x | 15/15 checks (1 hosts, 5 tasks, idempotent (run2=0), live-oracle 103.3x (32.4ms vs 3342ms)) |
| `39_module_find_and_register` | modules | PASS | 16/16 | 5.34 | 4816 | 901.4x | 16/16 checks (1 hosts, 5 tasks, idempotent (run2=0), live-oracle 901.4x (5.3ms vs 4816ms)) |
| `40_module_slurp_and_b64decode` | modules | PASS | 16/16 | 4.65 | 3504 | 753.5x | 16/16 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 753.5x (4.6ms vs 3504ms)) |
| `41_module_fetch_and_unarchive` | modules | PASS | 19/19 | 12.47 | 6404 | 513.6x | 19/19 checks (1 hosts, 4 tasks, idempotent (run2=0), live-oracle 513.6x (12.5ms vs 6404ms)) |
| `42_module_get_url_checksum_idempotent` | modules | PASS | 18/18 | 24.36 | 4108 | 168.6x | 18/18 checks (1 hosts, 4 tasks, idempotent (run2=0), live-oracle 168.6x (24.4ms vs 4108ms)) |
| `43_nested_role_dependencies_meta` | roles | PASS | 16/16 | 14.11 | 4686 | 332.1x | 16/16 checks (1 hosts, 5 tasks, idempotent (run2=0), live-oracle 332.1x (14.1ms vs 4686ms)) |
| `44_live_ssh_container_multi_task` | ssh | PASS | 12/12 | 2139.11 | 33235 | 15.5x | 12/12 checks (LIVE Docker OpenSSH parity, 12 tasks, idempotent (run2=0), live-oracle 15.5x (2139.1ms vs 33235ms)) |
| `45_stress_1000_hosts_template_fleet` | scale | PASS | 1007/1007 | 2866.08 | 498861 | 174.1x | 1007/1007 checks (1000 hosts, 10000 tasks, live-oracle 174.1x (2866.1ms vs 498861ms)) |
| `46_no_log_vault_secret_redaction` | vault | PASS | 35/35 | 223.90 | 5488 | 24.5x | 35/35 checks (1 hosts, check+diff clean, 5 tasks, idempotent (run2=0), live-oracle 24.5x (223.9ms vs 5488ms)) |
| `47_variable_precedence_set_fact_and_extra_vars` | precedence | PASS | 16/16 | 8.49 | 3714 | 437.6x | 16/16 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 437.6x (8.5ms vs 3714ms)) |
| `48_when_truthiness_and_defined_semantics` | playbook | PASS | 33/33 | 11.48 | 6811 | 593.2x | 33/33 checks (1 hosts, 17 tasks, idempotent (run2=0), live-oracle 593.2x (11.5ms vs 6811ms)) |
| `49_lineinfile_blockinfile_adversarial_edges` | modules | PASS | 37/37 | 28.00 | 9978 | 356.3x | 37/37 checks (1 hosts, check+diff clean, 9 tasks, idempotent (run2=0), live-oracle 356.3x (28.0ms vs 9978ms)) |
| `50_copy_template_symlinks_binary_modes` | modules | PASS | 52/52 | 5.51 | 19577 | 3552.8x | 52/52 checks (1 hosts, check+diff clean, 7 tasks, idempotent (run2=0), live-oracle 3552.8x (5.5ms vs 19577ms)) |
| `51_block_rescue_always_include_and_any_errors_fatal` | playbook | PASS | 36/36 | 40.37 | 10746 | 266.2x | 36/36 checks (2 hosts, 10 tasks, live-oracle 266.2x (40.4ms vs 10746ms)) |
| `52_ssh_adversarial_quoting_and_filenames` | ssh | PASS | 12/12 | 2145.59 | 30785 | 14.3x | 12/12 checks (LIVE Docker OpenSSH parity, 9 tasks, idempotent (run2=0), live-oracle 14.3x (2145.6ms vs 30785ms)) |
| `53_module_replace_backup_and_scoping` | modules | PASS | 23/23 | 12.27 | 5745 | 468.0x | 23/23 checks (1 hosts, check+diff clean, 4 tasks, idempotent (run2=0), live-oracle 468.0x (12.3ms vs 5745ms)) |
| `54_module_unarchive_zip_and_creates` | modules | PASS | 20/20 | 10.45 | 9208 | 881.3x | 20/20 checks (1 hosts, 4 tasks, idempotent (run2=0), live-oracle 881.3x (10.4ms vs 9208ms)) |
| `55_module_unarchive_zip_slip_rejection` | security | PASS | 8/8 | 0.71 | - | - | 8/8 checks (1 hosts, 4 tasks) |
| `56_module_get_url_guards_and_force_skip` | modules | PASS | 21/21 | 28.85 | 8828 | 306.0x | 21/21 checks (1 hosts, 5 tasks, idempotent (run2=0), live-oracle 306.0x (28.9ms vs 8828ms)) |
| `57_module_uri_rest_methods_and_changed_when` | modules | PASS | 10/10 | 34.78 | 12046 | 346.3x | 10/10 checks (1 hosts, 6 tasks, live-oracle 346.3x (34.8ms vs 12046ms)) |
| `58_module_wait_for_port_file_regex` | modules | PASS | 16/16 | 1007.77 | 14516 | 14.4x | 16/16 checks (1 hosts, 7 tasks, idempotent (run2=0), live-oracle 14.4x (1007.8ms vs 14516ms)) |
| `59_module_cron_idempotent_lifecycle` | modules | PASS | 23/23 | 13.31 | 4264 | 320.4x | 23/23 checks (1 hosts, check+diff clean, 3 tasks, idempotent (run2=0), live-oracle 320.4x (13.3ms vs 4264ms)) |
| `60_jinja2_complete_filter_pipeline` | templates | PASS | 30/30 | 9.15 | 5611 | 613.0x | 30/30 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 613.0x (9.2ms vs 5611ms)) |
| `61_serial_rolling_batches_and_percentages` | playbook | PASS | 36/36 | 10.13 | 15001 | 1480.2x | 36/36 checks (4 hosts, 7 tasks, 4 handlers, idempotent (run2=0), live-oracle 1480.2x (10.1ms vs 15001ms)) |
| `62_serial_max_fail_percentage_abort` | playbook | PASS | 18/18 | 12.49 | 1460 | 116.9x | 18/18 checks (4 hosts, 2 tasks, live-oracle 116.9x (12.5ms vs 1460ms)) |
| `63_serial_max_fail_percentage_within_limit` | playbook | PASS | 31/31 | 12.54 | 5969 | 476.1x | 31/31 checks (4 hosts, 7 tasks, live-oracle 476.1x (12.5ms vs 5969ms)) |
| `64_delegate_to_run_once_advanced` | playbook | PASS | 23/23 | 7.25 | 4238 | 584.5x | 23/23 checks (4 hosts, 5 tasks, idempotent (run2=0), live-oracle 584.5x (7.2ms vs 4238ms)) |
| `65_cli_limit_tags_skip_tags_start_at_task` | playbook | PASS | 22/22 | 4.51 | 5293 | 1174.3x | 22/22 checks (3 hosts, 2 tasks, idempotent (run2=0), live-oracle 1174.3x (4.5ms vs 5293ms)) |
| `66_ssh_become_and_production_modules_live` | ssh | PASS | 12/12 | 6396.54 | 52852 | 8.3x | 12/12 checks (LIVE Docker OpenSSH parity, 12 tasks, idempotent (run2=0), live-oracle 8.3x (6396.5ms vs 52852ms)) |
| `67_module_assemble_fragments_and_delimiter` | modules | PASS | 30/30 | 6.57 | 4903 | 746.1x | 30/30 checks (1 hosts, check+diff clean, 3 tasks, idempotent (run2=0), live-oracle 746.1x (6.6ms vs 4903ms)) |
| `68_module_find_recursive_contains_size` | modules | PASS | 16/16 | 4.98 | 5409 | 1086.7x | 16/16 checks (1 hosts, 5 tasks, idempotent (run2=0), live-oracle 1086.7x (5.0ms vs 5409ms)) |
| `69_module_slurp_and_binary_base64` | modules | PASS | 12/12 | 7.15 | 5545 | 775.4x | 12/12 checks (1 hosts, 5 tasks, live-oracle 775.4x (7.2ms vs 5545ms)) |
| `70_module_tempfile_file_and_dir_modes` | modules | PASS | 11/11 | 2856.61 | 20466 | 7.2x | 11/11 checks (1 hosts, 8 tasks, live-oracle 7.2x (2856.6ms vs 20466ms)) |
| `71_module_fetch_flat_and_nested_local` | modules | PASS | 16/16 | 9.66 | 5685 | 588.2x | 16/16 checks (1 hosts, 5 tasks, idempotent (run2=0), live-oracle 588.2x (9.7ms vs 5685ms)) |
| `72_meta_end_host_end_play_noop_flush` | playbook | PASS | 23/23 | 4.56 | 7610 | 1668.2x | 23/23 checks (1 hosts, 2 tasks, 1 handlers, idempotent (run2=0), live-oracle 1668.2x (4.6ms vs 7610ms)) |
| `73_inventory_cli_list_graph_host_static` | inventory | PASS | 37/37 | 3.87 | 1059 | 273.9x | 37/37 checks (3 hosts) |
| `74_inventory_dynamic_executable_script` | inventory | PASS | 59/59 | 35.37 | 2305 | 65.2x | 59/59 checks (3 hosts, 2 tasks, idempotent (run2=0), live-oracle 65.2x (35.4ms vs 2305ms)) |
| `75_vault_multi_id_and_rekey_live_interop` | vault | PASS | 24/24 | 8523.01 | 32010 | 3.8x | 24/24 checks (1 hosts, vault-id + rekey cross-interop OK) |
| `76_vault_inline_group_host_vars_multi_id` | vault | PASS | 54/54 | 95.94 | 3677 | 38.3x | 54/54 checks (1 hosts, check+diff clean, 2 tasks, idempotent (run2=0), live-oracle 38.3x (95.9ms vs 3677ms)) |
| `77_lint_playbook_static_analysis_rules` | lint | PASS | 24/24 | 6.60 | - | - | 24/24 checks (1 hosts, 3 lint checks) |
| `78_ssh_live_fetch_slurp_find_tempfile` | ssh | PASS | 13/13 | 5554.96 | 44495 | 8.0x | 13/13 checks (LIVE Docker OpenSSH parity, 12 tasks, idempotent (run2=0), live-oracle 8.0x (5555.0ms vs 44495ms)) |
| `79_ssh_live_assemble_remote_and_controller` | ssh | PASS | 12/12 | 5574.95 | 44279 | 7.9x | 12/12 checks (LIVE Docker OpenSSH parity, 8 tasks, idempotent (run2=0), live-oracle 7.9x (5574.9ms vs 44279ms)) |
| `80_module_assemble_vault_decrypt_and_backup` | modules | PASS | 26/26 | 967.76 | 3050 | 3.2x | 26/26 checks (1 hosts, check+diff clean, 2 tasks, live-oracle 3.2x (967.8ms vs 3050ms)) |
| `81_meta_end_host_multi_host_selective` | playbook | PASS | 41/41 | 4.93 | 9876 | 2003.7x | 41/41 checks (3 hosts, 5 tasks, 2 handlers, idempotent (run2=0), live-oracle 2003.7x (4.9ms vs 9876ms)) |
| `82_cli_playbook_multi_vault_id_end_to_end` | vault | PASS | 31/31 | 61.61 | 5242 | 85.1x | 31/31 checks (1 hosts, 5 tasks, idempotent (run2=0), live-oracle 85.1x (61.6ms vs 5242ms)) |
| `83_adhoc_host_patterns_and_ping_live` | adhoc | PASS | 46/46 | 17.74 | 9608 | 541.5x | 46/46 checks (4 hosts, 5 adhoc checks, live-oracle 541.5x (17.7ms vs 9608ms)) |
| `84_adhoc_command_shell_raw_live` | adhoc | PASS | 43/43 | 22.41 | 5922 | 264.2x | 43/43 checks (3 hosts, 4 adhoc checks, live-oracle 264.2x (22.4ms vs 5922ms)) |
| `85_adhoc_copy_file_stat_check_diff_live` | adhoc | PASS | 37/37 | 18.23 | 17026 | 933.9x | 37/37 checks (1 hosts, 5 adhoc checks, live-oracle 933.9x (18.2ms vs 17026ms)) |
| `86_adhoc_setup_filter_and_local_facts_live` | adhoc | PASS | 36/36 | 28.59 | 25623 | 896.3x | 36/36 checks (1 hosts, 4 adhoc checks, live-oracle 896.3x (28.6ms vs 25623ms)) |
| `87_setup_facts_core_keys_and_filter_live` | facts | PASS | 23/23 | 27.04 | 14932 | 552.2x | 23/23 checks (1 hosts, 4 tasks, idempotent (run2=0), live-oracle 552.2x (27.0ms vs 14932ms)) |
| `88_setup_custom_local_facts_json_ini_live` | facts | PASS | 16/16 | 13.47 | 10958 | 813.5x | 16/16 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 813.5x (13.5ms vs 10958ms)) |
| `89_setup_filtered_merge_preserves_facts_live` | facts | PASS | 16/16 | 10.02 | 19199 | 1916.6x | 16/16 checks (1 hosts, 6 tasks, idempotent (run2=0), live-oracle 1916.6x (10.0ms vs 19199ms)) |
| `90_module_raw_local_and_check_mode_live` | modules | PASS | 16/16 | 17.84 | 4421 | 247.8x | 16/16 checks (1 hosts, 5 tasks, idempotent (run2=0), live-oracle 247.8x (17.8ms vs 4421ms)) |
| `91_module_assert_list_quiet_fail_rescue_live` | modules | PASS | 17/17 | 8.45 | 4036 | 477.8x | 17/17 checks (1 hosts, 4 tasks, idempotent (run2=0), live-oracle 477.8x (8.4ms vs 4036ms)) |
| `92_module_ini_file_advanced_backup_sectionless` | modules | PASS | 15/15 | 13.18 | - | - | 15/15 checks (1 hosts, check+diff clean, 5 tasks, idempotent (run2=0)) |
| `93_module_patch_unified_diff_strip_idempotent` | modules | PASS | 12/12 | 0.42 | - | - | 12/12 checks (1 hosts, check+diff clean, 2 tasks, idempotent (run2=0)) |
| `94_module_patch_remote_src_reverse_and_errors` | modules | PASS | 6/6 | 5.95 | - | - | 6/6 checks (1 hosts, 5 tasks) |
| `95_role_meta_diamond_and_allow_duplicates_live` | roles | PASS | 16/16 | 7648.10 | 5096 | 0.7x | 16/16 checks (1 hosts, 8 tasks, idempotent (run2=0), live-oracle 0.7x (7648.1ms vs 5096ms)) |
| `96_role_meta_parameterized_dedup_and_handlers_live` | roles | PASS | 22/22 | 3.20 | 7302 | 2281.1x | 22/22 checks (1 hosts, 3 tasks, 2 handlers, idempotent (run2=0), live-oracle 2281.1x (3.2ms vs 7302ms)) |
| `97_role_meta_circular_dependency_rejected_live` | roles | PASS | 4/4 | 9.43 | 1483 | 157.3x | 4/4 checks (1 hosts, rejected playbook error cleanly, live-oracle 157.3x (9.4ms vs 1483ms)) |
| `98_galaxy_requirements_and_dag_check` | roles | PASS | 15/15 | 13.49 | - | - | 15/15 checks (1 hosts, 3 galaxy checks) |
| `99_ssh_live_setup_facts_and_ansible_local` | ssh | PASS | 8/8 | 3444.34 | 41529 | 12.1x | 8/8 checks (LIVE Docker OpenSSH parity, 7 tasks, idempotent (run2=0), live-oracle 12.1x (3444.3ms vs 41529ms)) |
| `100_ssh_live_raw_ping_and_assert_suite` | ssh | PASS | 8/8 | 2033.90 | 17698 | 8.7x | 8/8 checks (LIVE Docker OpenSSH parity, 6 tasks, idempotent (run2=0), live-oracle 8.7x (2033.9ms vs 17698ms)) |
| `101_module_ping_and_assert_conditionals_live` | modules | PASS | 17/17 | 7.08 | 6164 | 870.2x | 17/17 checks (1 hosts, 6 tasks, idempotent (run2=0), live-oracle 870.2x (7.1ms vs 6164ms)) |
| `102_multi_play_fullstack_roles_facts_raw_assert_live` | playbook | PASS | 24/24 | 123.79 | 39665 | 320.4x | 24/24 checks (3 hosts, 16 tasks, 2 handlers, idempotent (run2=0), live-oracle 320.4x (123.8ms vs 39665ms)) |
| `103_adhoc_forks_and_limit_complex_patterns_live` | adhoc | PASS | 20/20 | 7.22 | 6562 | 908.6x | 20/20 checks (6 hosts, 2 adhoc checks, live-oracle 908.6x (7.2ms vs 6562ms)) |
| `104_setup_facts_multi_host_hostvars_template_live` | facts | PASS | 21/21 | 67.28 | 5146 | 76.5x | 21/21 checks (2 hosts, 5 tasks, idempotent (run2=0), live-oracle 76.5x (67.3ms vs 5146ms)) |
| `105_role_meta_conditional_and_tagged_deps_live` | roles | PASS | 17/17 | 19.62 | 3653 | 186.1x | 17/17 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 186.1x (19.6ms vs 3653ms)) |
| `106_block_rescue_assert_and_raw_recovery_live` | playbook | PASS | 17/17 | 34.32 | 8192 | 238.7x | 17/17 checks (1 hosts, 6 tasks, idempotent (run2=0), live-oracle 238.7x (34.3ms vs 8192ms)) |
| `107_serial_rolling_roles_and_facts_live` | playbook | PASS | 43/43 | 79.67 | 44962 | 564.4x | 43/43 checks (4 hosts, 12 tasks, 4 handlers, idempotent (run2=0), live-oracle 564.4x (79.7ms vs 44962ms)) |
| `108_ssh_live_fullstack_facts_roles_raw_assemble` | ssh | PASS | 9/9 | 2903.45 | 30756 | 10.6x | 9/9 checks (LIVE Docker OpenSSH parity, 12 tasks, idempotent (run2=0), live-oracle 10.6x (2903.5ms vs 30756ms)) |
| `109_raw_ping_assert_check_mode_live` | modules | PASS | 9/9 | 3.54 | 3773 | 1065.3x | 9/9 checks (1 hosts, 3 tasks, live-oracle 1065.3x (3.5ms vs 3773ms)) |
| `110_loop_with_items_flatten_vs_with_list_live` | playbook | PASS | 15/15 | 6.60 | 11059 | 1675.8x | 15/15 checks (1 hosts, 5 tasks, idempotent (run2=0), live-oracle 1675.8x (6.6ms vs 11059ms)) |
| `111_loop_with_dict_key_value_live` | playbook | PASS | 18/18 | 4.88 | 12668 | 2593.7x | 18/18 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 2593.7x (4.9ms vs 12668ms)) |
| `112_loop_with_indexed_items_live` | playbook | PASS | 21/21 | 23.40 | 6757 | 288.8x | 21/21 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 288.8x (23.4ms vs 6757ms)) |
| `113_loop_with_together_unbalanced_live` | playbook | PASS | 19/19 | 29.65 | 12313 | 415.3x | 19/19 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 415.3x (29.6ms vs 12313ms)) |
| `114_loop_with_subelements_nested_skip_missing_live` | playbook | PASS | 19/19 | 16.13 | 14085 | 873.4x | 19/19 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 873.4x (16.1ms vs 14085ms)) |
| `115_loop_with_fileglob_controller_files_live` | playbook | PASS | 19/19 | 5.64 | 14858 | 2633.2x | 19/19 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 2633.2x (5.6ms vs 14858ms)) |
| `116_loop_with_sequence_kv_and_shortcuts_live` | playbook | PASS | 19/19 | 32.79 | 18240 | 556.2x | 19/19 checks (1 hosts, 6 tasks, idempotent (run2=0), live-oracle 556.2x (32.8ms vs 18240ms)) |
| `117_loop_with_all_combined_and_loop_control_live` | playbook | PASS | 25/25 | 23.19 | 21529 | 928.4x | 25/25 checks (1 hosts, 5 tasks, idempotent (run2=0), live-oracle 928.4x (23.2ms vs 21529ms)) |
| `118_module_authorized_key_present_absent_options_live` | modules | PASS | 24/24 | 20.04 | 6232 | 310.9x | 24/24 checks (1 hosts, check+diff clean, 2 tasks, idempotent (run2=0), live-oracle 310.9x (20.0ms vs 6232ms)) |
| `119_module_authorized_key_exclusive_multi_key_live` | modules | PASS | 25/25 | 9.95 | 4104 | 412.4x | 25/25 checks (1 hosts, check+diff clean, 1 tasks, idempotent (run2=0), live-oracle 412.4x (10.0ms vs 4104ms)) |
| `120_module_known_hosts_present_absent_multitype_live` | modules | PASS | 25/25 | 45.78 | 7720 | 168.6x | 25/25 checks (1 hosts, check+diff clean, 4 tasks, idempotent (run2=0), live-oracle 168.6x (45.8ms vs 7720ms)) |
| `121_module_known_hosts_hash_host_and_errors_live` | modules | PASS | 11/11 | 11.99 | 13885 | 1157.7x | 11/11 checks (1 hosts, 8 tasks, live-oracle 1157.7x (12.0ms vs 13885ms)) |
| `122_module_sysctl_present_absent_dedup_live` | modules | PASS | 15/15 | 7.27 | 8828 | 1213.9x | 15/15 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 1213.9x (7.3ms vs 8828ms)) |
| `123_module_sysctl_multi_params_with_dict_live` | modules | PASS | 15/15 | 124.83 | 8556 | 68.5x | 15/15 checks (1 hosts, 1 tasks, idempotent (run2=0), live-oracle 68.5x (124.8ms vs 8556ms)) |
| `124_plan_static_multi_play_roles_tags_live` | plan | PASS | 29/29 | 12.11 | 11410 | 942.0x | 29/29 checks (3 hosts, 6 tasks, plan OK, idempotent (run2=0), live-oracle 942.0x (12.1ms vs 11410ms)) |
| `125_junit_xml_ok_changed_skipped_rescue_live` | junit | PASS | 28/28 | 29.50 | 7772 | 263.5x | 28/28 checks (2 hosts, 8 tasks, 2 handlers, junit-xml OK, live-oracle 263.5x (29.5ms vs 7772ms)) |
| `126_junit_xml_no_log_secret_redaction_live` | junit | PASS | 23/23 | 17.28 | 11780 | 681.8x | 23/23 checks (1 hosts, 3 tasks, junit-xml OK, idempotent (run2=0), live-oracle 681.8x (17.3ms vs 11780ms)) |
| `127_ssh_live_controlmaster_multitask_with_loops` | ssh | PASS | 8/8 | 2232.05 | 32037 | 14.4x | 8/8 checks (LIVE Docker OpenSSH parity, 7 tasks, idempotent (run2=0), live-oracle 14.4x (2232.0ms vs 32037ms)) |
| `128_ssh_live_authorized_key_and_known_hosts` | ssh | PASS | 8/8 | 1077.69 | 10693 | 9.9x | 8/8 checks (LIVE Docker OpenSSH parity, 6 tasks, idempotent (run2=0), live-oracle 9.9x (1077.7ms vs 10693ms)) |
| `129_ssh_live_sysctl_and_hardening_stack` | ssh | PASS | 8/8 | 872.28 | 18829 | 21.6x | 8/8 checks (LIVE Docker OpenSSH parity, 7 tasks, idempotent (run2=0), live-oracle 21.6x (872.3ms vs 18829ms)) |
| `130_loop_with_sequence_hex_octal_negative_live` | playbook | PASS | 16/16 | 28.87 | 7575 | 262.4x | 16/16 checks (1 hosts, 6 tasks, idempotent (run2=0), live-oracle 262.4x (28.9ms vs 7575ms)) |
| `131_loop_with_subelements_dict_source_and_error_live` | playbook | PASS | 19/19 | 20.04 | 15572 | 777.1x | 19/19 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 777.1x (20.0ms vs 15572ms)) |
| `132_fullstack_with_loops_system_modules_plan_junit_live` | playbook | PASS | 45/45 | 27.05 | 25789 | 953.5x | 45/45 checks (2 hosts, check+diff clean, 8 tasks, plan OK, junit-xml OK, idempotent (run2=0), live-oracle 953.5x (27.0ms vs 25789ms)) |
| `133_config_ansible_cfg_defaults_and_ssh_live` | config | PASS | 21/21 | 0.04 | 1122 | 26864.9x | 21/21 checks (1 hosts, ansible.cfg OK) |
| `134_config_env_overrides_precedence_live` | config | PASS | 13/13 | 0.04 | 904 | 23240.7x | 13/13 checks (1 hosts, ansible.cfg OK) |
| `135_config_roles_path_and_gathering_explicit_live` | config | PASS | 15/15 | 3.09 | 3266 | 1056.1x | 15/15 checks (1 hosts, ansible.cfg OK, 2 tasks, idempotent (run2=0), live-oracle 1056.1x (3.1ms vs 3266ms)) |
| `136_config_gathering_implicit_and_fact_path_live` | config | PASS | 16/16 | 22.76 | 5159 | 226.7x | 16/16 checks (1 hosts, ansible.cfg OK, 3 tasks, idempotent (run2=0), live-oracle 226.7x (22.8ms vs 5159ms)) |
| `137_config_vault_password_file_and_callback_live` | config | PASS | 14/14 | 0.05 | 1500 | 29786.0x | 14/14 checks (1 hosts, ansible.cfg OK) |
| `138_module_git_clone_branch_and_idempotent_live` | modules | PASS | 23/23 | 113.95 | 7063 | 62.0x | 23/23 checks (1 hosts, check+diff clean, 2 tasks, idempotent (run2=0), live-oracle 62.0x (113.9ms vs 7063ms)) |
| `139_module_git_checkout_tag_and_branch_switch_live` | modules | PASS | 16/16 | 362.95 | 9271 | 25.5x | 16/16 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 25.5x (363.0ms vs 9271ms)) |
| `140_module_git_exact_commit_sha_and_depth_live` | modules | PASS | 14/14 | 182.29 | 10507 | 57.6x | 14/14 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 57.6x (182.3ms vs 10507ms)) |
| `141_module_git_update_false_and_force_reset_live` | modules | PASS | 10/10 | 315.96 | 16322 | 51.7x | 10/10 checks (1 hosts, 8 tasks, live-oracle 51.7x (316.0ms vs 16322ms)) |
| `142_module_git_check_diff_and_clone_false_live` | modules | PASS | 18/18 | 115.64 | 8239 | 71.2x | 18/18 checks (1 hosts, check+diff clean, 3 tasks, live-oracle 71.2x (115.6ms vs 8239ms)) |
| `143_ssh_live_git_clone_tag_and_wait_for_connection` | ssh | PASS | 8/8 | 1664.37 | 28499 | 17.1x | 8/8 checks (LIVE Docker OpenSSH parity, 6 tasks, idempotent (run2=0), live-oracle 17.1x (1664.4ms vs 28499ms)) |
| `144_module_wait_for_connection_local_live` | modules | PASS | 13/13 | 9.66 | 6579 | 681.1x | 13/13 checks (1 hosts, 2 tasks, idempotent (run2=0), live-oracle 681.1x (9.7ms vs 6579ms)) |
| `145_module_copy_validate_pass_and_reject_live` | modules | PASS | 11/11 | 13.33 | 11045 | 828.4x | 11/11 checks (1 hosts, 3 tasks, live-oracle 828.4x (13.3ms vs 11045ms)) |
| `146_module_template_validate_json_and_sh_live` | modules | PASS | 11/11 | 970.69 | 11947 | 12.3x | 11/11 checks (1 hosts, 3 tasks, live-oracle 12.3x (970.7ms vs 11947ms)) |
| `147_module_copy_template_backup_and_validate_live` | modules | PASS | 25/25 | 261.29 | 11541 | 44.2x | 25/25 checks (1 hosts, check+diff clean, 2 tasks, idempotent (run2=0), live-oracle 44.2x (261.3ms vs 11541ms)) |
| `148_module_archive_tar_gz_idempotent_live` | modules | PASS | 16/16 | 16.12 | 7999 | 496.1x | 16/16 checks (1 hosts, 4 tasks, idempotent (run2=0), live-oracle 496.1x (16.1ms vs 7999ms)) |
| `149_module_archive_zip_and_exclude_live` | modules | PASS | 16/16 | 8.01 | 10764 | 1344.4x | 16/16 checks (1 hosts, 4 tasks, idempotent (run2=0), live-oracle 1344.4x (8.0ms vs 10764ms)) |
| `150_module_archive_multi_path_glob_and_tar_live` | modules | PASS | 16/16 | 15.80 | 11337 | 717.3x | 16/16 checks (1 hosts, 4 tasks, idempotent (run2=0), live-oracle 717.3x (15.8ms vs 11337ms)) |
| `151_module_file_hardlink_and_force_replace_live` | modules | PASS | 15/15 | 6.97 | 7974 | 1143.2x | 15/15 checks (1 hosts, 4 tasks, idempotent (run2=0), live-oracle 1143.2x (7.0ms vs 7974ms)) |
| `152_module_file_recurse_directory_modes_live` | modules | PASS | 17/17 | 4.95 | 5420 | 1094.1x | 17/17 checks (1 hosts, 1 tasks, idempotent (run2=0), live-oracle 1094.1x (5.0ms vs 5420ms)) |
| `153_module_systemd_service_unit_dropin_enable_mask` | modules | PASS | 15/15 | 0.70 | - | - | 15/15 checks (1 hosts, check+diff clean, 3 tasks, idempotent (run2=0)) |
| `154_ssh_live_copy_validate_file_hard_and_recurse` | ssh | PASS | 8/8 | 2545.22 | 21196 | 8.3x | 8/8 checks (LIVE Docker OpenSSH parity, 7 tasks, idempotent (run2=0), live-oracle 8.3x (2545.2ms vs 21196ms)) |
| `155_jinja2_filter_subelements_nested_skip_missing_live` | templates | PASS | 14/14 | 7.65 | 8589 | 1123.2x | 14/14 checks (1 hosts, 1 tasks, idempotent (run2=0), live-oracle 1123.2x (7.6ms vs 8589ms)) |
| `156_jinja2_filter_product_zip_zip_longest_live` | templates | PASS | 14/14 | 8.42 | 5918 | 702.9x | 14/14 checks (1 hosts, 1 tasks, idempotent (run2=0), live-oracle 702.9x (8.4ms vs 5918ms)) |
| `157_jinja2_filter_path_splitext_expanduser_relpath_realpath_live` | templates | PASS | 14/14 | 9.57 | 6332 | 661.5x | 14/14 checks (1 hosts, 1 tasks, idempotent (run2=0), live-oracle 661.5x (9.6ms vs 6332ms)) |
| `158_jinja2_filter_urlsplit_components_and_ipv6_live` | templates | PASS | 14/14 | 5.41 | 6274 | 1159.5x | 14/14 checks (1 hosts, 1 tasks, idempotent (run2=0), live-oracle 1159.5x (5.4ms vs 6274ms)) |
| `159_jinja2_filter_human_to_bytes_units_and_bits_live` | templates | PASS | 14/14 | 3.65 | 5685 | 1555.8x | 14/14 checks (1 hosts, 1 tasks, idempotent (run2=0), live-oracle 1555.8x (3.7ms vs 5685ms)) |
| `160_jinja2_test_version_loose_and_operators_live` | templates | PASS | 14/14 | 9.05 | 4990 | 551.6x | 14/14 checks (1 hosts, 2 tasks, idempotent (run2=0), live-oracle 551.6x (9.0ms vs 4990ms)) |
| `161_jinja2_test_version_semver_strict_pep440_live` | templates | PASS | 14/14 | 15.23 | 5332 | 350.1x | 14/14 checks (1 hosts, 2 tasks, idempotent (run2=0), live-oracle 350.1x (15.2ms vs 5332ms)) |
| `162_jinja2_filter_json_query_dotpath_wildcards_filters_live` | templates | PASS | 14/14 | 11.64 | 5653 | 485.6x | 14/14 checks (1 hosts, 1 tasks, idempotent (run2=0), live-oracle 485.6x (11.6ms vs 5653ms)) |
| `163_playbook_end_to_end_git_validate_version_gate_live` | playbook | PASS | 17/17 | 121.31 | 11071 | 91.3x | 17/17 checks (1 hosts, 4 tasks, idempotent (run2=0), live-oracle 91.3x (121.3ms vs 11071ms)) |
| `164_ssh_live_full_pass8_production_deploy_stack` | ssh | PASS | 8/8 | 1757.19 | 25779 | 14.7x | 8/8 checks (LIVE Docker OpenSSH parity, 6 tasks, idempotent (run2=0), live-oracle 14.7x (1757.2ms vs 25779ms)) |
| `165_module_cron_file_schedule_and_special_times_live` | modules | PASS | 23/23 | 30.60 | 11506 | 376.1x | 23/23 checks (1 hosts, check+diff clean, 2 tasks, idempotent (run2=0), live-oracle 376.1x (30.6ms vs 11506ms)) |
| `166_module_cron_env_vars_insertafter_insertbefore_live` | modules | PASS | 10/10 | 371.74 | 11671 | 31.4x | 10/10 checks (1 hosts, 7 tasks, live-oracle 31.4x (371.7ms vs 11671ms)) |
| `167_module_cron_disabled_toggle_and_marker_adoption_live` | modules | PASS | 22/22 | 10.25 | 6175 | 602.1x | 22/22 checks (1 hosts, check+diff clean, 3 tasks, idempotent (run2=0), live-oracle 602.1x (10.3ms vs 6175ms)) |
| `168_module_cron_absent_deletes_empty_file_live` | modules | PASS | 9/9 | 3.85 | 6100 | 1583.2x | 9/9 checks (1 hosts, 3 tasks, live-oracle 1583.2x (3.9ms vs 6100ms)) |
| `169_module_cron_validation_errors_live` | modules | PASS | 14/14 | 14.23 | 7151 | 502.5x | 14/14 checks (1 hosts, 4 tasks, idempotent (run2=0), live-oracle 502.5x (14.2ms vs 7151ms)) |
| `170_module_cron_mixed_envs_and_jobs_check_diff_live` | modules | PASS | 23/23 | 12.60 | 8506 | 674.9x | 23/23 checks (1 hosts, check+diff clean, 4 tasks, idempotent (run2=0), live-oracle 674.9x (12.6ms vs 8506ms)) |
| `171_ssh_live_cron_file_etc_crond_and_user_crontab` | ssh | PASS | 8/8 | 1546.91 | 27051 | 17.5x | 8/8 checks (LIVE Docker OpenSSH parity, 8 tasks, idempotent (run2=0), live-oracle 17.5x (1546.9ms vs 27051ms)) |
| `172_module_cron_backup_and_return_lists_live` | modules | PASS | 13/13 | 8.93 | 6521 | 730.4x | 13/13 checks (1 hosts, 4 tasks, idempotent (run2=0), live-oracle 730.4x (8.9ms vs 6521ms)) |
| `173_module_unarchive_tar_gz_remote_and_controller_live` | modules | PASS | 16/16 | 14.70 | 9996 | 680.1x | 16/16 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 680.1x (14.7ms vs 9996ms)) |
| `174_module_unarchive_tar_bz2_and_exclude_live` | modules | PASS | 17/17 | 12.13 | 7184 | 592.4x | 17/17 checks (1 hosts, 1 tasks, idempotent (run2=0), live-oracle 592.4x (12.1ms vs 7184ms)) |
| `175_module_unarchive_tar_xz_and_creates_live` | modules | PASS | 16/16 | 10.29 | 7318 | 711.2x | 16/16 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 711.2x (10.3ms vs 7318ms)) |
| `176_module_unarchive_zip_exclude_and_mode_live` | modules | PASS | 18/18 | 4.29 | 5597 | 1306.1x | 18/18 checks (1 hosts, 1 tasks, idempotent (run2=0), live-oracle 1306.1x (4.3ms vs 5597ms)) |
| `177_module_unarchive_mode_override_idempotent_live` | modules | PASS | 17/17 | 12.08 | 5948 | 492.6x | 17/17 checks (1 hosts, 1 tasks, idempotent (run2=0), live-oracle 492.6x (12.1ms vs 5948ms)) |
| `178_module_unarchive_check_mode_no_mutation_live` | modules | PASS | 13/13 | 20.18 | 14960 | 741.5x | 13/13 checks (1 hosts, 4 tasks, live-oracle 741.5x (20.2ms vs 14960ms)) |
| `179_module_unarchive_all_four_formats_roundtrip_live` | modules | PASS | 18/18 | 8.32 | 18219 | 2190.1x | 18/18 checks (1 hosts, 4 tasks, idempotent (run2=0), live-oracle 2190.1x (8.3ms vs 18219ms)) |
| `180_ssh_live_unarchive_bz2_xz_zip_exclude_idempotent` | ssh | PASS | 8/8 | 1865.46 | 16499 | 8.8x | 8/8 checks (LIVE Docker OpenSSH parity, 4 tasks, idempotent (run2=0), live-oracle 8.8x (1865.5ms vs 16499ms)) |
| `181_module_synchronize_local_push_recursive_perms_live` | modules | PASS | 25/25 | 12.32 | 7907 | 641.7x | 25/25 checks (1 hosts, check+diff clean, 2 tasks, idempotent (run2=0), live-oracle 641.7x (12.3ms vs 7907ms)) |
| `182_module_synchronize_local_delete_stale_files_live` | modules | PASS | 26/26 | 12.69 | 7134 | 562.0x | 26/26 checks (1 hosts, check+diff clean, 2 tasks, idempotent (run2=0), live-oracle 562.0x (12.7ms vs 7134ms)) |
| `183_module_synchronize_trailing_slash_semantics_live` | modules | PASS | 15/15 | 9.64 | 6420 | 665.8x | 15/15 checks (1 hosts, 2 tasks, idempotent (run2=0), live-oracle 665.8x (9.6ms vs 6420ms)) |
| `184_module_synchronize_single_file_and_update_live` | modules | PASS | 23/23 | 13.68 | 5947 | 434.8x | 23/23 checks (1 hosts, check+diff clean, 2 tasks, idempotent (run2=0), live-oracle 434.8x (13.7ms vs 5947ms)) |
| `185_module_synchronize_rsync_opts_exclude_live` | modules | PASS | 17/17 | 11.38 | 4668 | 410.1x | 17/17 checks (1 hosts, 1 tasks, idempotent (run2=0), live-oracle 410.1x (11.4ms vs 4668ms)) |
| `186_module_synchronize_local_pull_mode_live` | modules | PASS | 16/16 | 8.38 | 4586 | 547.2x | 16/16 checks (1 hosts, 1 tasks, idempotent (run2=0), live-oracle 547.2x (8.4ms vs 4586ms)) |
| `187_ssh_live_synchronize_push_delete_perms_idempotent` | ssh | PASS | 8/8 | 973.38 | 9722 | 10.0x | 8/8 checks (LIVE Docker OpenSSH parity, 2 tasks, idempotent (run2=0), live-oracle 10.0x (973.4ms vs 9722ms)) |
| `188_ssh_live_synchronize_pull_mode_bidirectional` | ssh | PASS | 9/9 | 954.11 | 13809 | 14.5x | 9/9 checks (LIVE Docker OpenSSH parity, 3 tasks, idempotent (run2=0), live-oracle 14.5x (954.1ms vs 13809ms)) |
| `189_controlflow_nested_block_rescue_always_failed_vars_live` | control_flow | PASS | 13/13 | 12.29 | 11830 | 962.7x | 13/13 checks (1 hosts, 5 tasks, live-oracle 962.7x (12.3ms vs 11830ms)) |
| `190_controlflow_nested_block_inner_rescued_skips_outer_rescue_live` | control_flow | PASS | 14/14 | 12.22 | 12678 | 1037.2x | 14/14 checks (1 hosts, 5 tasks, live-oracle 1037.2x (12.2ms vs 12678ms)) |
| `191_controlflow_block_rescue_inside_role_and_include_tasks_live` | control_flow | PASS | 13/13 | 17.35 | 13668 | 787.9x | 13/13 checks (1 hosts, 5 tasks, live-oracle 787.9x (17.3ms vs 13668ms)) |
| `192_controlflow_block_rescue_fails_and_always_still_runs_live` | control_flow | PASS | 11/11 | 10.03 | 5344 | 532.7x | 11/11 checks (1 hosts, 3 tasks, live-oracle 532.7x (10.0ms vs 5344ms)) |
| `193_controlflow_any_errors_fatal_play_and_block_live` | control_flow | PASS | 20/20 | 5.46 | 2631 | 481.8x | 20/20 checks (3 hosts, 3 tasks, live-oracle 481.8x (5.5ms vs 2631ms)) |
| `194_controlflow_any_errors_fatal_rescued_does_not_abort_live` | control_flow | PASS | 19/19 | 28.81 | 12570 | 436.4x | 19/19 checks (2 hosts, 6 tasks, live-oracle 436.4x (28.8ms vs 12570ms)) |
| `195_controlflow_max_fail_percentage_threshold_boundary_live` | control_flow | PASS | 28/28 | 27.09 | 8447 | 311.9x | 28/28 checks (4 hosts, 10 tasks, live-oracle 311.9x (27.1ms vs 8447ms)) |
| `196_controlflow_run_once_delegate_to_and_delegate_facts_true_live` | control_flow | PASS | 24/24 | 10.20 | 10629 | 1041.6x | 24/24 checks (3 hosts, 5 tasks, idempotent (run2=0), live-oracle 1041.6x (10.2ms vs 10629ms)) |
| `197_controlflow_delegate_facts_setup_and_register_live` | control_flow | PASS | 14/14 | 18.48 | 10570 | 572.0x | 14/14 checks (2 hosts, 2 tasks, idempotent (run2=0), live-oracle 572.0x (18.5ms vs 10570ms)) |
| `198_controlflow_meta_flush_handlers_and_noop_live` | control_flow | PASS | 15/15 | 6.77 | 15579 | 2299.6x | 15/15 checks (1 hosts, 3 tasks, 1 handlers, idempotent (run2=0), live-oracle 2299.6x (6.8ms vs 15579ms)) |
| `199_controlflow_meta_end_host_inside_block_live` | control_flow | PASS | 16/16 | 10.66 | 10386 | 974.1x | 16/16 checks (2 hosts, 2 tasks, idempotent (run2=0), live-oracle 974.1x (10.7ms vs 10386ms)) |
| `200_controlflow_meta_end_play_and_clear_facts_live` | control_flow | PASS | 15/15 | 20.24 | 18439 | 911.1x | 15/15 checks (1 hosts, 4 tasks, idempotent (run2=0), live-oracle 911.1x (20.2ms vs 18439ms)) |
| `201_controlflow_changed_when_failed_when_loop_results_live` | control_flow | PASS | 9/9 | 24.90 | 11153 | 447.9x | 9/9 checks (1 hosts, 2 tasks, live-oracle 447.9x (24.9ms vs 11153ms)) |
| `202_controlflow_loop_failed_when_inside_block_rescue_live` | control_flow | PASS | 11/11 | 18.77 | 13689 | 729.4x | 11/11 checks (1 hosts, 3 tasks, live-oracle 729.4x (18.8ms vs 13689ms)) |
| `203_playbook_multi_role_web_app_config_local_live` | playbook | PASS | 22/22 | 16.93 | 28430 | 1679.7x | 22/22 checks (1 hosts, 7 tasks, 1 handlers, idempotent (run2=0), live-oracle 1679.7x (16.9ms vs 28430ms)) |
| `204_ssh_live_multi_role_web_app_config_deploy_stack` | ssh | PASS | 8/8 | 2697.27 | 32929 | 12.2x | 8/8 checks (LIVE Docker OpenSSH parity, 8 tasks, idempotent (run2=0), live-oracle 12.2x (2697.3ms vs 32929ms)) |

## Running with Live Upstream Oracle

To diff `ansible-rs` live against upstream `ansible/ansible` (`ansible-playbook`, `ansible-inventory`, `ansible-vault`):

```bash
# Option 1: with local oracle/.venv or host ansible-core installed
cargo run -p ansible_rs-parity -- verify --strict --live-oracle

# Option 2: with a local Docker image containing ansible-core
ANSIBLE_ORACLE_IMAGE=cytopia/ansible:latest cargo run -p ansible_rs-parity -- verify --live-oracle
```
