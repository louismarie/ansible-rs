# Parity Scoreboard — ansible-rs

Upstream target: `ansible/ansible (`ansible-playbook`, Python)`  
Oracle command: `ansible-playbook -i inventory.ini playbook.yml --check --diff`  
Live oracle status: active (ansible-playbook [core 2.22.1])

**Recorded Corpus Score:** `109/109` (100.0%) — `3881/3881` individual behavioral assertions passed  
**Live Upstream Oracle Diff:** `101` cases verified live — total Rust `12843.1 ms` vs Python `ansible-playbook` `954250 ms` (**`74.3x` speedup**)

| Case | Category | Status | Assertions | Rust (ms) | Oracle (ms) | Speedup | Detail |
|---|---|---|---:|---:|---:|---:|---|
| `01_inventory_and_vars` | inventory | PASS | 35/35 | 3.41 | 2171 | 636.6x | 35/35 checks (2 hosts, 2 tasks, idempotent (run2=0), live-oracle 636.6x (3.4ms vs 2171ms)) |
| `02_conditionals_and_loops` | playbook | PASS | 25/25 | 4.10 | 1854 | 452.2x | 25/25 checks (2 hosts, 6 tasks, live-oracle 452.2x (4.1ms vs 1854ms)) |
| `03_ini_host_ranges` | inventory | PASS | 45/45 | 1.87 | 617 | 329.8x | 45/45 checks (18 hosts) |
| `04_yaml_inventory_hierarchy` | inventory | PASS | 30/30 | 2.64 | 588 | 222.7x | 30/30 checks (4 hosts) |
| `05_variable_precedence` | precedence | PASS | 9/9 | 3.60 | 927 | 257.4x | 9/9 checks (1 hosts, 1 tasks, live-oracle 257.4x (3.6ms vs 927ms)) |
| `06_host_pattern_algebra` | patterns | PASS | 23/23 | 3.07 | 753 | 245.1x | 23/23 checks (5 hosts, 2 tasks, live-oracle 245.1x (3.1ms vs 753ms)) |
| `07_jinja2_ansible_filters` | templates | PASS | 13/13 | 0.57 | - | - | 13/13 checks (1 hosts) |
| `08_set_fact_and_register` | playbook | PASS | 11/11 | 3.40 | 807 | 237.2x | 11/11 checks (1 hosts, 3 tasks, live-oracle 237.2x (3.4ms vs 807ms)) |
| `09_handlers_dedup_and_order` | handlers | PASS | 14/14 | 3.44 | 2630 | 763.9x | 14/14 checks (1 hosts, 3 tasks, 3 handlers, idempotent (run2=0), live-oracle 763.9x (3.4ms vs 2630ms)) |
| `10_tags_and_skip_tags` | playbook | PASS | 13/13 | 2.95 | 836 | 284.0x | 13/13 checks (1 hosts, 2 tasks, live-oracle 284.0x (2.9ms vs 836ms)) |
| `11_block_rescue_always` | playbook | PASS | 12/12 | 3.58 | 972 | 271.9x | 12/12 checks (1 hosts, 6 tasks, live-oracle 271.9x (3.6ms vs 972ms)) |
| `12_module_file_states` | modules | PASS | 21/21 | 2.65 | 3817 | 1442.7x | 21/21 checks (1 hosts, 5 tasks, idempotent (run2=0), live-oracle 1442.7x (2.6ms vs 3817ms)) |
| `13_module_copy_check_diff` | modules | PASS | 32/32 | 2.81 | 3954 | 1406.3x | 32/32 checks (1 hosts, check+diff clean, 2 tasks, idempotent (run2=0), live-oracle 1406.3x (2.8ms vs 3954ms)) |
| `14_module_template_check_diff` | modules | PASS | 29/29 | 4.12 | 2687 | 653.0x | 29/29 checks (1 hosts, check+diff clean, 1 tasks, idempotent (run2=0), live-oracle 653.0x (4.1ms vs 2687ms)) |
| `15_module_lineinfile_idempotent` | modules | PASS | 27/27 | 23.00 | 2525 | 109.8x | 27/27 checks (1 hosts, check+diff clean, 4 tasks, idempotent (run2=0), live-oracle 109.8x (23.0ms vs 2525ms)) |
| `16_module_stat_command_e2e` | idempotency | PASS | 21/21 | 6.80 | 5206 | 765.3x | 21/21 checks (1 hosts, 7 tasks, 1 handlers, idempotent (run2=0), live-oracle 765.3x (6.8ms vs 5206ms)) |
| `17_vault_aes256_cross_interop` | vault | PASS | 20/20 | 239.73 | 4885 | 20.4x | 20/20 checks (1 hosts, vault cross-interop OK) |
| `18_vault_inline_yaml_playbook` | vault | PASS | 23/23 | 52.08 | 2181 | 41.9x | 23/23 checks (1 hosts, 1 tasks, idempotent (run2=0), live-oracle 41.9x (52.1ms vs 2181ms)) |
| `19_roles_precedence_and_templates` | roles | PASS | 23/23 | 4.76 | 3694 | 776.1x | 23/23 checks (1 hosts, 2 tasks, 1 handlers, idempotent (run2=0), live-oracle 776.1x (4.8ms vs 3694ms)) |
| `20_include_and_import_tasks` | includes | PASS | 23/23 | 3.50 | 3674 | 1051.2x | 23/23 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 1051.2x (3.5ms vs 3674ms)) |
| `21_block_rescue_always_fail` | playbook | PASS | 22/22 | 3.94 | 4767 | 1211.5x | 22/22 checks (1 hosts, 5 tasks, live-oracle 1211.5x (3.9ms vs 4767ms)) |
| `22_ansible_facts_gathering` | facts | PASS | 21/21 | 12.13 | 6131 | 505.7x | 21/21 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 505.7x (12.1ms vs 6131ms)) |
| `23_module_blockinfile_idempotent` | modules | PASS | 25/25 | 11.61 | 2091 | 180.1x | 25/25 checks (1 hosts, check+diff clean, 2 tasks, idempotent (run2=0), live-oracle 180.1x (11.6ms vs 2091ms)) |
| `24_module_replace_check_diff` | modules | PASS | 23/23 | 6.09 | 1698 | 278.8x | 23/23 checks (1 hosts, check+diff clean, 1 tasks, idempotent (run2=0), live-oracle 278.8x (6.1ms vs 1698ms)) |
| `25_module_ini_file_idempotent` | modules | PASS | 12/12 | 0.95 | - | - | 12/12 checks (1 hosts, check+diff clean, 3 tasks, idempotent (run2=0)) |
| `26_module_tempfile_and_cleanup` | modules | PASS | 8/8 | 5.13 | 3412 | 665.6x | 8/8 checks (1 hosts, 5 tasks, live-oracle 665.6x (5.1ms vs 3412ms)) |
| `27_meta_flush_handlers_multi_phase` | handlers | PASS | 20/20 | 3.68 | 3757 | 1021.6x | 20/20 checks (1 hosts, 3 tasks, 1 handlers, idempotent (run2=0), live-oracle 1021.6x (3.7ms vs 3757ms)) |
| `28_module_uri_mock_http` | modules | PASS | 16/16 | 11.49 | 3745 | 325.9x | 16/16 checks (1 hosts, 4 tasks, idempotent (run2=0), live-oracle 325.9x (11.5ms vs 3745ms)) |
| `29_inventory_json_complex_diff` | inventory | PASS | 38/38 | 39.46 | 776 | 19.7x | 38/38 checks (6 hosts) |
| `30_fleet_500_hosts_50_tasks_scale` | scale | PASS | 507/507 | 3319.96 | 405592 | 122.2x | 507/507 checks (500 hosts, 25000 tasks, live-oracle 122.2x (3320.0ms vs 405592ms)) |
| `31_lookup_env_file_template` | templates | PASS | 16/16 | 7.62 | 2014 | 264.2x | 16/16 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 264.2x (7.6ms vs 2014ms)) |
| `32_delegate_to_and_run_once` | playbook | PASS | 33/33 | 5.76 | 3406 | 590.9x | 33/33 checks (3 hosts, 8 tasks, idempotent (run2=0), live-oracle 590.9x (5.8ms vs 3406ms)) |
| `33_until_retries_polling` | playbook | PASS | 11/11 | 19.61 | 3408 | 173.8x | 11/11 checks (1 hosts, 3 tasks, live-oracle 173.8x (19.6ms vs 3408ms)) |
| `34_loop_control_and_ansible_loop` | playbook | PASS | 22/22 | 2.98 | 3399 | 1138.8x | 22/22 checks (1 hosts, 2 tasks, idempotent (run2=0), live-oracle 1138.8x (3.0ms vs 3399ms)) |
| `35_vars_files_and_encrypted_vault_vars` | vault | PASS | 16/16 | 69.97 | 2260 | 32.3x | 16/16 checks (1 hosts, 2 tasks, idempotent (run2=0), live-oracle 32.3x (70.0ms vs 2260ms)) |
| `36_import_playbook_multi_play` | includes | PASS | 29/29 | 4.92 | 3601 | 732.4x | 29/29 checks (2 hosts, 4 tasks, idempotent (run2=0), live-oracle 732.4x (4.9ms vs 3601ms)) |
| `37_changed_and_failed_when_expressions` | playbook | PASS | 18/18 | 9.06 | 2698 | 297.7x | 18/18 checks (1 hosts, 6 tasks, live-oracle 297.7x (9.1ms vs 2698ms)) |
| `38_module_shell_vs_command` | modules | PASS | 15/15 | 34.72 | 2340 | 67.4x | 15/15 checks (1 hosts, 5 tasks, idempotent (run2=0), live-oracle 67.4x (34.7ms vs 2340ms)) |
| `39_module_find_and_register` | modules | PASS | 16/16 | 4.77 | 3526 | 739.2x | 16/16 checks (1 hosts, 5 tasks, idempotent (run2=0), live-oracle 739.2x (4.8ms vs 3526ms)) |
| `40_module_slurp_and_b64decode` | modules | PASS | 16/16 | 3.44 | 2327 | 677.2x | 16/16 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 677.2x (3.4ms vs 2327ms)) |
| `41_module_fetch_and_unarchive` | modules | PASS | 19/19 | 11.47 | 2649 | 231.0x | 19/19 checks (1 hosts, 4 tasks, idempotent (run2=0), live-oracle 231.0x (11.5ms vs 2649ms)) |
| `42_module_get_url_checksum_idempotent` | modules | PASS | 18/18 | 12.47 | 1890 | 151.5x | 18/18 checks (1 hosts, 4 tasks, idempotent (run2=0), live-oracle 151.5x (12.5ms vs 1890ms)) |
| `43_nested_role_dependencies_meta` | roles | PASS | 16/16 | 7.80 | 1847 | 236.9x | 16/16 checks (1 hosts, 5 tasks, idempotent (run2=0), live-oracle 236.9x (7.8ms vs 1847ms)) |
| `44_live_ssh_container_multi_task` | ssh | PASS | 12/12 | 711.31 | 11248 | 15.8x | 12/12 checks (LIVE Docker OpenSSH parity, 12 tasks, idempotent (run2=0), live-oracle 15.8x (711.3ms vs 11248ms)) |
| `45_stress_1000_hosts_template_fleet` | scale | PASS | 1007/1007 | 1660.26 | 206934 | 124.6x | 1007/1007 checks (1000 hosts, 10000 tasks, live-oracle 124.6x (1660.3ms vs 206934ms)) |
| `46_no_log_vault_secret_redaction` | vault | PASS | 35/35 | 53.87 | 4463 | 82.8x | 35/35 checks (1 hosts, check+diff clean, 5 tasks, idempotent (run2=0), live-oracle 82.8x (53.9ms vs 4463ms)) |
| `47_variable_precedence_set_fact_and_extra_vars` | precedence | PASS | 16/16 | 9.44 | 2601 | 275.6x | 16/16 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 275.6x (9.4ms vs 2601ms)) |
| `48_when_truthiness_and_defined_semantics` | playbook | PASS | 33/33 | 5.75 | 5318 | 925.5x | 33/33 checks (1 hosts, 17 tasks, idempotent (run2=0), live-oracle 925.5x (5.7ms vs 5318ms)) |
| `49_lineinfile_blockinfile_adversarial_edges` | modules | PASS | 37/37 | 3.89 | 4609 | 1186.2x | 37/37 checks (1 hosts, check+diff clean, 9 tasks, idempotent (run2=0), live-oracle 1186.2x (3.9ms vs 4609ms)) |
| `50_copy_template_symlinks_binary_modes` | modules | PASS | 52/52 | 2.92 | 5317 | 1818.7x | 52/52 checks (1 hosts, check+diff clean, 7 tasks, idempotent (run2=0), live-oracle 1818.7x (2.9ms vs 5317ms)) |
| `51_block_rescue_always_include_and_any_errors_fatal` | playbook | PASS | 36/36 | 10.07 | 4530 | 450.0x | 36/36 checks (2 hosts, 10 tasks, live-oracle 450.0x (10.1ms vs 4530ms)) |
| `52_ssh_adversarial_quoting_and_filenames` | ssh | PASS | 12/12 | 635.40 | 7910 | 12.4x | 12/12 checks (LIVE Docker OpenSSH parity, 9 tasks, idempotent (run2=0), live-oracle 12.4x (635.4ms vs 7910ms)) |
| `53_module_replace_backup_and_scoping` | modules | PASS | 23/23 | 14.51 | 2012 | 138.6x | 23/23 checks (1 hosts, check+diff clean, 4 tasks, idempotent (run2=0), live-oracle 138.6x (14.5ms vs 2012ms)) |
| `54_module_unarchive_zip_and_creates` | modules | PASS | 20/20 | 15.57 | 2603 | 167.2x | 20/20 checks (1 hosts, 4 tasks, idempotent (run2=0), live-oracle 167.2x (15.6ms vs 2603ms)) |
| `55_module_unarchive_zip_slip_rejection` | security | PASS | 8/8 | 5.12 | - | - | 8/8 checks (1 hosts, 4 tasks) |
| `56_module_get_url_guards_and_force_skip` | modules | PASS | 21/21 | 13.56 | 2435 | 179.6x | 21/21 checks (1 hosts, 5 tasks, idempotent (run2=0), live-oracle 179.6x (13.6ms vs 2435ms)) |
| `57_module_uri_rest_methods_and_changed_when` | modules | PASS | 10/10 | 20.09 | 3251 | 161.8x | 10/10 checks (1 hosts, 6 tasks, live-oracle 161.8x (20.1ms vs 3251ms)) |
| `58_module_wait_for_port_file_regex` | modules | PASS | 16/16 | 1004.06 | 4677 | 4.7x | 16/16 checks (1 hosts, 7 tasks, idempotent (run2=0), live-oracle 4.7x (1004.1ms vs 4677ms)) |
| `59_module_cron_idempotent_lifecycle` | modules | PASS | 23/23 | 11.19 | 1901 | 169.9x | 23/23 checks (1 hosts, check+diff clean, 3 tasks, idempotent (run2=0), live-oracle 169.9x (11.2ms vs 1901ms)) |
| `60_jinja2_complete_filter_pipeline` | templates | PASS | 30/30 | 5.04 | 2032 | 402.7x | 30/30 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 402.7x (5.0ms vs 2032ms)) |
| `61_serial_rolling_batches_and_percentages` | playbook | PASS | 36/36 | 4.37 | 6318 | 1446.8x | 36/36 checks (4 hosts, 7 tasks, 4 handlers, idempotent (run2=0), live-oracle 1446.8x (4.4ms vs 6318ms)) |
| `62_serial_max_fail_percentage_abort` | playbook | PASS | 18/18 | 4.15 | 716 | 172.8x | 18/18 checks (4 hosts, 2 tasks, live-oracle 172.8x (4.1ms vs 716ms)) |
| `63_serial_max_fail_percentage_within_limit` | playbook | PASS | 31/31 | 3.24 | 2615 | 807.9x | 31/31 checks (4 hosts, 7 tasks, live-oracle 807.9x (3.2ms vs 2615ms)) |
| `64_delegate_to_run_once_advanced` | playbook | PASS | 23/23 | 4.86 | 1853 | 381.1x | 23/23 checks (4 hosts, 5 tasks, idempotent (run2=0), live-oracle 381.1x (4.9ms vs 1853ms)) |
| `65_cli_limit_tags_skip_tags_start_at_task` | playbook | PASS | 22/22 | 2.59 | 2175 | 839.0x | 22/22 checks (3 hosts, 2 tasks, idempotent (run2=0), live-oracle 839.0x (2.6ms vs 2175ms)) |
| `66_ssh_become_and_production_modules_live` | ssh | PASS | 12/12 | 766.38 | 9066 | 11.8x | 12/12 checks (LIVE Docker OpenSSH parity, 12 tasks, idempotent (run2=0), live-oracle 11.8x (766.4ms vs 9066ms)) |
| `67_module_assemble_fragments_and_delimiter` | modules | PASS | 30/30 | 9.35 | 2296 | 245.7x | 30/30 checks (1 hosts, check+diff clean, 3 tasks, idempotent (run2=0), live-oracle 245.7x (9.3ms vs 2296ms)) |
| `68_module_find_recursive_contains_size` | modules | PASS | 16/16 | 3.88 | 2857 | 736.0x | 16/16 checks (1 hosts, 5 tasks, idempotent (run2=0), live-oracle 736.0x (3.9ms vs 2857ms)) |
| `69_module_slurp_and_binary_base64` | modules | PASS | 12/12 | 3.48 | 2765 | 794.2x | 12/12 checks (1 hosts, 5 tasks, live-oracle 794.2x (3.5ms vs 2765ms)) |
| `70_module_tempfile_file_and_dir_modes` | modules | PASS | 11/11 | 4.10 | 4304 | 1049.6x | 11/11 checks (1 hosts, 8 tasks, live-oracle 1049.6x (4.1ms vs 4304ms)) |
| `71_module_fetch_flat_and_nested_local` | modules | PASS | 16/16 | 4.09 | 2396 | 586.3x | 16/16 checks (1 hosts, 5 tasks, idempotent (run2=0), live-oracle 586.3x (4.1ms vs 2396ms)) |
| `72_meta_end_host_end_play_noop_flush` | playbook | PASS | 23/23 | 2.71 | 2870 | 1058.6x | 23/23 checks (1 hosts, 2 tasks, 1 handlers, idempotent (run2=0), live-oracle 1058.6x (2.7ms vs 2870ms)) |
| `73_inventory_cli_list_graph_host_static` | inventory | PASS | 37/37 | 2.41 | 615 | 254.6x | 37/37 checks (3 hosts) |
| `74_inventory_dynamic_executable_script` | inventory | PASS | 59/59 | 27.25 | 1743 | 64.0x | 59/59 checks (3 hosts, 2 tasks, idempotent (run2=0), live-oracle 64.0x (27.2ms vs 1743ms)) |
| `75_vault_multi_id_and_rekey_live_interop` | vault | PASS | 24/24 | 186.40 | 4562 | 24.5x | 24/24 checks (1 hosts, vault-id + rekey cross-interop OK) |
| `76_vault_inline_group_host_vars_multi_id` | vault | PASS | 54/54 | 67.86 | 1571 | 23.2x | 54/54 checks (1 hosts, check+diff clean, 2 tasks, idempotent (run2=0), live-oracle 23.2x (67.9ms vs 1571ms)) |
| `77_lint_playbook_static_analysis_rules` | lint | PASS | 24/24 | 5.41 | - | - | 24/24 checks (1 hosts, 3 lint checks) |
| `78_ssh_live_fetch_slurp_find_tempfile` | ssh | PASS | 13/13 | 948.54 | 8953 | 9.4x | 13/13 checks (LIVE Docker OpenSSH parity, 12 tasks, idempotent (run2=0), live-oracle 9.4x (948.5ms vs 8953ms)) |
| `79_ssh_live_assemble_remote_and_controller` | ssh | PASS | 12/12 | 595.15 | 6895 | 11.6x | 12/12 checks (LIVE Docker OpenSSH parity, 8 tasks, idempotent (run2=0), live-oracle 11.6x (595.2ms vs 6895ms)) |
| `80_module_assemble_vault_decrypt_and_backup` | modules | PASS | 26/26 | 27.29 | 994 | 36.4x | 26/26 checks (1 hosts, check+diff clean, 2 tasks, live-oracle 36.4x (27.3ms vs 994ms)) |
| `81_meta_end_host_multi_host_selective` | playbook | PASS | 41/41 | 4.25 | 2548 | 599.4x | 41/41 checks (3 hosts, 5 tasks, 2 handlers, idempotent (run2=0), live-oracle 599.4x (4.3ms vs 2548ms)) |
| `82_cli_playbook_multi_vault_id_end_to_end` | vault | PASS | 31/31 | 47.05 | 2746 | 58.4x | 31/31 checks (1 hosts, 5 tasks, idempotent (run2=0), live-oracle 58.4x (47.1ms vs 2746ms)) |
| `83_adhoc_host_patterns_and_ping_live` | adhoc | PASS | 46/46 | 13.41 | 4651 | 346.9x | 46/46 checks (4 hosts, 5 adhoc checks, live-oracle 346.9x (13.4ms vs 4651ms)) |
| `84_adhoc_command_shell_raw_live` | adhoc | PASS | 43/43 | 16.35 | 2989 | 182.9x | 43/43 checks (3 hosts, 4 adhoc checks, live-oracle 182.9x (16.3ms vs 2989ms)) |
| `85_adhoc_copy_file_stat_check_diff_live` | adhoc | PASS | 37/37 | 12.55 | 6059 | 482.7x | 37/37 checks (1 hosts, 5 adhoc checks, live-oracle 482.7x (12.6ms vs 6059ms)) |
| `86_adhoc_setup_filter_and_local_facts_live` | adhoc | PASS | 36/36 | 17.41 | 9856 | 566.2x | 36/36 checks (1 hosts, 4 adhoc checks, live-oracle 566.2x (17.4ms vs 9856ms)) |
| `87_setup_facts_core_keys_and_filter_live` | facts | PASS | 23/23 | 12.83 | 5199 | 405.2x | 23/23 checks (1 hosts, 4 tasks, idempotent (run2=0), live-oracle 405.2x (12.8ms vs 5199ms)) |
| `88_setup_custom_local_facts_json_ini_live` | facts | PASS | 16/16 | 5.15 | 3567 | 692.8x | 16/16 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 692.8x (5.1ms vs 3567ms)) |
| `89_setup_filtered_merge_preserves_facts_live` | facts | PASS | 16/16 | 9.85 | 6046 | 613.8x | 16/16 checks (1 hosts, 6 tasks, idempotent (run2=0), live-oracle 613.8x (9.9ms vs 6046ms)) |
| `90_module_raw_local_and_check_mode_live` | modules | PASS | 16/16 | 6.25 | 1427 | 228.5x | 16/16 checks (1 hosts, 5 tasks, idempotent (run2=0), live-oracle 228.5x (6.2ms vs 1427ms)) |
| `91_module_assert_list_quiet_fail_rescue_live` | modules | PASS | 17/17 | 3.33 | 1490 | 447.0x | 17/17 checks (1 hosts, 4 tasks, idempotent (run2=0), live-oracle 447.0x (3.3ms vs 1490ms)) |
| `92_module_ini_file_advanced_backup_sectionless` | modules | PASS | 15/15 | 8.75 | - | - | 15/15 checks (1 hosts, check+diff clean, 5 tasks, idempotent (run2=0)) |
| `93_module_patch_unified_diff_strip_idempotent` | modules | PASS | 12/12 | 0.35 | - | - | 12/12 checks (1 hosts, check+diff clean, 2 tasks, idempotent (run2=0)) |
| `94_module_patch_remote_src_reverse_and_errors` | modules | PASS | 6/6 | 0.78 | - | - | 6/6 checks (1 hosts, 5 tasks) |
| `95_role_meta_diamond_and_allow_duplicates_live` | roles | PASS | 16/16 | 11.31 | 1934 | 170.9x | 16/16 checks (1 hosts, 8 tasks, idempotent (run2=0), live-oracle 170.9x (11.3ms vs 1934ms)) |
| `96_role_meta_parameterized_dedup_and_handlers_live` | roles | PASS | 22/22 | 3.70 | 2909 | 786.8x | 22/22 checks (1 hosts, 3 tasks, 2 handlers, idempotent (run2=0), live-oracle 786.8x (3.7ms vs 2909ms)) |
| `97_role_meta_circular_dependency_rejected_live` | roles | PASS | 4/4 | 2.96 | 830 | 280.2x | 4/4 checks (1 hosts, rejected playbook error cleanly, live-oracle 280.2x (3.0ms vs 830ms)) |
| `98_galaxy_requirements_and_dag_check` | roles | PASS | 15/15 | 8.77 | - | - | 15/15 checks (1 hosts, 3 galaxy checks) |
| `99_ssh_live_setup_facts_and_ansible_local` | ssh | PASS | 8/8 | 544.01 | 6813 | 12.5x | 8/8 checks (LIVE Docker OpenSSH parity, 7 tasks, idempotent (run2=0), live-oracle 12.5x (544.0ms vs 6813ms)) |
| `100_ssh_live_raw_ping_and_assert_suite` | ssh | PASS | 8/8 | 358.51 | 3610 | 10.1x | 8/8 checks (LIVE Docker OpenSSH parity, 6 tasks, idempotent (run2=0), live-oracle 10.1x (358.5ms vs 3610ms)) |
| `101_module_ping_and_assert_conditionals_live` | modules | PASS | 17/17 | 3.25 | 2744 | 845.1x | 17/17 checks (1 hosts, 6 tasks, idempotent (run2=0), live-oracle 845.1x (3.2ms vs 2744ms)) |
| `102_multi_play_fullstack_roles_facts_raw_assert_live` | playbook | PASS | 24/24 | 21.08 | 10036 | 476.1x | 24/24 checks (3 hosts, 16 tasks, 2 handlers, idempotent (run2=0), live-oracle 476.1x (21.1ms vs 10036ms)) |
| `103_adhoc_forks_and_limit_complex_patterns_live` | adhoc | PASS | 20/20 | 7.15 | 1773 | 248.1x | 20/20 checks (6 hosts, 2 adhoc checks, live-oracle 248.1x (7.1ms vs 1773ms)) |
| `104_setup_facts_multi_host_hostvars_template_live` | facts | PASS | 21/21 | 9.80 | 3536 | 361.0x | 21/21 checks (2 hosts, 5 tasks, idempotent (run2=0), live-oracle 361.0x (9.8ms vs 3536ms)) |
| `105_role_meta_conditional_and_tagged_deps_live` | roles | PASS | 17/17 | 3.33 | 1305 | 392.2x | 17/17 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 392.2x (3.3ms vs 1305ms)) |
| `106_block_rescue_assert_and_raw_recovery_live` | playbook | PASS | 17/17 | 10.74 | 1857 | 172.9x | 17/17 checks (1 hosts, 6 tasks, idempotent (run2=0), live-oracle 172.9x (10.7ms vs 1857ms)) |
| `107_serial_rolling_roles_and_facts_live` | playbook | PASS | 43/43 | 24.41 | 10364 | 424.5x | 43/43 checks (4 hosts, 12 tasks, 4 handlers, idempotent (run2=0), live-oracle 424.5x (24.4ms vs 10364ms)) |
| `108_ssh_live_fullstack_facts_roles_raw_assemble` | ssh | PASS | 9/9 | 865.60 | 9278 | 10.7x | 9/9 checks (LIVE Docker OpenSSH parity, 12 tasks, idempotent (run2=0), live-oracle 10.7x (865.6ms vs 9278ms)) |
| `109_raw_ping_assert_check_mode_live` | modules | PASS | 9/9 | 4.20 | 1166 | 277.4x | 9/9 checks (1 hosts, 3 tasks, live-oracle 277.4x (4.2ms vs 1166ms)) |

## Running with Live Upstream Oracle

To diff `ansible-rs` live against upstream `ansible/ansible` (`ansible-playbook`, `ansible-inventory`, `ansible-vault`):

```bash
# Option 1: with local oracle/.venv or host ansible-core installed
cargo run -p ansible_rs-parity -- verify --strict --live-oracle

# Option 2: with a local Docker image containing ansible-core
ANSIBLE_ORACLE_IMAGE=cytopia/ansible:latest cargo run -p ansible_rs-parity -- verify --live-oracle
```
