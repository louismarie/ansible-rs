#![forbid(unsafe_code)]

use ansible_rs_core::{
    check_galaxy_requirements, discover_installed_roles, is_vault_encrypted, lint_playbook_file,
    parse_extra_var, parse_galaxy_catalog_file, parse_ini_inventory_full,
    parse_inventory_file_with_keyring, parse_playbook_file_with_keyring, parse_requirements_file,
    plan_playbook, render_lint_sarif_pretty, resolve_galaxy_dependencies, run_adhoc, run_playbook,
    write_junit_xml, AdhocReport, AnsibleConfig, ExecutionPlan, GalaxyCheckReport,
    GalaxyLockManifest, LintReport, LintSeverity, PlaybookReport, RunOptions, TaskRecord,
    TaskStatus, VaultKeyring,
};
use clap::{Args, Parser, Subcommand};
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(Debug, Parser)]
#[command(
    name = "ansible-rs",
    version,
    about = "Drop-in Rust playbook runner compatible with Ansible inventory, YAML playbooks, Jinja2 templates, Vault AES256, roles, and core modules."
)]
struct Cli {
    /// Print target upstream compatibility info
    #[arg(long)]
    info: bool,

    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Run an Ansible playbook (`ansible-playbook` compatible)
    Playbook(PlaybookArgs),
    /// Run an ad-hoc Ansible module across inventory host patterns (`ansible <pattern> -m <mod> -a "<args>"`)
    Adhoc(AdhocArgs),
    /// Inspect and query an Ansible inventory (`ansible-inventory` compatible)
    Inventory(InventoryArgs),
    /// Encrypt, decrypt, view, or rekey Ansible Vault AES256 files (`ansible-vault` compatible)
    Vault(VaultArgs),
    /// Inspect installed roles, parse `requirements.yml`, and verify role dependency DAGs (`ansible-galaxy` compatible)
    Galaxy(GalaxyArgs),
    /// Statically resolve plays, inventories, host patterns, role dependencies, tags, and task counts without touching targets
    Plan(PlanArgs),
    /// Static playbook analyzer detecting syntax errors, duplicate keys, risky modes, shell-vs-command, truthy `when`, and hardcoded secrets
    Lint(LintArgs),
    /// Inspect resolved `ansible.cfg` and `ANSIBLE_*` environment configuration (`ansible-config` compatible)
    Config(ConfigArgs),
}

#[derive(Debug, Args)]
struct ConfigArgs {
    #[command(subcommand)]
    action: ConfigAction,
}

#[derive(Debug, Subcommand)]
enum ConfigAction {
    /// Dump the effective resolved configuration (following ANSIBLE_CONFIG -> ./ansible.cfg -> ~/.ansible.cfg -> /etc/ansible/ansible.cfg + env overrides)
    Dump {
        /// Emit machine-readable JSON configuration
        #[arg(long = "json")]
        json: bool,
    },
}

#[derive(Debug, Args)]
struct PlaybookArgs {
    /// Inventory file path (INI or YAML; defaults to `[defaults] inventory` from `ansible.cfg` / `ANSIBLE_INVENTORY`)
    #[arg(short = 'i', long = "inventory")]
    inventory: Option<PathBuf>,

    /// Playbook YAML file path
    playbook: PathBuf,

    /// Run in check (dry-run) mode without modifying targets
    #[arg(short = 'C', long = "check")]
    check: bool,

    /// Show unified diffs when files/templates change
    #[arg(short = 'D', long = "diff")]
    diff: bool,

    /// Limit execution to hosts matching this Ansible host pattern
    #[arg(short = 'l', long = "limit")]
    limit: Option<String>,

    /// Only run plays and tasks tagged with these values (comma-separated or repeatable)
    #[arg(short = 't', long = "tags", value_delimiter = ',')]
    tags: Vec<String>,

    /// Skip plays and tasks tagged with these values (comma-separated or repeatable)
    #[arg(long = "skip-tags", value_delimiter = ',')]
    skip_tags: Vec<String>,

    /// Start the playbook at the task matching this name or glob pattern
    #[arg(long = "start-at-task")]
    start_at_task: Option<String>,

    /// Set extra variables as `key=value` or JSON object (repeatable)
    #[arg(short = 'e', long = "extra-vars")]
    extra_vars: Vec<String>,

    /// Connection type (`local` or `ssh`)
    #[arg(short = 'c', long = "connection", default_value = "local")]
    connection: String,

    /// Number of parallel host execution forks (defaults to `[defaults] forks` from `ansible.cfg` / `ANSIBLE_FORKS`, or 5)
    #[arg(short = 'f', long = "forks")]
    forks: Option<usize>,

    /// Privilege escalation (`--become`)
    #[arg(short = 'b', long = "become")]
    r#become: bool,

    /// Privilege escalation target user (`--become-user`)
    #[arg(long = "become-user")]
    become_user: Option<String>,

    /// Vault password file for decrypting encrypted files and inline `!vault` variables
    #[arg(long = "vault-password-file")]
    vault_password_file: Option<PathBuf>,

    /// Labeled vault identity (`label@password_file`, repeatable, matching upstream `--vault-id`)
    #[arg(long = "vault-id")]
    vault_ids: Vec<String>,

    /// Optional sandbox root directory for local target filesystem writes
    #[arg(long = "sandbox")]
    sandbox: Option<PathBuf>,

    /// Write a JUnit XML `<testsuites>` CI report (GitLab CI, GitHub Actions, Jenkins) to this path
    #[arg(long = "junit-xml")]
    junit_xml: Option<PathBuf>,

    /// Emit machine-readable JSON execution report instead of Ansible text output
    #[arg(long = "json")]
    json: bool,
}

#[derive(Debug, Args)]
struct PlanArgs {
    /// Playbook YAML file path
    playbook: PathBuf,

    /// Inventory file path (INI, YAML, JSON, or executable script; defaults to `ansible.cfg`)
    #[arg(short = 'i', long = "inventory")]
    inventory: Option<PathBuf>,

