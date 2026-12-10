# Parity Scoreboard — ansible-rs

Upstream target: `ansible/ansible (`ansible-playbook`, Python)`  
Oracle command: `ansible-playbook -i inventory.ini playbook.yml --check --diff`  
Live oracle status: active (ansible-playbook [core 2.22.1])

**Recorded Corpus Score:** `164/164` (100.0%) — `4803/4803` individual behavioral assertions passed  
**Live Upstream Oracle Diff:** `155` cases verified live — total Rust `21281.8 ms` vs Python `ansible-playbook` `1338363 ms` (**`62.9x` speedup**)

| Case | Category | Status | Assertions | Rust (ms) | Oracle (ms) | Speedup | Detail |
|---|---|---|---:|---:|---:|---:|---|
| `01_inventory_and_vars` | inventory | PASS | 35/35 | 10.66 | 2865 | 268.8x | 35/35 checks (2 hosts, 2 tasks, idempotent (run2=0), live-oracle 268.8x (10.7ms vs 2865ms)) |
| `02_conditionals_and_loops` | playbook | PASS | 25/25 | 25.09 | 3082 | 122.8x | 25/25 checks (2 hosts, 6 tasks, live-oracle 122.8x (25.1ms vs 3082ms)) |
| `03_ini_host_ranges` | inventory | PASS | 45/45 | 8.74 | 1023 | 117.0x | 45/45 checks (18 hosts) |
| `04_yaml_inventory_hierarchy` | inventory | PASS | 30/30 | 3.36 | 916 | 272.6x | 30/30 checks (4 hosts) |
| `05_variable_precedence` | precedence | PASS | 9/9 | 9.83 | 1131 | 115.1x | 9/9 checks (1 hosts, 1 tasks, live-oracle 115.1x (9.8ms vs 1131ms)) |
| `06_host_pattern_algebra` | patterns | PASS | 23/23 | 12.14 | 1061 | 87.4x | 23/23 checks (5 hosts, 2 tasks, live-oracle 87.4x (12.1ms vs 1061ms)) |
| `07_jinja2_ansible_filters` | templates | PASS | 13/13 | 0.56 | - | - | 13/13 checks (1 hosts) |
| `08_set_fact_and_register` | playbook | PASS | 11/11 | 9.01 | 1195 | 132.6x | 11/11 checks (1 hosts, 3 tasks, live-oracle 132.6x (9.0ms vs 1195ms)) |
| `09_handlers_dedup_and_order` | handlers | PASS | 14/14 | 13.80 | 3422 | 248.0x | 14/14 checks (1 hosts, 3 tasks, 3 handlers, idempotent (run2=0), live-oracle 248.0x (13.8ms vs 3422ms)) |
| `10_tags_and_skip_tags` | playbook | PASS | 13/13 | 9.39 | 1385 | 147.5x | 13/13 checks (1 hosts, 2 tasks, live-oracle 147.5x (9.4ms vs 1385ms)) |
| `11_block_rescue_always` | playbook | PASS | 12/12 | 15.53 | 1375 | 88.5x | 12/12 checks (1 hosts, 6 tasks, live-oracle 88.5x (15.5ms vs 1375ms)) |
| `12_module_file_states` | modules | PASS | 21/21 | 11.05 | 5263 | 476.5x | 21/21 checks (1 hosts, 5 tasks, idempotent (run2=0), live-oracle 476.5x (11.0ms vs 5263ms)) |
| `13_module_copy_check_diff` | modules | PASS | 32/32 | 7.21 | 5834 | 808.9x | 32/32 checks (1 hosts, check+diff clean, 2 tasks, idempotent (run2=0), live-oracle 808.9x (7.2ms vs 5834ms)) |
| `14_module_template_check_diff` | modules | PASS | 29/29 | 7.61 | 3844 | 505.2x | 29/29 checks (1 hosts, check+diff clean, 1 tasks, idempotent (run2=0), live-oracle 505.2x (7.6ms vs 3844ms)) |
| `15_module_lineinfile_idempotent` | modules | PASS | 27/27 | 19.79 | 3471 | 175.4x | 27/27 checks (1 hosts, check+diff clean, 4 tasks, idempotent (run2=0), live-oracle 175.4x (19.8ms vs 3471ms)) |
| `16_module_stat_command_e2e` | idempotency | PASS | 21/21 | 17.64 | 7074 | 401.1x | 21/21 checks (1 hosts, 7 tasks, 1 handlers, idempotent (run2=0), live-oracle 401.1x (17.6ms vs 7074ms)) |
| `17_vault_aes256_cross_interop` | vault | PASS | 20/20 | 261.83 | 6035 | 23.0x | 20/20 checks (1 hosts, vault cross-interop OK) |
| `18_vault_inline_yaml_playbook` | vault | PASS | 23/23 | 68.90 | 2363 | 34.3x | 23/23 checks (1 hosts, 1 tasks, idempotent (run2=0), live-oracle 34.3x (68.9ms vs 2363ms)) |
| `19_roles_precedence_and_templates` | roles | PASS | 23/23 | 4.77 | 5026 | 1053.5x | 23/23 checks (1 hosts, 2 tasks, 1 handlers, idempotent (run2=0), live-oracle 1053.5x (4.8ms vs 5026ms)) |
| `20_include_and_import_tasks` | includes | PASS | 23/23 | 8.22 | 4586 | 558.3x | 23/23 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 558.3x (8.2ms vs 4586ms)) |
| `21_block_rescue_always_fail` | playbook | PASS | 22/22 | 4.45 | 5751 | 1293.3x | 22/22 checks (1 hosts, 5 tasks, live-oracle 1293.3x (4.4ms vs 5751ms)) |
| `22_ansible_facts_gathering` | facts | PASS | 21/21 | 11.68 | 7236 | 619.6x | 21/21 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 619.6x (11.7ms vs 7236ms)) |
| `23_module_blockinfile_idempotent` | modules | PASS | 25/25 | 7.89 | 2128 | 269.8x | 25/25 checks (1 hosts, check+diff clean, 2 tasks, idempotent (run2=0), live-oracle 269.8x (7.9ms vs 2128ms)) |
| `24_module_replace_check_diff` | modules | PASS | 23/23 | 4.79 | 1735 | 362.2x | 23/23 checks (1 hosts, check+diff clean, 1 tasks, idempotent (run2=0), live-oracle 362.2x (4.8ms vs 1735ms)) |
| `25_module_ini_file_idempotent` | modules | PASS | 12/12 | 1.89 | - | - | 12/12 checks (1 hosts, check+diff clean, 3 tasks, idempotent (run2=0)) |
| `26_module_tempfile_and_cleanup` | modules | PASS | 8/8 | 4.72 | 3866 | 818.8x | 8/8 checks (1 hosts, 5 tasks, live-oracle 818.8x (4.7ms vs 3866ms)) |
| `27_meta_flush_handlers_multi_phase` | handlers | PASS | 20/20 | 4.19 | 3916 | 933.7x | 20/20 checks (1 hosts, 3 tasks, 1 handlers, idempotent (run2=0), live-oracle 933.7x (4.2ms vs 3916ms)) |
| `28_module_uri_mock_http` | modules | PASS | 16/16 | 13.80 | 3921 | 284.2x | 16/16 checks (1 hosts, 4 tasks, idempotent (run2=0), live-oracle 284.2x (13.8ms vs 3921ms)) |
| `29_inventory_json_complex_diff` | inventory | PASS | 38/38 | 32.39 | 807 | 24.9x | 38/38 checks (6 hosts) |
| `30_fleet_500_hosts_50_tasks_scale` | scale | PASS | 507/507 | 1591.64 | 433297 | 272.2x | 507/507 checks (500 hosts, 25000 tasks, live-oracle 272.2x (1591.6ms vs 433297ms)) |
| `31_lookup_env_file_template` | templates | PASS | 16/16 | 10.84 | 3103 | 286.1x | 16/16 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 286.1x (10.8ms vs 3103ms)) |
| `32_delegate_to_and_run_once` | playbook | PASS | 33/33 | 6.03 | 4858 | 805.0x | 33/33 checks (3 hosts, 8 tasks, idempotent (run2=0), live-oracle 805.0x (6.0ms vs 4858ms)) |
| `33_until_retries_polling` | playbook | PASS | 11/11 | 1147.89 | 5226 | 4.6x | 11/11 checks (1 hosts, 3 tasks, live-oracle 4.6x (1147.9ms vs 5226ms)) |
| `34_loop_control_and_ansible_loop` | playbook | PASS | 22/22 | 3.84 | 7231 | 1883.4x | 22/22 checks (1 hosts, 2 tasks, idempotent (run2=0), live-oracle 1883.4x (3.8ms vs 7231ms)) |
| `35_vars_files_and_encrypted_vault_vars` | vault | PASS | 16/16 | 109.55 | 2478 | 22.6x | 16/16 checks (1 hosts, 2 tasks, idempotent (run2=0), live-oracle 22.6x (109.5ms vs 2478ms)) |
| `36_import_playbook_multi_play` | includes | PASS | 29/29 | 3.43 | 4100 | 1195.7x | 29/29 checks (2 hosts, 4 tasks, idempotent (run2=0), live-oracle 1195.7x (3.4ms vs 4100ms)) |
| `37_changed_and_failed_when_expressions` | playbook | PASS | 18/18 | 9.87 | 3400 | 344.6x | 18/18 checks (1 hosts, 6 tasks, live-oracle 344.6x (9.9ms vs 3400ms)) |
| `38_module_shell_vs_command` | modules | PASS | 15/15 | 11.62 | 2534 | 218.0x | 15/15 checks (1 hosts, 5 tasks, idempotent (run2=0), live-oracle 218.0x (11.6ms vs 2534ms)) |
| `39_module_find_and_register` | modules | PASS | 16/16 | 5.90 | 3126 | 529.5x | 16/16 checks (1 hosts, 5 tasks, idempotent (run2=0), live-oracle 529.5x (5.9ms vs 3126ms)) |
| `40_module_slurp_and_b64decode` | modules | PASS | 16/16 | 2.87 | 3230 | 1124.3x | 16/16 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 1124.3x (2.9ms vs 3230ms)) |
| `41_module_fetch_and_unarchive` | modules | PASS | 19/19 | 34.49 | 3082 | 89.4x | 19/19 checks (1 hosts, 4 tasks, idempotent (run2=0), live-oracle 89.4x (34.5ms vs 3082ms)) |
| `42_module_get_url_checksum_idempotent` | modules | PASS | 18/18 | 12.91 | 2726 | 211.2x | 18/18 checks (1 hosts, 4 tasks, idempotent (run2=0), live-oracle 211.2x (12.9ms vs 2726ms)) |
| `43_nested_role_dependencies_meta` | roles | PASS | 16/16 | 6.97 | 3058 | 438.6x | 16/16 checks (1 hosts, 5 tasks, idempotent (run2=0), live-oracle 438.6x (7.0ms vs 3058ms)) |
| `44_live_ssh_container_multi_task` | ssh | PASS | 12/12 | 1150.55 | 11968 | 10.4x | 12/12 checks (LIVE Docker OpenSSH parity, 12 tasks, idempotent (run2=0), live-oracle 10.4x (1150.6ms vs 11968ms)) |
| `45_stress_1000_hosts_template_fleet` | scale | PASS | 1007/1007 | 1294.43 | 203758 | 157.4x | 1007/1007 checks (1000 hosts, 10000 tasks, live-oracle 157.4x (1294.4ms vs 203758ms)) |
| `46_no_log_vault_secret_redaction` | vault | PASS | 35/35 | 61.81 | 5216 | 84.4x | 35/35 checks (1 hosts, check+diff clean, 5 tasks, idempotent (run2=0), live-oracle 84.4x (61.8ms vs 5216ms)) |
| `47_variable_precedence_set_fact_and_extra_vars` | precedence | PASS | 16/16 | 4.54 | 2591 | 570.1x | 16/16 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 570.1x (4.5ms vs 2591ms)) |
| `48_when_truthiness_and_defined_semantics` | playbook | PASS | 33/33 | 8.63 | 6242 | 723.3x | 33/33 checks (1 hosts, 17 tasks, idempotent (run2=0), live-oracle 723.3x (8.6ms vs 6242ms)) |
| `49_lineinfile_blockinfile_adversarial_edges` | modules | PASS | 37/37 | 29.62 | 6858 | 231.6x | 37/37 checks (1 hosts, check+diff clean, 9 tasks, idempotent (run2=0), live-oracle 231.6x (29.6ms vs 6858ms)) |
| `50_copy_template_symlinks_binary_modes` | modules | PASS | 52/52 | 6.25 | 10809 | 1728.3x | 52/52 checks (1 hosts, check+diff clean, 7 tasks, idempotent (run2=0), live-oracle 1728.3x (6.3ms vs 10809ms)) |
| `51_block_rescue_always_include_and_any_errors_fatal` | playbook | PASS | 36/36 | 32.57 | 7244 | 222.4x | 36/36 checks (2 hosts, 10 tasks, live-oracle 222.4x (32.6ms vs 7244ms)) |
| `52_ssh_adversarial_quoting_and_filenames` | ssh | PASS | 12/12 | 758.78 | 8946 | 11.8x | 12/12 checks (LIVE Docker OpenSSH parity, 9 tasks, idempotent (run2=0), live-oracle 11.8x (758.8ms vs 8946ms)) |
| `53_module_replace_backup_and_scoping` | modules | PASS | 23/23 | 3.68 | 2513 | 682.4x | 23/23 checks (1 hosts, check+diff clean, 4 tasks, idempotent (run2=0), live-oracle 682.4x (3.7ms vs 2513ms)) |
| `54_module_unarchive_zip_and_creates` | modules | PASS | 20/20 | 11.78 | 2776 | 235.6x | 20/20 checks (1 hosts, 4 tasks, idempotent (run2=0), live-oracle 235.6x (11.8ms vs 2776ms)) |
| `55_module_unarchive_zip_slip_rejection` | security | PASS | 8/8 | 4.95 | - | - | 8/8 checks (1 hosts, 4 tasks) |
| `56_module_get_url_guards_and_force_skip` | modules | PASS | 21/21 | 18.92 | 4071 | 215.2x | 21/21 checks (1 hosts, 5 tasks, idempotent (run2=0), live-oracle 215.2x (18.9ms vs 4071ms)) |
| `57_module_uri_rest_methods_and_changed_when` | modules | PASS | 10/10 | 25.96 | 4075 | 157.0x | 10/10 checks (1 hosts, 6 tasks, live-oracle 157.0x (26.0ms vs 4075ms)) |
| `58_module_wait_for_port_file_regex` | modules | PASS | 16/16 | 1006.81 | 5750 | 5.7x | 16/16 checks (1 hosts, 7 tasks, idempotent (run2=0), live-oracle 5.7x (1006.8ms vs 5750ms)) |
| `59_module_cron_idempotent_lifecycle` | modules | PASS | 23/23 | 10.58 | 2273 | 214.8x | 23/23 checks (1 hosts, check+diff clean, 3 tasks, idempotent (run2=0), live-oracle 214.8x (10.6ms vs 2273ms)) |
| `60_jinja2_complete_filter_pipeline` | templates | PASS | 30/30 | 5.26 | 2001 | 380.7x | 30/30 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 380.7x (5.3ms vs 2001ms)) |
| `61_serial_rolling_batches_and_percentages` | playbook | PASS | 36/36 | 10.70 | 7788 | 727.8x | 36/36 checks (4 hosts, 7 tasks, 4 handlers, idempotent (run2=0), live-oracle 727.8x (10.7ms vs 7788ms)) |
| `62_serial_max_fail_percentage_abort` | playbook | PASS | 18/18 | 4.26 | 773 | 181.2x | 18/18 checks (4 hosts, 2 tasks, live-oracle 181.2x (4.3ms vs 773ms)) |
| `63_serial_max_fail_percentage_within_limit` | playbook | PASS | 31/31 | 5.44 | 3589 | 659.9x | 31/31 checks (4 hosts, 7 tasks, live-oracle 659.9x (5.4ms vs 3589ms)) |
| `64_delegate_to_run_once_advanced` | playbook | PASS | 23/23 | 5.02 | 2650 | 528.4x | 23/23 checks (4 hosts, 5 tasks, idempotent (run2=0), live-oracle 528.4x (5.0ms vs 2650ms)) |
| `65_cli_limit_tags_skip_tags_start_at_task` | playbook | PASS | 22/22 | 6.72 | 3694 | 550.1x | 22/22 checks (3 hosts, 2 tasks, idempotent (run2=0), live-oracle 550.1x (6.7ms vs 3694ms)) |
| `66_ssh_become_and_production_modules_live` | ssh | PASS | 12/12 | 877.89 | 13015 | 14.8x | 12/12 checks (LIVE Docker OpenSSH parity, 12 tasks, idempotent (run2=0), live-oracle 14.8x (877.9ms vs 13015ms)) |
| `67_module_assemble_fragments_and_delimiter` | modules | PASS | 30/30 | 4.06 | 3652 | 899.7x | 30/30 checks (1 hosts, check+diff clean, 3 tasks, idempotent (run2=0), live-oracle 899.7x (4.1ms vs 3652ms)) |
| `68_module_find_recursive_contains_size` | modules | PASS | 16/16 | 9.08 | 4457 | 491.1x | 16/16 checks (1 hosts, 5 tasks, idempotent (run2=0), live-oracle 491.1x (9.1ms vs 4457ms)) |
| `69_module_slurp_and_binary_base64` | modules | PASS | 12/12 | 4.17 | 4372 | 1047.2x | 12/12 checks (1 hosts, 5 tasks, live-oracle 1047.2x (4.2ms vs 4372ms)) |
| `70_module_tempfile_file_and_dir_modes` | modules | PASS | 11/11 | 108.98 | 6614 | 60.7x | 11/11 checks (1 hosts, 8 tasks, live-oracle 60.7x (109.0ms vs 6614ms)) |
| `71_module_fetch_flat_and_nested_local` | modules | PASS | 16/16 | 4.11 | 4513 | 1098.3x | 16/16 checks (1 hosts, 5 tasks, idempotent (run2=0), live-oracle 1098.3x (4.1ms vs 4513ms)) |
| `72_meta_end_host_end_play_noop_flush` | playbook | PASS | 23/23 | 4.45 | 4277 | 960.4x | 23/23 checks (1 hosts, 2 tasks, 1 handlers, idempotent (run2=0), live-oracle 960.4x (4.5ms vs 4277ms)) |
| `73_inventory_cli_list_graph_host_static` | inventory | PASS | 37/37 | 2.73 | 850 | 311.9x | 37/37 checks (3 hosts) |
| `74_inventory_dynamic_executable_script` | inventory | PASS | 59/59 | 41.98 | 2815 | 67.1x | 59/59 checks (3 hosts, 2 tasks, idempotent (run2=0), live-oracle 67.1x (42.0ms vs 2815ms)) |
| `75_vault_multi_id_and_rekey_live_interop` | vault | PASS | 24/24 | 319.90 | 6754 | 21.1x | 24/24 checks (1 hosts, vault-id + rekey cross-interop OK) |
| `76_vault_inline_group_host_vars_multi_id` | vault | PASS | 54/54 | 91.43 | 2830 | 30.9x | 54/54 checks (1 hosts, check+diff clean, 2 tasks, idempotent (run2=0), live-oracle 30.9x (91.4ms vs 2830ms)) |
| `77_lint_playbook_static_analysis_rules` | lint | PASS | 24/24 | 10.48 | - | - | 24/24 checks (1 hosts, 3 lint checks) |
| `78_ssh_live_fetch_slurp_find_tempfile` | ssh | PASS | 13/13 | 1699.50 | 16259 | 9.6x | 13/13 checks (LIVE Docker OpenSSH parity, 12 tasks, idempotent (run2=0), live-oracle 9.6x (1699.5ms vs 16259ms)) |
| `79_ssh_live_assemble_remote_and_controller` | ssh | PASS | 12/12 | 1065.69 | 12592 | 11.8x | 12/12 checks (LIVE Docker OpenSSH parity, 8 tasks, idempotent (run2=0), live-oracle 11.8x (1065.7ms vs 12592ms)) |
| `80_module_assemble_vault_decrypt_and_backup` | modules | PASS | 26/26 | 35.80 | 2015 | 56.3x | 26/26 checks (1 hosts, check+diff clean, 2 tasks, live-oracle 56.3x (35.8ms vs 2015ms)) |
| `81_meta_end_host_multi_host_selective` | playbook | PASS | 41/41 | 8.42 | 6393 | 759.1x | 41/41 checks (3 hosts, 5 tasks, 2 handlers, idempotent (run2=0), live-oracle 759.1x (8.4ms vs 6393ms)) |
| `82_cli_playbook_multi_vault_id_end_to_end` | vault | PASS | 31/31 | 82.66 | 5308 | 64.2x | 31/31 checks (1 hosts, 5 tasks, idempotent (run2=0), live-oracle 64.2x (82.7ms vs 5308ms)) |
| `83_adhoc_host_patterns_and_ping_live` | adhoc | PASS | 46/46 | 26.79 | 9393 | 350.6x | 46/46 checks (4 hosts, 5 adhoc checks, live-oracle 350.6x (26.8ms vs 9393ms)) |
| `84_adhoc_command_shell_raw_live` | adhoc | PASS | 43/43 | 35.59 | 6156 | 173.0x | 43/43 checks (3 hosts, 4 adhoc checks, live-oracle 173.0x (35.6ms vs 6156ms)) |
| `85_adhoc_copy_file_stat_check_diff_live` | adhoc | PASS | 37/37 | 23.52 | 12407 | 527.4x | 37/37 checks (1 hosts, 5 adhoc checks, live-oracle 527.4x (23.5ms vs 12407ms)) |
| `86_adhoc_setup_filter_and_local_facts_live` | adhoc | PASS | 36/36 | 35.59 | 18948 | 532.4x | 36/36 checks (1 hosts, 4 adhoc checks, live-oracle 532.4x (35.6ms vs 18948ms)) |
| `87_setup_facts_core_keys_and_filter_live` | facts | PASS | 23/23 | 16.99 | 9689 | 570.2x | 23/23 checks (1 hosts, 4 tasks, idempotent (run2=0), live-oracle 570.2x (17.0ms vs 9689ms)) |
| `88_setup_custom_local_facts_json_ini_live` | facts | PASS | 16/16 | 9.54 | 6180 | 647.6x | 16/16 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 647.6x (9.5ms vs 6180ms)) |
| `89_setup_filtered_merge_preserves_facts_live` | facts | PASS | 16/16 | 22.59 | 11499 | 509.1x | 16/16 checks (1 hosts, 6 tasks, idempotent (run2=0), live-oracle 509.1x (22.6ms vs 11499ms)) |
| `90_module_raw_local_and_check_mode_live` | modules | PASS | 16/16 | 14.22 | 2931 | 206.1x | 16/16 checks (1 hosts, 5 tasks, idempotent (run2=0), live-oracle 206.1x (14.2ms vs 2931ms)) |
| `91_module_assert_list_quiet_fail_rescue_live` | modules | PASS | 17/17 | 7.36 | 3005 | 408.1x | 17/17 checks (1 hosts, 4 tasks, idempotent (run2=0), live-oracle 408.1x (7.4ms vs 3005ms)) |
| `92_module_ini_file_advanced_backup_sectionless` | modules | PASS | 15/15 | 11.53 | - | - | 15/15 checks (1 hosts, check+diff clean, 5 tasks, idempotent (run2=0)) |
| `93_module_patch_unified_diff_strip_idempotent` | modules | PASS | 12/12 | 1.47 | - | - | 12/12 checks (1 hosts, check+diff clean, 2 tasks, idempotent (run2=0)) |
| `94_module_patch_remote_src_reverse_and_errors` | modules | PASS | 6/6 | 3.15 | - | - | 6/6 checks (1 hosts, 5 tasks) |
| `95_role_meta_diamond_and_allow_duplicates_live` | roles | PASS | 16/16 | 6.12 | 3981 | 650.4x | 16/16 checks (1 hosts, 8 tasks, idempotent (run2=0), live-oracle 650.4x (6.1ms vs 3981ms)) |
| `96_role_meta_parameterized_dedup_and_handlers_live` | roles | PASS | 22/22 | 3.43 | 5363 | 1562.4x | 22/22 checks (1 hosts, 3 tasks, 2 handlers, idempotent (run2=0), live-oracle 1562.4x (3.4ms vs 5363ms)) |
| `97_role_meta_circular_dependency_rejected_live` | roles | PASS | 4/4 | 2.32 | 1040 | 448.6x | 4/4 checks (1 hosts, rejected playbook error cleanly, live-oracle 448.6x (2.3ms vs 1040ms)) |
| `98_galaxy_requirements_and_dag_check` | roles | PASS | 15/15 | 8.50 | - | - | 15/15 checks (1 hosts, 3 galaxy checks) |
| `99_ssh_live_setup_facts_and_ansible_local` | ssh | PASS | 8/8 | 867.93 | 8552 | 9.9x | 8/8 checks (LIVE Docker OpenSSH parity, 7 tasks, idempotent (run2=0), live-oracle 9.9x (867.9ms vs 8552ms)) |
| `100_ssh_live_raw_ping_and_assert_suite` | ssh | PASS | 8/8 | 488.35 | 4895 | 10.0x | 8/8 checks (LIVE Docker OpenSSH parity, 6 tasks, idempotent (run2=0), live-oracle 10.0x (488.4ms vs 4895ms)) |
| `101_module_ping_and_assert_conditionals_live` | modules | PASS | 17/17 | 5.49 | 4054 | 738.2x | 17/17 checks (1 hosts, 6 tasks, idempotent (run2=0), live-oracle 738.2x (5.5ms vs 4054ms)) |
| `102_multi_play_fullstack_roles_facts_raw_assert_live` | playbook | PASS | 24/24 | 25.35 | 16357 | 645.3x | 24/24 checks (3 hosts, 16 tasks, 2 handlers, idempotent (run2=0), live-oracle 645.3x (25.3ms vs 16357ms)) |
| `103_adhoc_forks_and_limit_complex_patterns_live` | adhoc | PASS | 20/20 | 8.13 | 2483 | 305.6x | 20/20 checks (6 hosts, 2 adhoc checks, live-oracle 305.6x (8.1ms vs 2483ms)) |
| `104_setup_facts_multi_host_hostvars_template_live` | facts | PASS | 21/21 | 10.15 | 4602 | 453.4x | 21/21 checks (2 hosts, 5 tasks, idempotent (run2=0), live-oracle 453.4x (10.1ms vs 4602ms)) |
| `105_role_meta_conditional_and_tagged_deps_live` | roles | PASS | 17/17 | 15.56 | 1646 | 105.8x | 17/17 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 105.8x (15.6ms vs 1646ms)) |
| `106_block_rescue_assert_and_raw_recovery_live` | playbook | PASS | 17/17 | 17.50 | 3005 | 171.7x | 17/17 checks (1 hosts, 6 tasks, idempotent (run2=0), live-oracle 171.7x (17.5ms vs 3005ms)) |
| `107_serial_rolling_roles_and_facts_live` | playbook | PASS | 43/43 | 38.91 | 15629 | 401.6x | 43/43 checks (4 hosts, 12 tasks, 4 handlers, idempotent (run2=0), live-oracle 401.6x (38.9ms vs 15629ms)) |
| `108_ssh_live_fullstack_facts_roles_raw_assemble` | ssh | PASS | 9/9 | 1274.14 | 12392 | 9.7x | 9/9 checks (LIVE Docker OpenSSH parity, 12 tasks, idempotent (run2=0), live-oracle 9.7x (1274.1ms vs 12392ms)) |
| `109_raw_ping_assert_check_mode_live` | modules | PASS | 9/9 | 5.11 | 1229 | 240.3x | 9/9 checks (1 hosts, 3 tasks, live-oracle 240.3x (5.1ms vs 1229ms)) |
| `110_loop_with_items_flatten_vs_with_list_live` | playbook | PASS | 15/15 | 5.55 | 2053 | 370.0x | 15/15 checks (1 hosts, 5 tasks, idempotent (run2=0), live-oracle 370.0x (5.5ms vs 2053ms)) |
| `111_loop_with_dict_key_value_live` | playbook | PASS | 18/18 | 3.38 | 2481 | 733.3x | 18/18 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 733.3x (3.4ms vs 2481ms)) |
| `112_loop_with_indexed_items_live` | playbook | PASS | 21/21 | 4.25 | 3446 | 811.6x | 21/21 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 811.6x (4.2ms vs 3446ms)) |
| `113_loop_with_together_unbalanced_live` | playbook | PASS | 19/19 | 6.85 | 2818 | 411.6x | 19/19 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 411.6x (6.8ms vs 2818ms)) |
| `114_loop_with_subelements_nested_skip_missing_live` | playbook | PASS | 19/19 | 4.02 | 3415 | 849.8x | 19/19 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 849.8x (4.0ms vs 3415ms)) |
| `115_loop_with_fileglob_controller_files_live` | playbook | PASS | 19/19 | 3.45 | 2800 | 811.7x | 19/19 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 811.7x (3.4ms vs 2800ms)) |
| `116_loop_with_sequence_kv_and_shortcuts_live` | playbook | PASS | 19/19 | 5.95 | 5313 | 892.5x | 19/19 checks (1 hosts, 6 tasks, idempotent (run2=0), live-oracle 892.5x (6.0ms vs 5313ms)) |
| `117_loop_with_all_combined_and_loop_control_live` | playbook | PASS | 25/25 | 3.85 | 8412 | 2183.1x | 25/25 checks (1 hosts, 5 tasks, idempotent (run2=0), live-oracle 2183.1x (3.9ms vs 8412ms)) |
| `118_module_authorized_key_present_absent_options_live` | modules | PASS | 24/24 | 8.40 | 1786 | 212.7x | 24/24 checks (1 hosts, check+diff clean, 2 tasks, idempotent (run2=0), live-oracle 212.7x (8.4ms vs 1786ms)) |
| `119_module_authorized_key_exclusive_multi_key_live` | modules | PASS | 25/25 | 3.40 | 1841 | 541.0x | 25/25 checks (1 hosts, check+diff clean, 1 tasks, idempotent (run2=0), live-oracle 541.0x (3.4ms vs 1841ms)) |
| `120_module_known_hosts_present_absent_multitype_live` | modules | PASS | 25/25 | 6.66 | 3897 | 585.3x | 25/25 checks (1 hosts, check+diff clean, 4 tasks, idempotent (run2=0), live-oracle 585.3x (6.7ms vs 3897ms)) |
| `121_module_known_hosts_hash_host_and_errors_live` | modules | PASS | 11/11 | 4.27 | 4564 | 1069.2x | 11/11 checks (1 hosts, 8 tasks, live-oracle 1069.2x (4.3ms vs 4564ms)) |
| `122_module_sysctl_present_absent_dedup_live` | modules | PASS | 15/15 | 11.71 | 2228 | 190.2x | 15/15 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 190.2x (11.7ms vs 2228ms)) |
| `123_module_sysctl_multi_params_with_dict_live` | modules | PASS | 15/15 | 10.13 | 3736 | 368.7x | 15/15 checks (1 hosts, 1 tasks, idempotent (run2=0), live-oracle 368.7x (10.1ms vs 3736ms)) |
| `124_plan_static_multi_play_roles_tags_live` | plan | PASS | 29/29 | 3.78 | 2580 | 682.2x | 29/29 checks (3 hosts, 6 tasks, plan OK, idempotent (run2=0), live-oracle 682.2x (3.8ms vs 2580ms)) |
| `125_junit_xml_ok_changed_skipped_rescue_live` | junit | PASS | 28/28 | 3.39 | 2448 | 721.9x | 28/28 checks (2 hosts, 8 tasks, 2 handlers, junit-xml OK, live-oracle 721.9x (3.4ms vs 2448ms)) |
| `126_junit_xml_no_log_secret_redaction_live` | junit | PASS | 23/23 | 3.46 | 3018 | 872.2x | 23/23 checks (1 hosts, 3 tasks, junit-xml OK, idempotent (run2=0), live-oracle 872.2x (3.5ms vs 3018ms)) |
| `127_ssh_live_controlmaster_multitask_with_loops` | ssh | PASS | 8/8 | 918.76 | 13380 | 14.6x | 8/8 checks (LIVE Docker OpenSSH parity, 7 tasks, idempotent (run2=0), live-oracle 14.6x (918.8ms vs 13380ms)) |
| `128_ssh_live_authorized_key_and_known_hosts` | ssh | PASS | 8/8 | 406.07 | 4370 | 10.8x | 8/8 checks (LIVE Docker OpenSSH parity, 6 tasks, idempotent (run2=0), live-oracle 10.8x (406.1ms vs 4370ms)) |
| `129_ssh_live_sysctl_and_hardening_stack` | ssh | PASS | 8/8 | 761.46 | 6964 | 9.1x | 8/8 checks (LIVE Docker OpenSSH parity, 7 tasks, idempotent (run2=0), live-oracle 9.1x (761.5ms vs 6964ms)) |
| `130_loop_with_sequence_hex_octal_negative_live` | playbook | PASS | 16/16 | 4.16 | 2550 | 613.2x | 16/16 checks (1 hosts, 6 tasks, idempotent (run2=0), live-oracle 613.2x (4.2ms vs 2550ms)) |
| `131_loop_with_subelements_dict_source_and_error_live` | playbook | PASS | 19/19 | 4.77 | 4156 | 871.4x | 19/19 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 871.4x (4.8ms vs 4156ms)) |
| `132_fullstack_with_loops_system_modules_plan_junit_live` | playbook | PASS | 45/45 | 18.39 | 5975 | 324.9x | 45/45 checks (2 hosts, check+diff clean, 8 tasks, plan OK, junit-xml OK, idempotent (run2=0), live-oracle 324.9x (18.4ms vs 5975ms)) |
| `133_config_ansible_cfg_defaults_and_ssh_live` | config | PASS | 21/21 | 0.06 | 949 | 16564.0x | 21/21 checks (1 hosts, ansible.cfg OK) |
| `134_config_env_overrides_precedence_live` | config | PASS | 13/13 | 0.04 | 892 | 20870.3x | 13/13 checks (1 hosts, ansible.cfg OK) |
| `135_config_roles_path_and_gathering_explicit_live` | config | PASS | 15/15 | 2.65 | 1734 | 654.8x | 15/15 checks (1 hosts, ansible.cfg OK, 2 tasks, idempotent (run2=0), live-oracle 654.8x (2.6ms vs 1734ms)) |
| `136_config_gathering_implicit_and_fact_path_live` | config | PASS | 16/16 | 6.24 | 4193 | 671.9x | 16/16 checks (1 hosts, ansible.cfg OK, 3 tasks, idempotent (run2=0), live-oracle 671.9x (6.2ms vs 4193ms)) |
| `137_config_vault_password_file_and_callback_live` | config | PASS | 14/14 | 0.05 | 959 | 19515.7x | 14/14 checks (1 hosts, ansible.cfg OK) |
| `138_module_git_clone_branch_and_idempotent_live` | modules | PASS | 23/23 | 30.10 | 1489 | 49.5x | 23/23 checks (1 hosts, check+diff clean, 2 tasks, idempotent (run2=0), live-oracle 49.5x (30.1ms vs 1489ms)) |
| `139_module_git_checkout_tag_and_branch_switch_live` | modules | PASS | 16/16 | 87.86 | 1897 | 21.6x | 16/16 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 21.6x (87.9ms vs 1897ms)) |
| `140_module_git_exact_commit_sha_and_depth_live` | modules | PASS | 14/14 | 114.20 | 3170 | 27.8x | 14/14 checks (1 hosts, 3 tasks, idempotent (run2=0), live-oracle 27.8x (114.2ms vs 3170ms)) |
| `141_module_git_update_false_and_force_reset_live` | modules | PASS | 10/10 | 69.23 | 5538 | 80.0x | 10/10 checks (1 hosts, 8 tasks, live-oracle 80.0x (69.2ms vs 5538ms)) |
| `142_module_git_check_diff_and_clone_false_live` | modules | PASS | 18/18 | 85.55 | 1474 | 17.2x | 18/18 checks (1 hosts, check+diff clean, 3 tasks, live-oracle 17.2x (85.6ms vs 1474ms)) |
| `143_ssh_live_git_clone_tag_and_wait_for_connection` | ssh | PASS | 8/8 | 932.12 | 6578 | 7.1x | 8/8 checks (LIVE Docker OpenSSH parity, 6 tasks, idempotent (run2=0), live-oracle 7.1x (932.1ms vs 6578ms)) |
| `144_module_wait_for_connection_local_live` | modules | PASS | 13/13 | 5.08 | 1847 | 363.4x | 13/13 checks (1 hosts, 2 tasks, idempotent (run2=0), live-oracle 363.4x (5.1ms vs 1847ms)) |
| `145_module_copy_validate_pass_and_reject_live` | modules | PASS | 11/11 | 25.17 | 3245 | 128.9x | 11/11 checks (1 hosts, 3 tasks, live-oracle 128.9x (25.2ms vs 3245ms)) |
| `146_module_template_validate_json_and_sh_live` | modules | PASS | 11/11 | 141.41 | 3511 | 24.8x | 11/11 checks (1 hosts, 3 tasks, live-oracle 24.8x (141.4ms vs 3511ms)) |
| `147_module_copy_template_backup_and_validate_live` | modules | PASS | 25/25 | 86.61 | 4813 | 55.6x | 25/25 checks (1 hosts, check+diff clean, 2 tasks, idempotent (run2=0), live-oracle 55.6x (86.6ms vs 4813ms)) |
| `148_module_archive_tar_gz_idempotent_live` | modules | PASS | 16/16 | 46.48 | 4799 | 103.2x | 16/16 checks (1 hosts, 4 tasks, idempotent (run2=0), live-oracle 103.2x (46.5ms vs 4799ms)) |
| `149_module_archive_zip_and_exclude_live` | modules | PASS | 16/16 | 13.10 | 4321 | 329.8x | 16/16 checks (1 hosts, 4 tasks, idempotent (run2=0), live-oracle 329.8x (13.1ms vs 4321ms)) |
| `150_module_archive_multi_path_glob_and_tar_live` | modules | PASS | 16/16 | 15.64 | 4515 | 288.7x | 16/16 checks (1 hosts, 4 tasks, idempotent (run2=0), live-oracle 288.7x (15.6ms vs 4515ms)) |
| `151_module_file_hardlink_and_force_replace_live` | modules | PASS | 15/15 | 8.19 | 3205 | 391.5x | 15/15 checks (1 hosts, 4 tasks, idempotent (run2=0), live-oracle 391.5x (8.2ms vs 3205ms)) |
| `152_module_file_recurse_directory_modes_live` | modules | PASS | 17/17 | 4.09 | 1689 | 413.2x | 17/17 checks (1 hosts, 1 tasks, idempotent (run2=0), live-oracle 413.2x (4.1ms vs 1689ms)) |
| `153_module_systemd_service_unit_dropin_enable_mask` | modules | PASS | 15/15 | 0.99 | - | - | 15/15 checks (1 hosts, check+diff clean, 3 tasks, idempotent (run2=0)) |
| `154_ssh_live_copy_validate_file_hard_and_recurse` | ssh | PASS | 8/8 | 959.13 | 8588 | 9.0x | 8/8 checks (LIVE Docker OpenSSH parity, 7 tasks, idempotent (run2=0), live-oracle 9.0x (959.1ms vs 8588ms)) |
| `155_jinja2_filter_subelements_nested_skip_missing_live` | templates | PASS | 14/14 | 6.78 | 2502 | 369.0x | 14/14 checks (1 hosts, 1 tasks, idempotent (run2=0), live-oracle 369.0x (6.8ms vs 2502ms)) |
| `156_jinja2_filter_product_zip_zip_longest_live` | templates | PASS | 14/14 | 9.75 | 2527 | 259.1x | 14/14 checks (1 hosts, 1 tasks, idempotent (run2=0), live-oracle 259.1x (9.8ms vs 2527ms)) |
| `157_jinja2_filter_path_splitext_expanduser_relpath_realpath_live` | templates | PASS | 14/14 | 4.04 | 2518 | 623.5x | 14/14 checks (1 hosts, 1 tasks, idempotent (run2=0), live-oracle 623.5x (4.0ms vs 2518ms)) |
| `158_jinja2_filter_urlsplit_components_and_ipv6_live` | templates | PASS | 14/14 | 6.74 | 2407 | 357.3x | 14/14 checks (1 hosts, 1 tasks, idempotent (run2=0), live-oracle 357.3x (6.7ms vs 2407ms)) |
| `159_jinja2_filter_human_to_bytes_units_and_bits_live` | templates | PASS | 14/14 | 3.87 | 2635 | 681.6x | 14/14 checks (1 hosts, 1 tasks, idempotent (run2=0), live-oracle 681.6x (3.9ms vs 2635ms)) |
| `160_jinja2_test_version_loose_and_operators_live` | templates | PASS | 14/14 | 3.81 | 2549 | 668.9x | 14/14 checks (1 hosts, 2 tasks, idempotent (run2=0), live-oracle 668.9x (3.8ms vs 2549ms)) |
| `161_jinja2_test_version_semver_strict_pep440_live` | templates | PASS | 14/14 | 7.75 | 2337 | 301.5x | 14/14 checks (1 hosts, 2 tasks, idempotent (run2=0), live-oracle 301.5x (7.8ms vs 2337ms)) |
| `162_jinja2_filter_json_query_dotpath_wildcards_filters_live` | templates | PASS | 14/14 | 6.29 | 3196 | 508.0x | 14/14 checks (1 hosts, 1 tasks, idempotent (run2=0), live-oracle 508.0x (6.3ms vs 3196ms)) |
| `163_playbook_end_to_end_git_validate_version_gate_live` | playbook | PASS | 17/17 | 49.77 | 5247 | 105.4x | 17/17 checks (1 hosts, 4 tasks, idempotent (run2=0), live-oracle 105.4x (49.8ms vs 5247ms)) |
| `164_ssh_live_full_pass8_production_deploy_stack` | ssh | PASS | 8/8 | 993.67 | 9312 | 9.4x | 8/8 checks (LIVE Docker OpenSSH parity, 6 tasks, idempotent (run2=0), live-oracle 9.4x (993.7ms vs 9312ms)) |

## Running with Live Upstream Oracle

To diff `ansible-rs` live against upstream `ansible/ansible` (`ansible-playbook`, `ansible-inventory`, `ansible-vault`):

```bash
# Option 1: with local oracle/.venv or host ansible-core installed
cargo run -p ansible_rs-parity -- verify --strict --live-oracle

# Option 2: with a local Docker image containing ansible-core
ANSIBLE_ORACLE_IMAGE=cytopia/ansible:latest cargo run -p ansible_rs-parity -- verify --live-oracle
```
