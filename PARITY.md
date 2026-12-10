# Parity Scoreboard — ansible-rs

Upstream target: `ansible/ansible (`ansible-playbook`, Python)`  
Oracle command: `ansible-playbook -i inventory.ini playbook.yml --check --diff`  
Live oracle status: active (ansible-playbook [core 2.22.1])

**Recorded Corpus Score:** `242/242` (100.0%) — `6195/6195` individual behavioral assertions passed  
**Live Upstream Oracle Diff:** `231` cases verified live — total Rust `86014.4 ms` vs Python `ansible-playbook` `3455163 ms` (**`40.2x` speedup**)

| Case | Category | Status | Assertions | Rust (ms) | Oracle (ms) | Speedup | Detail |
|---|---|---|---:|---:|---:|---:|---|
| `01_inventory_and_vars` | inventory | PASS | 35/35 | 72.49 | 5364 | 74.0x | 35/35 checks (2 hosts, 2 tasks, idempotent (run2=0), live-oracle 74.0x (72.5ms vs 5364ms)) |
| `02_conditionals_and_loops` | playbook | PASS | 25/25 | 27.28 | 5817 | 213.2x | 25/25 checks (2 hosts, 6 tasks, live-oracle 213.2x (27.3ms vs 5817ms)) |
| `03_ini_host_ranges` | inventory | PASS | 45/45 | 4.75 | 1325 | 279.0x | 45/45 checks (18 hosts) |
| `04_yaml_inventory_hierarchy` | inventory | PASS | 30/30 | 5.80 | 2206 | 380.4x | 30/30 checks (4 hosts) |
| `05_variable_precedence` | precedence | PASS | 9/9 | 12.48 | 1946 | 155.9x | 9/9 checks (1 hosts, 1 tasks, live-oracle 155.9x (12.5ms vs 1946ms)) |
| `06_host_pattern_algebra` | patterns | PASS | 23/23 | 23.52 | 1803 | 76.6x | 23/23 checks (5 hosts, 2 tasks, live-oracle 76.6x (23.5ms vs 1803ms)) |
| `07_jinja2_ansible_filters` | templates | PASS | 13/13 | 0.48 | - | - | 13/13 checks (1 hosts) |
| `08_set_fact_and_register` | playbook | PASS | 11/11 | 21.92 | 2675 | 122.0x | 11/11 checks (1 hosts, 3 tasks, live-oracle 122.0x (21.9ms vs 2675ms)) |
| `09_handlers_dedup_and_order` | handlers | PASS | 14/14 | 29.54 | 6677 | 226.0x | 14/14 checks (1 hosts, 3 tasks, 3 handlers, idempotent (run2=0), live-oracle 226.0x (29.5ms vs 6677ms)) |
| `10_tags_and_skip_tags` | playbook | PASS | 13/13 | 16.20 | 2025 | 125.0x | 13/13 checks (1 hosts, 2 tasks, live-oracle 125.0x (16.2ms vs 2025ms)) |
| `11_block_rescue_always` | playbook | PASS | 12/12 | 25.32 | 2699 | 106.6x | 12/12 checks (1 hosts, 6 tasks, live-oracle 106.6x (25.3ms vs 2699ms)) |
| `12_module_file_states` | modules | PASS | 21/21 | 8.34 | 8265 | 991.2x | 21/21 checks (1 hosts, 5 tasks, idempotent (run2=0), live-oracle 991.2x (8.3ms vs 8265ms)) |
| `13_module_copy_check_diff` | modules | PASS | 32/32 | 29.13 | 11410 | 391.7x | 32/32 checks (1 hosts, check+diff clean, 2 tasks, idempotent (run2=0), live-oracle 391.7x (29.1ms vs 11410ms)) |
| `14_module_template_check_diff` | modules | PASS | 29/29 | 27.33 | 7235 | 264.8x | 29/29 checks (1 hosts, check+diff clean, 1 tasks, idempotent (run2=0), live-oracle 264.8x (27.3ms vs 7235ms)) |
| `15_module_lineinfile_idempotent` | modules | PASS | 27/27 | 32.07 | 8763 | 273.3x | 27/27 checks (1 hosts, check+diff clean, 4 tasks, idempotent (run2=0), live-oracle 273.3x (32.1ms vs 8763ms)) |
| `16_module_stat_command_e2e` | idempotency | PASS | 21/21 | 49.06 | 17501 | 356.7x | 21/21 checks (1 hosts, 7 tasks, 1 handlers, idempotent (run2=0), live-oracle 356.7x (49.1ms vs 17501ms)) |
| `17_vault_aes256_cross_interop` | vault | PASS | 20/20 | 948.56 | 14702 | 15.5x | 20/20 checks (1 hosts, vault cross-interop OK) |
| `18_vault_inline_yaml_playbook` | vault | PASS | 23/23 | 170.62 | 4428 | 26.0x | 23/23 checks (1 hosts, 1 tasks, idempotent (run2=0), live-oracle 26.0x (170.6ms vs 4428ms)) |
| `19_roles_precedence_and_templates` | roles | PASS | 23/23 | 31.44 | 10683 | 339.8x | 23/23 checks (1 hosts, 2 tasks, 1 handlers, idempotent (run2=0), live-oracle 339.8x (31.4ms vs 10683ms)) |
| `20_include_and_import_tasks` | includes | PASS | 23/23 | 30.16 | 11384 | 377.5x | 23/23 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 377.5x (30.2ms vs 11384ms)) |
| `21_block_rescue_always_fail` | playbook | PASS | 22/22 | 26.00 | 14055 | 540.6x | 22/22 checks (1 hosts, 5 tasks, live-oracle 540.6x (26.0ms vs 14055ms)) |
| `22_ansible_facts_gathering` | facts | PASS | 21/21 | 25.22 | 17621 | 698.6x | 21/21 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 698.6x (25.2ms vs 17621ms)) |
| `23_module_blockinfile_idempotent` | modules | PASS | 25/25 | 17.13 | 6619 | 386.4x | 25/25 checks (1 hosts, check+diff clean, 2 tasks, idempotent (run2=0), live-oracle 386.4x (17.1ms vs 6619ms)) |
| `24_module_replace_check_diff` | modules | PASS | 23/23 | 12.21 | 6577 | 538.9x | 23/23 checks (1 hosts, check+diff clean, 1 tasks, idempotent (run2=0), live-oracle 538.9x (12.2ms vs 6577ms)) |
| `25_module_ini_file_idempotent` | modules | PASS | 23/23 | 15.22 | 8420 | 553.3x | 23/23 checks (1 hosts, check+diff clean, 3 tasks, idempotent (run2=0), live-oracle 553.3x (15.2ms vs 8420ms)) |
| `26_module_tempfile_and_cleanup` | modules | PASS | 8/8 | 8.84 | 11560 | 1308.3x | 8/8 checks (1 hosts, 5 tasks, live-oracle 1308.3x (8.8ms vs 11560ms)) |
| `27_meta_flush_handlers_multi_phase` | handlers | PASS | 20/20 | 19.95 | 13213 | 662.4x | 20/20 checks (1 hosts, 3 tasks, 1 handlers, idempotent (run2=0), live-oracle 662.4x (19.9ms vs 13213ms)) |
| `28_module_uri_mock_http` | modules | PASS | 16/16 | 40.57 | 11293 | 278.4x | 16/16 checks (1 hosts, 4 tasks, idempotent (run2=0), live-oracle 278.4x (40.6ms vs 11293ms)) |
| `29_inventory_json_complex_diff` | inventory | PASS | 38/38 | 129.13 | 1914 | 14.8x | 38/38 checks (6 hosts) |
| `30_fleet_500_hosts_50_tasks_scale` | scale | PASS | 507/507 | 7052.85 | 1042768 | 147.9x | 507/507 checks (500 hosts, 25000 tasks, live-oracle 147.9x (7052.9ms vs 1042768ms)) |
| `31_lookup_env_file_template` | templates | PASS | 16/16 | 19.30 | 4057 | 210.3x | 16/16 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 210.3x (19.3ms vs 4057ms)) |
| `32_delegate_to_and_run_once` | playbook | PASS | 33/33 | 14.50 | 11481 | 791.9x | 33/33 checks (3 hosts, 8 tasks, idempotent (run2=0), live-oracle 791.9x (14.5ms vs 11481ms)) |
| `33_until_retries_polling` | playbook | PASS | 11/11 | 48.21 | 14685 | 304.6x | 11/11 checks (1 hosts, 3 tasks, live-oracle 304.6x (48.2ms vs 14685ms)) |
| `34_loop_control_and_ansible_loop` | playbook | PASS | 22/22 | 4.82 | 15506 | 3219.9x | 22/22 checks (1 hosts, 2 tasks, idempotent (run2=0), live-oracle 3219.9x (4.8ms vs 15506ms)) |
| `35_vars_files_and_encrypted_vault_vars` | vault | PASS | 16/16 | 184.29 | 8673 | 47.1x | 16/16 checks (1 hosts, 2 tasks, idempotent (run2=0), live-oracle 47.1x (184.3ms vs 8673ms)) |
| `36_import_playbook_multi_play` | includes | PASS | 29/29 | 14.14 | 12775 | 903.4x | 29/29 checks (2 hosts, 4 tasks, idempotent (run2=0), live-oracle 903.4x (14.1ms vs 12775ms)) |
| `37_changed_and_failed_when_expressions` | playbook | PASS | 18/18 | 27.58 | 9314 | 337.7x | 18/18 checks (1 hosts, 6 tasks, live-oracle 337.7x (27.6ms vs 9314ms)) |
| `38_module_shell_vs_command` | modules | PASS | 15/15 | 35.41 | 6072 | 171.5x | 15/15 checks (1 hosts, 5 tasks, idempotent (run2=0), live-oracle 171.5x (35.4ms vs 6072ms)) |
| `39_module_find_and_register` | modules | PASS | 16/16 | 6.39 | 8597 | 1344.5x | 16/16 checks (1 hosts, 5 tasks, idempotent (run2=0), live-oracle 1344.5x (6.4ms vs 8597ms)) |
| `40_module_slurp_and_b64decode` | modules | PASS | 16/16 | 4.49 | 5671 | 1263.9x | 16/16 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 1263.9x (4.5ms vs 5671ms)) |
| `41_module_fetch_and_unarchive` | modules | PASS | 19/19 | 11.66 | 9135 | 783.3x | 19/19 checks (1 hosts, 4 tasks, idempotent (run2=0), live-oracle 783.3x (11.7ms vs 9135ms)) |
| `42_module_get_url_checksum_idempotent` | modules | PASS | 18/18 | 21.92 | 3527 | 160.9x | 18/18 checks (1 hosts, 4 tasks, idempotent (run2=0), live-oracle 160.9x (21.9ms vs 3527ms)) |
| `43_nested_role_dependencies_meta` | roles | PASS | 16/16 | 5.08 | 3961 | 780.1x | 16/16 checks (1 hosts, 5 tasks, idempotent (run2=0), live-oracle 780.1x (5.1ms vs 3961ms)) |
| `44_live_ssh_container_multi_task` | ssh | PASS | 12/12 | 2594.39 | 50854 | 19.6x | 12/12 checks (LIVE Docker OpenSSH parity, 12 tasks, idempotent (run2=0), live-oracle 19.6x (2594.4ms vs 50854ms)) |
| `45_stress_1000_hosts_template_fleet` | scale | PASS | 1007/1007 | 6718.72 | 637695 | 94.9x | 1007/1007 checks (1000 hosts, 10000 tasks, live-oracle 94.9x (6718.7ms vs 637695ms)) |
| `46_no_log_vault_secret_redaction` | vault | PASS | 35/35 | 126.83 | 6296 | 49.6x | 35/35 checks (1 hosts, check+diff clean, 5 tasks, idempotent (run2=0), live-oracle 49.6x (126.8ms vs 6296ms)) |
| `47_variable_precedence_set_fact_and_extra_vars` | precedence | PASS | 16/16 | 4.99 | 3725 | 746.6x | 16/16 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 746.6x (5.0ms vs 3725ms)) |
| `48_when_truthiness_and_defined_semantics` | playbook | PASS | 33/33 | 5.90 | 7404 | 1254.7x | 33/33 checks (1 hosts, 17 tasks, idempotent (run2=0), live-oracle 1254.7x (5.9ms vs 7404ms)) |
| `49_lineinfile_blockinfile_adversarial_edges` | modules | PASS | 37/37 | 540.05 | 12872 | 23.8x | 37/37 checks (1 hosts, check+diff clean, 9 tasks, idempotent (run2=0), live-oracle 23.8x (540.1ms vs 12872ms)) |
| `50_copy_template_symlinks_binary_modes` | modules | PASS | 52/52 | 10.36 | 22056 | 2128.3x | 52/52 checks (1 hosts, check+diff clean, 7 tasks, idempotent (run2=0), live-oracle 2128.3x (10.4ms vs 22056ms)) |
| `51_block_rescue_always_include_and_any_errors_fatal` | playbook | PASS | 36/36 | 17.17 | 15868 | 924.1x | 36/36 checks (2 hosts, 10 tasks, live-oracle 924.1x (17.2ms vs 15868ms)) |
| `52_ssh_adversarial_quoting_and_filenames` | ssh | PASS | 12/12 | 3640.70 | 47023 | 12.9x | 12/12 checks (LIVE Docker OpenSSH parity, 9 tasks, idempotent (run2=0), live-oracle 12.9x (3640.7ms vs 47023ms)) |
| `53_module_replace_backup_and_scoping` | modules | PASS | 23/23 | 18.60 | 7474 | 401.7x | 23/23 checks (1 hosts, check+diff clean, 4 tasks, idempotent (run2=0), live-oracle 401.7x (18.6ms vs 7474ms)) |
| `54_module_unarchive_zip_and_creates` | modules | PASS | 20/20 | 11.52 | 12452 | 1080.5x | 20/20 checks (1 hosts, 4 tasks, idempotent (run2=0), live-oracle 1080.5x (11.5ms vs 12452ms)) |
| `55_module_unarchive_zip_slip_rejection` | security | PASS | 8/8 | 1.42 | - | - | 8/8 checks (1 hosts, 4 tasks) |
| `56_module_get_url_guards_and_force_skip` | modules | PASS | 21/21 | 16.84 | 7360 | 437.1x | 21/21 checks (1 hosts, 5 tasks, idempotent (run2=0), live-oracle 437.1x (16.8ms vs 7360ms)) |
| `57_module_uri_rest_methods_and_changed_when` | modules | PASS | 10/10 | 35.39 | 6385 | 180.4x | 10/10 checks (1 hosts, 6 tasks, live-oracle 180.4x (35.4ms vs 6385ms)) |
| `58_module_wait_for_port_file_regex` | modules | PASS | 16/16 | 1007.34 | 7414 | 7.4x | 16/16 checks (1 hosts, 7 tasks, idempotent (run2=0), live-oracle 7.4x (1007.3ms vs 7414ms)) |
| `59_module_cron_idempotent_lifecycle` | modules | PASS | 23/23 | 11.32 | 2299 | 203.1x | 23/23 checks (1 hosts, check+diff clean, 3 tasks, idempotent (run2=0), live-oracle 203.1x (11.3ms vs 2299ms)) |
| `60_jinja2_complete_filter_pipeline` | templates | PASS | 30/30 | 7.42 | 3434 | 462.9x | 30/30 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 462.9x (7.4ms vs 3434ms)) |
| `61_serial_rolling_batches_and_percentages` | playbook | PASS | 36/36 | 5.59 | 8714 | 1557.9x | 36/36 checks (4 hosts, 7 tasks, 4 handlers, idempotent (run2=0), live-oracle 1557.9x (5.6ms vs 8714ms)) |
| `62_serial_max_fail_percentage_abort` | playbook | PASS | 18/18 | 3.18 | 888 | 279.1x | 18/18 checks (4 hosts, 2 tasks, live-oracle 279.1x (3.2ms vs 888ms)) |
| `63_serial_max_fail_percentage_within_limit` | playbook | PASS | 31/31 | 6.07 | 4115 | 677.8x | 31/31 checks (4 hosts, 7 tasks, live-oracle 677.8x (6.1ms vs 4115ms)) |
| `64_delegate_to_run_once_advanced` | playbook | PASS | 23/23 | 3.92 | 2580 | 658.5x | 23/23 checks (4 hosts, 5 tasks, idempotent (run2=0), live-oracle 658.5x (3.9ms vs 2580ms)) |
| `65_cli_limit_tags_skip_tags_start_at_task` | playbook | PASS | 22/22 | 7.27 | 2923 | 402.3x | 22/22 checks (3 hosts, 2 tasks, idempotent (run2=0), live-oracle 402.3x (7.3ms vs 2923ms)) |
| `66_ssh_become_and_production_modules_live` | ssh | PASS | 12/12 | 3750.75 | 38354 | 10.2x | 12/12 checks (LIVE Docker OpenSSH parity, 12 tasks, idempotent (run2=0), live-oracle 10.2x (3750.7ms vs 38354ms)) |
| `67_module_assemble_fragments_and_delimiter` | modules | PASS | 30/30 | 4.68 | 3388 | 723.9x | 30/30 checks (1 hosts, check+diff clean, 3 tasks, idempotent (run2=0), live-oracle 723.9x (4.7ms vs 3388ms)) |
| `68_module_find_recursive_contains_size` | modules | PASS | 16/16 | 5.40 | 3550 | 657.3x | 16/16 checks (1 hosts, 5 tasks, idempotent (run2=0), live-oracle 657.3x (5.4ms vs 3550ms)) |
| `69_module_slurp_and_binary_base64` | modules | PASS | 12/12 | 2.80 | 3575 | 1277.2x | 12/12 checks (1 hosts, 5 tasks, live-oracle 1277.2x (2.8ms vs 3575ms)) |
| `70_module_tempfile_file_and_dir_modes` | modules | PASS | 11/11 | 4.78 | 5955 | 1245.5x | 11/11 checks (1 hosts, 8 tasks, live-oracle 1245.5x (4.8ms vs 5955ms)) |
| `71_module_fetch_flat_and_nested_local` | modules | PASS | 16/16 | 5.08 | 3892 | 766.8x | 16/16 checks (1 hosts, 5 tasks, idempotent (run2=0), live-oracle 766.8x (5.1ms vs 3892ms)) |
| `72_meta_end_host_end_play_noop_flush` | playbook | PASS | 23/23 | 3.67 | 3920 | 1067.9x | 23/23 checks (1 hosts, 2 tasks, 1 handlers, idempotent (run2=0), live-oracle 1067.9x (3.7ms vs 3920ms)) |
| `73_inventory_cli_list_graph_host_static` | inventory | PASS | 37/37 | 2.86 | 644 | 225.1x | 37/37 checks (3 hosts) |
| `74_inventory_dynamic_executable_script` | inventory | PASS | 59/59 | 38.58 | 2302 | 59.7x | 59/59 checks (3 hosts, 2 tasks, idempotent (run2=0), live-oracle 59.7x (38.6ms vs 2302ms)) |
| `75_vault_multi_id_and_rekey_live_interop` | vault | PASS | 24/24 | 304.56 | 6076 | 20.0x | 24/24 checks (1 hosts, vault-id + rekey cross-interop OK) |
| `76_vault_inline_group_host_vars_multi_id` | vault | PASS | 54/54 | 95.64 | 2642 | 27.6x | 54/54 checks (1 hosts, check+diff clean, 2 tasks, idempotent (run2=0), live-oracle 27.6x (95.6ms vs 2642ms)) |
| `77_lint_playbook_static_analysis_rules` | lint | PASS | 24/24 | 7.81 | - | - | 24/24 checks (1 hosts, 3 lint checks) |
| `78_ssh_live_fetch_slurp_find_tempfile` | ssh | PASS | 13/13 | 3782.62 | 40871 | 10.8x | 13/13 checks (LIVE Docker OpenSSH parity, 12 tasks, idempotent (run2=0), live-oracle 10.8x (3782.6ms vs 40871ms)) |
| `79_ssh_live_assemble_remote_and_controller` | ssh | PASS | 12/12 | 5101.85 | 25232 | 4.9x | 12/12 checks (LIVE Docker OpenSSH parity, 8 tasks, idempotent (run2=0), live-oracle 4.9x (5101.8ms vs 25232ms)) |
| `80_module_assemble_vault_decrypt_and_backup` | modules | PASS | 26/26 | 24.26 | 1735 | 71.5x | 26/26 checks (1 hosts, check+diff clean, 2 tasks, live-oracle 71.5x (24.3ms vs 1735ms)) |
| `81_meta_end_host_multi_host_selective` | playbook | PASS | 41/41 | 17.70 | 4684 | 264.6x | 41/41 checks (3 hosts, 5 tasks, 2 handlers, idempotent (run2=0), live-oracle 264.6x (17.7ms vs 4684ms)) |
| `82_cli_playbook_multi_vault_id_end_to_end` | vault | PASS | 31/31 | 68.13 | 5499 | 80.7x | 31/31 checks (1 hosts, 5 tasks, idempotent (run2=0), live-oracle 80.7x (68.1ms vs 5499ms)) |
| `83_adhoc_host_patterns_and_ping_live` | adhoc | PASS | 46/46 | 31.11 | 11493 | 369.4x | 46/46 checks (4 hosts, 5 adhoc checks, live-oracle 369.4x (31.1ms vs 11493ms)) |
| `84_adhoc_command_shell_raw_live` | adhoc | PASS | 43/43 | 46.24 | 7192 | 155.5x | 43/43 checks (3 hosts, 4 adhoc checks, live-oracle 155.5x (46.2ms vs 7192ms)) |
| `85_adhoc_copy_file_stat_check_diff_live` | adhoc | PASS | 37/37 | 44.76 | 17040 | 380.7x | 37/37 checks (1 hosts, 5 adhoc checks, live-oracle 380.7x (44.8ms vs 17040ms)) |
| `86_adhoc_setup_filter_and_local_facts_live` | adhoc | PASS | 36/36 | 41.93 | 23355 | 557.0x | 36/36 checks (1 hosts, 4 adhoc checks, live-oracle 557.0x (41.9ms vs 23355ms)) |
| `87_setup_facts_core_keys_and_filter_live` | facts | PASS | 23/23 | 17.46 | 14211 | 813.7x | 23/23 checks (1 hosts, 4 tasks, idempotent (run2=0), live-oracle 813.7x (17.5ms vs 14211ms)) |
| `88_setup_custom_local_facts_json_ini_live` | facts | PASS | 16/16 | 15.73 | 9590 | 609.8x | 16/16 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 609.8x (15.7ms vs 9590ms)) |
| `89_setup_filtered_merge_preserves_facts_live` | facts | PASS | 16/16 | 18.23 | 12315 | 675.6x | 16/16 checks (1 hosts, 6 tasks, idempotent (run2=0), live-oracle 675.6x (18.2ms vs 12315ms)) |
| `90_module_raw_local_and_check_mode_live` | modules | PASS | 16/16 | 20.96 | 2516 | 120.1x | 16/16 checks (1 hosts, 5 tasks, idempotent (run2=0), live-oracle 120.1x (21.0ms vs 2516ms)) |
| `91_module_assert_list_quiet_fail_rescue_live` | modules | PASS | 17/17 | 4.30 | 3710 | 862.3x | 17/17 checks (1 hosts, 4 tasks, idempotent (run2=0), live-oracle 862.3x (4.3ms vs 3710ms)) |
| `92_module_ini_file_advanced_backup_sectionless` | modules | PASS | 26/26 | 15.46 | 3932 | 254.4x | 26/26 checks (1 hosts, check+diff clean, 5 tasks, idempotent (run2=0), live-oracle 254.4x (15.5ms vs 3932ms)) |
| `93_module_patch_unified_diff_strip_idempotent` | modules | PASS | 12/12 | 0.79 | - | - | 12/12 checks (1 hosts, check+diff clean, 2 tasks, idempotent (run2=0)) |
| `94_module_patch_remote_src_reverse_and_errors` | modules | PASS | 6/6 | 1.24 | - | - | 6/6 checks (1 hosts, 5 tasks) |
| `95_role_meta_diamond_and_allow_duplicates_live` | roles | PASS | 16/16 | 5.01 | 3994 | 797.2x | 16/16 checks (1 hosts, 8 tasks, idempotent (run2=0), live-oracle 797.2x (5.0ms vs 3994ms)) |
| `96_role_meta_parameterized_dedup_and_handlers_live` | roles | PASS | 22/22 | 6.08 | 4458 | 733.2x | 22/22 checks (1 hosts, 3 tasks, 2 handlers, idempotent (run2=0), live-oracle 733.2x (6.1ms vs 4458ms)) |
| `97_role_meta_circular_dependency_rejected_live` | roles | PASS | 4/4 | 2.86 | 1274 | 445.0x | 4/4 checks (1 hosts, rejected playbook error cleanly, live-oracle 445.0x (2.9ms vs 1274ms)) |
| `98_galaxy_requirements_and_dag_check` | roles | PASS | 15/15 | 8.81 | - | - | 15/15 checks (1 hosts, 3 galaxy checks) |
| `99_ssh_live_setup_facts_and_ansible_local` | ssh | PASS | 8/8 | 3165.43 | 21779 | 6.9x | 8/8 checks (LIVE Docker OpenSSH parity, 7 tasks, idempotent (run2=0), live-oracle 6.9x (3165.4ms vs 21779ms)) |
| `100_ssh_live_raw_ping_and_assert_suite` | ssh | PASS | 8/8 | 2942.15 | 27960 | 9.5x | 8/8 checks (LIVE Docker OpenSSH parity, 6 tasks, idempotent (run2=0), live-oracle 9.5x (2942.1ms vs 27960ms)) |
| `101_module_ping_and_assert_conditionals_live` | modules | PASS | 17/17 | 3.41 | 4244 | 1242.9x | 17/17 checks (1 hosts, 6 tasks, idempotent (run2=0), live-oracle 1242.9x (3.4ms vs 4244ms)) |
| `102_multi_play_fullstack_roles_facts_raw_assert_live` | playbook | PASS | 24/24 | 39.11 | 18761 | 479.7x | 24/24 checks (3 hosts, 16 tasks, 2 handlers, idempotent (run2=0), live-oracle 479.7x (39.1ms vs 18761ms)) |
| `103_adhoc_forks_and_limit_complex_patterns_live` | adhoc | PASS | 20/20 | 12.01 | 4879 | 406.2x | 20/20 checks (6 hosts, 2 adhoc checks, live-oracle 406.2x (12.0ms vs 4879ms)) |
| `104_setup_facts_multi_host_hostvars_template_live` | facts | PASS | 21/21 | 14.67 | 8190 | 558.3x | 21/21 checks (2 hosts, 5 tasks, idempotent (run2=0), live-oracle 558.3x (14.7ms vs 8190ms)) |
| `105_role_meta_conditional_and_tagged_deps_live` | roles | PASS | 17/17 | 5.60 | 3028 | 540.5x | 17/17 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 540.5x (5.6ms vs 3028ms)) |
| `106_block_rescue_assert_and_raw_recovery_live` | playbook | PASS | 17/17 | 11.59 | 3157 | 272.4x | 17/17 checks (1 hosts, 6 tasks, idempotent (run2=0), live-oracle 272.4x (11.6ms vs 3157ms)) |
| `107_serial_rolling_roles_and_facts_live` | playbook | PASS | 43/43 | 41.34 | 18180 | 439.8x | 43/43 checks (4 hosts, 12 tasks, 4 handlers, idempotent (run2=0), live-oracle 439.8x (41.3ms vs 18180ms)) |
| `108_ssh_live_fullstack_facts_roles_raw_assemble` | ssh | PASS | 9/9 | 4042.38 | 60684 | 15.0x | 9/9 checks (LIVE Docker OpenSSH parity, 12 tasks, idempotent (run2=0), live-oracle 15.0x (4042.4ms vs 60684ms)) |
| `109_raw_ping_assert_check_mode_live` | modules | PASS | 9/9 | 4.06 | 1768 | 435.3x | 9/9 checks (1 hosts, 3 tasks, live-oracle 435.3x (4.1ms vs 1768ms)) |
| `110_loop_with_items_flatten_vs_with_list_live` | playbook | PASS | 15/15 | 6.39 | 2641 | 413.0x | 15/15 checks (1 hosts, 5 tasks, idempotent (run2=0), live-oracle 413.0x (6.4ms vs 2641ms)) |
| `111_loop_with_dict_key_value_live` | playbook | PASS | 18/18 | 4.47 | 4484 | 1002.2x | 18/18 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 1002.2x (4.5ms vs 4484ms)) |
| `112_loop_with_indexed_items_live` | playbook | PASS | 21/21 | 4.95 | 5807 | 1173.7x | 21/21 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 1173.7x (4.9ms vs 5807ms)) |
| `113_loop_with_together_unbalanced_live` | playbook | PASS | 19/19 | 4.95 | 4848 | 979.9x | 19/19 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 979.9x (4.9ms vs 4848ms)) |
| `114_loop_with_subelements_nested_skip_missing_live` | playbook | PASS | 19/19 | 4.83 | 4331 | 896.9x | 19/19 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 896.9x (4.8ms vs 4331ms)) |
| `115_loop_with_fileglob_controller_files_live` | playbook | PASS | 19/19 | 4.05 | 3613 | 892.6x | 19/19 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 892.6x (4.0ms vs 3613ms)) |
| `116_loop_with_sequence_kv_and_shortcuts_live` | playbook | PASS | 19/19 | 10.07 | 4465 | 443.2x | 19/19 checks (1 hosts, 6 tasks, idempotent (run2=0), live-oracle 443.2x (10.1ms vs 4465ms)) |
| `117_loop_with_all_combined_and_loop_control_live` | playbook | PASS | 25/25 | 7.76 | 8474 | 1092.5x | 25/25 checks (1 hosts, 5 tasks, idempotent (run2=0), live-oracle 1092.5x (7.8ms vs 8474ms)) |
| `118_module_authorized_key_present_absent_options_live` | modules | PASS | 24/24 | 11.27 | 3398 | 301.5x | 24/24 checks (1 hosts, check+diff clean, 2 tasks, idempotent (run2=0), live-oracle 301.5x (11.3ms vs 3398ms)) |
| `119_module_authorized_key_exclusive_multi_key_live` | modules | PASS | 25/25 | 4.44 | 2571 | 579.5x | 25/25 checks (1 hosts, check+diff clean, 1 tasks, idempotent (run2=0), live-oracle 579.5x (4.4ms vs 2571ms)) |
| `120_module_known_hosts_present_absent_multitype_live` | modules | PASS | 25/25 | 12.02 | 4213 | 350.4x | 25/25 checks (1 hosts, check+diff clean, 4 tasks, idempotent (run2=0), live-oracle 350.4x (12.0ms vs 4213ms)) |
| `121_module_known_hosts_hash_host_and_errors_live` | modules | PASS | 11/11 | 9.59 | 5828 | 607.4x | 11/11 checks (1 hosts, 8 tasks, live-oracle 607.4x (9.6ms vs 5828ms)) |
| `122_module_sysctl_present_absent_dedup_live` | modules | PASS | 15/15 | 4.16 | 3611 | 868.0x | 15/15 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 868.0x (4.2ms vs 3611ms)) |
| `123_module_sysctl_multi_params_with_dict_live` | modules | PASS | 15/15 | 33.37 | 3246 | 97.3x | 15/15 checks (1 hosts, 1 tasks, idempotent (run2=0), live-oracle 97.3x (33.4ms vs 3246ms)) |
| `124_plan_static_multi_play_roles_tags_live` | plan | PASS | 29/29 | 5.56 | 3732 | 671.0x | 29/29 checks (3 hosts, 6 tasks, plan OK, idempotent (run2=0), live-oracle 671.0x (5.6ms vs 3732ms)) |
| `125_junit_xml_ok_changed_skipped_rescue_live` | junit | PASS | 28/28 | 6.09 | 3511 | 576.2x | 28/28 checks (2 hosts, 8 tasks, 2 handlers, junit-xml OK, live-oracle 576.2x (6.1ms vs 3511ms)) |
| `126_junit_xml_no_log_secret_redaction_live` | junit | PASS | 23/23 | 7.40 | 4965 | 671.2x | 23/23 checks (1 hosts, 3 tasks, junit-xml OK, idempotent (run2=0), live-oracle 671.2x (7.4ms vs 4965ms)) |
| `127_ssh_live_controlmaster_multitask_with_loops` | ssh | PASS | 8/8 | 4841.94 | 45275 | 9.4x | 8/8 checks (LIVE Docker OpenSSH parity, 7 tasks, idempotent (run2=0), live-oracle 9.4x (4841.9ms vs 45275ms)) |
| `128_ssh_live_authorized_key_and_known_hosts` | ssh | PASS | 8/8 | 2686.59 | 25444 | 9.5x | 8/8 checks (LIVE Docker OpenSSH parity, 6 tasks, idempotent (run2=0), live-oracle 9.5x (2686.6ms vs 25444ms)) |
| `129_ssh_live_sysctl_and_hardening_stack` | ssh | PASS | 8/8 | 2335.00 | 27854 | 11.9x | 8/8 checks (LIVE Docker OpenSSH parity, 7 tasks, idempotent (run2=0), live-oracle 11.9x (2335.0ms vs 27854ms)) |
| `130_loop_with_sequence_hex_octal_negative_live` | playbook | PASS | 16/16 | 10.62 | 2739 | 257.8x | 16/16 checks (1 hosts, 6 tasks, idempotent (run2=0), live-oracle 257.8x (10.6ms vs 2739ms)) |
| `131_loop_with_subelements_dict_source_and_error_live` | playbook | PASS | 19/19 | 8.96 | 5883 | 656.7x | 19/19 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 656.7x (9.0ms vs 5883ms)) |
| `132_fullstack_with_loops_system_modules_plan_junit_live` | playbook | PASS | 45/45 | 29.00 | 10049 | 346.5x | 45/45 checks (2 hosts, check+diff clean, 8 tasks, plan OK, junit-xml OK, idempotent (run2=0), live-oracle 346.5x (29.0ms vs 10049ms)) |
| `133_config_ansible_cfg_defaults_and_ssh_live` | config | PASS | 21/21 | 0.07 | 1862 | 26856.2x | 21/21 checks (1 hosts, ansible.cfg OK) |
| `134_config_env_overrides_precedence_live` | config | PASS | 13/13 | 0.06 | 1466 | 25176.9x | 13/13 checks (1 hosts, ansible.cfg OK) |
| `135_config_roles_path_and_gathering_explicit_live` | config | PASS | 15/15 | 7.24 | 3036 | 419.4x | 15/15 checks (1 hosts, ansible.cfg OK, 2 tasks, idempotent (run2=0), live-oracle 419.4x (7.2ms vs 3036ms)) |
| `136_config_gathering_implicit_and_fact_path_live` | config | PASS | 16/16 | 9.42 | 5966 | 633.6x | 16/16 checks (1 hosts, ansible.cfg OK, 3 tasks, idempotent (run2=0), live-oracle 633.6x (9.4ms vs 5966ms)) |
| `137_config_vault_password_file_and_callback_live` | config | PASS | 14/14 | 0.05 | 1416 | 27600.2x | 14/14 checks (1 hosts, ansible.cfg OK) |
| `138_module_git_clone_branch_and_idempotent_live` | modules | PASS | 23/23 | 35.24 | 2809 | 79.7x | 23/23 checks (1 hosts, check+diff clean, 2 tasks, idempotent (run2=0), live-oracle 79.7x (35.2ms vs 2809ms)) |
| `139_module_git_checkout_tag_and_branch_switch_live` | modules | PASS | 16/16 | 145.43 | 3352 | 23.0x | 16/16 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 23.0x (145.4ms vs 3352ms)) |
| `140_module_git_exact_commit_sha_and_depth_live` | modules | PASS | 14/14 | 120.38 | 4146 | 34.4x | 14/14 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 34.4x (120.4ms vs 4146ms)) |
| `141_module_git_update_false_and_force_reset_live` | modules | PASS | 10/10 | 230.89 | 8009 | 34.7x | 10/10 checks (1 hosts, 8 tasks, live-oracle 34.7x (230.9ms vs 8009ms)) |
| `142_module_git_check_diff_and_clone_false_live` | modules | PASS | 18/18 | 96.10 | 3170 | 33.0x | 18/18 checks (1 hosts, check+diff clean, 3 tasks, live-oracle 33.0x (96.1ms vs 3170ms)) |
| `143_ssh_live_git_clone_tag_and_wait_for_connection` | ssh | PASS | 8/8 | 2155.71 | 16821 | 7.8x | 8/8 checks (LIVE Docker OpenSSH parity, 6 tasks, idempotent (run2=0), live-oracle 7.8x (2155.7ms vs 16821ms)) |
| `144_module_wait_for_connection_local_live` | modules | PASS | 13/13 | 4.32 | 2465 | 570.7x | 13/13 checks (1 hosts, 2 tasks, idempotent (run2=0), live-oracle 570.7x (4.3ms vs 2465ms)) |
| `145_module_copy_validate_pass_and_reject_live` | modules | PASS | 11/11 | 13.47 | 5257 | 390.4x | 11/11 checks (1 hosts, 3 tasks, live-oracle 390.4x (13.5ms vs 5257ms)) |
| `146_module_template_validate_json_and_sh_live` | modules | PASS | 11/11 | 203.03 | 5307 | 26.1x | 11/11 checks (1 hosts, 3 tasks, live-oracle 26.1x (203.0ms vs 5307ms)) |
| `147_module_copy_template_backup_and_validate_live` | modules | PASS | 25/25 | 124.96 | 11494 | 92.0x | 25/25 checks (1 hosts, check+diff clean, 2 tasks, idempotent (run2=0), live-oracle 92.0x (125.0ms vs 11494ms)) |
| `148_module_archive_tar_gz_idempotent_live` | modules | PASS | 16/16 | 14.36 | 6275 | 437.1x | 16/16 checks (1 hosts, 4 tasks, idempotent (run2=0), live-oracle 437.1x (14.4ms vs 6275ms)) |
| `149_module_archive_zip_and_exclude_live` | modules | PASS | 16/16 | 13.98 | 7603 | 543.8x | 16/16 checks (1 hosts, 4 tasks, idempotent (run2=0), live-oracle 543.8x (14.0ms vs 7603ms)) |
| `150_module_archive_multi_path_glob_and_tar_live` | modules | PASS | 16/16 | 7.14 | 9526 | 1334.6x | 16/16 checks (1 hosts, 4 tasks, idempotent (run2=0), live-oracle 1334.6x (7.1ms vs 9526ms)) |
| `151_module_file_hardlink_and_force_replace_live` | modules | PASS | 15/15 | 12.24 | 5914 | 483.2x | 15/15 checks (1 hosts, 4 tasks, idempotent (run2=0), live-oracle 483.2x (12.2ms vs 5914ms)) |
| `152_module_file_recurse_directory_modes_live` | modules | PASS | 17/17 | 3.34 | 2659 | 796.4x | 17/17 checks (1 hosts, 1 tasks, idempotent (run2=0), live-oracle 796.4x (3.3ms vs 2659ms)) |
| `153_module_systemd_service_unit_dropin_enable_mask` | modules | PASS | 15/15 | 0.94 | - | - | 15/15 checks (1 hosts, check+diff clean, 3 tasks, idempotent (run2=0)) |
| `154_ssh_live_copy_validate_file_hard_and_recurse` | ssh | PASS | 8/8 | 3603.48 | 28842 | 8.0x | 8/8 checks (LIVE Docker OpenSSH parity, 7 tasks, idempotent (run2=0), live-oracle 8.0x (3603.5ms vs 28842ms)) |
| `155_jinja2_filter_subelements_nested_skip_missing_live` | templates | PASS | 14/14 | 6.73 | 2837 | 421.4x | 14/14 checks (1 hosts, 1 tasks, idempotent (run2=0), live-oracle 421.4x (6.7ms vs 2837ms)) |
| `156_jinja2_filter_product_zip_zip_longest_live` | templates | PASS | 14/14 | 4.70 | 3189 | 677.8x | 14/14 checks (1 hosts, 1 tasks, idempotent (run2=0), live-oracle 677.8x (4.7ms vs 3189ms)) |
| `157_jinja2_filter_path_splitext_expanduser_relpath_realpath_live` | templates | PASS | 14/14 | 11.89 | 3147 | 264.8x | 14/14 checks (1 hosts, 1 tasks, idempotent (run2=0), live-oracle 264.8x (11.9ms vs 3147ms)) |
| `158_jinja2_filter_urlsplit_components_and_ipv6_live` | templates | PASS | 14/14 | 10.09 | 3045 | 301.8x | 14/14 checks (1 hosts, 1 tasks, idempotent (run2=0), live-oracle 301.8x (10.1ms vs 3045ms)) |
| `159_jinja2_filter_human_to_bytes_units_and_bits_live` | templates | PASS | 14/14 | 3.65 | 2817 | 771.2x | 14/14 checks (1 hosts, 1 tasks, idempotent (run2=0), live-oracle 771.2x (3.7ms vs 2817ms)) |
| `160_jinja2_test_version_loose_and_operators_live` | templates | PASS | 14/14 | 10.10 | 3523 | 348.8x | 14/14 checks (1 hosts, 2 tasks, idempotent (run2=0), live-oracle 348.8x (10.1ms vs 3523ms)) |
| `161_jinja2_test_version_semver_strict_pep440_live` | templates | PASS | 14/14 | 8.54 | 3566 | 417.6x | 14/14 checks (1 hosts, 2 tasks, idempotent (run2=0), live-oracle 417.6x (8.5ms vs 3566ms)) |
| `162_jinja2_filter_json_query_dotpath_wildcards_filters_live` | templates | PASS | 14/14 | 7.84 | 2889 | 368.3x | 14/14 checks (1 hosts, 1 tasks, idempotent (run2=0), live-oracle 368.3x (7.8ms vs 2889ms)) |
| `163_playbook_end_to_end_git_validate_version_gate_live` | playbook | PASS | 17/17 | 87.32 | 7973 | 91.3x | 17/17 checks (1 hosts, 4 tasks, idempotent (run2=0), live-oracle 91.3x (87.3ms vs 7973ms)) |
| `164_ssh_live_full_pass8_production_deploy_stack` | ssh | PASS | 8/8 | 3602.22 | 29139 | 8.1x | 8/8 checks (LIVE Docker OpenSSH parity, 6 tasks, idempotent (run2=0), live-oracle 8.1x (3602.2ms vs 29139ms)) |
| `165_module_cron_file_schedule_and_special_times_live` | modules | PASS | 23/23 | 11.21 | 8936 | 797.4x | 23/23 checks (1 hosts, check+diff clean, 2 tasks, idempotent (run2=0), live-oracle 797.4x (11.2ms vs 8936ms)) |
| `166_module_cron_env_vars_insertafter_insertbefore_live` | modules | PASS | 10/10 | 7.78 | 8587 | 1103.9x | 10/10 checks (1 hosts, 7 tasks, live-oracle 1103.9x (7.8ms vs 8587ms)) |
| `167_module_cron_disabled_toggle_and_marker_adoption_live` | modules | PASS | 22/22 | 11.94 | 4398 | 368.2x | 22/22 checks (1 hosts, check+diff clean, 3 tasks, idempotent (run2=0), live-oracle 368.2x (11.9ms vs 4398ms)) |
| `168_module_cron_absent_deletes_empty_file_live` | modules | PASS | 9/9 | 5.82 | 3706 | 637.1x | 9/9 checks (1 hosts, 3 tasks, live-oracle 637.1x (5.8ms vs 3706ms)) |
| `169_module_cron_validation_errors_live` | modules | PASS | 14/14 | 2.62 | 5646 | 2154.1x | 14/14 checks (1 hosts, 4 tasks, idempotent (run2=0), live-oracle 2154.1x (2.6ms vs 5646ms)) |
| `170_module_cron_mixed_envs_and_jobs_check_diff_live` | modules | PASS | 23/23 | 5.47 | 4741 | 866.1x | 23/23 checks (1 hosts, check+diff clean, 4 tasks, idempotent (run2=0), live-oracle 866.1x (5.5ms vs 4741ms)) |
| `171_ssh_live_cron_file_etc_crond_and_user_crontab` | ssh | PASS | 8/8 | 2382.11 | 23997 | 10.1x | 8/8 checks (LIVE Docker OpenSSH parity, 8 tasks, idempotent (run2=0), live-oracle 10.1x (2382.1ms vs 23997ms)) |
| `172_module_cron_backup_and_return_lists_live` | modules | PASS | 13/13 | 11.25 | 5645 | 501.6x | 13/13 checks (1 hosts, 4 tasks, idempotent (run2=0), live-oracle 501.6x (11.3ms vs 5645ms)) |
| `173_module_unarchive_tar_gz_remote_and_controller_live` | modules | PASS | 16/16 | 4.46 | 4482 | 1004.1x | 16/16 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 1004.1x (4.5ms vs 4482ms)) |
| `174_module_unarchive_tar_bz2_and_exclude_live` | modules | PASS | 17/17 | 4.45 | 3142 | 706.8x | 17/17 checks (1 hosts, 1 tasks, idempotent (run2=0), live-oracle 706.8x (4.4ms vs 3142ms)) |
| `175_module_unarchive_tar_xz_and_creates_live` | modules | PASS | 16/16 | 3.65 | 3221 | 881.4x | 16/16 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 881.4x (3.7ms vs 3221ms)) |
| `176_module_unarchive_zip_exclude_and_mode_live` | modules | PASS | 18/18 | 4.54 | 2288 | 504.0x | 18/18 checks (1 hosts, 1 tasks, idempotent (run2=0), live-oracle 504.0x (4.5ms vs 2288ms)) |
| `177_module_unarchive_mode_override_idempotent_live` | modules | PASS | 17/17 | 4.00 | 2762 | 690.7x | 17/17 checks (1 hosts, 1 tasks, idempotent (run2=0), live-oracle 690.7x (4.0ms vs 2762ms)) |
| `178_module_unarchive_check_mode_no_mutation_live` | modules | PASS | 13/13 | 3.84 | 5898 | 1536.5x | 13/13 checks (1 hosts, 4 tasks, live-oracle 1536.5x (3.8ms vs 5898ms)) |
| `179_module_unarchive_all_four_formats_roundtrip_live` | modules | PASS | 18/18 | 3.67 | 5737 | 1562.5x | 18/18 checks (1 hosts, 4 tasks, idempotent (run2=0), live-oracle 1562.5x (3.7ms vs 5737ms)) |
| `180_ssh_live_unarchive_bz2_xz_zip_exclude_idempotent` | ssh | PASS | 8/8 | 1720.87 | 15059 | 8.8x | 8/8 checks (LIVE Docker OpenSSH parity, 4 tasks, idempotent (run2=0), live-oracle 8.8x (1720.9ms vs 15059ms)) |
| `181_module_synchronize_local_push_recursive_perms_live` | modules | PASS | 25/25 | 4.31 | 2217 | 514.8x | 25/25 checks (1 hosts, check+diff clean, 2 tasks, idempotent (run2=0), live-oracle 514.8x (4.3ms vs 2217ms)) |
| `182_module_synchronize_local_delete_stale_files_live` | modules | PASS | 26/26 | 3.91 | 2011 | 514.6x | 26/26 checks (1 hosts, check+diff clean, 2 tasks, idempotent (run2=0), live-oracle 514.6x (3.9ms vs 2011ms)) |
| `183_module_synchronize_trailing_slash_semantics_live` | modules | PASS | 15/15 | 4.76 | 1939 | 406.9x | 15/15 checks (1 hosts, 2 tasks, idempotent (run2=0), live-oracle 406.9x (4.8ms vs 1939ms)) |
| `184_module_synchronize_single_file_and_update_live` | modules | PASS | 23/23 | 5.68 | 2285 | 402.2x | 23/23 checks (1 hosts, check+diff clean, 2 tasks, idempotent (run2=0), live-oracle 402.2x (5.7ms vs 2285ms)) |
| `185_module_synchronize_rsync_opts_exclude_live` | modules | PASS | 17/17 | 6.61 | 1332 | 201.5x | 17/17 checks (1 hosts, 1 tasks, idempotent (run2=0), live-oracle 201.5x (6.6ms vs 1332ms)) |
| `186_module_synchronize_local_pull_mode_live` | modules | PASS | 16/16 | 4.00 | 1221 | 305.0x | 16/16 checks (1 hosts, 1 tasks, idempotent (run2=0), live-oracle 305.0x (4.0ms vs 1221ms)) |
| `187_ssh_live_synchronize_push_delete_perms_idempotent` | ssh | PASS | 8/8 | 985.97 | 6936 | 7.0x | 8/8 checks (LIVE Docker OpenSSH parity, 2 tasks, idempotent (run2=0), live-oracle 7.0x (986.0ms vs 6936ms)) |
| `188_ssh_live_synchronize_pull_mode_bidirectional` | ssh | PASS | 9/9 | 1029.92 | 11264 | 10.9x | 9/9 checks (LIVE Docker OpenSSH parity, 3 tasks, idempotent (run2=0), live-oracle 10.9x (1029.9ms vs 11264ms)) |
| `189_controlflow_nested_block_rescue_always_failed_vars_live` | control_flow | PASS | 13/13 | 4.43 | 5842 | 1317.3x | 13/13 checks (1 hosts, 5 tasks, live-oracle 1317.3x (4.4ms vs 5842ms)) |
| `190_controlflow_nested_block_inner_rescued_skips_outer_rescue_live` | control_flow | PASS | 14/14 | 5.00 | 6069 | 1212.7x | 14/14 checks (1 hosts, 5 tasks, live-oracle 1212.7x (5.0ms vs 6069ms)) |
| `191_controlflow_block_rescue_inside_role_and_include_tasks_live` | control_flow | PASS | 13/13 | 4.45 | 5985 | 1344.9x | 13/13 checks (1 hosts, 5 tasks, live-oracle 1344.9x (4.5ms vs 5985ms)) |
| `192_controlflow_block_rescue_fails_and_always_still_runs_live` | control_flow | PASS | 11/11 | 4.19 | 2504 | 597.1x | 11/11 checks (1 hosts, 3 tasks, live-oracle 597.1x (4.2ms vs 2504ms)) |
| `193_controlflow_any_errors_fatal_play_and_block_live` | control_flow | PASS | 20/20 | 7.37 | 989 | 134.1x | 20/20 checks (3 hosts, 3 tasks, live-oracle 134.1x (7.4ms vs 989ms)) |
| `194_controlflow_any_errors_fatal_rescued_does_not_abort_live` | control_flow | PASS | 19/19 | 6.23 | 4381 | 703.7x | 19/19 checks (2 hosts, 6 tasks, live-oracle 703.7x (6.2ms vs 4381ms)) |
| `195_controlflow_max_fail_percentage_threshold_boundary_live` | control_flow | PASS | 28/28 | 9.62 | 3216 | 334.2x | 28/28 checks (4 hosts, 10 tasks, live-oracle 334.2x (9.6ms vs 3216ms)) |
| `196_controlflow_run_once_delegate_to_and_delegate_facts_true_live` | control_flow | PASS | 24/24 | 4.51 | 3248 | 720.8x | 24/24 checks (3 hosts, 5 tasks, idempotent (run2=0), live-oracle 720.8x (4.5ms vs 3248ms)) |
| `197_controlflow_delegate_facts_setup_and_register_live` | control_flow | PASS | 14/14 | 3.54 | 3270 | 924.3x | 14/14 checks (2 hosts, 2 tasks, idempotent (run2=0), live-oracle 924.3x (3.5ms vs 3270ms)) |
| `198_controlflow_meta_flush_handlers_and_noop_live` | control_flow | PASS | 15/15 | 4.40 | 4876 | 1107.8x | 15/15 checks (1 hosts, 3 tasks, 1 handlers, idempotent (run2=0), live-oracle 1107.8x (4.4ms vs 4876ms)) |
| `199_controlflow_meta_end_host_inside_block_live` | control_flow | PASS | 16/16 | 3.90 | 3429 | 880.0x | 16/16 checks (2 hosts, 2 tasks, idempotent (run2=0), live-oracle 880.0x (3.9ms vs 3429ms)) |
| `200_controlflow_meta_end_play_and_clear_facts_live` | control_flow | PASS | 15/15 | 8.56 | 6501 | 759.3x | 15/15 checks (1 hosts, 4 tasks, idempotent (run2=0), live-oracle 759.3x (8.6ms vs 6501ms)) |
| `201_controlflow_changed_when_failed_when_loop_results_live` | control_flow | PASS | 9/9 | 9.38 | 4129 | 440.2x | 9/9 checks (1 hosts, 2 tasks, live-oracle 440.2x (9.4ms vs 4129ms)) |
| `202_controlflow_loop_failed_when_inside_block_rescue_live` | control_flow | PASS | 11/11 | 12.02 | 4261 | 354.6x | 11/11 checks (1 hosts, 3 tasks, live-oracle 354.6x (12.0ms vs 4261ms)) |
| `203_playbook_multi_role_web_app_config_local_live` | playbook | PASS | 22/22 | 6.63 | 8798 | 1326.2x | 22/22 checks (1 hosts, 7 tasks, 1 handlers, idempotent (run2=0), live-oracle 1326.2x (6.6ms vs 8798ms)) |
| `204_ssh_live_multi_role_web_app_config_deploy_stack` | ssh | PASS | 8/8 | 2208.68 | 22986 | 10.4x | 8/8 checks (LIVE Docker OpenSSH parity, 8 tasks, idempotent (run2=0), live-oracle 10.4x (2208.7ms vs 22986ms)) |
| `205_module_known_hosts_key_rotation_and_comments_live` | modules | PASS | 23/23 | 12.17 | 2848 | 234.1x | 23/23 checks (1 hosts, check+diff clean, 2 tasks, idempotent (run2=0), live-oracle 234.1x (12.2ms vs 2848ms)) |
| `206_module_known_hosts_specific_key_absent_and_cert_authority_live` | modules | PASS | 23/23 | 10.42 | 2613 | 250.8x | 23/23 checks (1 hosts, check+diff clean, 3 tasks, idempotent (run2=0), live-oracle 250.8x (10.4ms vs 2613ms)) |
| `207_module_known_hosts_hash_host_upgrade_and_absent_key_live` | modules | PASS | 10/10 | 15.42 | 2846 | 184.6x | 10/10 checks (1 hosts, 4 tasks, live-oracle 184.6x (15.4ms vs 2846ms)) |
| `208_module_known_hosts_loop_fleet_ipv4_ipv6_and_ports_live` | modules | PASS | 23/23 | 9.12 | 3058 | 335.4x | 23/23 checks (1 hosts, check+diff clean, 2 tasks, idempotent (run2=0), live-oracle 335.4x (9.1ms vs 3058ms)) |
| `209_ssh_live_known_hosts_rotation_and_hashed_lifecycle` | ssh | PASS | 8/8 | 2480.32 | 7142 | 2.9x | 8/8 checks (LIVE Docker OpenSSH parity, 4 tasks, idempotent (run2=0), live-oracle 2.9x (2480.3ms vs 7142ms)) |
| `210_module_ini_file_crud_create_and_modes_live` | modules | PASS | 24/24 | 12.10 | 2475 | 204.6x | 24/24 checks (1 hosts, check+diff clean, 3 tasks, idempotent (run2=0), live-oracle 204.6x (12.1ms vs 2475ms)) |
| `211_module_ini_file_exclusive_false_multivalue_live` | modules | PASS | 23/23 | 7.48 | 1919 | 256.4x | 23/23 checks (1 hosts, check+diff clean, 2 tasks, idempotent (run2=0), live-oracle 256.4x (7.5ms vs 1919ms)) |
| `212_module_ini_file_modify_inactive_and_ignore_spaces_live` | modules | PASS | 23/23 | 16.80 | 2438 | 145.1x | 23/23 checks (1 hosts, check+diff clean, 3 tasks, idempotent (run2=0), live-oracle 145.1x (16.8ms vs 2438ms)) |
| `213_module_ini_file_sectionless_allow_no_value_and_error_rescue_live` | modules | PASS | 16/16 | 7.60 | 3309 | 435.5x | 16/16 checks (1 hosts, 7 tasks, idempotent (run2=0), live-oracle 435.5x (7.6ms vs 3309ms)) |
| `214_module_ini_file_backup_and_section_has_values_live` | modules | PASS | 23/23 | 13.25 | 2083 | 157.2x | 23/23 checks (1 hosts, check+diff clean, 2 tasks, idempotent (run2=0), live-oracle 157.2x (13.3ms vs 2083ms)) |
| `215_module_ini_file_loop_and_symlink_follow_live` | modules | PASS | 25/25 | 14.76 | 2404 | 162.9x | 25/25 checks (1 hosts, check+diff clean, 1 tasks, idempotent (run2=0), live-oracle 162.9x (14.8ms vs 2404ms)) |
| `216_ssh_live_ini_file_multi_section_and_exclusive_modes` | ssh | PASS | 8/8 | 931.95 | 16913 | 18.1x | 8/8 checks (LIVE Docker OpenSSH parity, 5 tasks, idempotent (run2=0), live-oracle 18.1x (931.9ms vs 16913ms)) |
| `217_module_sysctl_builtin_fqcn_file_mode_crud_live` | modules | PASS | 10/10 | 8.89 | 3128 | 351.7x | 10/10 checks (1 hosts, 6 tasks, live-oracle 351.7x (8.9ms vs 3128ms)) |
| `218_module_sysctl_boolean_coercion_and_multiword_values_live` | modules | PASS | 15/15 | 4.59 | 2762 | 601.9x | 15/15 checks (1 hosts, 4 tasks, idempotent (run2=0), live-oracle 601.9x (4.6ms vs 2762ms)) |
| `219_module_sysctl_comments_semicolons_and_dedup_live` | modules | PASS | 15/15 | 7.54 | 2217 | 294.2x | 15/15 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 294.2x (7.5ms vs 2217ms)) |
| `220_module_sysctl_absent_noop_aliases_and_error_rescue_live` | modules | PASS | 17/17 | 3.65 | 2089 | 571.8x | 17/17 checks (1 hosts, 5 tasks, idempotent (run2=0), live-oracle 571.8x (3.7ms vs 2089ms)) |
| `221_module_sysctl_loop_multi_dropin_hardening_live` | modules | PASS | 17/17 | 8.58 | 2690 | 313.6x | 17/17 checks (1 hosts, 1 tasks, idempotent (run2=0), live-oracle 313.6x (8.6ms vs 2690ms)) |
| `222_ssh_live_sysctl_builtin_file_mode_and_dropins` | ssh | PASS | 8/8 | 1103.34 | 17774 | 16.1x | 8/8 checks (LIVE Docker OpenSSH parity, 5 tasks, idempotent (run2=0), live-oracle 16.1x (1103.3ms vs 17774ms)) |
| `223_module_mount_fstab_present_create_and_update_live` | modules | PASS | 15/15 | 3.92 | 1711 | 436.0x | 15/15 checks (1 hosts, 2 tasks, idempotent (run2=0), live-oracle 436.0x (3.9ms vs 1711ms)) |
| `224_module_mount_fstab_absent_and_absent_from_fstab_live` | modules | PASS | 15/15 | 4.15 | 2049 | 493.3x | 15/15 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 493.3x (4.2ms vs 2049ms)) |
| `225_module_mount_fstab_boot_false_and_noauto_live` | modules | PASS | 15/15 | 10.98 | 2223 | 202.5x | 15/15 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 202.5x (11.0ms vs 2223ms)) |
| `226_module_mount_fstab_escaping_spaces_and_ampersands_live` | modules | PASS | 10/10 | 15.48 | 2998 | 193.6x | 10/10 checks (1 hosts, 6 tasks, live-oracle 193.6x (15.5ms vs 2998ms)) |
| `227_module_mount_fstab_swap_and_4field_canonicalization_live` | modules | PASS | 15/15 | 9.20 | 2202 | 239.3x | 15/15 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 239.3x (9.2ms vs 2202ms)) |
| `228_module_mount_fstab_backup_loop_and_validation_rescue_live` | modules | PASS | 16/16 | 14.81 | 3269 | 220.7x | 16/16 checks (1 hosts, 6 tasks, idempotent (run2=0), live-oracle 220.7x (14.8ms vs 3269ms)) |
| `229_ssh_live_mount_fstab_lifecycle_and_absent` | ssh | PASS | 8/8 | 1988.35 | 10553 | 5.3x | 8/8 checks (LIVE Docker OpenSSH parity, 5 tasks, idempotent (run2=0), live-oracle 5.3x (1988.3ms vs 10553ms)) |
| `230_module_replace_validate_pass_and_reject_live` | modules | PASS | 11/11 | 8.72 | 1964 | 225.3x | 11/11 checks (1 hosts, 4 tasks, live-oracle 225.3x (8.7ms vs 1964ms)) |
| `231_module_replace_validate_json_and_missing_placeholder_live` | modules | PASS | 11/11 | 74.64 | 2029 | 27.2x | 11/11 checks (1 hosts, 4 tasks, live-oracle 27.2x (74.6ms vs 2029ms)) |
| `232_module_replace_named_and_explicit_backrefs_live` | modules | PASS | 23/23 | 12.30 | 2948 | 239.7x | 23/23 checks (1 hosts, check+diff clean, 2 tasks, idempotent (run2=0), live-oracle 239.7x (12.3ms vs 2948ms)) |
| `233_module_replace_before_only_and_after_only_anchors_live` | modules | PASS | 23/23 | 10.33 | 3106 | 300.6x | 23/23 checks (1 hosts, check+diff clean, 3 tasks, idempotent (run2=0), live-oracle 300.6x (10.3ms vs 3106ms)) |
| `234_module_replace_mode_destfile_and_directory_error_live` | modules | PASS | 17/17 | 4.30 | 3242 | 753.7x | 17/17 checks (1 hosts, 6 tasks, idempotent (run2=0), live-oracle 753.7x (4.3ms vs 3242ms)) |
| `235_ssh_live_replace_validate_and_anchored_edits` | ssh | PASS | 8/8 | 953.14 | 8734 | 9.2x | 8/8 checks (LIVE Docker OpenSSH parity, 5 tasks, idempotent (run2=0), live-oracle 9.2x (953.1ms vs 8734ms)) |
| `236_playbook_sysconfig_hardening_e2e_local_live` | playbook | PASS | 31/31 | 13.05 | 3381 | 259.2x | 31/31 checks (1 hosts, check+diff clean, 5 tasks, idempotent (run2=0), live-oracle 259.2x (13.0ms vs 3381ms)) |
| `237_galaxy_semver_resolver_diamond_and_lockfile` | roles | PASS | 16/16 | 6.42 | - | - | 16/16 checks (1 hosts, 1 galaxy resolve checks) |
| `238_galaxy_semver_resolver_conflicts_and_cycles` | roles | PASS | 26/26 | 20.73 | - | - | 26/26 checks (1 hosts, 4 galaxy resolve checks) |
| `239_lint_sarif_210_full_rules_schema_compliance` | lint | PASS | 86/86 | 15.51 | - | - | 86/86 checks (1 hosts, 2 SARIF 2.1.0 lint checks) |
| `240_lint_sarif_210_clean_playbook_and_vault_exclusions` | lint | PASS | 19/19 | 8.65 | - | - | 19/19 checks (1 hosts, 1 SARIF 2.1.0 lint checks) |
| `241_ssh_live_full_sysconfig_hardening_e2e_stack` | ssh | PASS | 8/8 | 1202.81 | 17942 | 14.9x | 8/8 checks (LIVE Docker OpenSSH parity, 7 tasks, idempotent (run2=0), live-oracle 14.9x (1202.8ms vs 17942ms)) |
| `242_playbook_integrated_sysconfig_galaxy_and_sarif_live` | playbook | PASS | 50/50 | 7.31 | 3402 | 465.6x | 50/50 checks (1 hosts, 1 SARIF 2.1.0 lint checks, 1 galaxy resolve checks, check+diff clean, 5 tasks, idempotent (run2=0), live-oracle 465.6x (7.3ms vs 3402ms)) |

## Running with Live Upstream Oracle

To diff `ansible-rs` live against upstream `ansible/ansible` (`ansible-playbook`, `ansible-inventory`, `ansible-vault`):

```bash
# Option 1: with local oracle/.venv or host ansible-core installed
cargo run -p ansible_rs-parity -- verify --strict --live-oracle

# Option 2: with a local Docker image containing ansible-core
ANSIBLE_ORACLE_IMAGE=cytopia/ansible:latest cargo run -p ansible_rs-parity -- verify --live-oracle
```