    /// Limit execution plan to hosts matching this Ansible host pattern
    #[arg(short = 'l', long = "limit")]
    limit: Option<String>,

    /// Only select plays and tasks tagged with these values (comma-separated or repeatable)
    #[arg(short = 't', long = "tags", value_delimiter = ',')]
    tags: Vec<String>,

    /// Skip plays and tasks tagged with these values (comma-separated or repeatable)
    #[arg(long = "skip-tags", value_delimiter = ',')]
    skip_tags: Vec<String>,

    /// Start selection at the task matching this name or glob pattern
    #[arg(long = "start-at-task")]
    start_at_task: Option<String>,

    /// Set extra variables as `key=value` or JSON object (repeatable)
    #[arg(short = 'e', long = "extra-vars")]
    extra_vars: Vec<String>,

    /// Vault password file for decrypting encrypted inventory/playbook/role files
    #[arg(long = "vault-password-file")]
    vault_password_file: Option<PathBuf>,

    /// Labeled vault identity (`label@password_file`, repeatable)
    #[arg(long = "vault-id")]
    vault_ids: Vec<String>,

    /// Emit machine-readable JSON execution plan
    #[arg(long = "json")]
    json: bool,
}

#[derive(Debug, Args)]
struct AdhocArgs {
    /// Target host pattern (e.g. `all`, `web:!staging`, `db:&prod`, `host1,host2`)
    pattern: String,

    /// Inventory file path (INI, YAML, JSON, executable script) or comma-separated host list (`host1,host2,`)
    #[arg(short = 'i', long = "inventory")]
    inventory: Option<String>,

    /// Module name to execute (default: `command`; e.g. `ping`, `command`, `shell`, `copy`, `file`, `setup`, `stat`, `raw`, `ini_file`, `patch`, `assert`)
    #[arg(short = 'm', long = "module-name", default_value = "command")]
    module_name: String,

    /// Module arguments string (`key=val ...`, raw command string, or JSON object)
    #[arg(short = 'a', long = "args")]
    module_args: Option<String>,

    /// Run in check (dry-run) mode without modifying targets
    #[arg(short = 'C', long = "check")]
    check: bool,

    /// Show unified diffs when files change
    #[arg(short = 'D', long = "diff")]
    diff: bool,

    /// Further limit selected hosts to an additional pattern
    #[arg(short = 'l', long = "limit")]
    limit: Option<String>,

    /// Set extra variables as `key=value` or JSON object (repeatable)
    #[arg(short = 'e', long = "extra-vars")]
    extra_vars: Vec<String>,

    /// Connection type (`local` or `ssh`)
    #[arg(short = 'c', long = "connection", default_value = "local")]
    connection: String,

    /// Number of parallel host execution forks (defaults to `[defaults] forks` from `ansible.cfg` / `ANSIBLE_FORKS`, or 5)
    #[arg(short = 'f', long = "forks")]
    forks: Option<usize>,

    /// Privilege escalation (`--become`)
    #[arg(short = 'b', long = "become")]
    r#become: bool,

    /// Privilege escalation target user (`--become-user`)
    #[arg(long = "become-user")]
    become_user: Option<String>,

    /// Vault password file for decrypting encrypted inventory or inline `!vault` variables
    #[arg(long = "vault-password-file")]
    vault_password_file: Option<PathBuf>,

    /// Labeled vault identity (`label@password_file`, repeatable)
    #[arg(long = "vault-id")]
    vault_ids: Vec<String>,

    /// Optional sandbox root directory for local target filesystem writes
    #[arg(long = "sandbox")]
    sandbox: Option<PathBuf>,

    /// Condense output to one line per host (`ansible -o`)
    #[arg(short = 'o', long = "one-line")]
    one_line: bool,

    /// Emit machine-readable JSON output
    #[arg(long = "json")]
    json: bool,
}

#[derive(Debug, Args)]
struct GalaxyArgs {
    #[command(subcommand)]
    action: GalaxyAction,
}

#[derive(Debug, Subcommand)]
enum GalaxyAction {
    /// List locally installed roles and parsed `requirements.yml` entries
    List {
        /// Roles directory path(s) to scan (defaults to `./roles`)
        #[arg(short = 'p', long = "roles-path")]
        roles_path: Vec<PathBuf>,
        /// Optional `requirements.yml` path to list alongside installed roles
        #[arg(short = 'r', long = "requirements")]
        requirements: Option<PathBuf>,
        /// Emit machine-readable JSON output
        #[arg(long = "json")]
        json: bool,
    },
    /// Verify installed roles, `requirements.yml` satisfaction, and `meta/main.yml` DAG acyclicity
    Check {
        /// Roles directory path(s) to scan (defaults to `./roles`)
        #[arg(short = 'p', long = "roles-path")]
        roles_path: Vec<PathBuf>,
        /// Optional `requirements.yml` file to verify against installed roles
        #[arg(short = 'r', long = "requirements")]
        requirements: Option<PathBuf>,
        /// Emit machine-readable JSON output
        #[arg(long = "json")]
        json: bool,
    },
    /// Resolve `requirements.yml` roles & collections with SemVer backtracking, conflict/cycle detection, and deterministic lock manifest output
    Resolve {
        /// Path to `requirements.yml`
        #[arg(short = 'r', long = "requirements")]
        requirements: PathBuf,
        /// Roles directory path(s) to scan (defaults to `./roles`)
        #[arg(short = 'p', long = "roles-path")]
        roles_path: Vec<PathBuf>,
        /// Collections directory path(s) containing `galaxy.yml` / `MANIFEST.json` (defaults to `./collections`)
        #[arg(short = 'c', long = "collections-path")]
        collections_path: Vec<PathBuf>,
        /// Optional offline catalog YAML/JSON listing available collection/role versions and dependencies
        #[arg(long = "catalog")]
        catalog: Option<PathBuf>,
        /// Optional path to write the deterministic JSON lock manifest
        #[arg(long = "lockfile")]
        lockfile: Option<PathBuf>,
        /// Emit machine-readable JSON lock manifest to stdout
        #[arg(long = "json")]
        json: bool,
    },
}

