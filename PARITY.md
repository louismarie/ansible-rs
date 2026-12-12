# Parity Scoreboard — ansible-rs

Upstream target: `ansible/ansible (`ansible-playbook`, Python)`  
Oracle command: `ansible-playbook -i inventory.ini playbook.yml --check --diff`  
Live oracle status: not requested (unavailable (no host `ansible-playbook` or `oracle/.venv` detected; verified against recorded upstream corpus))

**Recorded Corpus Score:** `242/242` (100.0%) — `2966/2966` individual behavioral assertions passed

| Case | Category | Status | Assertions | Rust (ms) | Oracle (ms) | Speedup | Detail |
|---|---|---|---:|---:|---:|---:|---|
| `01_inventory_and_vars` | inventory | PASS | 21/21 | 3.87 | - | - | 21/21 checks (2 hosts, 2 tasks, idempotent (run2=0)) |
| `02_conditionals_and_loops` | playbook | PASS | 19/19 | 2.27 | - | - | 19/19 checks (2 hosts, 6 tasks) |
| `03_ini_host_ranges` | inventory | PASS | 37/37 | 3.72 | - | - | 37/37 checks (18 hosts) |
| `04_yaml_inventory_hierarchy` | inventory | PASS | 24/24 | 0.38 | - | - | 24/24 checks (4 hosts) |
| `05_variable_precedence` | precedence | PASS | 4/4 | 0.55 | - | - | 4/4 checks (1 hosts, 1 tasks) |
| `06_host_pattern_algebra` | patterns | PASS | 17/17 | 31.88 | - | - | 17/17 checks (5 hosts, 2 tasks) |
| `07_jinja2_ansible_filters` | templates | PASS | 13/13 | 2.53 | - | - | 13/13 checks (1 hosts) |
| `08_set_fact_and_register` | playbook | PASS | 6/6 | 1.59 | - | - | 6/6 checks (1 hosts, 3 tasks) |
| `09_handlers_dedup_and_order` | handlers | PASS | 7/7 | 4.32 | - | - | 7/7 checks (1 hosts, 3 tasks, 3 handlers, idempotent (run2=0)) |
| `10_tags_and_skip_tags` | playbook | PASS | 8/8 | 0.21 | - | - | 8/8 checks (1 hosts, 2 tasks) |
| `11_block_rescue_always` | playbook | PASS | 7/7 | 1.25 | - | - | 7/7 checks (1 hosts, 6 tasks) |
| `12_module_file_states` | modules | PASS | 14/14 | 3.47 | - | - | 14/14 checks (1 hosts, 5 tasks, idempotent (run2=0)) |
| `13_module_copy_check_diff` | modules | PASS | 21/21 | 1.01 | - | - | 21/21 checks (1 hosts, check+diff clean, 2 tasks, idempotent (run2=0)) |
| `14_module_template_check_diff` | modules | PASS | 18/18 | 0.40 | - | - | 18/18 checks (1 hosts, check+diff clean, 1 tasks, idempotent (run2=0)) |
| `15_module_lineinfile_idempotent` | modules | PASS | 16/16 | 2.03 | - | - | 16/16 checks (1 hosts, check+diff clean, 4 tasks, idempotent (run2=0)) |
| `16_module_stat_command_e2e` | idempotency | PASS | 14/14 | 30.55 | - | - | 14/14 checks (1 hosts, 7 tasks, 1 handlers, idempotent (run2=0)) |
| `17_vault_aes256_cross_interop` | vault | PASS | 8/8 | 3388.24 | - | - | 8/8 checks (1 hosts, vault AES256 OK) |
| `18_vault_inline_yaml_playbook` | vault | PASS | 12/12 | 0.50 | - | - | 12/12 checks (1 hosts, 1 tasks, idempotent (run2=0)) |
| `19_roles_precedence_and_templates` | roles | PASS | 16/16 | 2.28 | - | - | 16/16 checks (1 hosts, 2 tasks, 1 handlers, idempotent (run2=0)) |
| `20_include_and_import_tasks` | includes | PASS | 16/16 | 4.17 | - | - | 16/16 checks (1 hosts, 3 tasks, idempotent (run2=0)) |
| `21_block_rescue_always_fail` | playbook | PASS | 17/17 | 0.90 | - | - | 17/17 checks (1 hosts, 5 tasks) |
| `22_ansible_facts_gathering` | facts | PASS | 14/14 | 66.23 | - | - | 14/14 checks (1 hosts, 3 tasks, idempotent (run2=0)) |
| `23_module_blockinfile_idempotent` | modules | PASS | 14/14 | 0.55 | - | - | 14/14 checks (1 hosts, check+diff clean, 2 tasks, idempotent (run2=0)) |
| `24_module_replace_check_diff` | modules | PASS | 12/12 | 1.84 | - | - | 12/12 checks (1 hosts, check+diff clean, 1 tasks, idempotent (run2=0)) |
| `25_module_ini_file_idempotent` | modules | PASS | 12/12 | 11.77 | - | - | 12/12 checks (1 hosts, check+diff clean, 3 tasks, idempotent (run2=0)) |
| `26_module_tempfile_and_cleanup` | modules | PASS | 3/3 | 1.03 | - | - | 3/3 checks (1 hosts, 5 tasks) |
| `27_meta_flush_handlers_multi_phase` | handlers | PASS | 13/13 | 1.19 | - | - | 13/13 checks (1 hosts, 3 tasks, 1 handlers, idempotent (run2=0)) |
| `28_module_uri_mock_http` | modules | PASS | 9/9 | 12.99 | - | - | 9/9 checks (1 hosts, 4 tasks, idempotent (run2=0)) |
| `29_inventory_json_complex_diff` | inventory | PASS | 31/31 | 339.25 | - | - | 31/31 checks (6 hosts) |
| `30_fleet_500_hosts_50_tasks_scale` | scale | PASS | 3/3 | 3405.53 | - | - | 3/3 checks (500 hosts, 25000 tasks) |
| `31_lookup_env_file_template` | templates | PASS | 9/9 | 72.78 | - | - | 9/9 checks (1 hosts, 3 tasks, idempotent (run2=0)) |
| `32_delegate_to_and_run_once` | playbook | PASS | 24/24 | 9.89 | - | - | 24/24 checks (3 hosts, 8 tasks, idempotent (run2=0)) |
| `33_until_retries_polling` | playbook | PASS | 6/6 | 150.16 | - | - | 6/6 checks (1 hosts, 3 tasks) |
| `34_loop_control_and_ansible_loop` | playbook | PASS | 15/15 | 1.75 | - | - | 15/15 checks (1 hosts, 2 tasks, idempotent (run2=0)) |
| `35_vars_files_and_encrypted_vault_vars` | vault | PASS | 9/9 | 759.84 | - | - | 9/9 checks (1 hosts, 2 tasks, idempotent (run2=0)) |
| `36_import_playbook_multi_play` | includes | PASS | 21/21 | 2.54 | - | - | 21/21 checks (2 hosts, 4 tasks, idempotent (run2=0)) |
| `37_changed_and_failed_when_expressions` | playbook | PASS | 13/13 | 145.62 | - | - | 13/13 checks (1 hosts, 6 tasks) |
| `38_module_shell_vs_command` | modules | PASS | 8/8 | 179.50 | - | - | 8/8 checks (1 hosts, 5 tasks, idempotent (run2=0)) |
| `39_module_find_and_register` | modules | PASS | 9/9 | 2.32 | - | - | 9/9 checks (1 hosts, 5 tasks, idempotent (run2=0)) |
| `40_module_slurp_and_b64decode` | modules | PASS | 9/9 | 0.70 | - | - | 9/9 checks (1 hosts, 3 tasks, idempotent (run2=0)) |
| `41_module_fetch_and_unarchive` | modules | PASS | 12/12 | 4.88 | - | - | 12/12 checks (1 hosts, 4 tasks, idempotent (run2=0)) |
| `42_module_get_url_checksum_idempotent` | modules | PASS | 11/11 | 21.80 | - | - | 11/11 checks (1 hosts, 4 tasks, idempotent (run2=0)) |
| `43_nested_role_dependencies_meta` | roles | PASS | 9/9 | 3.02 | - | - | 9/9 checks (1 hosts, 5 tasks, idempotent (run2=0)) |
| `44_live_ssh_container_multi_task` | ssh | PASS | 14/14 | 5.35 | - | - | 14/14 checks (mock-ssh transport, 12 tasks, 9 remote cmds, idempotent (run2=0)) |
| `45_stress_1000_hosts_template_fleet` | scale | PASS | 3/3 | 1437.94 | - | - | 3/3 checks (1000 hosts, 10000 tasks) |
| `46_no_log_vault_secret_redaction` | vault | PASS | 19/19 | 0.98 | - | - | 19/19 checks (1 hosts, check+diff clean, 5 tasks, idempotent (run2=0)) |
| `47_variable_precedence_set_fact_and_extra_vars` | precedence | PASS | 9/9 | 1.96 | - | - | 9/9 checks (1 hosts, 3 tasks, idempotent (run2=0)) |
| `48_when_truthiness_and_defined_semantics` | playbook | PASS | 26/26 | 3.28 | - | - | 26/26 checks (1 hosts, 17 tasks, idempotent (run2=0)) |
| `49_lineinfile_blockinfile_adversarial_edges` | modules | PASS | 26/26 | 4.62 | - | - | 26/26 checks (1 hosts, check+diff clean, 9 tasks, idempotent (run2=0)) |
| `50_copy_template_symlinks_binary_modes` | modules | PASS | 41/41 | 1.67 | - | - | 41/41 checks (1 hosts, check+diff clean, 7 tasks, idempotent (run2=0)) |
| `51_block_rescue_always_include_and_any_errors_fatal` | playbook | PASS | 30/30 | 60.72 | - | - | 30/30 checks (2 hosts, 10 tasks) |
| `52_ssh_adversarial_quoting_and_filenames` | ssh | PASS | 16/16 | 7.72 | - | - | 16/16 checks (mock-ssh transport, 9 tasks, 5 remote cmds, idempotent (run2=0)) |
| `53_module_replace_backup_and_scoping` | modules | PASS | 12/12 | 1.65 | - | - | 12/12 checks (1 hosts, check+diff clean, 4 tasks, idempotent (run2=0)) |
| `54_module_unarchive_zip_and_creates` | modules | PASS | 13/13 | 3.89 | - | - | 13/13 checks (1 hosts, 4 tasks, idempotent (run2=0)) |
| `55_module_unarchive_zip_slip_rejection` | security | PASS | 8/8 | 2.73 | - | - | 8/8 checks (1 hosts, 4 tasks) |
| `56_module_get_url_guards_and_force_skip` | modules | PASS | 14/14 | 19.70 | - | - | 14/14 checks (1 hosts, 5 tasks, idempotent (run2=0)) |
| `57_module_uri_rest_methods_and_changed_when` | modules | PASS | 5/5 | 26.82 | - | - | 5/5 checks (1 hosts, 6 tasks) |
| `58_module_wait_for_port_file_regex` | modules | PASS | 9/9 | 1009.49 | - | - | 9/9 checks (1 hosts, 7 tasks, idempotent (run2=0)) |
| `59_module_cron_idempotent_lifecycle` | modules | PASS | 12/12 | 3.28 | - | - | 12/12 checks (1 hosts, check+diff clean, 3 tasks, idempotent (run2=0)) |
| `60_jinja2_complete_filter_pipeline` | templates | PASS | 23/23 | 7.39 | - | - | 23/23 checks (1 hosts, 3 tasks, idempotent (run2=0)) |
| `61_serial_rolling_batches_and_percentages` | playbook | PASS | 26/26 | 4.24 | - | - | 26/26 checks (4 hosts, 7 tasks, 4 handlers, idempotent (run2=0)) |
| `62_serial_max_fail_percentage_abort` | playbook | PASS | 12/12 | 0.52 | - | - | 12/12 checks (4 hosts, 2 tasks) |
| `63_serial_max_fail_percentage_within_limit` | playbook | PASS | 23/23 | 3.40 | - | - | 23/23 checks (4 hosts, 7 tasks) |
| `64_delegate_to_run_once_advanced` | playbook | PASS | 14/14 | 1.31 | - | - | 14/14 checks (4 hosts, 5 tasks, idempotent (run2=0)) |
| `65_cli_limit_tags_skip_tags_start_at_task` | playbook | PASS | 15/15 | 0.85 | - | - | 15/15 checks (3 hosts, 2 tasks, idempotent (run2=0)) |
| `66_ssh_become_and_production_modules_live` | ssh | PASS | 13/13 | 3.60 | - | - | 13/13 checks (mock-ssh transport, 12 tasks, 12 remote cmds, idempotent (run2=0)) |
| `67_module_assemble_fragments_and_delimiter` | modules | PASS | 19/19 | 1.29 | - | - | 19/19 checks (1 hosts, check+diff clean, 3 tasks, idempotent (run2=0)) |
| `68_module_find_recursive_contains_size` | modules | PASS | 9/9 | 4.55 | - | - | 9/9 checks (1 hosts, 5 tasks, idempotent (run2=0)) |
| `69_module_slurp_and_binary_base64` | modules | PASS | 7/7 | 8.19 | - | - | 7/7 checks (1 hosts, 5 tasks) |
| `70_module_tempfile_file_and_dir_modes` | modules | PASS | 6/6 | 2.47 | - | - | 6/6 checks (1 hosts, 8 tasks) |
| `71_module_fetch_flat_and_nested_local` | modules | PASS | 10/10 | 2.75 | - | - | 10/10 checks (1 hosts, 5 tasks, idempotent (run2=0)) |
| `72_meta_end_host_end_play_noop_flush` | playbook | PASS | 16/16 | 0.83 | - | - | 16/16 checks (1 hosts, 2 tasks, 1 handlers, idempotent (run2=0)) |
| `73_inventory_cli_list_graph_host_static` | inventory | PASS | 20/20 | 0.18 | - | - | 20/20 checks (3 hosts) |
| `74_inventory_dynamic_executable_script` | inventory | PASS | 36/36 | 3.84 | - | - | 36/36 checks (3 hosts, 2 tasks, idempotent (run2=0)) |
| `75_vault_multi_id_and_rekey_live_interop` | vault | PASS | 12/12 | 7028.76 | - | - | 12/12 checks (1 hosts, vault-id + rekey OK) |
| `76_vault_inline_group_host_vars_multi_id` | vault | PASS | 24/24 | 2.10 | - | - | 24/24 checks (1 hosts, check+diff clean, 2 tasks, idempotent (run2=0)) |
| `77_lint_playbook_static_analysis_rules` | lint | PASS | 18/18 | 0.96 | - | - | 18/18 checks (1 hosts, 3 lint checks) |
| `78_ssh_live_fetch_slurp_find_tempfile` | ssh | PASS | 13/13 | 8.67 | - | - | 13/13 checks (mock-ssh transport, 12 tasks, 10 remote cmds, idempotent (run2=0)) |
| `79_ssh_live_assemble_remote_and_controller` | ssh | PASS | 12/12 | 3.64 | - | - | 12/12 checks (mock-ssh transport, 8 tasks, 8 remote cmds, idempotent (run2=0)) |
| `80_module_assemble_vault_decrypt_and_backup` | modules | PASS | 13/13 | 306.38 | - | - | 13/13 checks (1 hosts, check+diff clean, 2 tasks) |
| `81_meta_end_host_multi_host_selective` | playbook | PASS | 32/32 | 9.17 | - | - | 32/32 checks (3 hosts, 5 tasks, 2 handlers, idempotent (run2=0)) |
| `82_cli_playbook_multi_vault_id_end_to_end` | vault | PASS | 16/16 | 306.58 | - | - | 16/16 checks (1 hosts, 5 tasks, idempotent (run2=0)) |
| `83_adhoc_host_patterns_and_ping_live` | adhoc | PASS | 27/27 | 4.94 | - | - | 27/27 checks (4 hosts, 5 adhoc checks) |
| `84_adhoc_command_shell_raw_live` | adhoc | PASS | 27/27 | 88.66 | - | - | 27/27 checks (3 hosts, 4 adhoc checks) |
| `85_adhoc_copy_file_stat_check_diff_live` | adhoc | PASS | 20/20 | 1.65 | - | - | 20/20 checks (1 hosts, 5 adhoc checks) |
| `86_adhoc_setup_filter_and_local_facts_live` | adhoc | PASS | 18/18 | 158.18 | - | - | 18/18 checks (1 hosts, 4 adhoc checks) |
| `87_setup_facts_core_keys_and_filter_live` | facts | PASS | 16/16 | 142.97 | - | - | 16/16 checks (1 hosts, 4 tasks, idempotent (run2=0)) |
| `88_setup_custom_local_facts_json_ini_live` | facts | PASS | 9/9 | 69.45 | - | - | 9/9 checks (1 hosts, 3 tasks, idempotent (run2=0)) |
| `89_setup_filtered_merge_preserves_facts_live` | facts | PASS | 9/9 | 127.07 | - | - | 9/9 checks (1 hosts, 6 tasks, idempotent (run2=0)) |
| `90_module_raw_local_and_check_mode_live` | modules | PASS | 9/9 | 48.33 | - | - | 9/9 checks (1 hosts, 5 tasks, idempotent (run2=0)) |
| `91_module_assert_list_quiet_fail_rescue_live` | modules | PASS | 10/10 | 1.05 | - | - | 10/10 checks (1 hosts, 4 tasks, idempotent (run2=0)) |
| `92_module_ini_file_advanced_backup_sectionless` | modules | PASS | 15/15 | 22.00 | - | - | 15/15 checks (1 hosts, check+diff clean, 5 tasks, idempotent (run2=0)) |
| `93_module_patch_unified_diff_strip_idempotent` | modules | PASS | 12/12 | 3.26 | - | - | 12/12 checks (1 hosts, check+diff clean, 2 tasks, idempotent (run2=0)) |
| `94_module_patch_remote_src_reverse_and_errors` | modules | PASS | 6/6 | 1.13 | - | - | 6/6 checks (1 hosts, 5 tasks) |
| `95_role_meta_diamond_and_allow_duplicates_live` | roles | PASS | 9/9 | 1.69 | - | - | 9/9 checks (1 hosts, 8 tasks, idempotent (run2=0)) |
| `96_role_meta_parameterized_dedup_and_handlers_live` | roles | PASS | 15/15 | 1.55 | - | - | 15/15 checks (1 hosts, 3 tasks, 2 handlers, idempotent (run2=0)) |
| `97_role_meta_circular_dependency_rejected_live` | roles | PASS | 2/2 | 0.22 | - | - | 2/2 checks (1 hosts, rejected playbook error cleanly) |
| `98_galaxy_requirements_and_dag_check` | roles | PASS | 9/9 | 12.40 | - | - | 9/9 checks (1 hosts, 3 galaxy checks) |
| `99_ssh_live_setup_facts_and_ansible_local` | ssh | PASS | 8/8 | 372.59 | - | - | 8/8 checks (mock-ssh transport, 7 tasks, 8 remote cmds, idempotent (run2=0)) |
| `100_ssh_live_raw_ping_and_assert_suite` | ssh | PASS | 6/6 | 12.89 | - | - | 6/6 checks (mock-ssh transport, 6 tasks, 5 remote cmds, idempotent (run2=0)) |
| `101_module_ping_and_assert_conditionals_live` | modules | PASS | 10/10 | 1.29 | - | - | 10/10 checks (1 hosts, 6 tasks, idempotent (run2=0)) |
| `102_multi_play_fullstack_roles_facts_raw_assert_live` | playbook | PASS | 15/15 | 156.34 | - | - | 15/15 checks (3 hosts, 16 tasks, 2 handlers, idempotent (run2=0)) |
| `103_adhoc_forks_and_limit_complex_patterns_live` | adhoc | PASS | 11/11 | 9.38 | - | - | 11/11 checks (6 hosts, 2 adhoc checks) |
| `104_setup_facts_multi_host_hostvars_template_live` | facts | PASS | 13/13 | 108.76 | - | - | 13/13 checks (2 hosts, 5 tasks, idempotent (run2=0)) |
| `105_role_meta_conditional_and_tagged_deps_live` | roles | PASS | 10/10 | 1.12 | - | - | 10/10 checks (1 hosts, 3 tasks, idempotent (run2=0)) |
| `106_block_rescue_assert_and_raw_recovery_live` | playbook | PASS | 10/10 | 49.12 | - | - | 10/10 checks (1 hosts, 6 tasks, idempotent (run2=0)) |
| `107_serial_rolling_roles_and_facts_live` | playbook | PASS | 33/33 | 263.36 | - | - | 33/33 checks (4 hosts, 12 tasks, 4 handlers, idempotent (run2=0)) |
| `108_ssh_live_fullstack_facts_roles_raw_assemble` | ssh | PASS | 9/9 | 298.61 | - | - | 9/9 checks (mock-ssh transport, 12 tasks, 14 remote cmds, idempotent (run2=0)) |
| `109_raw_ping_assert_check_mode_live` | modules | PASS | 4/4 | 0.49 | - | - | 4/4 checks (1 hosts, 3 tasks) |
| `110_loop_with_items_flatten_vs_with_list_live` | playbook | PASS | 8/8 | 3.20 | - | - | 8/8 checks (1 hosts, 5 tasks, idempotent (run2=0)) |
| `111_loop_with_dict_key_value_live` | playbook | PASS | 11/11 | 1.48 | - | - | 11/11 checks (1 hosts, 3 tasks, idempotent (run2=0)) |
| `112_loop_with_indexed_items_live` | playbook | PASS | 14/14 | 3.70 | - | - | 14/14 checks (1 hosts, 3 tasks, idempotent (run2=0)) |
| `113_loop_with_together_unbalanced_live` | playbook | PASS | 12/12 | 1.72 | - | - | 12/12 checks (1 hosts, 3 tasks, idempotent (run2=0)) |
| `114_loop_with_subelements_nested_skip_missing_live` | playbook | PASS | 12/12 | 3.30 | - | - | 12/12 checks (1 hosts, 3 tasks, idempotent (run2=0)) |
| `115_loop_with_fileglob_controller_files_live` | playbook | PASS | 12/12 | 1.02 | - | - | 12/12 checks (1 hosts, 3 tasks, idempotent (run2=0)) |
| `116_loop_with_sequence_kv_and_shortcuts_live` | playbook | PASS | 12/12 | 5.09 | - | - | 12/12 checks (1 hosts, 6 tasks, idempotent (run2=0)) |
| `117_loop_with_all_combined_and_loop_control_live` | playbook | PASS | 18/18 | 2.81 | - | - | 18/18 checks (1 hosts, 5 tasks, idempotent (run2=0)) |
| `118_module_authorized_key_present_absent_options_live` | modules | PASS | 13/13 | 3.67 | - | - | 13/13 checks (1 hosts, check+diff clean, 2 tasks, idempotent (run2=0)) |
| `119_module_authorized_key_exclusive_multi_key_live` | modules | PASS | 14/14 | 0.50 | - | - | 14/14 checks (1 hosts, check+diff clean, 1 tasks, idempotent (run2=0)) |
| `120_module_known_hosts_present_absent_multitype_live` | modules | PASS | 14/14 | 1.25 | - | - | 14/14 checks (1 hosts, check+diff clean, 4 tasks, idempotent (run2=0)) |
| `121_module_known_hosts_hash_host_and_errors_live` | modules | PASS | 6/6 | 1.58 | - | - | 6/6 checks (1 hosts, 8 tasks) |
| `122_module_sysctl_present_absent_dedup_live` | modules | PASS | 8/8 | 0.78 | - | - | 8/8 checks (1 hosts, 3 tasks, idempotent (run2=0)) |
| `123_module_sysctl_multi_params_with_dict_live` | modules | PASS | 8/8 | 1.27 | - | - | 8/8 checks (1 hosts, 1 tasks, idempotent (run2=0)) |
| `124_plan_static_multi_play_roles_tags_live` | plan | PASS | 21/21 | 1.49 | - | - | 21/21 checks (3 hosts, 6 tasks, plan OK, idempotent (run2=0)) |
| `125_junit_xml_ok_changed_skipped_rescue_live` | junit | PASS | 22/22 | 2.78 | - | - | 22/22 checks (2 hosts, 8 tasks, 2 handlers, junit-xml OK) |
| `126_junit_xml_no_log_secret_redaction_live` | junit | PASS | 14/14 | 2.04 | - | - | 14/14 checks (1 hosts, 3 tasks, junit-xml OK, idempotent (run2=0)) |
| `127_ssh_live_controlmaster_multitask_with_loops` | ssh | PASS | 15/15 | 7.73 | - | - | 15/15 checks (mock-ssh transport, 7 tasks, 13 remote cmds, idempotent (run2=0)) |
| `128_ssh_live_authorized_key_and_known_hosts` | ssh | PASS | 7/7 | 1.68 | - | - | 7/7 checks (mock-ssh transport, 6 tasks, 6 remote cmds, idempotent (run2=0)) |
| `129_ssh_live_sysctl_and_hardening_stack` | ssh | PASS | 8/8 | 388.44 | - | - | 8/8 checks (mock-ssh transport, 7 tasks, 10 remote cmds, idempotent (run2=0)) |
| `130_loop_with_sequence_hex_octal_negative_live` | playbook | PASS | 9/9 | 4.27 | - | - | 9/9 checks (1 hosts, 6 tasks, idempotent (run2=0)) |
| `131_loop_with_subelements_dict_source_and_error_live` | playbook | PASS | 12/12 | 6.17 | - | - | 12/12 checks (1 hosts, 3 tasks, idempotent (run2=0)) |
| `132_fullstack_with_loops_system_modules_plan_junit_live` | playbook | PASS | 33/33 | 8.81 | - | - | 33/33 checks (2 hosts, check+diff clean, 8 tasks, plan OK, junit-xml OK, idempotent (run2=0)) |
| `133_config_ansible_cfg_defaults_and_ssh_live` | config | PASS | 14/14 | 0.34 | - | - | 14/14 checks (1 hosts, ansible.cfg OK) |
| `134_config_env_overrides_precedence_live` | config | PASS | 6/6 | 0.06 | - | - | 6/6 checks (1 hosts, ansible.cfg OK) |
| `135_config_roles_path_and_gathering_explicit_live` | config | PASS | 7/7 | 2.47 | - | - | 7/7 checks (1 hosts, ansible.cfg OK, 2 tasks, idempotent (run2=0)) |
| `136_config_gathering_implicit_and_fact_path_live` | config | PASS | 8/8 | 273.58 | - | - | 8/8 checks (1 hosts, ansible.cfg OK, 3 tasks, idempotent (run2=0)) |
| `137_config_vault_password_file_and_callback_live` | config | PASS | 9/9 | 0.12 | - | - | 9/9 checks (1 hosts, ansible.cfg OK) |
| `138_module_git_clone_branch_and_idempotent_live` | modules | PASS | 12/12 | 531.30 | - | - | 12/12 checks (1 hosts, check+diff clean, 2 tasks, idempotent (run2=0)) |
| `139_module_git_checkout_tag_and_branch_switch_live` | modules | PASS | 9/9 | 1388.11 | - | - | 9/9 checks (1 hosts, 3 tasks, idempotent (run2=0)) |
| `140_module_git_exact_commit_sha_and_depth_live` | modules | PASS | 7/7 | 1190.84 | - | - | 7/7 checks (1 hosts, 3 tasks, idempotent (run2=0)) |
| `141_module_git_update_false_and_force_reset_live` | modules | PASS | 5/5 | 1524.38 | - | - | 5/5 checks (1 hosts, 8 tasks) |
| `142_module_git_check_diff_and_clone_false_live` | modules | PASS | 9/9 | 1038.04 | - | - | 9/9 checks (1 hosts, check+diff clean, 3 tasks) |
| `143_ssh_live_git_clone_tag_and_wait_for_connection` | ssh | PASS | 2/2 | 871.15 | - | - | 2/2 checks (offline local git fallback, 6 tasks, idempotent (run2=0)) |
| `144_module_wait_for_connection_local_live` | modules | PASS | 6/6 | 0.45 | - | - | 6/6 checks (1 hosts, 2 tasks, idempotent (run2=0)) |
| `145_module_copy_validate_pass_and_reject_live` | modules | PASS | 6/6 | 97.87 | - | - | 6/6 checks (1 hosts, 3 tasks) |
| `146_module_template_validate_json_and_sh_live` | modules | PASS | 6/6 | 217.75 | - | - | 6/6 checks (1 hosts, 3 tasks) |
| `147_module_copy_template_backup_and_validate_live` | modules | PASS | 14/14 | 302.75 | - | - | 14/14 checks (1 hosts, check+diff clean, 2 tasks, idempotent (run2=0)) |
| `148_module_archive_tar_gz_idempotent_live` | modules | PASS | 10/10 | 66.88 | - | - | 10/10 checks (1 hosts, 4 tasks, idempotent (run2=0)) |
| `149_module_archive_zip_and_exclude_live` | modules | PASS | 10/10 | 2.90 | - | - | 10/10 checks (1 hosts, 4 tasks, idempotent (run2=0)) |
| `150_module_archive_multi_path_glob_and_tar_live` | modules | PASS | 10/10 | 47.04 | - | - | 10/10 checks (1 hosts, 4 tasks, idempotent (run2=0)) |
| `151_module_file_hardlink_and_force_replace_live` | modules | PASS | 8/8 | 3.80 | - | - | 8/8 checks (1 hosts, 4 tasks, idempotent (run2=0)) |
| `152_module_file_recurse_directory_modes_live` | modules | PASS | 10/10 | 0.82 | - | - | 10/10 checks (1 hosts, 1 tasks, idempotent (run2=0)) |
| `153_module_systemd_service_unit_dropin_enable_mask` | modules | PASS | 15/15 | 3.56 | - | - | 15/15 checks (1 hosts, check+diff clean, 3 tasks, idempotent (run2=0)) |
| `154_ssh_live_copy_validate_file_hard_and_recurse` | ssh | PASS | 2/2 | 335.42 | - | - | 2/2 checks (offline local git fallback, 7 tasks, idempotent (run2=0)) |
| `155_jinja2_filter_subelements_nested_skip_missing_live` | templates | PASS | 7/7 | 2.40 | - | - | 7/7 checks (1 hosts, 1 tasks, idempotent (run2=0)) |
| `156_jinja2_filter_product_zip_zip_longest_live` | templates | PASS | 7/7 | 0.78 | - | - | 7/7 checks (1 hosts, 1 tasks, idempotent (run2=0)) |
| `157_jinja2_filter_path_splitext_expanduser_relpath_realpath_live` | templates | PASS | 7/7 | 0.57 | - | - | 7/7 checks (1 hosts, 1 tasks, idempotent (run2=0)) |
| `158_jinja2_filter_urlsplit_components_and_ipv6_live` | templates | PASS | 7/7 | 0.46 | - | - | 7/7 checks (1 hosts, 1 tasks, idempotent (run2=0)) |
| `159_jinja2_filter_human_to_bytes_units_and_bits_live` | templates | PASS | 7/7 | 0.45 | - | - | 7/7 checks (1 hosts, 1 tasks, idempotent (run2=0)) |
| `160_jinja2_test_version_loose_and_operators_live` | templates | PASS | 7/7 | 0.78 | - | - | 7/7 checks (1 hosts, 2 tasks, idempotent (run2=0)) |
| `161_jinja2_test_version_semver_strict_pep440_live` | templates | PASS | 7/7 | 22.34 | - | - | 7/7 checks (1 hosts, 2 tasks, idempotent (run2=0)) |
| `162_jinja2_filter_json_query_dotpath_wildcards_filters_live` | templates | PASS | 7/7 | 1.60 | - | - | 7/7 checks (1 hosts, 1 tasks, idempotent (run2=0)) |
| `163_playbook_end_to_end_git_validate_version_gate_live` | playbook | PASS | 10/10 | 318.00 | - | - | 10/10 checks (1 hosts, 4 tasks, idempotent (run2=0)) |
| `164_ssh_live_full_pass8_production_deploy_stack` | ssh | PASS | 2/2 | 488.03 | - | - | 2/2 checks (offline local git fallback, 6 tasks, idempotent (run2=0)) |
| `165_module_cron_file_schedule_and_special_times_live` | modules | PASS | 12/12 | 1.90 | - | - | 12/12 checks (1 hosts, check+diff clean, 2 tasks, idempotent (run2=0)) |
| `166_module_cron_env_vars_insertafter_insertbefore_live` | modules | PASS | 5/5 | 1.91 | - | - | 5/5 checks (1 hosts, 7 tasks) |
| `167_module_cron_disabled_toggle_and_marker_adoption_live` | modules | PASS | 11/11 | 1.46 | - | - | 11/11 checks (1 hosts, check+diff clean, 3 tasks, idempotent (run2=0)) |
| `168_module_cron_absent_deletes_empty_file_live` | modules | PASS | 4/4 | 0.62 | - | - | 4/4 checks (1 hosts, 3 tasks) |
| `169_module_cron_validation_errors_live` | modules | PASS | 7/7 | 0.51 | - | - | 7/7 checks (1 hosts, 4 tasks, idempotent (run2=0)) |
| `170_module_cron_mixed_envs_and_jobs_check_diff_live` | modules | PASS | 12/12 | 2.19 | - | - | 12/12 checks (1 hosts, check+diff clean, 4 tasks, idempotent (run2=0)) |
| `171_ssh_live_cron_file_etc_crond_and_user_crontab` | ssh | PASS | 7/7 | 5.68 | - | - | 7/7 checks (mock-ssh transport, 8 tasks, 10 remote cmds, idempotent (run2=0)) |
| `172_module_cron_backup_and_return_lists_live` | modules | PASS | 6/6 | 1.19 | - | - | 6/6 checks (1 hosts, 4 tasks, idempotent (run2=0)) |
| `173_module_unarchive_tar_gz_remote_and_controller_live` | modules | PASS | 9/9 | 5.64 | - | - | 9/9 checks (1 hosts, 3 tasks, idempotent (run2=0)) |
| `174_module_unarchive_tar_bz2_and_exclude_live` | modules | PASS | 10/10 | 7.37 | - | - | 10/10 checks (1 hosts, 1 tasks, idempotent (run2=0)) |
| `175_module_unarchive_tar_xz_and_creates_live` | modules | PASS | 9/9 | 5.79 | - | - | 9/9 checks (1 hosts, 3 tasks, idempotent (run2=0)) |
| `176_module_unarchive_zip_exclude_and_mode_live` | modules | PASS | 11/11 | 2.14 | - | - | 11/11 checks (1 hosts, 1 tasks, idempotent (run2=0)) |
| `177_module_unarchive_mode_override_idempotent_live` | modules | PASS | 10/10 | 1.12 | - | - | 10/10 checks (1 hosts, 1 tasks, idempotent (run2=0)) |
| `178_module_unarchive_check_mode_no_mutation_live` | modules | PASS | 8/8 | 1.16 | - | - | 8/8 checks (1 hosts, 4 tasks) |
| `179_module_unarchive_all_four_formats_roundtrip_live` | modules | PASS | 11/11 | 6.32 | - | - | 11/11 checks (1 hosts, 4 tasks, idempotent (run2=0)) |
| `180_ssh_live_unarchive_bz2_xz_zip_exclude_idempotent` | ssh | PASS | 8/8 | 3.10 | - | - | 8/8 checks (mock-ssh transport, 4 tasks, 14 remote cmds, idempotent (run2=0)) |
| `181_module_synchronize_local_push_recursive_perms_live` | modules | PASS | 14/14 | 6.59 | - | - | 14/14 checks (1 hosts, check+diff clean, 2 tasks, idempotent (run2=0)) |
| `182_module_synchronize_local_delete_stale_files_live` | modules | PASS | 15/15 | 2.04 | - | - | 15/15 checks (1 hosts, check+diff clean, 2 tasks, idempotent (run2=0)) |
| `183_module_synchronize_trailing_slash_semantics_live` | modules | PASS | 8/8 | 0.98 | - | - | 8/8 checks (1 hosts, 2 tasks, idempotent (run2=0)) |
| `184_module_synchronize_single_file_and_update_live` | modules | PASS | 12/12 | 0.42 | - | - | 12/12 checks (1 hosts, check+diff clean, 2 tasks, idempotent (run2=0)) |
| `185_module_synchronize_rsync_opts_exclude_live` | modules | PASS | 10/10 | 7.26 | - | - | 10/10 checks (1 hosts, 1 tasks, idempotent (run2=0)) |
| `186_module_synchronize_local_pull_mode_live` | modules | PASS | 9/9 | 0.89 | - | - | 9/9 checks (1 hosts, 1 tasks, idempotent (run2=0)) |
| `187_ssh_live_synchronize_push_delete_perms_idempotent` | ssh | PASS | 8/8 | 2.46 | - | - | 8/8 checks (mock-ssh transport, 2 tasks, 8 remote cmds, idempotent (run2=0)) |
| `188_ssh_live_synchronize_pull_mode_bidirectional` | ssh | PASS | 7/7 | 1.67 | - | - | 7/7 checks (mock-ssh transport, 3 tasks, 6 remote cmds, idempotent (run2=0)) |
| `189_controlflow_nested_block_rescue_always_failed_vars_live` | control_flow | PASS | 8/8 | 1.56 | - | - | 8/8 checks (1 hosts, 5 tasks) |
| `190_controlflow_nested_block_inner_rescued_skips_outer_rescue_live` | control_flow | PASS | 9/9 | 1.31 | - | - | 9/9 checks (1 hosts, 5 tasks) |
| `191_controlflow_block_rescue_inside_role_and_include_tasks_live` | control_flow | PASS | 8/8 | 1.70 | - | - | 8/8 checks (1 hosts, 5 tasks) |
| `192_controlflow_block_rescue_fails_and_always_still_runs_live` | control_flow | PASS | 6/6 | 0.65 | - | - | 6/6 checks (1 hosts, 3 tasks) |
| `193_controlflow_any_errors_fatal_play_and_block_live` | control_flow | PASS | 13/13 | 40.37 | - | - | 13/13 checks (3 hosts, 3 tasks) |
| `194_controlflow_any_errors_fatal_rescued_does_not_abort_live` | control_flow | PASS | 13/13 | 5.21 | - | - | 13/13 checks (2 hosts, 6 tasks) |
| `195_controlflow_max_fail_percentage_threshold_boundary_live` | control_flow | PASS | 20/20 | 4.59 | - | - | 20/20 checks (4 hosts, 10 tasks) |
| `196_controlflow_run_once_delegate_to_and_delegate_facts_true_live` | control_flow | PASS | 15/15 | 1.93 | - | - | 15/15 checks (3 hosts, 5 tasks, idempotent (run2=0)) |
| `197_controlflow_delegate_facts_setup_and_register_live` | control_flow | PASS | 7/7 | 1.51 | - | - | 7/7 checks (2 hosts, 2 tasks, idempotent (run2=0)) |
| `198_controlflow_meta_flush_handlers_and_noop_live` | control_flow | PASS | 8/8 | 0.89 | - | - | 8/8 checks (1 hosts, 3 tasks, 1 handlers, idempotent (run2=0)) |
| `199_controlflow_meta_end_host_inside_block_live` | control_flow | PASS | 11/11 | 1.14 | - | - | 11/11 checks (2 hosts, 2 tasks, idempotent (run2=0)) |
| `200_controlflow_meta_end_play_and_clear_facts_live` | control_flow | PASS | 8/8 | 163.58 | - | - | 8/8 checks (1 hosts, 4 tasks, idempotent (run2=0)) |
| `201_controlflow_changed_when_failed_when_loop_results_live` | control_flow | PASS | 4/4 | 171.24 | - | - | 4/4 checks (1 hosts, 2 tasks) |
| `202_controlflow_loop_failed_when_inside_block_rescue_live` | control_flow | PASS | 6/6 | 79.30 | - | - | 6/6 checks (1 hosts, 3 tasks) |
| `203_playbook_multi_role_web_app_config_local_live` | playbook | PASS | 15/15 | 9.74 | - | - | 15/15 checks (1 hosts, 7 tasks, 1 handlers, idempotent (run2=0)) |
| `204_ssh_live_multi_role_web_app_config_deploy_stack` | ssh | PASS | 11/11 | 7.26 | - | - | 11/11 checks (mock-ssh transport, 8 tasks, 21 remote cmds, idempotent (run2=0)) |
| `205_module_known_hosts_key_rotation_and_comments_live` | modules | PASS | 12/12 | 0.43 | - | - | 12/12 checks (1 hosts, check+diff clean, 2 tasks, idempotent (run2=0)) |
| `206_module_known_hosts_specific_key_absent_and_cert_authority_live` | modules | PASS | 12/12 | 0.54 | - | - | 12/12 checks (1 hosts, check+diff clean, 3 tasks, idempotent (run2=0)) |
| `207_module_known_hosts_hash_host_upgrade_and_absent_key_live` | modules | PASS | 5/5 | 1.06 | - | - | 5/5 checks (1 hosts, 4 tasks) |
| `208_module_known_hosts_loop_fleet_ipv4_ipv6_and_ports_live` | modules | PASS | 12/12 | 1.10 | - | - | 12/12 checks (1 hosts, check+diff clean, 2 tasks, idempotent (run2=0)) |
| `209_ssh_live_known_hosts_rotation_and_hashed_lifecycle` | ssh | PASS | 6/6 | 3.15 | - | - | 6/6 checks (mock-ssh transport, 4 tasks, 4 remote cmds, idempotent (run2=0)) |
| `210_module_ini_file_crud_create_and_modes_live` | modules | PASS | 13/13 | 7.83 | - | - | 13/13 checks (1 hosts, check+diff clean, 3 tasks, idempotent (run2=0)) |
| `211_module_ini_file_exclusive_false_multivalue_live` | modules | PASS | 12/12 | 5.73 | - | - | 12/12 checks (1 hosts, check+diff clean, 2 tasks, idempotent (run2=0)) |
| `212_module_ini_file_modify_inactive_and_ignore_spaces_live` | modules | PASS | 12/12 | 18.41 | - | - | 12/12 checks (1 hosts, check+diff clean, 3 tasks, idempotent (run2=0)) |
| `213_module_ini_file_sectionless_allow_no_value_and_error_rescue_live` | modules | PASS | 9/9 | 20.08 | - | - | 9/9 checks (1 hosts, 7 tasks, idempotent (run2=0)) |
| `214_module_ini_file_backup_and_section_has_values_live` | modules | PASS | 12/12 | 9.14 | - | - | 12/12 checks (1 hosts, check+diff clean, 2 tasks, idempotent (run2=0)) |
| `215_module_ini_file_loop_and_symlink_follow_live` | modules | PASS | 14/14 | 21.60 | - | - | 14/14 checks (1 hosts, check+diff clean, 1 tasks, idempotent (run2=0)) |
| `216_ssh_live_ini_file_multi_section_and_exclusive_modes` | ssh | PASS | 6/6 | 46.77 | - | - | 6/6 checks (mock-ssh transport, 5 tasks, 6 remote cmds, idempotent (run2=0)) |
| `217_module_sysctl_builtin_fqcn_file_mode_crud_live` | modules | PASS | 5/5 | 0.95 | - | - | 5/5 checks (1 hosts, 6 tasks) |
| `218_module_sysctl_boolean_coercion_and_multiword_values_live` | modules | PASS | 8/8 | 4.56 | - | - | 8/8 checks (1 hosts, 4 tasks, idempotent (run2=0)) |
| `219_module_sysctl_comments_semicolons_and_dedup_live` | modules | PASS | 8/8 | 0.98 | - | - | 8/8 checks (1 hosts, 3 tasks, idempotent (run2=0)) |
| `220_module_sysctl_absent_noop_aliases_and_error_rescue_live` | modules | PASS | 10/10 | 0.62 | - | - | 10/10 checks (1 hosts, 5 tasks, idempotent (run2=0)) |
| `221_module_sysctl_loop_multi_dropin_hardening_live` | modules | PASS | 10/10 | 2.94 | - | - | 10/10 checks (1 hosts, 1 tasks, idempotent (run2=0)) |
| `222_ssh_live_sysctl_builtin_file_mode_and_dropins` | ssh | PASS | 6/6 | 0.98 | - | - | 6/6 checks (mock-ssh transport, 5 tasks, 5 remote cmds, idempotent (run2=0)) |
| `223_module_mount_fstab_present_create_and_update_live` | modules | PASS | 8/8 | 0.91 | - | - | 8/8 checks (1 hosts, 2 tasks, idempotent (run2=0)) |
| `224_module_mount_fstab_absent_and_absent_from_fstab_live` | modules | PASS | 8/8 | 1.05 | - | - | 8/8 checks (1 hosts, 3 tasks, idempotent (run2=0)) |
| `225_module_mount_fstab_boot_false_and_noauto_live` | modules | PASS | 8/8 | 1.05 | - | - | 8/8 checks (1 hosts, 3 tasks, idempotent (run2=0)) |
| `226_module_mount_fstab_escaping_spaces_and_ampersands_live` | modules | PASS | 5/5 | 1.38 | - | - | 5/5 checks (1 hosts, 6 tasks) |
| `227_module_mount_fstab_swap_and_4field_canonicalization_live` | modules | PASS | 8/8 | 0.78 | - | - | 8/8 checks (1 hosts, 3 tasks, idempotent (run2=0)) |
| `228_module_mount_fstab_backup_loop_and_validation_rescue_live` | modules | PASS | 9/9 | 2.05 | - | - | 9/9 checks (1 hosts, 6 tasks, idempotent (run2=0)) |
| `229_ssh_live_mount_fstab_lifecycle_and_absent` | ssh | PASS | 6/6 | 0.67 | - | - | 6/6 checks (mock-ssh transport, 5 tasks, 5 remote cmds, idempotent (run2=0)) |
| `230_module_replace_validate_pass_and_reject_live` | modules | PASS | 6/6 | 67.70 | - | - | 6/6 checks (1 hosts, 4 tasks) |
| `231_module_replace_validate_json_and_missing_placeholder_live` | modules | PASS | 6/6 | 122.02 | - | - | 6/6 checks (1 hosts, 4 tasks) |
| `232_module_replace_named_and_explicit_backrefs_live` | modules | PASS | 12/12 | 2.73 | - | - | 12/12 checks (1 hosts, check+diff clean, 2 tasks, idempotent (run2=0)) |
| `233_module_replace_before_only_and_after_only_anchors_live` | modules | PASS | 12/12 | 5.88 | - | - | 12/12 checks (1 hosts, check+diff clean, 3 tasks, idempotent (run2=0)) |
| `234_module_replace_mode_destfile_and_directory_error_live` | modules | PASS | 10/10 | 1.93 | - | - | 10/10 checks (1 hosts, 6 tasks, idempotent (run2=0)) |
| `235_ssh_live_replace_validate_and_anchored_edits` | ssh | PASS | 2/2 | 216.61 | - | - | 2/2 checks (offline local git fallback, 5 tasks, idempotent (run2=0)) |
| `236_playbook_sysconfig_hardening_e2e_local_live` | playbook | PASS | 20/20 | 52.72 | - | - | 20/20 checks (1 hosts, check+diff clean, 5 tasks, idempotent (run2=0)) |
| `237_galaxy_semver_resolver_diamond_and_lockfile` | roles | PASS | 14/14 | 8.59 | - | - | 14/14 checks (1 hosts, 1 galaxy resolve checks) |
| `238_galaxy_semver_resolver_conflicts_and_cycles` | roles | PASS | 18/18 | 14.58 | - | - | 18/18 checks (1 hosts, 4 galaxy resolve checks) |
| `239_lint_sarif_210_full_rules_schema_compliance` | lint | PASS | 80/80 | 1.14 | - | - | 80/80 checks (1 hosts, 2 SARIF 2.1.0 lint checks) |
| `240_lint_sarif_210_clean_playbook_and_vault_exclusions` | lint | PASS | 16/16 | 2.67 | - | - | 16/16 checks (1 hosts, 1 SARIF 2.1.0 lint checks) |
| `241_ssh_live_full_sysconfig_hardening_e2e_stack` | ssh | PASS | 2/2 | 62.45 | - | - | 2/2 checks (offline local git fallback, 7 tasks, idempotent (run2=0)) |
| `242_playbook_integrated_sysconfig_galaxy_and_sarif_live` | playbook | PASS | 34/34 | 33.70 | - | - | 34/34 checks (1 hosts, 1 SARIF 2.1.0 lint checks, 1 galaxy resolve checks, check+diff clean, 5 tasks, idempotent (run2=0)) |

## Running with Live Upstream Oracle

To diff `ansible-rs` live against upstream `ansible/ansible` (`ansible-playbook`, `ansible-inventory`, `ansible-vault`):

```bash
# Option 1: with local oracle/.venv or host ansible-core installed
cargo run -p ansible_rs-parity -- verify --strict --live-oracle

# Option 2: with a local Docker image containing ansible-core
ANSIBLE_ORACLE_IMAGE=cytopia/ansible:latest cargo run -p ansible_rs-parity -- verify --live-oracle
```
