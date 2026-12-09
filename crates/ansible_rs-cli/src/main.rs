#![forbid(unsafe_code)]

use ansible_rs_core::{
    is_vault_encrypted, lint_playbook_file, parse_extra_var, parse_inventory_file_with_keyring,
    parse_playbook_file_with_keyring, run_playbook, LintReport, LintSeverity, PlaybookReport,
    RunOptions, TaskRecord, TaskStatus, VaultKeyring,
};
use clap::{Args, Parser, Subcommand};
use serde_json::Value;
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
    /// Inspect and query an Ansible inventory (`ansible-inventory` compatible)
    Inventory(InventoryArgs),
    /// Encrypt, decrypt, view, or rekey Ansible Vault AES256 files (`ansible-vault` compatible)
    Vault(VaultArgs),
    /// Static playbook analyzer detecting syntax errors, duplicate keys, risky modes, shell-vs-command, truthy `when`, and hardcoded secrets
    Lint(LintArgs),
}

#[derive(Debug, Args)]
struct PlaybookArgs {
    /// Inventory file path (INI or YAML)
    #[arg(short = 'i', long = "inventory")]
    inventory: PathBuf,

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

    /// Number of parallel host execution forks
    #[arg(short = 'f', long = "forks", default_value_t = 5)]
    forks: usize,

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

    /// Emit machine-readable JSON execution report instead of Ansible text output
    #[arg(long = "json")]
    json: bool,
}

#[derive(Debug, Args)]
struct InventoryArgs {
    /// Inventory file path (INI, YAML, JSON, or executable dynamic inventory script)
    #[arg(short = 'i', long = "inventory")]
    inventory: PathBuf,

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

    /// Output format (`json` or `text`; defaults to structured `json`)
    #[arg(long = "format", default_value = "json")]
    format: String,

    /// Only fail with non-zero exit code on `error`-severity findings (allow warnings)
    #[arg(long = "errors-only")]
    errors_only: bool,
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
        None => {
            println!(
                "ansible-rs v{} — use `ansible-rs playbook ...`, `ansible-rs inventory ...`, `ansible-rs vault ...`, or `ansible-rs lint ...` (see `--help`).",
                env!("CARGO_PKG_VERSION")
            );
            ExitCode::SUCCESS
        }
    }
}

fn build_keyring(
    vault_password_file: Option<&PathBuf>,
    vault_ids: &[String],
) -> Result<VaultKeyring, Box<dyn std::error::Error>> {
    let mut keyring = VaultKeyring::new();
    for spec in vault_ids {
        keyring.add_vault_id_spec(spec)?;
    }
    if let Some(p) = vault_password_file {
        keyring.add_password_file(p)?;
    }
    Ok(keyring)
}

fn handle_playbook(args: PlaybookArgs) -> Result<bool, Box<dyn std::error::Error>> {
    if args.connection != "local" && args.connection != "ssh" {
        return Err(format!(
            "unsupported connection '{}': supported connections are 'local' and 'ssh'",
            args.connection
        )
        .into());
    }

    let keyring = build_keyring(args.vault_password_file.as_ref(), &args.vault_ids)?;
    let kr_opt = if keyring.is_empty() {
        None
    } else {
        Some(&keyring)
    };

    let inventory = parse_inventory_file_with_keyring(&args.inventory, kr_opt)?;
    let playbook = parse_playbook_file_with_keyring(&args.playbook, kr_opt)?;

    let mut extra_vars: BTreeMap<String, Value> = BTreeMap::new();
    for spec in &args.extra_vars {
        let parsed = parse_extra_var(spec)?;
        for (k, v) in parsed {
            extra_vars.insert(k, v);
        }
    }

    let base_dir = args.playbook.parent().map(PathBuf::from);
    let options = RunOptions {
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
        forks: args.forks.max(1),
        connection: args.connection,
        vault_password: None,
        vault_keyring: keyring,
        r#become: args.r#become,
        become_user: args.become_user,
        inline_files: BTreeMap::new(),
        mock_ssh: None,
    };

    let report = run_playbook(&inventory, &playbook, &options)?;

    let env_json_callback = std::env::var("ANSIBLE_STDOUT_CALLBACK")
        .ok()
        .is_some_and(|v| v.trim().eq_ignore_ascii_case("json"));

    if args.json || env_json_callback {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        print_ansible_output(&report);
    }

    Ok(report.succeeded())
}

fn handle_inventory(args: InventoryArgs) -> Result<(), Box<dyn std::error::Error>> {
    let keyring = build_keyring(args.vault_password_file.as_ref(), &args.vault_ids)?;
    let kr_opt = if keyring.is_empty() {
        None
    } else {
        Some(&keyring)
    };
    let inventory = parse_inventory_file_with_keyring(&args.inventory, kr_opt)?;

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
    if args.format.eq_ignore_ascii_case("text") {
        print_lint_text(&report);
    } else {
        println!("{}", serde_json::to_string_pretty(&report)?);
    }
    let ok = if args.errors_only {
        report.error_count == 0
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
        };
        let loc = match f.line {
            Some(l) => format!("{}:{l}", report.file),
            None => report.file.clone(),
        };
        println!("{loc}: [{sev}] {}: {}", f.rule, f.message);
    }
    if report.passed {
        println!("{}: OK (0 errors, 0 warnings)", report.file);
    } else {
        println!(
            "{}: FAILED ({} errors, {} warnings)",
            report.file, report.error_count, report.warning_count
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