#[derive(Debug, Args)]
struct InventoryArgs {
    /// Inventory file path (INI, YAML, JSON, or executable dynamic inventory script; defaults to `ansible.cfg`)
    #[arg(short = 'i', long = "inventory")]
    inventory: Option<PathBuf>,

    /// Output Ansible-compatible JSON inventory (`_meta.hostvars` + groups)
    #[arg(long = "list")]
    list: bool,

    /// Output resolved JSON variables for a single host
    #[arg(long = "host")]
    host: Option<String>,

    /// Output an ASCII group/host hierarchy graph
    #[arg(long = "graph")]
    graph: bool,

    /// Include group/host variables in `--graph` output
    #[arg(long = "vars")]
    vars: bool,

    /// Vault password file for decrypting encrypted inventory or `!vault` variables
    #[arg(long = "vault-password-file")]
    vault_password_file: Option<PathBuf>,

    /// Labeled vault identity (`label@password_file`, repeatable)
    #[arg(long = "vault-id")]
    vault_ids: Vec<String>,
}

#[derive(Debug, Args)]
struct LintArgs {
    /// Playbook YAML file path to lint
    playbook: PathBuf,

    /// Output format (`json`, `text`, or `sarif` for OASIS SARIF 2.1.0; defaults to structured `json`)
    #[arg(long = "format", default_value = "json")]
    format: String,

    /// Only fail with non-zero exit code on `error`-severity findings (allow warnings and notes)
    #[arg(long = "errors-only")]
    errors_only: bool,

    /// Fail with non-zero exit code on `note`-severity findings too (e.g. `no-changed-when`)
    #[arg(long = "strict")]
    strict: bool,
}

#[derive(Debug, Args)]
struct VaultArgs {
    #[command(subcommand)]
    action: VaultAction,
}

#[derive(Debug, Subcommand)]
enum VaultAction {
    /// Encrypt a file in-place (or to `--output`) in `$ANSIBLE_VAULT;1.1|1.2;AES256` format
    Encrypt {
        /// Path to vault password file
        #[arg(long = "vault-password-file")]
        vault_password_file: Option<PathBuf>,
        /// Labeled vault identity (`label@password_file`, repeatable)
        #[arg(long = "vault-id")]
        vault_ids: Vec<String>,
        /// Vault ID label to encrypt with (emits `$ANSIBLE_VAULT;1.2;AES256;<label>`)
        #[arg(long = "encrypt-vault-id")]
        encrypt_vault_id: Option<String>,
        /// Optional output file path (defaults to in-place)
        #[arg(long = "output")]
        output: Option<PathBuf>,
        /// Target file to encrypt
        file: PathBuf,
    },
    /// Decrypt a vaulted file in-place (or to `--output`)
    Decrypt {
        /// Path to vault password file
        #[arg(long = "vault-password-file")]
        vault_password_file: Option<PathBuf>,
        /// Labeled vault identity (`label@password_file`, repeatable)
        #[arg(long = "vault-id")]
        vault_ids: Vec<String>,
        /// Optional output file path (defaults to in-place)
        #[arg(long = "output")]
        output: Option<PathBuf>,
        /// Target file to decrypt
        file: PathBuf,
    },
    /// Decrypt a vaulted file and print its plaintext to stdout
    View {
        /// Path to vault password file
        #[arg(long = "vault-password-file")]
        vault_password_file: Option<PathBuf>,
        /// Labeled vault identity (`label@password_file`, repeatable)
        #[arg(long = "vault-id")]
        vault_ids: Vec<String>,
        /// Target file to view
        file: PathBuf,
    },
    /// Re-encrypt a vaulted file with a new password or vault ID (`ansible-vault rekey` compatible)
    Rekey {
        /// Current vault password file
        #[arg(long = "vault-password-file")]
        vault_password_file: Option<PathBuf>,
        /// Current vault identity (`label@password_file`, repeatable)
        #[arg(long = "vault-id")]
        vault_ids: Vec<String>,
        /// New vault password file
        #[arg(long = "new-vault-password-file")]
        new_vault_password_file: Option<PathBuf>,
        /// New vault identity (`label@password_file`)
        #[arg(long = "new-vault-id")]
        new_vault_id: Option<String>,
        /// Explicit vault ID label for re-encrypted output
        #[arg(long = "encrypt-vault-id")]
        encrypt_vault_id: Option<String>,
        /// Optional output file path (defaults to in-place)
        #[arg(long = "output")]
        output: Option<PathBuf>,
        /// Target vaulted file to rekey
        file: PathBuf,
    },
}

fn main() -> ExitCode {
    let cli = Cli::parse();

    if cli.info {
        println!(
            "ansible-rs {} targeting compatibility with ansible/ansible (`ansible-playbook`, Python)",
            env!("CARGO_PKG_VERSION")
        );
        return ExitCode::SUCCESS;
    }

    match cli.command {
        Some(Command::Playbook(args)) => match handle_playbook(args) {
            Ok(succeeded) => {
                if succeeded {
                    ExitCode::SUCCESS
                } else {
                    ExitCode::from(2)
                }
            }
            Err(err) => {
                eprintln!("ERROR! {err}");
                ExitCode::from(1)
            }
        },
        Some(Command::Adhoc(args)) => match handle_adhoc(args) {
            Ok(succeeded) => {
                if succeeded {
                    ExitCode::SUCCESS
                } else {
                    ExitCode::from(2)
                }
            }
            Err(err) => {
                eprintln!("ERROR! {err}");
                ExitCode::from(1)
            }
        },
        Some(Command::Inventory(args)) => match handle_inventory(args) {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("ERROR! {err}");
                ExitCode::from(1)
            }
        },
        Some(Command::Vault(args)) => match handle_vault(args) {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("ERROR! {err}");
                ExitCode::from(1)
            }
        },
        Some(Command::Galaxy(args)) => match handle_galaxy(args) {
            Ok(passed) => {
                if passed {
                    ExitCode::SUCCESS
                } else {
                    ExitCode::from(2)
                }
            }
            Err(err) => {
                eprintln!("ERROR! {err}");
                ExitCode::from(1)
            }
        },
        Some(Command::Plan(args)) => match handle_plan(args) {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("ERROR! {err}");
                ExitCode::from(1)
            }
        },
        Some(Command::Lint(args)) => match handle_lint(args) {
            Ok(passed) => {
                if passed {
                    ExitCode::SUCCESS
                } else {
                    ExitCode::from(2)
                }
            }
            Err(err) => {
                eprintln!("ERROR! {err}");
                ExitCode::from(1)
            }
        },
        Some(Command::Config(args)) => match handle_config(args) {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("ERROR! {err}");
                ExitCode::from(1)
            }
        },
        None => {
            println!(
                "ansible-rs v{} — use `ansible-rs playbook ...`, `ansible-rs plan ...`, `ansible-rs adhoc ...`, `ansible-rs inventory ...`, `ansible-rs vault ...`, `ansible-rs galaxy ...`, `ansible-rs config ...`, or `ansible-rs lint ...` (see `--help`).",
                env!("CARGO_PKG_VERSION")
            );
            ExitCode::SUCCESS
        }
    }
}

