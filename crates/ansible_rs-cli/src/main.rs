#![forbid(unsafe_code)]

use ansible_rs_core::{
    parse_extra_var, parse_inventory_file, parse_playbook_file, run_playbook, PlaybookReport,
    RunOptions, TaskRecord, TaskStatus,
};
use clap::{Args, Parser, Subcommand};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(Debug, Parser)]
#[command(
    name = "ansible-rs",
    version,
    about = "Drop-in Rust playbook runner compatible with Ansible inventory, YAML playbooks, Jinja2 templates, and core modules."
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

    /// Set extra variables as `key=value` or JSON object (repeatable)
    #[arg(short = 'e', long = "extra-vars")]
    extra_vars: Vec<String>,

    /// Connection type (supports `local`)
    #[arg(short = 'c', long = "connection", default_value = "local")]
    connection: String,

    /// Optional sandbox root directory for local target filesystem writes
    #[arg(long = "sandbox")]
    sandbox: Option<PathBuf>,

    /// Emit machine-readable JSON execution report instead of Ansible text output
    #[arg(long = "json")]
    json: bool,
}

#[derive(Debug, Args)]
struct InventoryArgs {
    /// Inventory file path (INI or YAML)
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
        None => {
            println!(
                "ansible-rs v{} — use `ansible-rs playbook ...` or `ansible-rs inventory ...` (see `--help`).",
                env!("CARGO_PKG_VERSION")
            );
            ExitCode::SUCCESS
        }
    }
}

fn handle_playbook(args: PlaybookArgs) -> Result<bool, Box<dyn std::error::Error>> {
    if args.connection != "local" {
        return Err(format!(
            "unsupported connection '{}': only 'local' connection is currently enabled",
            args.connection
        )
        .into());
    }

    let inventory = parse_inventory_file(&args.inventory)?;
    let playbook = parse_playbook_file(&args.playbook)?;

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
        extra_vars,
        target_root: args.sandbox,
        base_dir,
        allow_commands: true,
        inline_files: BTreeMap::new(),
    };

    let report = run_playbook(&inventory, &playbook, &options)?;

    if args.json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        print_ansible_output(&report);
    }

    Ok(report.succeeded())
}

fn handle_inventory(args: InventoryArgs) -> Result<(), Box<dyn std::error::Error>> {
    let inventory = parse_inventory_file(&args.inventory)?;

    if let Some(host) = args.host {
        let vars = inventory.inventory_vars_for_host(&host);
        println!("{}", serde_json::to_string_pretty(&vars)?);
        return Ok(());
    }

    if args.graph {
        print_inventory_graph(&inventory, "all", "", true);
        return Ok(());
    }

    // Default or explicit `--list` emits Ansible-compatible JSON inventory.
    let _ = args.list;
    let json = inventory.to_ansible_inventory_json();
    println!("{}", serde_json::to_string_pretty(&json)?);
    Ok(())
}

fn print_inventory_graph(
    inv: &ansible_rs_core::Inventory,
    group: &str,
    prefix: &str,
    is_root: bool,
) {
    if is_root {
        println!("@{group}:");
    } else {
        println!("{prefix}|--@{group}:");
    }
    let child_prefix = if is_root {
        "  ".to_string()
    } else {
        format!("{prefix}|  ")
    };
    if let Some(children) = inv.group_children.get(group) {
        for child in children {
            print_inventory_graph(inv, child, &child_prefix, false);
        }
    }
    if let Some(hosts) = inv.group_hosts.get(group) {
        for host in hosts {
            println!("{child_prefix}|--{host}");
        }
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
    if let Some(diff) = &rec.diff {
        print!("{diff}");
    }
    if !rec.item_results.is_empty() {
        for item in &rec.item_results {
            if let Some(d) = &item.diff {
                print!("{d}");
            }
            let label = status_label(item.status);
            println!("{label}: [{}] => (item={})", rec.host, item.item);
        }
        if rec.ignored {
            println!("...ignoring");
        }
        return;
    }

    let label = status_label(rec.status);
    match &rec.msg {
        Some(msg) => println!("{label}: [{}] => {{\"msg\": {:?}}}", rec.host, msg),
        None => println!("{label}: [{}]", rec.host),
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
