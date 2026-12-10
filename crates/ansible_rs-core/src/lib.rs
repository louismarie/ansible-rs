#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)
)]

pub mod config;
pub mod error;
pub mod facts;
pub mod galaxy;
pub mod inventory;
pub mod junit;
pub mod lint;
pub mod modules;
pub mod plan;
pub mod playbook;
pub mod runner;
pub mod ssh;
pub mod template;
pub mod value;
pub mod vault;

pub use config::{
    discover_config_path, discover_config_path_with_system, normalize_lexical_path,
    parse_ansible_cfg, parse_ansible_cfg_with_home, AnsibleConfig, GatheringPolicy,
    SshConnectionConfig,
};
pub use error::AnsibleError;
pub use facts::{
    filter_facts, gather_local_facts, gather_local_facts_with_options, gather_remote_facts,
    inject_facts, parse_local_fact_content, DEFAULT_FACT_PATH,
};
pub use galaxy::{
    check_galaxy_requirements, check_version_reqs_satisfiable, detect_role_cycles,
    discover_installed_collections, discover_installed_roles, parse_galaxy_catalog_file,
    parse_galaxy_catalog_yaml, parse_galaxy_manifest_file, parse_galaxy_manifest_yaml,
    parse_requirements_file, parse_requirements_yaml, resolve_galaxy_dependencies,
    CatalogPackageVersion, CollectionManifest, CollectionRequirement, ConstraintOrigin,
    GalaxyCatalog, GalaxyCheckReport, GalaxyConflict, GalaxyLockManifest, GalaxyRequirements,
    InstalledRoleInfo, LockedCollection, LockedRole, RoleRequirement, SemVer, VersionComparator,
    VersionReq,
};
pub use inventory::{
    expand_host_range, parse_dynamic_inventory_json, parse_ini_inventory, parse_ini_inventory_full,
    parse_inventory, parse_inventory_file, parse_inventory_file_with_keyring,
    parse_inventory_file_with_vault, parse_inventory_with_keyring, parse_inventory_with_vault,
    parse_yaml_inventory, parse_yaml_inventory_with_keyring, parse_yaml_inventory_with_vault,
    Inventory, ResolvedInventory,
};
pub use junit::{escape_xml, render_junit_xml, write_junit_xml};
pub use lint::{
    lint_playbook_file, lint_playbook_str, render_lint_sarif, render_lint_sarif_pretty,
    LintFinding, LintReport, LintSeverity,
};
pub use modules::{compute_unified_diff, sha256_hex, validate_archive_entry_path, ModuleOutput};
pub use plan::{plan_playbook, ExecutionPlan, PlannedPlay, PlannedRole, PlannedTask};
pub use playbook::{
    compute_serial_batches, parse_playbook, parse_playbook_file, parse_playbook_file_with_keyring,
    parse_playbook_file_with_vault, parse_playbook_with_keyring, parse_playbook_with_vault,
    parse_role_meta_yaml_with_keyring, parse_role_meta_yaml_with_vault,
    parse_tasks_yaml_with_keyring, parse_tasks_yaml_with_vault, parse_vars_yaml_with_keyring,
    parse_vars_yaml_with_vault, LoopControl, LoopKind, Play, Playbook, RoleMeta, RoleRef,
    SerialSpec, TaskAction, TaskSpec,
};
pub use runner::{
    expand_sequence_spec, parse_adhoc_args, run_adhoc, run_playbook, should_run_tags,
    AdhocHostResult, AdhocReport, HostRecap, LoopItemRecord, PlaybookReport, RunOptions,
    TaskRecord, TaskStatus,
};
pub use ssh::{
    shell_escape, CommandResult, LocalTransport, MockSshTransport, RemoteDirEntry, RemoteStat,
    SshConfig, SshControlPool, SshPoolDefaults, SshTransport, Transport,
};
pub use template::{LookupContext, LookupGuard, TemplateEngine};
pub use value::{is_jinja_truthy, parse_extra_var, parse_ini_value, to_ansible_bool};
pub use vault::{
    decrypt_bytes, decrypt_string, encrypt_bytes, encrypt_bytes_with_label,
    encrypt_bytes_with_salt, encrypt_bytes_with_salt_and_label, encrypt_string, is_vault_encrypted,
    parse_vault_header_id, read_vault_password_file, VaultKeyring, VaultSecret,
};