fn build_keyring_with_config(
    vault_password_file: Option<&PathBuf>,
    vault_ids: &[String],
    cfg: Option<&AnsibleConfig>,
) -> Result<VaultKeyring, Box<dyn std::error::Error>> {
    let mut keyring = VaultKeyring::new();
    for spec in vault_ids {
        keyring.add_vault_id_spec(spec)?;
    }
    if let Some(p) = vault_password_file {
        keyring.add_password_file(p)?;
    }
    if let Some(c) = cfg {
        if vault_ids.is_empty() {
            for spec in &c.vault_identity_list {
                if spec.contains('@') {
                    keyring.add_vault_id_spec(spec)?;
                } else {
                    keyring.add_password_file(std::path::Path::new(spec))?;
                }
            }
        }
        if vault_password_file.is_none() {
            if let Some(p) = &c.vault_password_file {
                keyring.add_password_file(p)?;
            }
        }
    }
    Ok(keyring)
}

fn build_keyring(
    vault_password_file: Option<&PathBuf>,
    vault_ids: &[String],
) -> Result<VaultKeyring, Box<dyn std::error::Error>> {
    build_keyring_with_config(vault_password_file, vault_ids, None)
}

fn handle_config(args: ConfigArgs) -> Result<(), Box<dyn std::error::Error>> {
    match args.action {
        ConfigAction::Dump { json } => {
            let cfg = AnsibleConfig::load(None)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&cfg)?);
            } else {
                println!(
                    "CONFIG_FILE() = {}",
                    cfg.source_file
                        .as_ref()
                        .map(|p| p.display().to_string())
                        .unwrap_or_else(|| "None".to_string())
                );
                if let Some(inv) = &cfg.inventory {
                    println!("DEFAULT_HOST_LIST = ['{}']", inv.display());
                }
                if !cfg.roles_path.is_empty() {
                    let list: Vec<String> = cfg
                        .roles_path
                        .iter()
                        .map(|p| format!("'{}'", p.display()))
                        .collect();
                    println!("DEFAULT_ROLES_PATH = [{}]", list.join(", "));
                }
                println!("DEFAULT_FORKS = {}", cfg.forks);
                println!("DEFAULT_TIMEOUT = {}", cfg.timeout);
                println!("DEFAULT_STDOUT_CALLBACK = {}", cfg.stdout_callback);
                println!("DEFAULT_GATHERING = {}", cfg.gathering.as_str());
                if let Some(fp) = &cfg.fact_path {
                    println!("DEFAULT_FACT_PATH = {}", fp.display());
                }
                println!("HOST_KEY_CHECKING = {}", cfg.host_key_checking);
                if let Some(vp) = &cfg.vault_password_file {
                    println!("DEFAULT_VAULT_PASSWORD_FILE = {}", vp.display());
                }
                if !cfg.vault_identity_list.is_empty() {
                    println!(
                        "DEFAULT_VAULT_IDENTITY_LIST = {:?}",
                        cfg.vault_identity_list
                    );
                }
                println!("ANSIBLE_PIPELINING = {}", cfg.ssh_connection.pipelining);
                if let Some(sa) = &cfg.ssh_connection.ssh_args {
                    println!("ANSIBLE_SSH_ARGS = {sa}");
                }
                if let Some(cp) = &cfg.ssh_connection.control_path {
                    println!("ANSIBLE_SSH_CONTROL_PATH = {cp}");
                }
                println!("ANSIBLE_SSH_RETRIES = {}", cfg.ssh_connection.retries);
            }
            Ok(())
        }
    }
}

fn handle_playbook(args: PlaybookArgs) -> Result<bool, Box<dyn std::error::Error>> {
    if args.connection != "local" && args.connection != "ssh" {
        return Err(format!(
            "unsupported connection '{}': supported connections are 'local' and 'ssh'",
            args.connection
        )
        .into());
    }

    let cfg = AnsibleConfig::load(None)?;
    let keyring = build_keyring_with_config(
        args.vault_password_file.as_ref(),
        &args.vault_ids,
        Some(&cfg),
    )?;
    let kr_opt = if keyring.is_empty() {
        None
    } else {
        Some(&keyring)
    };

    let inv_path = args
        .inventory
        .or_else(|| cfg.inventory.clone())
        .ok_or("no inventory specified (pass `-i <path>` or set `inventory` in ansible.cfg / ANSIBLE_INVENTORY)")?;
    let inventory = parse_inventory_file_with_keyring(&inv_path, kr_opt)?;
    let playbook = parse_playbook_file_with_keyring(&args.playbook, kr_opt)?;

    let mut extra_vars: BTreeMap<String, Value> = BTreeMap::new();
    for spec in &args.extra_vars {
        let parsed = parse_extra_var(spec)?;
        for (k, v) in parsed {
            extra_vars.insert(k, v);
        }
    }

    let base_dir = args.playbook.parent().map(PathBuf::from);
    let mut options = RunOptions {
        check_mode: args.check,
        diff_mode: args.diff,
        limit: args.limit,
        tags: args.tags,
        skip_tags: args.skip_tags,
        start_at_task: args.start_at_task,
        extra_vars,
        target_root: args.sandbox,
        base_dir,
        allow_commands: true,
        forks: args.forks.unwrap_or(cfg.forks).max(1),
        connection: args.connection,
        vault_password: None,
        vault_keyring: keyring,
        r#become: args.r#become,
        become_user: args.become_user,
        inline_files: BTreeMap::new(),
        mock_ssh: None,
        ..Default::default()
    };
    options.apply_config(&cfg);
    if let Some(cli_forks) = args.forks {
        options.forks = cli_forks.max(1);
    }

    let report = run_playbook(&inventory, &playbook, &options)?;

    if let Some(junit_path) = &args.junit_xml {
        write_junit_xml(&report, junit_path)?;
    }

    let cfg_json_callback = cfg.stdout_callback.trim().eq_ignore_ascii_case("json");

    if args.json || cfg_json_callback {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        print_ansible_output(&report);
    }

    Ok(report.succeeded())
}

