# Parity Scoreboard — ansible-rs

Upstream target: `ansible/ansible (`ansible-playbook`, Python)`  
Oracle command: `ansible-playbook -i inventory.ini playbook.yml --check --diff`  
Live oracle status: active (ansible-playbook [core 2.22.1])

**Recorded Corpus Score:** `132/132` (100.0%) — `4335/4335` individual behavioral assertions passed  
**Live Upstream Oracle Diff:** `124` cases verified live — total Rust `23749.4 ms` vs Python `ansible-playbook` `1344912 ms` (**`56.6x` speedup**)

| Case | Category | Status | Assertions | Rust (ms) | Oracle (ms) | Speedup | Detail |
|---|---|---|---:|---:|---:|---:|---|
| `01_inventory_and_vars` | inventory | PASS | 35/35 | 4.05 | 2430 | 600.1x | 35/35 checks (2 hosts, 2 tasks, idempotent (run2=0), live-oracle 600.1x (4.0ms vs 2430ms)) |
| `02_conditionals_and_loops` | playbook | PASS | 25/25 | 7.17 | 2312 | 322.5x | 25/25 checks (2 hosts, 6 tasks, live-oracle 322.5x (7.2ms vs 2312ms)) |
| `03_ini_host_ranges` | inventory | PASS | 45/45 | 3.99 | 997 | 249.7x | 45/45 checks (18 hosts) |
| `04_yaml_inventory_hierarchy` | inventory | PASS | 30/30 | 3.31 | 704 | 212.6x | 30/30 checks (4 hosts) |
| `05_variable_precedence` | precedence | PASS | 9/9 | 3.81 | 869 | 228.2x | 9/9 checks (1 hosts, 1 tasks, live-oracle 228.2x (3.8ms vs 869ms)) |
| `06_host_pattern_algebra` | patterns | PASS | 23/23 | 3.91 | 842 | 215.4x | 23/23 checks (5 hosts, 2 tasks, live-oracle 215.4x (3.9ms vs 842ms)) |
| `07_jinja2_ansible_filters` | templates | PASS | 13/13 | 0.47 | - | - | 13/13 checks (1 hosts) |
| `08_set_fact_and_register` | playbook | PASS | 11/11 | 3.87 | 884 | 228.2x | 11/11 checks (1 hosts, 3 tasks, live-oracle 228.2x (3.9ms vs 884ms)) |
| `09_handlers_dedup_and_order` | handlers | PASS | 14/14 | 5.77 | 3183 | 552.0x | 14/14 checks (1 hosts, 3 tasks, 3 handlers, idempotent (run2=0), live-oracle 552.0x (5.8ms vs 3183ms)) |
| `10_tags_and_skip_tags` | playbook | PASS | 13/13 | 6.52 | 1114 | 171.0x | 13/13 checks (1 hosts, 2 tasks, live-oracle 171.0x (6.5ms vs 1114ms)) |
| `11_block_rescue_always` | playbook | PASS | 12/12 | 4.18 | 1213 | 290.0x | 12/12 checks (1 hosts, 6 tasks, live-oracle 290.0x (4.2ms vs 1213ms)) |
| `12_module_file_states` | modules | PASS | 21/21 | 3.87 | 4320 | 1116.5x | 21/21 checks (1 hosts, 5 tasks, idempotent (run2=0), live-oracle 1116.5x (3.9ms vs 4320ms)) |
| `13_module_copy_check_diff` | modules | PASS | 32/32 | 3.94 | 4519 | 1147.2x | 32/32 checks (1 hosts, check+diff clean, 2 tasks, idempotent (run2=0), live-oracle 1147.2x (3.9ms vs 4519ms)) |
| `14_module_template_check_diff` | modules | PASS | 29/29 | 3.93 | 5356 | 1361.7x | 29/29 checks (1 hosts, check+diff clean, 1 tasks, idempotent (run2=0), live-oracle 1361.7x (3.9ms vs 5356ms)) |
| `15_module_lineinfile_idempotent` | modules | PASS | 27/27 | 4.49 | 2414 | 537.4x | 27/27 checks (1 hosts, check+diff clean, 4 tasks, idempotent (run2=0), live-oracle 537.4x (4.5ms vs 2414ms)) |
| `16_module_stat_command_e2e` | idempotency | PASS | 21/21 | 5.85 | 5154 | 881.1x | 21/21 checks (1 hosts, 7 tasks, 1 handlers, idempotent (run2=0), live-oracle 881.1x (5.9ms vs 5154ms)) |
| `17_vault_aes256_cross_interop` | vault | PASS | 20/20 | 179.79 | 4588 | 25.5x | 20/20 checks (1 hosts, vault cross-interop OK) |
| `18_vault_inline_yaml_playbook` | vault | PASS | 23/23 | 70.30 | 3022 | 43.0x | 23/23 checks (1 hosts, 1 tasks, idempotent (run2=0), live-oracle 43.0x (70.3ms vs 3022ms)) |
| `19_roles_precedence_and_templates` | roles | PASS | 23/23 | 3.68 | 3833 | 1042.6x | 23/23 checks (1 hosts, 2 tasks, 1 handlers, idempotent (run2=0), live-oracle 1042.6x (3.7ms vs 3833ms)) |
| `20_include_and_import_tasks` | includes | PASS | 23/23 | 3.08 | 3456 | 1123.2x | 23/23 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 1123.2x (3.1ms vs 3456ms)) |
| `21_block_rescue_always_fail` | playbook | PASS | 22/22 | 2.96 | 3803 | 1284.8x | 22/22 checks (1 hosts, 5 tasks, live-oracle 1284.8x (3.0ms vs 3803ms)) |
| `22_ansible_facts_gathering` | facts | PASS | 21/21 | 9.68 | 4352 | 449.8x | 21/21 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 449.8x (9.7ms vs 4352ms)) |
| `23_module_blockinfile_idempotent` | modules | PASS | 25/25 | 4.36 | 1643 | 377.0x | 25/25 checks (1 hosts, check+diff clean, 2 tasks, idempotent (run2=0), live-oracle 377.0x (4.4ms vs 1643ms)) |
| `24_module_replace_check_diff` | modules | PASS | 23/23 | 2.79 | 1211 | 434.6x | 23/23 checks (1 hosts, check+diff clean, 1 tasks, idempotent (run2=0), live-oracle 434.6x (2.8ms vs 1211ms)) |
| `25_module_ini_file_idempotent` | modules | PASS | 12/12 | 2.56 | - | - | 12/12 checks (1 hosts, check+diff clean, 3 tasks, idempotent (run2=0)) |
| `26_module_tempfile_and_cleanup` | modules | PASS | 8/8 | 3.30 | 2847 | 861.7x | 8/8 checks (1 hosts, 5 tasks, live-oracle 861.7x (3.3ms vs 2847ms)) |
| `27_meta_flush_handlers_multi_phase` | handlers | PASS | 20/20 | 3.92 | 2394 | 610.9x | 20/20 checks (1 hosts, 3 tasks, 1 handlers, idempotent (run2=0), live-oracle 610.9x (3.9ms vs 2394ms)) |
| `28_module_uri_mock_http` | modules | PASS | 16/16 | 14.68 | 3307 | 225.2x | 16/16 checks (1 hosts, 4 tasks, idempotent (run2=0), live-oracle 225.2x (14.7ms vs 3307ms)) |
| `29_inventory_json_complex_diff` | inventory | PASS | 38/38 | 34.62 | 875 | 25.3x | 38/38 checks (6 hosts) |
| `30_fleet_500_hosts_50_tasks_scale` | scale | PASS | 507/507 | 7172.35 | 484524 | 67.6x | 507/507 checks (500 hosts, 25000 tasks, live-oracle 67.6x (7172.4ms vs 484524ms)) |
| `31_lookup_env_file_template` | templates | PASS | 16/16 | 12.02 | 2617 | 217.8x | 16/16 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 217.8x (12.0ms vs 2617ms)) |
| `32_delegate_to_and_run_once` | playbook | PASS | 33/33 | 9.74 | 4789 | 491.6x | 33/33 checks (3 hosts, 8 tasks, idempotent (run2=0), live-oracle 491.6x (9.7ms vs 4789ms)) |
| `33_until_retries_polling` | playbook | PASS | 11/11 | 28.98 | 4855 | 167.5x | 11/11 checks (1 hosts, 3 tasks, live-oracle 167.5x (29.0ms vs 4855ms)) |
| `34_loop_control_and_ansible_loop` | playbook | PASS | 22/22 | 5.45 | 5185 | 950.9x | 22/22 checks (1 hosts, 2 tasks, idempotent (run2=0), live-oracle 950.9x (5.5ms vs 5185ms)) |
| `35_vars_files_and_encrypted_vault_vars` | vault | PASS | 16/16 | 81.27 | 2763 | 34.0x | 16/16 checks (1 hosts, 2 tasks, idempotent (run2=0), live-oracle 34.0x (81.3ms vs 2763ms)) |
| `36_import_playbook_multi_play` | includes | PASS | 29/29 | 9.18 | 5733 | 624.5x | 29/29 checks (2 hosts, 4 tasks, idempotent (run2=0), live-oracle 624.5x (9.2ms vs 5733ms)) |
| `37_changed_and_failed_when_expressions` | playbook | PASS | 18/18 | 21.26 | 4697 | 220.9x | 18/18 checks (1 hosts, 6 tasks, live-oracle 220.9x (21.3ms vs 4697ms)) |
| `38_module_shell_vs_command` | modules | PASS | 15/15 | 34.01 | 3969 | 116.7x | 15/15 checks (1 hosts, 5 tasks, idempotent (run2=0), live-oracle 116.7x (34.0ms vs 3969ms)) |
| `39_module_find_and_register` | modules | PASS | 16/16 | 4.34 | 4922 | 1134.2x | 16/16 checks (1 hosts, 5 tasks, idempotent (run2=0), live-oracle 1134.2x (4.3ms vs 4922ms)) |
| `40_module_slurp_and_b64decode` | modules | PASS | 16/16 | 3.73 | 9175 | 2462.9x | 16/16 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 2462.9x (3.7ms vs 9175ms)) |
| `41_module_fetch_and_unarchive` | modules | PASS | 19/19 | 17.75 | 3795 | 213.8x | 19/19 checks (1 hosts, 4 tasks, idempotent (run2=0), live-oracle 213.8x (17.7ms vs 3795ms)) |
| `42_module_get_url_checksum_idempotent` | modules | PASS | 18/18 | 11.18 | 2069 | 185.1x | 18/18 checks (1 hosts, 4 tasks, idempotent (run2=0), live-oracle 185.1x (11.2ms vs 2069ms)) |
| `43_nested_role_dependencies_meta` | roles | PASS | 16/16 | 11.65 | 3103 | 266.3x | 16/16 checks (1 hosts, 5 tasks, idempotent (run2=0), live-oracle 266.3x (11.7ms vs 3103ms)) |
| `44_live_ssh_container_multi_task` | ssh | PASS | 12/12 | 595.35 | 11005 | 18.5x | 12/12 checks (LIVE Docker OpenSSH parity, 12 tasks, idempotent (run2=0), live-oracle 18.5x (595.3ms vs 11005ms)) |
| `45_stress_1000_hosts_template_fleet` | scale | PASS | 1007/1007 | 950.92 | 241414 | 253.9x | 1007/1007 checks (1000 hosts, 10000 tasks, live-oracle 253.9x (950.9ms vs 241414ms)) |
| `46_no_log_vault_secret_redaction` | vault | PASS | 35/35 | 52.91 | 4002 | 75.6x | 35/35 checks (1 hosts, check+diff clean, 5 tasks, idempotent (run2=0), live-oracle 75.6x (52.9ms vs 4002ms)) |
| `47_variable_precedence_set_fact_and_extra_vars` | precedence | PASS | 16/16 | 3.09 | 1453 | 470.0x | 16/16 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 470.0x (3.1ms vs 1453ms)) |
| `48_when_truthiness_and_defined_semantics` | playbook | PASS | 33/33 | 5.91 | 4610 | 780.0x | 33/33 checks (1 hosts, 17 tasks, idempotent (run2=0), live-oracle 780.0x (5.9ms vs 4610ms)) |
| `49_lineinfile_blockinfile_adversarial_edges` | modules | PASS | 37/37 | 4.53 | 5876 | 1295.9x | 37/37 checks (1 hosts, check+diff clean, 9 tasks, idempotent (run2=0), live-oracle 1295.9x (4.5ms vs 5876ms)) |
| `50_copy_template_symlinks_binary_modes` | modules | PASS | 52/52 | 4.88 | 10459 | 2142.8x | 52/52 checks (1 hosts, check+diff clean, 7 tasks, idempotent (run2=0), live-oracle 2142.8x (4.9ms vs 10459ms)) |
| `51_block_rescue_always_include_and_any_errors_fatal` | playbook | PASS | 36/36 | 10.91 | 6356 | 582.7x | 36/36 checks (2 hosts, 10 tasks, live-oracle 582.7x (10.9ms vs 6356ms)) |
| `52_ssh_adversarial_quoting_and_filenames` | ssh | PASS | 12/12 | 1156.95 | 12075 | 10.4x | 12/12 checks (LIVE Docker OpenSSH parity, 9 tasks, idempotent (run2=0), live-oracle 10.4x (1157.0ms vs 12075ms)) |
| `53_module_replace_backup_and_scoping` | modules | PASS | 23/23 | 6.57 | 4768 | 725.3x | 23/23 checks (1 hosts, check+diff clean, 4 tasks, idempotent (run2=0), live-oracle 725.3x (6.6ms vs 4768ms)) |
| `54_module_unarchive_zip_and_creates` | modules | PASS | 20/20 | 46.50 | 5389 | 115.9x | 20/20 checks (1 hosts, 4 tasks, idempotent (run2=0), live-oracle 115.9x (46.5ms vs 5389ms)) |
| `55_module_unarchive_zip_slip_rejection` | security | PASS | 8/8 | 8.14 | - | - | 8/8 checks (1 hosts, 4 tasks) |
| `56_module_get_url_guards_and_force_skip` | modules | PASS | 21/21 | 17.59 | 5889 | 334.8x | 21/21 checks (1 hosts, 5 tasks, idempotent (run2=0), live-oracle 334.8x (17.6ms vs 5889ms)) |
| `57_module_uri_rest_methods_and_changed_when` | modules | PASS | 10/10 | 21.45 | 7219 | 336.5x | 10/10 checks (1 hosts, 6 tasks, live-oracle 336.5x (21.4ms vs 7219ms)) |
| `58_module_wait_for_port_file_regex` | modules | PASS | 16/16 | 1020.82 | 8071 | 7.9x | 16/16 checks (1 hosts, 7 tasks, idempotent (run2=0), live-oracle 7.9x (1020.8ms vs 8071ms)) |
| `59_module_cron_idempotent_lifecycle` | modules | PASS | 23/23 | 7.53 | 2533 | 336.1x | 23/23 checks (1 hosts, check+diff clean, 3 tasks, idempotent (run2=0), live-oracle 336.1x (7.5ms vs 2533ms)) |
| `60_jinja2_complete_filter_pipeline` | templates | PASS | 30/30 | 6.61 | 2661 | 402.2x | 30/30 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 402.2x (6.6ms vs 2661ms)) |
| `61_serial_rolling_batches_and_percentages` | playbook | PASS | 36/36 | 507.27 | 15522 | 30.6x | 36/36 checks (4 hosts, 7 tasks, 4 handlers, idempotent (run2=0), live-oracle 30.6x (507.3ms vs 15522ms)) |
| `62_serial_max_fail_percentage_abort` | playbook | PASS | 18/18 | 4.05 | 1302 | 321.3x | 18/18 checks (4 hosts, 2 tasks, live-oracle 321.3x (4.1ms vs 1302ms)) |
| `63_serial_max_fail_percentage_within_limit` | playbook | PASS | 31/31 | 10.81 | 4316 | 399.3x | 31/31 checks (4 hosts, 7 tasks, live-oracle 399.3x (10.8ms vs 4316ms)) |
| `64_delegate_to_run_once_advanced` | playbook | PASS | 23/23 | 7.29 | 2827 | 387.9x | 23/23 checks (4 hosts, 5 tasks, idempotent (run2=0), live-oracle 387.9x (7.3ms vs 2827ms)) |
| `65_cli_limit_tags_skip_tags_start_at_task` | playbook | PASS | 22/22 | 4.23 | 3580 | 846.6x | 22/22 checks (3 hosts, 2 tasks, idempotent (run2=0), live-oracle 846.6x (4.2ms vs 3580ms)) |
| `66_ssh_become_and_production_modules_live` | ssh | PASS | 12/12 | 1086.93 | 12593 | 11.6x | 12/12 checks (LIVE Docker OpenSSH parity, 12 tasks, idempotent (run2=0), live-oracle 11.6x (1086.9ms vs 12593ms)) |
| `67_module_assemble_fragments_and_delimiter` | modules | PASS | 30/30 | 3.62 | 4020 | 1110.5x | 30/30 checks (1 hosts, check+diff clean, 3 tasks, idempotent (run2=0), live-oracle 1110.5x (3.6ms vs 4020ms)) |
| `68_module_find_recursive_contains_size` | modules | PASS | 16/16 | 6.15 | 4481 | 729.3x | 16/16 checks (1 hosts, 5 tasks, idempotent (run2=0), live-oracle 729.3x (6.1ms vs 4481ms)) |
| `69_module_slurp_and_binary_base64` | modules | PASS | 12/12 | 3.83 | 4006 | 1047.0x | 12/12 checks (1 hosts, 5 tasks, live-oracle 1047.0x (3.8ms vs 4006ms)) |
| `70_module_tempfile_file_and_dir_modes` | modules | PASS | 11/11 | 18.88 | 6179 | 327.3x | 11/11 checks (1 hosts, 8 tasks, live-oracle 327.3x (18.9ms vs 6179ms)) |
| `71_module_fetch_flat_and_nested_local` | modules | PASS | 16/16 | 8.24 | 3654 | 443.6x | 16/16 checks (1 hosts, 5 tasks, idempotent (run2=0), live-oracle 443.6x (8.2ms vs 3654ms)) |
| `72_meta_end_host_end_play_noop_flush` | playbook | PASS | 23/23 | 3.85 | 3860 | 1003.3x | 23/23 checks (1 hosts, 2 tasks, 1 handlers, idempotent (run2=0), live-oracle 1003.3x (3.8ms vs 3860ms)) |
| `73_inventory_cli_list_graph_host_static` | inventory | PASS | 37/37 | 2.85 | 820 | 287.4x | 37/37 checks (3 hosts) |
| `74_inventory_dynamic_executable_script` | inventory | PASS | 59/59 | 40.91 | 2303 | 56.3x | 59/59 checks (3 hosts, 2 tasks, idempotent (run2=0), live-oracle 56.3x (40.9ms vs 2303ms)) |
| `75_vault_multi_id_and_rekey_live_interop` | vault | PASS | 24/24 | 1614.10 | 20639 | 12.8x | 24/24 checks (1 hosts, vault-id + rekey cross-interop OK) |
| `76_vault_inline_group_host_vars_multi_id` | vault | PASS | 54/54 | 123.29 | 2831 | 23.0x | 54/54 checks (1 hosts, check+diff clean, 2 tasks, idempotent (run2=0), live-oracle 23.0x (123.3ms vs 2831ms)) |
| `77_lint_playbook_static_analysis_rules` | lint | PASS | 24/24 | 8.70 | - | - | 24/24 checks (1 hosts, 3 lint checks) |
| `78_ssh_live_fetch_slurp_find_tempfile` | ssh | PASS | 13/13 | 1893.62 | 18362 | 9.7x | 13/13 checks (LIVE Docker OpenSSH parity, 12 tasks, idempotent (run2=0), live-oracle 9.7x (1893.6ms vs 18362ms)) |
| `79_ssh_live_assemble_remote_and_controller` | ssh | PASS | 12/12 | 1038.06 | 13034 | 12.6x | 12/12 checks (LIVE Docker OpenSSH parity, 8 tasks, idempotent (run2=0), live-oracle 12.6x (1038.1ms vs 13034ms)) |
| `80_module_assemble_vault_decrypt_and_backup` | modules | PASS | 26/26 | 30.24 | 1620 | 53.6x | 26/26 checks (1 hosts, check+diff clean, 2 tasks, live-oracle 53.6x (30.2ms vs 1620ms)) |
| `81_meta_end_host_multi_host_selective` | playbook | PASS | 41/41 | 5.52 | 4360 | 789.3x | 41/41 checks (3 hosts, 5 tasks, 2 handlers, idempotent (run2=0), live-oracle 789.3x (5.5ms vs 4360ms)) |
| `82_cli_playbook_multi_vault_id_end_to_end` | vault | PASS | 31/31 | 59.88 | 4330 | 72.3x | 31/31 checks (1 hosts, 5 tasks, idempotent (run2=0), live-oracle 72.3x (59.9ms vs 4330ms)) |
| `83_adhoc_host_patterns_and_ping_live` | adhoc | PASS | 46/46 | 18.43 | 7455 | 404.4x | 46/46 checks (4 hosts, 5 adhoc checks, live-oracle 404.4x (18.4ms vs 7455ms)) |
| `84_adhoc_command_shell_raw_live` | adhoc | PASS | 43/43 | 22.37 | 5380 | 240.5x | 43/43 checks (3 hosts, 4 adhoc checks, live-oracle 240.5x (22.4ms vs 5380ms)) |
| `85_adhoc_copy_file_stat_check_diff_live` | adhoc | PASS | 37/37 | 15.81 | 9126 | 577.3x | 37/37 checks (1 hosts, 5 adhoc checks, live-oracle 577.3x (15.8ms vs 9126ms)) |
| `86_adhoc_setup_filter_and_local_facts_live` | adhoc | PASS | 36/36 | 20.52 | 17412 | 848.6x | 36/36 checks (1 hosts, 4 adhoc checks, live-oracle 848.6x (20.5ms vs 17412ms)) |
| `87_setup_facts_core_keys_and_filter_live` | facts | PASS | 23/23 | 13.46 | 6359 | 472.3x | 23/23 checks (1 hosts, 4 tasks, idempotent (run2=0), live-oracle 472.3x (13.5ms vs 6359ms)) |
| `88_setup_custom_local_facts_json_ini_live` | facts | PASS | 16/16 | 6.64 | 5866 | 883.2x | 16/16 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 883.2x (6.6ms vs 5866ms)) |
| `89_setup_filtered_merge_preserves_facts_live` | facts | PASS | 16/16 | 16.51 | 10996 | 666.2x | 16/16 checks (1 hosts, 6 tasks, idempotent (run2=0), live-oracle 666.2x (16.5ms vs 10996ms)) |
| `90_module_raw_local_and_check_mode_live` | modules | PASS | 16/16 | 9.55 | 2481 | 260.0x | 16/16 checks (1 hosts, 5 tasks, idempotent (run2=0), live-oracle 260.0x (9.5ms vs 2481ms)) |
| `91_module_assert_list_quiet_fail_rescue_live` | modules | PASS | 17/17 | 5.21 | 2428 | 466.4x | 17/17 checks (1 hosts, 4 tasks, idempotent (run2=0), live-oracle 466.4x (5.2ms vs 2428ms)) |
| `92_module_ini_file_advanced_backup_sectionless` | modules | PASS | 15/15 | 7.09 | - | - | 15/15 checks (1 hosts, check+diff clean, 5 tasks, idempotent (run2=0)) |
| `93_module_patch_unified_diff_strip_idempotent` | modules | PASS | 12/12 | 0.50 | - | - | 12/12 checks (1 hosts, check+diff clean, 2 tasks, idempotent (run2=0)) |
| `94_module_patch_remote_src_reverse_and_errors` | modules | PASS | 6/6 | 1.16 | - | - | 6/6 checks (1 hosts, 5 tasks) |
| `95_role_meta_diamond_and_allow_duplicates_live` | roles | PASS | 16/16 | 7.27 | 3410 | 468.9x | 16/16 checks (1 hosts, 8 tasks, idempotent (run2=0), live-oracle 468.9x (7.3ms vs 3410ms)) |
| `96_role_meta_parameterized_dedup_and_handlers_live` | roles | PASS | 22/22 | 5.15 | 4975 | 966.6x | 22/22 checks (1 hosts, 3 tasks, 2 handlers, idempotent (run2=0), live-oracle 966.6x (5.1ms vs 4975ms)) |
| `97_role_meta_circular_dependency_rejected_live` | roles | PASS | 4/4 | 3.87 | 1576 | 407.8x | 4/4 checks (1 hosts, rejected playbook error cleanly, live-oracle 407.8x (3.9ms vs 1576ms)) |
| `98_galaxy_requirements_and_dag_check` | roles | PASS | 15/15 | 13.54 | - | - | 15/15 checks (1 hosts, 3 galaxy checks) |
| `99_ssh_live_setup_facts_and_ansible_local` | ssh | PASS | 8/8 | 965.21 | 10518 | 10.9x | 8/8 checks (LIVE Docker OpenSSH parity, 7 tasks, idempotent (run2=0), live-oracle 10.9x (965.2ms vs 10518ms)) |
| `100_ssh_live_raw_ping_and_assert_suite` | ssh | PASS | 8/8 | 526.97 | 5421 | 10.3x | 8/8 checks (LIVE Docker OpenSSH parity, 6 tasks, idempotent (run2=0), live-oracle 10.3x (527.0ms vs 5421ms)) |
| `101_module_ping_and_assert_conditionals_live` | modules | PASS | 17/17 | 4.33 | 4438 | 1023.8x | 17/17 checks (1 hosts, 6 tasks, idempotent (run2=0), live-oracle 1023.8x (4.3ms vs 4438ms)) |
| `102_multi_play_fullstack_roles_facts_raw_assert_live` | playbook | PASS | 24/24 | 35.52 | 16267 | 458.0x | 24/24 checks (3 hosts, 16 tasks, 2 handlers, idempotent (run2=0), live-oracle 458.0x (35.5ms vs 16267ms)) |
| `103_adhoc_forks_and_limit_complex_patterns_live` | adhoc | PASS | 20/20 | 15.08 | 3554 | 235.7x | 20/20 checks (6 hosts, 2 adhoc checks, live-oracle 235.7x (15.1ms vs 3554ms)) |
| `104_setup_facts_multi_host_hostvars_template_live` | facts | PASS | 21/21 | 20.62 | 6291 | 305.0x | 21/21 checks (2 hosts, 5 tasks, idempotent (run2=0), live-oracle 305.0x (20.6ms vs 6291ms)) |
| `105_role_meta_conditional_and_tagged_deps_live` | roles | PASS | 17/17 | 4.64 | 2461 | 530.1x | 17/17 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 530.1x (4.6ms vs 2461ms)) |
| `106_block_rescue_assert_and_raw_recovery_live` | playbook | PASS | 17/17 | 7.01 | 3652 | 520.8x | 17/17 checks (1 hosts, 6 tasks, idempotent (run2=0), live-oracle 520.8x (7.0ms vs 3652ms)) |
| `107_serial_rolling_roles_and_facts_live` | playbook | PASS | 43/43 | 34.50 | 18948 | 549.2x | 43/43 checks (4 hosts, 12 tasks, 4 handlers, idempotent (run2=0), live-oracle 549.2x (34.5ms vs 18948ms)) |
| `108_ssh_live_fullstack_facts_roles_raw_assemble` | ssh | PASS | 9/9 | 1452.16 | 16635 | 11.5x | 9/9 checks (LIVE Docker OpenSSH parity, 12 tasks, idempotent (run2=0), live-oracle 11.5x (1452.2ms vs 16635ms)) |
| `109_raw_ping_assert_check_mode_live` | modules | PASS | 9/9 | 3.87 | 1393 | 360.5x | 9/9 checks (1 hosts, 3 tasks, live-oracle 360.5x (3.9ms vs 1393ms)) |
| `110_loop_with_items_flatten_vs_with_list_live` | playbook | PASS | 15/15 | 7.09 | 1981 | 279.3x | 15/15 checks (1 hosts, 5 tasks, idempotent (run2=0), live-oracle 279.3x (7.1ms vs 1981ms)) |
| `111_loop_with_dict_key_value_live` | playbook | PASS | 18/18 | 3.56 | 3127 | 879.4x | 18/18 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 879.4x (3.6ms vs 3127ms)) |
| `112_loop_with_indexed_items_live` | playbook | PASS | 21/21 | 3.89 | 4123 | 1060.1x | 21/21 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 1060.1x (3.9ms vs 4123ms)) |
| `113_loop_with_together_unbalanced_live` | playbook | PASS | 19/19 | 5.03 | 3553 | 707.1x | 19/19 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 707.1x (5.0ms vs 3553ms)) |
| `114_loop_with_subelements_nested_skip_missing_live` | playbook | PASS | 19/19 | 6.54 | 3757 | 574.4x | 19/19 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 574.4x (6.5ms vs 3757ms)) |
| `115_loop_with_fileglob_controller_files_live` | playbook | PASS | 19/19 | 3.43 | 3349 | 977.6x | 19/19 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 977.6x (3.4ms vs 3349ms)) |
| `116_loop_with_sequence_kv_and_shortcuts_live` | playbook | PASS | 19/19 | 4.81 | 3477 | 723.3x | 19/19 checks (1 hosts, 6 tasks, idempotent (run2=0), live-oracle 723.3x (4.8ms vs 3477ms)) |
| `117_loop_with_all_combined_and_loop_control_live` | playbook | PASS | 25/25 | 4.71 | 6049 | 1283.8x | 25/25 checks (1 hosts, 5 tasks, idempotent (run2=0), live-oracle 1283.8x (4.7ms vs 6049ms)) |
| `118_module_authorized_key_present_absent_options_live` | modules | PASS | 24/24 | 5.03 | 3248 | 645.4x | 24/24 checks (1 hosts, check+diff clean, 2 tasks, idempotent (run2=0), live-oracle 645.4x (5.0ms vs 3248ms)) |
| `119_module_authorized_key_exclusive_multi_key_live` | modules | PASS | 25/25 | 3.68 | 1629 | 442.1x | 25/25 checks (1 hosts, check+diff clean, 1 tasks, idempotent (run2=0), live-oracle 442.1x (3.7ms vs 1629ms)) |
| `120_module_known_hosts_present_absent_multitype_live` | modules | PASS | 25/25 | 12.24 | 2760 | 225.5x | 25/25 checks (1 hosts, check+diff clean, 4 tasks, idempotent (run2=0), live-oracle 225.5x (12.2ms vs 2760ms)) |
| `121_module_known_hosts_hash_host_and_errors_live` | modules | PASS | 11/11 | 5.08 | 4264 | 840.1x | 11/11 checks (1 hosts, 8 tasks, live-oracle 840.1x (5.1ms vs 4264ms)) |
| `122_module_sysctl_present_absent_dedup_live` | modules | PASS | 15/15 | 11.23 | 2170 | 193.3x | 15/15 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 193.3x (11.2ms vs 2170ms)) |
| `123_module_sysctl_multi_params_with_dict_live` | modules | PASS | 15/15 | 13.41 | 4557 | 339.9x | 15/15 checks (1 hosts, 1 tasks, idempotent (run2=0), live-oracle 339.9x (13.4ms vs 4557ms)) |
| `124_plan_static_multi_play_roles_tags_live` | plan | PASS | 29/29 | 4.57 | 3120 | 683.2x | 29/29 checks (3 hosts, 6 tasks, plan OK, idempotent (run2=0), live-oracle 683.2x (4.6ms vs 3120ms)) |
| `125_junit_xml_ok_changed_skipped_rescue_live` | junit | PASS | 28/28 | 7.07 | 2994 | 423.4x | 28/28 checks (2 hosts, 8 tasks, 2 handlers, junit-xml OK, live-oracle 423.4x (7.1ms vs 2994ms)) |
| `126_junit_xml_no_log_secret_redaction_live` | junit | PASS | 23/23 | 3.06 | 3308 | 1081.1x | 23/23 checks (1 hosts, 3 tasks, junit-xml OK, idempotent (run2=0), live-oracle 1081.1x (3.1ms vs 3308ms)) |
| `127_ssh_live_controlmaster_multitask_with_loops` | ssh | PASS | 8/8 | 1121.06 | 14505 | 12.9x | 8/8 checks (LIVE Docker OpenSSH parity, 7 tasks, idempotent (run2=0), live-oracle 12.9x (1121.1ms vs 14505ms)) |
| `128_ssh_live_authorized_key_and_known_hosts` | ssh | PASS | 8/8 | 485.24 | 4405 | 9.1x | 8/8 checks (LIVE Docker OpenSSH parity, 6 tasks, idempotent (run2=0), live-oracle 9.1x (485.2ms vs 4405ms)) |
| `129_ssh_live_sysctl_and_hardening_stack` | ssh | PASS | 8/8 | 575.73 | 7345 | 12.8x | 8/8 checks (LIVE Docker OpenSSH parity, 7 tasks, idempotent (run2=0), live-oracle 12.8x (575.7ms vs 7345ms)) |
| `130_loop_with_sequence_hex_octal_negative_live` | playbook | PASS | 16/16 | 9.80 | 1875 | 191.3x | 16/16 checks (1 hosts, 6 tasks, idempotent (run2=0), live-oracle 191.3x (9.8ms vs 1875ms)) |
| `131_loop_with_subelements_dict_source_and_error_live` | playbook | PASS | 19/19 | 4.59 | 3737 | 814.0x | 19/19 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 814.0x (4.6ms vs 3737ms)) |
| `132_fullstack_with_loops_system_modules_plan_junit_live` | playbook | PASS | 45/45 | 22.96 | 6276 | 273.4x | 45/45 checks (2 hosts, check+diff clean, 8 tasks, plan OK, junit-xml OK, idempotent (run2=0), live-oracle 273.4x (23.0ms vs 6276ms)) |

## Running with Live Upstream Oracle

To diff `ansible-rs` live against upstream `ansible/ansible` (`ansible-playbook`, `ansible-inventory`, `ansible-vault`):

```bash
# Option 1: with local oracle/.venv or host ansible-core installed
cargo run -p ansible_rs-parity -- verify --strict --live-oracle

# Option 2: with a local Docker image containing ansible-core
ANSIBLE_ORACLE_IMAGE=cytopia/ansible:latest cargo run -p ansible_rs-parity -- verify --live-oracle
```
