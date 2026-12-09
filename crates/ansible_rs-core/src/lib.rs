#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)
)]

pub mod error;
pub mod inventory;
pub mod modules;
pub mod playbook;
pub mod runner;
pub mod template;
pub mod value;

pub use error::AnsibleError;
pub use inventory::{
    expand_host_range, parse_ini_inventory, parse_ini_inventory_full, parse_inventory,
    parse_inventory_file, parse_yaml_inventory, Inventory, ResolvedInventory,
};
pub use modules::{compute_unified_diff, sha256_hex, ModuleOutput};
pub use playbook::{parse_playbook, parse_playbook_file, Play, Playbook, TaskAction, TaskSpec};
pub use runner::{
    run_playbook, should_run_tags, HostRecap, LoopItemRecord, PlaybookReport, RunOptions,
    TaskRecord, TaskStatus,
};
pub use template::TemplateEngine;
pub use value::{is_jinja_truthy, parse_extra_var, parse_ini_value, to_ansible_bool};