fn handle_plan(args: PlanArgs) -> Result<(), Box<dyn std::error::Error>> {
    let cfg = AnsibleConfig::load(None)?;
    let keyring = build_keyring_with_config(
        args.vault_password_file.as_ref(),
        &args.vault_ids,
        Some(&cfg),
    )?;
    let kr_opt = if keyring.is_empty() {
        None
    } else {
        Some(&keyring)
    };

    let inv_path = args
        .inventory
        .or_else(|| cfg.inventory.clone())
        .ok_or("no inventory specified (pass `-i <path>` or set `inventory` in ansible.cfg / ANSIBLE_INVENTORY)")?;
    let inventory = parse_inventory_file_with_keyring(&inv_path, kr_opt)?;
    let playbook = parse_playbook_file_with_keyring(&args.playbook, kr_opt)?;

    let mut extra_vars: BTreeMap<String, Value> = BTreeMap::new();
    for spec in &args.extra_vars {
        let parsed = parse_extra_var(spec)?;
        for (k, v) in parsed {
            extra_vars.insert(k, v);
        }
    }

    let base_dir = args.playbook.parent().map(PathBuf::from);
    let mut options = RunOptions {
        limit: args.limit,
        tags: args.tags,
        skip_tags: args.skip_tags,
        start_at_task: args.start_at_task,
        extra_vars,
        base_dir,
        vault_keyring: keyring,
        ..Default::default()
    };
    options.apply_config(&cfg);

    let plan = plan_playbook(&inventory, &playbook, &options)?;
    if args.json {
        println!("{}", serde_json::to_string_pretty(&plan)?);
    } else {
        print_execution_plan(&plan);
    }
    Ok(())
}

fn print_execution_plan(plan: &ExecutionPlan) {
    println!(
        "EXECUTION PLAN: {} play(s), {} unique host(s), {} role(s), {}/{} active task(s), {} host-task exec(s), {} handler(s)",
        plan.total_plays,
        plan.total_unique_hosts,
        plan.total_roles,
        plan.total_active_tasks,
        plan.total_tasks,
        plan.total_host_task_executions,
        plan.total_handlers
    );
    for play in &plan.plays {
        println!(
            "\nPlay #{}: {} (hosts: '{}' -> {} matched: [{}], conn={}, gather_facts={})",
            play.play_index,
            play.name,
            play.hosts_pattern,
            play.host_count,
            play.matched_hosts.join(", "),
            play.connection,
            play.gather_facts
        );
        if play.serial_batches.len() > 1 {
            let batches: Vec<String> = play
                .serial_batches
                .iter()
                .map(|b| format!("[{}]", b.join(",")))
                .collect();
            println!("  serial batches: {}", batches.join(" -> "));
        }
        if !play.roles.is_empty() {
            println!("  roles:");
            for r in &play.roles {
                let deps = if r.dependencies.is_empty() {
                    String::new()
                } else {
                    format!(" (deps: {})", r.dependencies.join(", "))
                };
                println!(
                    "    - {} ({} task(s), {} handler(s)){}",
                    r.name, r.task_count, r.handler_count, deps
                );
            }
        }
        println!(
            "  tasks ({} active / {} total, {} skipped by tags):",
            play.active_task_count, play.task_count, play.skipped_by_tags_count
        );
        for t in &play.tasks {
            let mark = if t.selected { "+" } else { "-" };
            let tags_s = if t.tags.is_empty() {
                String::new()
            } else {
                format!(" [tags: {}]", t.tags.join(","))
            };
            let loop_s = t
                .loop_kind
                .as_ref()
                .map(|lk| format!(" ({lk})"))
                .unwrap_or_default();
            println!(
                "    [{mark}] ({}) {} -> {}{}{}",
                t.section, t.name, t.module, loop_s, tags_s
            );
        }
        if !play.handlers.is_empty() {
            println!("  handlers ({}):", play.handlers.len());
            for h in &play.handlers {
                println!("    [*] ({}) {} -> {}", h.section, h.name, h.module);
            }
        }
    }
}

