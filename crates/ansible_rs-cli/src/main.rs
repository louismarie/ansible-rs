#![forbid(unsafe_code)]

use clap::Parser;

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
}

fn main() {
    let cli = Cli::parse();
    if cli.info {
        println!(
            "ansible-rs targeting compatibility with ansible/ansible (`ansible-playbook`, Python)"
        );
    } else {
        println!("ansible-rs v0.1.0 — run `cargo run -p ansible_rs-parity -- verify` for the differential parity harness.");
    }
}