fn handle_adhoc(args: AdhocArgs) -> Result<bool, Box<dyn std::error::Error>> {
    if args.connection != "local" && args.connection != "ssh" {
        return Err(format!(
            "unsupported connection '{}': supported connections are 'local' and 'ssh'",
            args.connection
        )
        .into());
    }

    let cfg = AnsibleConfig::load(None)?;
    let keyring = build_keyring_with_config(
        args.vault_password_file.as_ref(),
        &args.vault_ids,
        Some(&cfg),
    )?;
    let kr_opt = if keyring.is_empty() {
        None
    } else {
        Some(&keyring)
    };

    let effective_inv_spec = args
        .inventory
        .clone()
        .or_else(|| cfg.inventory.as_ref().map(|p| p.display().to_string()));
    let (inventory, base_dir) = match &effective_inv_spec {
        Some(inv_spec) => {
            let p = PathBuf::from(inv_spec);
            if p.exists() {
                let inv = parse_inventory_file_with_keyring(&p, kr_opt)?;
                let parent = p.parent().map(PathBuf::from);
                (inv, parent)
            } else if inv_spec.contains(',') {
                let lines: Vec<String> = inv_spec
                    .split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(String::from)
                    .collect();
                let ini = format!("{}\n", lines.join("\n"));
                let inv = parse_ini_inventory_full(&ini)?;
                (inv, std::env::current_dir().ok())
            } else {
                let inv = parse_inventory_file_with_keyring(&p, kr_opt)?;
                (inv, p.parent().map(PathBuf::from))
            }
        }
        None => {
            // Implicit localhost matching upstream `ansible localhost ...`
            let inv = parse_ini_inventory_full("localhost ansible_connection=local\n")?;
            (inv, std::env::current_dir().ok())
        }
    };

    let mut extra_vars: BTreeMap<String, Value> = BTreeMap::new();
    for spec in &args.extra_vars {
        let parsed = parse_extra_var(spec)?;
        for (k, v) in parsed {
            extra_vars.insert(k, v);
        }
    }

    let mut options = RunOptions {
        check_mode: args.check,
        diff_mode: args.diff,
        limit: args.limit,
        tags: Vec::new(),
        skip_tags: Vec::new(),
        start_at_task: None,
        extra_vars,
        target_root: args.sandbox,
        base_dir,
        allow_commands: true,
        forks: args.forks.unwrap_or(cfg.forks).max(1),
        connection: args.connection,
        vault_password: None,
        vault_keyring: keyring,
        r#become: args.r#become,
        become_user: args.become_user,
        inline_files: BTreeMap::new(),
        mock_ssh: None,
        ..Default::default()
    };
    options.apply_config(&cfg);
    if let Some(cli_forks) = args.forks {
        options.forks = cli_forks.max(1);
    }

    let report = run_adhoc(
        &inventory,
        &args.pattern,
        &args.module_name,
        args.module_args.as_deref(),
        &options,
    )?;

    let cfg_json_callback = cfg.stdout_callback.trim().eq_ignore_ascii_case("json");

    if args.json || cfg_json_callback {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        print_adhoc_output(&report, args.one_line)?;
    }

    Ok(report.succeeded)
}

fn print_adhoc_output(
    report: &AdhocReport,
    one_line: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    if report.hosts.is_empty() {
        eprintln!("[WARNING]: No hosts matched, nothing to do");
        return Ok(());
    }

    let is_cmd_module = matches!(report.module.as_str(), "command" | "shell" | "raw");

    for (host, res) in &report.hosts {
        if let Some(diff) = &res.diff {
            print!("{diff}");
        }
        let status_hdr = match res.status {
            TaskStatus::Ok => "SUCCESS",
            TaskStatus::Changed => "CHANGED",
            TaskStatus::Skipped => "SKIPPED",
            TaskStatus::Failed | TaskStatus::Ignored => "FAILED!",
        };

        if is_cmd_module && !res.skipped {
            let rc = res.data.get("rc").and_then(|v| v.as_i64()).unwrap_or(0);
            let stdout = res
                .data
                .get("stdout")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let stderr = res
                .data
                .get("stderr")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let hdr_clean = if res.failed { "FAILED" } else { status_hdr };
            if one_line {
                let flat = stdout.trim_end_matches('\n').replace('\n', "\\n");
                println!("{host} | {hdr_clean} | rc={rc} | (stdout) {flat}");
            } else {
                println!("{host} | {hdr_clean} | rc={rc} >>");
                if !stdout.is_empty() {
                    println!("{}", stdout.trim_end_matches('\n'));
                }
                if !stderr.is_empty() {
                    println!("{}", stderr.trim_end_matches('\n'));
                }
            }
        } else {
            let mut obj = Map::new();
            obj.insert("changed".to_string(), Value::Bool(res.changed));
            if let Some(msg) = &res.msg {
                obj.insert("msg".to_string(), Value::String(msg.clone()));
            }
            for (k, v) in &res.data {
                obj.insert(k.clone(), v.clone());
            }
            if one_line {
                println!("{host} | {status_hdr} => {}", serde_json::to_string(&obj)?);
            } else {
                println!(
                    "{host} | {status_hdr} => {}",
                    serde_json::to_string_pretty(&obj)?
                );
            }
        }
    }
    Ok(())
}

fn handle_galaxy(args: GalaxyArgs) -> Result<bool, Box<dyn std::error::Error>> {
    match args.action {
        GalaxyAction::List {
            roles_path,
            requirements,
            json,
        } => {
            let paths = if roles_path.is_empty() {
                vec![PathBuf::from("roles")]
            } else {
                roles_path
            };
            let installed = discover_installed_roles(&paths)?;
            let reqs = match requirements {
                Some(ref p) => Some(parse_requirements_file(p)?),
                None => None,
            };
            if json {
                let mut obj = Map::new();
                obj.insert(
                    "roles_paths".to_string(),
                    Value::Array(
                        paths
                            .iter()
                            .map(|p| Value::String(p.display().to_string()))
                            .collect(),
                    ),
                );
                obj.insert(
                    "installed_roles".to_string(),
                    serde_json::to_value(&installed)?,
                );
                if let Some(r) = &reqs {
                    obj.insert("requirements".to_string(), serde_json::to_value(r)?);
                }
                println!("{}", serde_json::to_string_pretty(&Value::Object(obj))?);
            } else {
                println!(
                    "# roles paths: {}",
                    paths
                        .iter()
                        .map(|p| p.display().to_string())
                        .collect::<Vec<_>>()
                        .join(", ")
                );
                for role in &installed {
                    let deps = if role.dependencies.is_empty() {
                        String::new()
                    } else {
                        format!(" (deps: {})", role.dependencies.join(", "))
                    };
                    println!("- {}, {}{}", role.name, role.path, deps);
                }
                if let Some(r) = &reqs {
                    if !r.roles.is_empty() {
                        println!("# required roles:");
                        for rr in &r.roles {
                            println!(
                                "- {} (version: {})",
                                rr.name,
                                rr.version.as_deref().unwrap_or("latest")
                            );
                        }
                    }
                    if !r.collections.is_empty() {
                        println!("# required collections:");
                        for cr in &r.collections {
                            println!(
                                "- {} (version: {})",
                                cr.name,
                                cr.version.as_deref().unwrap_or("*")
                            );
                        }
                    }
                }
            }
            Ok(true)
        }
        GalaxyAction::Check {
            roles_path,
            requirements,
            json,
        } => {
            let paths = if roles_path.is_empty() {
                vec![PathBuf::from("roles")]
            } else {
                roles_path
            };
            let reqs = match requirements {
                Some(ref p) => Some(parse_requirements_file(p)?),
                None => None,
            };
            let report: GalaxyCheckReport = check_galaxy_requirements(reqs.as_ref(), &paths)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                println!(
                    "Galaxy check: {} ({} installed role(s), {} missing, {} cycle(s))",
                    if report.passed { "OK" } else { "FAILED" },
                    report.installed_roles.len(),
                    report.missing_roles.len(),
                    report.cycles.len()
                );
                for err in &report.errors {
                    println!("  ERROR: {err}");
                }
            }
            Ok(report.passed)
        }
        GalaxyAction::Resolve {
            requirements,
            roles_path,
            collections_path,
            catalog,
            lockfile,
            json,
        } => {
            let r_paths = if roles_path.is_empty() {
                vec![PathBuf::from("roles")]
            } else {
                roles_path
            };
            let c_paths = if collections_path.is_empty() {
                vec![PathBuf::from("collections")]
            } else {
                collections_path
            };
            let reqs = parse_requirements_file(&requirements)?;
            let cat_opt = match catalog {
                Some(ref p) => Some(parse_galaxy_catalog_file(p)?),
                None => None,
            };
            let manifest: GalaxyLockManifest =
                resolve_galaxy_dependencies(&reqs, &c_paths, &r_paths, cat_opt.as_ref())?;
            let rendered_json = serde_json::to_string_pretty(&manifest)?;
            if let Some(ref lock_path) = lockfile {
                if let Some(parent) = lock_path.parent() {
                    if !parent.as_os_str().is_empty() && !parent.exists() {
                        fs::create_dir_all(parent)?;
                    }
                }
                fs::write(lock_path, format!("{rendered_json}\n"))?;
            }
            if json {
                println!("{rendered_json}");
            } else {
                println!(
                    "Galaxy resolve: {} ({} collection(s), {} role(s), {} conflict(s), {} cycle(s))",
                    if manifest.passed { "OK" } else { "FAILED" },
                    manifest.resolved_collections.len(),
                    manifest.resolved_roles.len(),
                    manifest.conflicts.len(),
                    manifest.cycles.len()
                );
                for (name, col) in &manifest.resolved_collections {
                    println!(
                        "  collection {} == {} ({})",
                        name,
                        col.version,
                        &col.sha256[..12]
                    );
                }
                for (name, role) in &manifest.resolved_roles {
                    println!(
                        "  role {} == {} ({})",
                        name,
                        role.version,
                        &role.sha256[..12]
                    );
                }
                if !manifest.install_order.is_empty() {
                    println!("  install order: {}", manifest.install_order.join(" -> "));
                }
                for err in &manifest.errors {
                    println!("  ERROR: {err}");
                }
            }
            Ok(manifest.passed)
        }
    }
}

fn handle_inventory(args: InventoryArgs) -> Result<(), Box<dyn std::error::Error>> {
    let cfg = AnsibleConfig::load(None)?;
    let keyring = build_keyring_with_config(
        args.vault_password_file.as_ref(),
        &args.vault_ids,
        Some(&cfg),
    )?;
    let kr_opt = if keyring.is_empty() {
        None
    } else {
        Some(&keyring)
    };
    let inv_path = args
        .inventory
        .or_else(|| cfg.inventory.clone())
        .ok_or("no inventory specified (pass `-i <path>` or set `inventory` in ansible.cfg / ANSIBLE_INVENTORY)")?;
    let inventory = parse_inventory_file_with_keyring(&inv_path, kr_opt)?;

    if let Some(host) = args.host {
        let vars = inventory.inventory_vars_for_host_checked(&host)?;
        println!("{}", serde_json::to_string_pretty(&vars)?);
        return Ok(());
    }

    if args.graph {
        print!("{}", inventory.to_ansible_inventory_graph("all", args.vars));
        return Ok(());
    }

    let _ = args.list;
    let json = inventory.to_ansible_inventory_json();
    println!("{}", serde_json::to_string_pretty(&json)?);
    Ok(())
}

fn handle_vault(args: VaultArgs) -> Result<(), Box<dyn std::error::Error>> {
    match args.action {
        VaultAction::Encrypt {
            vault_password_file,
            vault_ids,
            encrypt_vault_id,
            output,
            file,
        } => {
            let keyring = build_keyring(vault_password_file.as_ref(), &vault_ids)?;
            let raw = fs::read(&file)?;
            if let Ok(text) = std::str::from_utf8(&raw) {
                if is_vault_encrypted(text) {
                    return Err(format!("'{}' is already vault-encrypted", file.display()).into());
                }
            }
            let encrypted = keyring.encrypt_bytes(&raw, encrypt_vault_id.as_deref())?;
            let dest = output.unwrap_or(file);
            fs::write(&dest, encrypted.as_bytes())?;
            println!("Encryption successful");
            Ok(())
        }
        VaultAction::Decrypt {
            vault_password_file,
            vault_ids,
            output,
            file,
        } => {
            let keyring = build_keyring(vault_password_file.as_ref(), &vault_ids)?;
            let vault_text = fs::read_to_string(&file)?;
            let plaintext = keyring.decrypt_bytes(&vault_text)?;
            let dest = output.unwrap_or(file);
            fs::write(&dest, plaintext)?;
            println!("Decryption successful");
            Ok(())
        }
        VaultAction::View {
            vault_password_file,
            vault_ids,
            file,
        } => {
            let keyring = build_keyring(vault_password_file.as_ref(), &vault_ids)?;
            let vault_text = fs::read_to_string(&file)?;
            let plaintext = keyring.decrypt_bytes(&vault_text)?;
            let mut stdout = std::io::stdout().lock();
            stdout.write_all(&plaintext)?;
            stdout.flush()?;
            Ok(())
        }
        VaultAction::Rekey {
            vault_password_file,
            vault_ids,
            new_vault_password_file,
            new_vault_id,
            encrypt_vault_id,
            output,
            file,
        } => {
            let old_keyring = build_keyring(vault_password_file.as_ref(), &vault_ids)?;
            let mut new_keyring = VaultKeyring::new();
            if let Some(ref spec) = new_vault_id {
                new_keyring.add_vault_id_spec(spec)?;
            }
            if let Some(ref p) = new_vault_password_file {
                new_keyring.add_password_file(p)?;
            }
            if new_keyring.is_empty() {
                return Err("rekey requires --new-vault-password-file or --new-vault-id".into());
            }
            let vault_text = fs::read_to_string(&file)?;
            let rekeyed =
                old_keyring.rekey_bytes(&vault_text, &new_keyring, encrypt_vault_id.as_deref())?;
            let dest = output.unwrap_or(file);
            fs::write(&dest, rekeyed.as_bytes())?;
            println!("Rekey successful");
            Ok(())
        }
    }
}

fn handle_lint(args: LintArgs) -> Result<bool, Box<dyn std::error::Error>> {
    let report = lint_playbook_file(&args.playbook)?;
    let fmt = args.format.trim().to_ascii_lowercase();
    match fmt.as_str() {
        "text" => print_lint_text(&report),
        "json" => println!("{}", serde_json::to_string_pretty(&report)?),
        "sarif" => println!("{}", render_lint_sarif_pretty(&report)?),
        other => {
            return Err(format!(
                "unsupported lint format '{other}': expected 'json', 'text', or 'sarif'"
            )
            .into());
        }
    }
    let ok = if args.errors_only {
        report.error_count == 0
    } else if args.strict {
        report.passed_strict()
    } else {
        report.passed
    };
    Ok(ok)
}

fn print_lint_text(report: &LintReport) {
    for f in &report.findings {
        let sev = match f.severity {
            LintSeverity::Error => "error",
            LintSeverity::Warning => "warning",
            LintSeverity::Note => "note",
        };
        let loc = match f.line {
            Some(l) => format!("{}:{l}", report.file),
            None => report.file.clone(),
        };
        println!("{loc}: [{sev}] {}: {}", f.rule, f.message);
    }
    if report.passed {
        println!(
            "{}: OK (0 errors, 0 warnings, {} notes)",
            report.file, report.note_count
        );
    } else {
        println!(
            "{}: FAILED ({} errors, {} warnings, {} notes)",
            report.file, report.error_count, report.warning_count, report.note_count
        );
    }
}

fn print_ansible_output(report: &PlaybookReport) {
    let mut current_play: Option<&str> = None;
    let mut current_task: Option<&str> = None;

    for rec in &report.tasks {
        if current_play != Some(rec.play.as_str()) {
            println!("\nPLAY [{}] {}", rec.play, "*".repeat(50));
            current_play = Some(rec.play.as_str());
            current_task = None;
        }
        if current_task != Some(rec.task.as_str()) {
            println!("\nTASK [{}] {}", rec.task, "*".repeat(45));
            current_task = Some(rec.task.as_str());
        }
        print_task_record(rec);
    }

    let mut current_handler: Option<&str> = None;
    for rec in &report.handlers_executed {
        if current_handler != Some(rec.task.as_str()) {
            println!("\nRUNNING HANDLER [{}] {}", rec.task, "*".repeat(36));
            current_handler = Some(rec.task.as_str());
        }
        print_task_record(rec);
    }

    println!("\nPLAY RECAP {}", "*".repeat(58));
    for (host, r) in &report.recap {
        println!(
            "{:<26} : ok={:<4} changed={:<4} unreachable={:<4} failed={:<4} skipped={:<4} rescued={:<4} ignored={:<4}",
            host, r.ok, r.changed, r.unreachable, r.failed, r.skipped, r.rescued, r.ignored
        );
    }
}

fn print_task_record(rec: &TaskRecord) {
    if !rec.no_log {
        if let Some(diff) = &rec.diff {
            print!("{diff}");
        }
    }
    if !rec.item_results.is_empty() {
        for item in &rec.item_results {
            if !rec.no_log {
                if let Some(d) = &item.diff {
                    print!("{d}");
                }
            }
            let label = status_label(item.status);
            let display_item = if rec.no_log {
                "(censored due to no_log)".to_string()
            } else {
                item.label
                    .as_deref()
                    .map(String::from)
                    .unwrap_or_else(|| item.item.to_string())
            };
            println!("{label}: [{}] => (item={display_item})", rec.host);
        }
        if rec.ignored {
            println!("...ignoring");
        }
        return;
    }

    let label = status_label(rec.status);
    if rec.no_log {
        if rec.failed {
            println!(
                "{label}: [{}] => {{\"censored\": \"the output has been hidden due to the fact that 'no_log: true' was specified for this result\"}}",
                rec.host
            );
        } else {
            println!("{label}: [{}]", rec.host);
        }
    } else {
        match &rec.msg {
            Some(msg) => println!("{label}: [{}] => {{\"msg\": {:?}}}", rec.host, msg),
            None => println!("{label}: [{}]", rec.host),
        }
    }
    if rec.ignored {
        println!("...ignoring");
    }
}

fn status_label(status: TaskStatus) -> &'static str {
    match status {
        TaskStatus::Ok => "ok",
        TaskStatus::Changed => "changed",
        TaskStatus::Skipped => "skipping",
        TaskStatus::Failed | TaskStatus::Ignored => "fatal",
    }
}
