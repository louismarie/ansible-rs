#![forbid(unsafe_code)]

use ansible_rs_core::{
    check_galaxy_requirements, decrypt_bytes, encrypt_bytes, lint_playbook_str,
    parse_galaxy_catalog_yaml, parse_ini_inventory_full, parse_inventory_file_with_keyring,
    parse_inventory_with_keyring, parse_playbook_with_keyring, parse_requirements_yaml,
    parse_yaml_inventory_with_keyring, plan_playbook, render_junit_xml, render_lint_sarif,
    resolve_galaxy_dependencies, run_adhoc, run_playbook, AnsibleConfig, HostRecap, Inventory,
    MockSshTransport, PlaybookReport, RunOptions, SshConfig, SshTransport, TaskStatus,
    TemplateEngine, Transport, VaultKeyring,
};
use base64::engine::general_purpose::STANDARD as BASE64_STD;
use base64::Engine;
use clap::{Parser, Subcommand};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tempfile::TempDir;

#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;

#[derive(Debug, Parser)]
#[command(name = "ansible_rs-parity")]
struct Cli {
    #[command(subcommand)]
    command: CommandArg,
}

#[derive(Debug, Subcommand)]
enum CommandArg {
    Verify {
        #[arg(long)]
        strict: bool,
        #[arg(long)]
        live_oracle: bool,
        #[arg(long)]
        filter: Option<String>,
        #[arg(long)]
        jobs: Option<usize>,
    },
    Bench,
}

#[derive(Debug, Deserialize)]
struct Manifest {
    repo: String,
    upstream: String,
    oracle_cmd: String,
    cases: Vec<ManifestCase>,
}

#[derive(Debug, Deserialize)]
struct ManifestCase {
    id: String,
    category: String,
    description: String,
    fixture: String,
}

#[derive(Debug, Serialize)]
struct CaseReport {
    id: String,
    category: String,
    description: String,
    passed: bool,
    elapsed_us: u128,
    rust_ms: Option<f64>,
    oracle_ms: Option<f64>,
    speedup: Option<f64>,
    checks_passed: usize,
    checks_total: usize,
    detail: String,
}

#[derive(Debug, Serialize)]
struct ParityReport {
    repo: String,
    upstream: String,
    oracle_cmd: String,
    passed: usize,
    total: usize,
    pass_rate_pct: f64,
    checks_passed: usize,
    checks_total: usize,
    live_oracle_requested: bool,
    live_oracle_status: String,
    live_oracle_cases_verified: usize,
    total_rust_ms: f64,
    total_oracle_ms: f64,
    overall_speedup: Option<f64>,
    cases: Vec<CaseReport>,
}

#[derive(Debug, Deserialize, Default)]
struct FixtureOptions {
    #[serde(default)]
    check_mode: bool,
    #[serde(default)]
    diff_mode: bool,
    limit: Option<String>,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    skip_tags: Vec<String>,
    start_at_task: Option<String>,
    #[serde(default)]
    extra_vars: BTreeMap<String, Value>,
    #[serde(default)]
    allow_commands: bool,
    forks: Option<usize>,
}

#[derive(Debug, Deserialize)]
struct TemplateCheck {
    template: String,
    host: Option<String>,
    #[serde(default)]
    vars: BTreeMap<String, Value>,
    expected: String,
}

#[derive(Debug, Deserialize)]
struct ExpectedRecap {
    ok: Option<usize>,
    changed: Option<usize>,
    failed: Option<usize>,
    skipped: Option<usize>,
    rescued: Option<usize>,
    ignored: Option<usize>,
}

#[derive(Debug, Deserialize)]
struct ExpectedTaskCheck {
    task: String,
    host: Option<String>,
    status: Option<String>,
    changed: Option<bool>,
    diff_contains: Option<String>,
    msg: Option<String>,
}

#[derive(Debug, Deserialize, Clone)]
struct ExpectedFileCheck {
    exists: bool,
    content: Option<String>,
    content_b64: Option<String>,
    #[serde(default)]
    contains: Vec<String>,
    mode: Option<String>,
    is_symlink: Option<bool>,
}

#[derive(Debug, Deserialize, Clone)]
struct MockHttpRoute {
    #[serde(default = "default_http_status")]
    status: u16,
    #[serde(default = "default_content_type")]
    content_type: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    echo: bool,
}

fn default_http_status() -> u16 {
    200
}

fn default_content_type() -> String {
    "application/json".to_string()
}

#[derive(Debug, Deserialize, Clone)]
struct BenchmarkScaleSpec {
    hosts: usize,
    tasks: usize,
    #[serde(default)]
    mode: Option<String>,
}

#[derive(Debug, Deserialize, Clone)]
struct VaultRekeyCheck {
    payload: String,
    from_id: String,
    from_password: String,
    to_id: String,
    to_password: String,
}

#[derive(Debug, Deserialize, Clone)]
struct LintFixtureCheck {
    yaml: String,
    expect_passed: bool,
    #[serde(default)]
    expected_rules: Vec<String>,
    #[serde(default)]
    forbidden_rules: Vec<String>,
    expected_exit_code: Option<i32>,
}

#[derive(Debug, Deserialize, Clone)]
struct SarifLintFixtureCheck {
    yaml: String,
    #[serde(default)]
    file_name: Option<String>,
    expect_passed: bool,
    #[serde(default)]
    expect_strict_passed: Option<bool>,
    #[serde(default)]
    expected_rules: Vec<String>,
    #[serde(default)]
    forbidden_rules: Vec<String>,
    #[serde(default)]
    expected_levels: BTreeMap<String, String>,
    expected_exit_code: Option<i32>,
    #[serde(default)]
    expected_strict_exit_code: Option<i32>,
}

#[derive(Debug, Deserialize, Clone)]
struct GalaxyResolveFixtureCheck {
    requirements_yaml: String,
    #[serde(default)]
    catalog_yaml: Option<String>,
    #[serde(default)]
    collection_files: BTreeMap<String, String>,
    #[serde(default)]
    role_files: BTreeMap<String, String>,
    expect_passed: bool,
    #[serde(default)]
    expected_collections: BTreeMap<String, String>,
    #[serde(default)]
    expected_roles: BTreeMap<String, String>,
    #[serde(default)]
    expected_install_order_before: Vec<[String; 2]>,
    #[serde(default)]
    expect_conflict: bool,
    #[serde(default)]
    expected_conflict_packages: Vec<String>,
    #[serde(default)]
    expect_cycle: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Deserialize, Clone)]
struct AdhocFixtureCheck {
    pattern: String,
    #[serde(default = "default_adhoc_module")]
    module: String,
    args: Option<String>,
    #[serde(default)]
    check_mode: bool,
    #[serde(default)]
    diff_mode: bool,
    forks: Option<usize>,
    limit: Option<String>,
    #[serde(default)]
    expected_hosts: Vec<String>,
    #[serde(default = "default_true")]
    expect_succeeded: bool,
    expected_status: Option<String>,
    #[serde(default)]
    expected_stdout_contains: Vec<String>,
    #[serde(default)]
    expected_data_keys: Vec<String>,
    #[serde(default)]
    expected_files: BTreeMap<String, ExpectedFileCheck>,
}

fn default_adhoc_module() -> String {
    "command".to_string()
}

#[derive(Debug, Deserialize, Clone)]
struct GalaxyFixtureCheck {
    requirements_yaml: Option<String>,
    #[serde(default)]
    role_files: BTreeMap<String, String>,
    expect_passed: bool,
    #[serde(default)]
    expected_missing_roles: Vec<String>,
    #[serde(default)]
    expect_cycle: bool,
    expected_role_count: Option<usize>,
    expected_collection_count: Option<usize>,
}

#[derive(Debug, Deserialize, Clone)]
struct ExpectedPlanCheck {
    total_plays: Option<usize>,
    total_unique_hosts: Option<usize>,
    total_roles: Option<usize>,
    total_tasks: Option<usize>,
    total_active_tasks: Option<usize>,
    total_host_task_executions: Option<usize>,
    total_handlers: Option<usize>,
    #[serde(default)]
    expected_role_order: Vec<String>,
}

#[derive(Debug, Deserialize, Clone)]
struct ExpectedJunitCheck {
    #[serde(default)]
    contains: Vec<String>,
    #[serde(default)]
    forbidden: Vec<String>,
}

fn default_main_branch() -> String {
    "main".to_string()
}

#[derive(Debug, Deserialize, Clone)]
struct PreseedGitCommit {
    message: String,
    files: BTreeMap<String, String>,
    #[serde(default)]
    branch: Option<String>,
    #[serde(default)]
    tag: Option<String>,
}

#[derive(Debug, Deserialize, Clone)]
struct PreseedGitRepoSpec {
    #[serde(default = "default_main_branch")]
    default_branch: String,
    commits: Vec<PreseedGitCommit>,
}

#[derive(Debug, Deserialize, Clone)]
struct ExpectedConfigCheck {
    forks: Option<usize>,
    timeout: Option<u64>,
    stdout_callback: Option<String>,
    gathering: Option<String>,
    host_key_checking: Option<bool>,
    fact_path_contains: Option<String>,
    roles_path_count: Option<usize>,
    has_inventory: Option<bool>,
    has_vault_password_file: Option<bool>,
    vault_identity_count: Option<usize>,
    ssh_pipelining: Option<bool>,
    ssh_args: Option<String>,
    control_path: Option<String>,
    ssh_retries: Option<usize>,
}

#[derive(Debug, Deserialize)]
struct FixtureSpec {
    #[serde(default)]
    inventory: String,
    inventory_format: Option<String>,
    inventory_script: Option<String>,
    #[serde(default)]
    inventory_extra_files: BTreeMap<String, String>,
    playbook: Option<String>,
    ansible_cfg: Option<String>,
    expected_config: Option<ExpectedConfigCheck>,
    vault_password: Option<String>,
    #[serde(default)]
    vault_ids: BTreeMap<String, String>,
    #[serde(default)]
    vault_roundtrip_payloads: Vec<String>,
    #[serde(default)]
    vault_rekey_checks: Vec<VaultRekeyCheck>,
    #[serde(default)]
    lint_checks: Vec<LintFixtureCheck>,
    #[serde(default)]
    sarif_lint_checks: Vec<SarifLintFixtureCheck>,
    #[serde(default)]
    adhoc_checks: Vec<AdhocFixtureCheck>,
    #[serde(default)]
    galaxy_checks: Vec<GalaxyFixtureCheck>,
    #[serde(default)]
    galaxy_resolve_checks: Vec<GalaxyResolveFixtureCheck>,
    expected_plan: Option<ExpectedPlanCheck>,
    expected_junit: Option<ExpectedJunitCheck>,
    #[serde(default)]
    expect_playbook_error: bool,
    expected_error_contains: Option<String>,
    #[serde(default)]
    inline_files: BTreeMap<String, String>,
    #[serde(default)]
    preseed_dirs: Vec<String>,
    #[serde(default)]
    preseed_files: BTreeMap<String, String>,
    #[serde(default)]
    preseed_binary_files_b64: BTreeMap<String, String>,
    #[serde(default)]
    preseed_modes: BTreeMap<String, String>,
    #[serde(default)]
    preseed_symlinks: BTreeMap<String, String>,
    #[serde(default)]
    preseed_archives: BTreeMap<String, BTreeMap<String, String>>,
    #[serde(default)]
    preseed_raw_archives: BTreeMap<String, BTreeMap<String, String>>,
    #[serde(default)]
    preseed_git_repos: BTreeMap<String, PreseedGitRepoSpec>,
    #[serde(default)]
    forbidden_in_report_and_stdout: Vec<String>,
    #[serde(default)]
    expected_mock_ssh_files: Vec<String>,
    #[serde(default)]
    expect_nonzero_exit: bool,
    #[serde(default)]
    env_vars: BTreeMap<String, String>,
    #[serde(default)]
    mock_http_routes: BTreeMap<String, MockHttpRoute>,
    benchmark_scale: Option<BenchmarkScaleSpec>,
    #[serde(default)]
    live_ssh_container: bool,
    #[serde(default)]
    options: FixtureOptions,
    #[serde(default)]
    expected_hosts: Vec<String>,
    #[serde(default)]
    expected_groups: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    expected_vars: BTreeMap<String, BTreeMap<String, Value>>,
    #[serde(default)]
    pattern_checks: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    template_checks: Vec<TemplateCheck>,
    #[serde(default)]
    expected_recap: BTreeMap<String, ExpectedRecap>,
    #[serde(default)]
    expected_tasks: Vec<ExpectedTaskCheck>,
    #[serde(default)]
    expected_task_order: Vec<[String; 2]>,
    expected_handlers: Option<Vec<String>>,
    #[serde(default)]
    expected_facts: BTreeMap<String, BTreeMap<String, Value>>,
    #[serde(default)]
    expected_files: BTreeMap<String, ExpectedFileCheck>,
    #[serde(default)]
    verify_idempotent: bool,
    #[serde(default)]
    verify_check_diff: bool,
    #[serde(default)]
    verify_inventory_json: bool,
    #[serde(default)]
    verify_inventory_graph: bool,
    #[serde(default)]
    verify_inventory_hosts: Vec<String>,
    #[serde(default)]
    verify_missing_host_error: bool,
    #[serde(default)]
    skip_live_oracle_playbook: bool,
    #[serde(default)]
    skip_live_oracle_recap: bool,
    #[serde(default)]
    skip_live_oracle_fs: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum OracleBackend {
    HostBinaries {
        ansible_bin: PathBuf,
        playbook_bin: PathBuf,
        inventory_bin: PathBuf,
        vault_bin: PathBuf,
        version: String,
    },
    DockerImage(String),
    Unavailable(String),
}

impl OracleBackend {
    fn detect() -> Self {
        // 1. Prefer repo-local gitignored venv (`oracle/.venv/bin`)
        let local_venv_dir = PathBuf::from("oracle/.venv/bin");
        if let Some(found) = Self::probe_bin_dir(&local_venv_dir) {
            return found;
        }

        // 2. Check explicit env override `ANSIBLE_ORACLE_BIN_DIR`
        if let Ok(dir) = std::env::var("ANSIBLE_ORACLE_BIN_DIR") {
            let p = PathBuf::from(dir.trim());
            if let Some(found) = Self::probe_bin_dir(&p) {
                return found;
            }
        }

        // 3. Check `ansible-playbook` on PATH
        if let Ok(out) = Command::new("ansible-playbook").arg("--version").output() {
            if out.status.success() {
                let version = first_version_line(&out.stdout);
                return Self::HostBinaries {
                    ansible_bin: PathBuf::from("ansible"),
                    playbook_bin: PathBuf::from("ansible-playbook"),
                    inventory_bin: PathBuf::from("ansible-inventory"),
                    vault_bin: PathBuf::from("ansible-vault"),
                    version,
                };
            }
        }

        // 4. Optional Docker image
        if let Ok(img) = std::env::var("ANSIBLE_ORACLE_IMAGE") {
            if !img.trim().is_empty() {
                if let Ok(out) = Command::new("docker")
                    .args(["image", "inspect", img.trim()])
                    .output()
                {
                    if out.status.success() {
                        return Self::DockerImage(img.trim().to_string());
                    }
                }
            }
        }

        Self::Unavailable(
            "no host `ansible-playbook` or `oracle/.venv` detected; verified against recorded upstream corpus"
                .to_string(),
        )
    }

    fn probe_bin_dir(dir: &Path) -> Option<Self> {
        let abs_dir = fs::canonicalize(dir).ok()?;
        let pb = abs_dir.join("ansible-playbook");
        if !pb.is_file() {
            return None;
        }
        let out = Command::new(&pb).arg("--version").output().ok()?;
        if !out.status.success() {
            return None;
        }
        let version = first_version_line(&out.stdout);
        Some(Self::HostBinaries {
            ansible_bin: abs_dir.join("ansible"),
            playbook_bin: pb,
            inventory_bin: abs_dir.join("ansible-inventory"),
            vault_bin: abs_dir.join("ansible-vault"),
            version,
        })
    }

    fn description(&self) -> String {
        match self {
            Self::HostBinaries { version, .. } => format!("active ({version})"),
            Self::DockerImage(img) => format!("active (docker: {img})"),
            Self::Unavailable(reason) => format!("unavailable ({reason})"),
        }
    }
}

fn first_version_line(stdout: &[u8]) -> String {
    let text = String::from_utf8_lossy(stdout);
    text.lines()
        .find(|l| l.contains("ansible-playbook"))
        .or_else(|| text.lines().next())
        .unwrap_or("ansible-playbook")
        .trim()
        .to_string()
}

/// Locate a compiled `ansible-rs` CLI binary for apples-to-apples subprocess benchmarking.
fn find_ansible_rs_binary() -> Option<PathBuf> {
    for candidate in ["target/release/ansible-rs", "target/debug/ansible-rs"] {
        let p = PathBuf::from(candidate);
        if p.is_file() {
            return fs::canonicalize(&p).ok().or(Some(p));
        }
    }
    None
}

struct CheckCounter {
    passed: usize,
    total: usize,
    failures: Vec<String>,
}

impl CheckCounter {
    fn new() -> Self {
        Self {
            passed: 0,
            total: 0,
            failures: Vec::new(),
        }
    }

    fn check(&mut self, cond: bool, err_msg: impl FnOnce() -> String) {
        self.total += 1;
        if cond {
            self.passed += 1;
        } else {
            self.failures.push(err_msg());
        }
    }
}

struct MockHttpServer {
    base_url: String,
    port: u16,
    stop: Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl MockHttpServer {
    fn start(routes: BTreeMap<String, MockHttpRoute>) -> Result<Self, Box<dyn std::error::Error>> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        listener.set_nonblocking(true)?;
        let port = listener.local_addr()?.port();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_flag = Arc::clone(&stop);

        let handle = std::thread::spawn(move || {
            while !stop_flag.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        // BSD sockets inherit O_NONBLOCK from the listening socket.
                        // Wait for the request instead of treating WouldBlock as EOF.
                        if stream.set_nonblocking(false).is_err() {
                            continue;
                        }
                        let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
                        let mut raw = Vec::new();
                        let mut buf = [0u8; 4096];
                        let mut header_end: Option<usize> = None;
                        let mut content_len: usize = 0;
                        loop {
                            match stream.read(&mut buf) {
                                Ok(0) => break,
                                Ok(n) => {
                                    raw.extend_from_slice(&buf[..n]);
                                    if header_end.is_none() {
                                        if let Some(pos) =
                                            raw.windows(4).position(|w| w == b"\r\n\r\n")
                                        {
                                            header_end = Some(pos + 4);
                                            let hdr_text = String::from_utf8_lossy(&raw[..pos]);
                                            for line in hdr_text.lines().skip(1) {
                                                if let Some((k, v)) = line.split_once(':') {
                                                    if k.trim()
                                                        .eq_ignore_ascii_case("content-length")
                                                    {
                                                        content_len =
                                                            v.trim().parse::<usize>().unwrap_or(0);
                                                    }
                                                }
                                            }
                                        }
                                    }
                                    if let Some(he) = header_end {
                                        if raw.len() >= he + content_len {
                                            break;
                                        }
                                    }
                                }
                                Err(_) => break,
                            }
                        }

                        let he = header_end.unwrap_or(raw.len());
                        let hdr_str =
                            String::from_utf8_lossy(&raw[..he.saturating_sub(4).min(raw.len())]);
                        let req_body_bytes = if he <= raw.len() { &raw[he..] } else { &[] };
                        let req_body = String::from_utf8_lossy(req_body_bytes).into_owned();
                        let mut lines = hdr_str.lines();
                        let first_line = lines.next().unwrap_or("");
                        let mut parts = first_line.split_whitespace();
                        let req_method = parts.next().unwrap_or("GET").to_ascii_uppercase();
                        let req_path = parts.next().unwrap_or("/");

                        let mut req_headers = serde_json::Map::new();
                        for line in lines {
                            if let Some((k, v)) = line.split_once(':') {
                                req_headers.insert(
                                    k.trim().to_ascii_lowercase(),
                                    Value::String(v.trim().to_string()),
                                );
                            }
                        }

                        let method_key = format!("{req_method} {req_path}");
                        let route_opt = routes.get(&method_key).or_else(|| routes.get(req_path));
                        let (status, ct, body_owned): (u16, String, String) = match route_opt {
                            Some(r) if r.echo => {
                                let parsed_json =
                                    serde_json::from_str::<Value>(&req_body).unwrap_or(Value::Null);
                                let payload = serde_json::json!({
                                    "method": req_method,
                                    "path": req_path,
                                    "headers": req_headers,
                                    "body": req_body,
                                    "json": parsed_json,
                                });
                                (
                                    r.status,
                                    "application/json".to_string(),
                                    payload.to_string(),
                                )
                            }
                            Some(r) => (r.status, r.content_type.clone(), r.body.clone()),
                            None => (404, "text/plain".to_string(), "not found".to_string()),
                        };
                        let reason = match status {
                            200 => "OK",
                            201 => "Created",
                            202 => "Accepted",
                            204 => "No Content",
                            400 => "Bad Request",
                            404 => "Not Found",
                            500 => "Internal Server Error",
                            _ => "Status",
                        };
                        let resp = if status == 204 {
                            format!("HTTP/1.1 {status} {reason}\r\nConnection: close\r\n\r\n")
                        } else {
                            format!(
                                "HTTP/1.1 {status} {reason}\r\nContent-Type: {ct}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body_owned}",
                                body_owned.len()
                            )
                        };
                        let _ = stream.write_all(resp.as_bytes());
                        let _ = stream.flush();
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        });

        Ok(Self {
            base_url: format!("http://127.0.0.1:{port}"),
            port,
            stop,
            handle: Some(handle),
        })
    }
}

impl Drop for MockHttpServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum TreeEntry {
    Dir { mode: u32 },
    File { content: Vec<u8>, mode: u32 },
    Symlink { target: String },
}

struct EvalResult {
    passed: bool,
    checks_passed: usize,
    checks_total: usize,
    rust_ms: Option<f64>,
    oracle_ms: Option<f64>,
    live_verified: bool,
    detail: String,
}

fn generate_scale_fixture(scale: &BenchmarkScaleSpec) -> (String, String) {
    if scale.mode.as_deref() == Some("template_fleet") {
        let half = (scale.hosts / 2).max(1);
        let width = scale.hosts.to_string().len();
        let inv = format!(
            "[eu]\nweb[{:0w$}:{:0w$}] region=eu-west tier=frontend\n\n\
             [us]\nweb[{:0w$}:{:0w$}] region=us-east tier=backend\n\n\
             [fleet:children]\neu\nus\n\n\
             [fleet:vars]\nrelease_ver=3.0.0\napp_domain=example.internal\n",
            1,
            half,
            half + 1,
            scale.hosts,
            w = width
        );
        let mut pb = String::from(
            "- name: 1000-host template & inventory fleet benchmark\n  hosts: fleet\n  gather_facts: false\n  vars:\n    base_cfg:\n      retries: 3\n      tls: true\n  tasks:\n",
        );
        for i in 1..=scale.tasks {
            pb.push_str(&format!(
                "    - name: Render fleet fact {i:02}\n      set_fact:\n        cfg_{i:02}: \"{{{{ inventory_hostname | upper }}}}.{{{{ region }}}}.{{{{ app_domain }}}}:{{{{ release_ver }}}}-{i:02}\"\n"
            ));
        }
        return (inv, pb);
    }

    let mut inv = String::from("[fleet]\n");
    inv.push_str(&format!(
        "node[001:{:03}] app_tier=prod region=eu-west\n",
        scale.hosts
    ));
    let mut pb = String::from(
        "- name: Fleet planning scale benchmark\n  hosts: fleet\n  gather_facts: false\n  vars:\n    release_ver: \"2.5.0\"\n  tasks:\n",
    );
    for i in 1..=scale.tasks {
        pb.push_str(&format!(
            "    - name: Plan task {i:02}\n      set_fact:\n        step_{i:02}: \"{{{{ inventory_hostname }}}}-{{{{ release_ver }}}}-{i:02}\"\n"
        ));
    }
    (inv, pb)
}

struct EnvGuard {
    saved: Vec<(String, Option<String>)>,
}

impl EnvGuard {
    fn apply(vars: &BTreeMap<String, String>) -> Self {
        let mut saved = Vec::with_capacity(vars.len());
        for (k, v) in vars {
            saved.push((k.clone(), std::env::var(k).ok()));
            std::env::set_var(k, v);
        }
        Self { saved }
    }
}

impl Drop for EnvGuard {
    fn drop(&mut self) {
        for (k, prev) in self.saved.iter().rev() {
            match prev {
                Some(v) => std::env::set_var(k, v),
                None => std::env::remove_var(k),
            }
        }
    }
}

fn seed_archives(
    root: &Path,
    archives: &BTreeMap<String, BTreeMap<String, String>>,
) -> Result<(), Box<dyn std::error::Error>> {
    for (archive_rel, entries) in archives {
        let cleaned = archive_rel.trim_start_matches('/');
        let dest = root.join(cleaned);
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)?;
        }
        if cleaned.to_ascii_lowercase().ends_with(".zip") {
            let entries_json = serde_json::to_string(entries)?;
            let py_code = "import sys, json, zipfile\ndest = sys.argv[1]\nentries = json.loads(sys.argv[2])\nwith zipfile.ZipFile(dest, 'w', compression=zipfile.ZIP_DEFLATED) as zf:\n    for name in sorted(entries.keys()):\n        zf.writestr(name, entries[name].encode('utf-8'))\n";
            let out = Command::new("python3")
                .args(["-c", py_code])
                .arg(&dest)
                .arg(&entries_json)
                .output()?;
            if !out.status.success() {
                return Err(format!(
                    "failed to create zip archive '{archive_rel}': {}",
                    String::from_utf8_lossy(&out.stderr)
                )
                .into());
            }
            continue;
        }
        let stage = TempDir::new()?;
        for (entry_rel, content) in entries {
            let ep = stage.path().join(entry_rel.trim_start_matches('/'));
            if let Some(parent) = ep.parent() {
                fs::create_dir_all(parent)?;
                #[cfg(unix)]
                {
                    let mut cur = parent;
                    while cur != stage.path() && cur.starts_with(stage.path()) {
                        let _ = fs::set_permissions(cur, fs::Permissions::from_mode(0o755));
                        let Some(next) = cur.parent() else {
                            break;
                        };
                        cur = next;
                    }
                }
            }
            fs::write(&ep, content)?;
            #[cfg(unix)]
            {
                let _ = fs::set_permissions(&ep, fs::Permissions::from_mode(0o644));
            }
        }
        let mut names: Vec<String> = Vec::new();
        for e in fs::read_dir(stage.path())? {
            let e = e?;
            names.push(e.file_name().to_string_lossy().into_owned());
        }
        names.sort();
        let tar_flag = if cleaned.ends_with(".tar.gz") || cleaned.ends_with(".tgz") {
            "-czf"
        } else if cleaned.ends_with(".tar.bz2")
            || cleaned.ends_with(".tbz2")
            || cleaned.ends_with(".tbz")
        {
            "-cjf"
        } else if cleaned.ends_with(".tar.xz") || cleaned.ends_with(".txz") {
            "-cJf"
        } else {
            "-cf"
        };
        let mut cmd = Command::new("tar");
        cmd.arg(tar_flag).arg(&dest).arg("-C").arg(stage.path());
        for n in &names {
            cmd.arg(n);
        }
        let out = cmd.output()?;
        if !out.status.success() {
            return Err(format!(
                "failed to create archive '{archive_rel}': {}",
                String::from_utf8_lossy(&out.stderr)
            )
            .into());
        }
    }
    Ok(())
}

/// Create archives with verbatim (potentially adversarial/zip-slip) entry names like `../../escape.txt`.
fn seed_raw_archives(
    root: &Path,
    archives: &BTreeMap<String, BTreeMap<String, String>>,
) -> Result<(), Box<dyn std::error::Error>> {
    for (archive_rel, entries) in archives {
        let cleaned = archive_rel.trim_start_matches('/');
        let dest = root.join(cleaned);
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)?;
        }
        let entries_json = serde_json::to_string(entries)?;
        let py_code = if cleaned.to_ascii_lowercase().ends_with(".zip") {
            "import sys, json, zipfile\ndest = sys.argv[1]\nentries = json.loads(sys.argv[2])\nwith zipfile.ZipFile(dest, 'w', compression=zipfile.ZIP_DEFLATED) as zf:\n    for name in sorted(entries.keys()):\n        zf.writestr(name, entries[name].encode('utf-8'))\n"
        } else {
            "import sys, json, io, tarfile\ndest = sys.argv[1]\nentries = json.loads(sys.argv[2])\nmode = 'w:gz' if dest.endswith(('.tar.gz', '.tgz')) else 'w'\nwith tarfile.open(dest, mode) as tf:\n    for name in sorted(entries.keys()):\n        raw = entries[name].encode('utf-8')\n        ti = tarfile.TarInfo(name=name)\n        ti.size = len(raw)\n        tf.addfile(ti, io.BytesIO(raw))\n"
        };
        let out = Command::new("python3")
            .args(["-c", py_code])
            .arg(&dest)
            .arg(&entries_json)
            .output()?;
        if !out.status.success() {
            return Err(format!(
                "failed to create raw archive '{archive_rel}': {}",
                String::from_utf8_lossy(&out.stderr)
            )
            .into());
        }
    }
    Ok(())
}

fn seed_git_repos(
    root: &Path,
    repos: &BTreeMap<String, PreseedGitRepoSpec>,
) -> Result<(), Box<dyn std::error::Error>> {
    if repos.is_empty() {
        return Ok(());
    }
    let git_env = [
        ("GIT_AUTHOR_NAME", "Parity Test"),
        ("GIT_AUTHOR_EMAIL", "parity@example.com"),
        ("GIT_COMMITTER_NAME", "Parity Test"),
        ("GIT_COMMITTER_EMAIL", "parity@example.com"),
        ("GIT_AUTHOR_DATE", "2026-01-01T00:00:00Z"),
        ("GIT_COMMITTER_DATE", "2026-01-01T00:00:00Z"),
    ];
    for (rel, spec) in repos {
        let bare_path = root.join(rel.trim_start_matches('/'));
        if let Some(parent) = bare_path.parent() {
            fs::create_dir_all(parent)?;
        }
        let init = Command::new("git")
            .args(["init", "--bare", "-b", &spec.default_branch])
            .arg(&bare_path)
            .output()?;
        if !init.status.success() {
            return Err(format!(
                "git init --bare failed: {}",
                String::from_utf8_lossy(&init.stderr)
            )
            .into());
        }
        let stage = TempDir::new()?;
        let work = stage.path().join("work");
        let cl = Command::new("git")
            .arg("clone")
            .arg(&bare_path)
            .arg(&work)
            .output()?;
        if !cl.status.success() {
            return Err(format!(
                "git clone stage failed: {}",
                String::from_utf8_lossy(&cl.stderr)
            )
            .into());
        }
        let mut current_branch = spec.default_branch.clone();
        let mut created_branches = std::collections::BTreeSet::new();
        for (idx, commit) in spec.commits.iter().enumerate() {
            if let Some(ref br) = commit.branch {
                if br != &current_branch {
                    let mut co = Command::new("git");
                    co.arg("-C").arg(&work).arg("checkout");
                    if !created_branches.contains(br) {
                        co.arg("-b");
                        created_branches.insert(br.clone());
                    }
                    co.arg(br);
                    let out = co.envs(git_env).output()?;
                    if !out.status.success() {
                        return Err(format!(
                            "git checkout branch '{br}' failed: {}",
                            String::from_utf8_lossy(&out.stderr)
                        )
                        .into());
                    }
                    current_branch = br.clone();
                }
            } else if idx == 0 {
                created_branches.insert(current_branch.clone());
            }
            for (fpath, content) in &commit.files {
                let p = work.join(fpath.trim_start_matches('/'));
                if let Some(parent) = p.parent() {
                    fs::create_dir_all(parent)?;
                }
                fs::write(&p, content)?;
            }
            let add = Command::new("git")
                .args(["-C"])
                .arg(&work)
                .args(["add", "-A"])
                .envs(git_env)
                .output()?;
            if !add.status.success() {
                return Err(
                    format!("git add failed: {}", String::from_utf8_lossy(&add.stderr)).into(),
                );
            }
            let cm = Command::new("git")
                .args(["-C"])
                .arg(&work)
                .args(["commit", "--allow-empty", "-m", &commit.message])
                .envs(git_env)
                .output()?;
            if !cm.status.success() {
                return Err(
                    format!("git commit failed: {}", String::from_utf8_lossy(&cm.stderr)).into(),
                );
            }
            if let Some(ref tag) = commit.tag {
                let tg = Command::new("git")
                    .args(["-C"])
                    .arg(&work)
                    .args(["tag", tag])
                    .envs(git_env)
                    .output()?;
                if !tg.status.success() {
                    return Err(format!(
                        "git tag '{tag}' failed: {}",
                        String::from_utf8_lossy(&tg.stderr)
                    )
                    .into());
                }
            }
        }
        let push = Command::new("git")
            .args(["-C"])
            .arg(&work)
            .args(["push", "--all", "origin"])
            .envs(git_env)
            .output()?;
        if !push.status.success() {
            return Err(format!(
                "git push --all failed: {}",
                String::from_utf8_lossy(&push.stderr)
            )
            .into());
        }
        let push_tags = Command::new("git")
            .args(["-C"])
            .arg(&work)
            .args(["push", "--tags", "origin"])
            .envs(git_env)
            .output()?;
        if !push_tags.status.success() {
            return Err(format!(
                "git push --tags failed: {}",
                String::from_utf8_lossy(&push_tags.stderr)
            )
            .into());
        }
    }
    Ok(())
}

fn eval_fixture(
    spec: &FixtureSpec,
    oracle: Option<&OracleBackend>,
) -> Result<EvalResult, Box<dyn std::error::Error>> {
    if spec.live_ssh_container {
        return eval_live_ssh_fixture(spec, oracle);
    }

    let _env_guard = EnvGuard::apply(&spec.env_vars);
    let mut c = CheckCounter::new();
    let mut rust_ms: Option<f64> = None;
    let mut oracle_ms: Option<f64> = None;
    let mut live_verified = false;

    // Optional mock HTTP server for `uri` fixtures
    let mock_http = if !spec.mock_http_routes.is_empty() {
        Some(MockHttpServer::start(spec.mock_http_routes.clone())?)
    } else {
        None
    };

    // Support synthetic scale fixtures (e.g., 500 hosts x 50 tasks)
    let (inventory_text, playbook_text_opt) = if let Some(scale) = &spec.benchmark_scale {
        let (inv_s, pb_s) = generate_scale_fixture(scale);
        (inv_s, Some(pb_s))
    } else {
        (spec.inventory.clone(), spec.playbook.clone())
    };

    let vault_pw = spec.vault_password.as_deref();
    let mut vault_kr = VaultKeyring::new();
    for (lbl, pw) in &spec.vault_ids {
        vault_kr.add(lbl.clone(), pw.clone());
    }
    if let Some(pw) = vault_pw {
        vault_kr.add("default", pw);
    }
    let kr_opt = if vault_kr.is_empty() {
        None
    } else {
        Some(&vault_kr)
    };

    // 1. Parse inventory (supports static INI/YAML, executable dynamic script, and adjacent group_vars/host_vars)
    let inv: Inventory =
        if spec.inventory_script.is_some() || !spec.inventory_extra_files.is_empty() {
            let inv_tmp = TempDir::new()?;
            for (rel, content) in &spec.inventory_extra_files {
                let p = inv_tmp.path().join(rel.trim_start_matches('/'));
                if let Some(parent) = p.parent() {
                    fs::create_dir_all(parent)?;
                }
                fs::write(&p, content)?;
            }
            let inv_file = if let Some(script) = &spec.inventory_script {
                let p = inv_tmp.path().join("dynamic_inventory.py");
                fs::write(&p, script)?;
                #[cfg(unix)]
                fs::set_permissions(&p, fs::Permissions::from_mode(0o755))?;
                p
            } else {
                let ext = match spec.inventory_format.as_deref() {
                    Some("yaml") => "yml",
                    _ => "ini",
                };
                let p = inv_tmp.path().join(format!("hosts.{ext}"));
                fs::write(&p, &inventory_text)?;
                p
            };
            parse_inventory_file_with_keyring(&inv_file, kr_opt)?
        } else {
            match spec.inventory_format.as_deref() {
                Some("ini") => parse_ini_inventory_full(&inventory_text)?,
                Some("yaml") => parse_yaml_inventory_with_keyring(&inventory_text, kr_opt)?,
                _ => parse_inventory_with_keyring(&inventory_text, kr_opt)?,
            }
        };

    // 2. Check expected hosts
    for h in &spec.expected_hosts {
        c.check(inv.hosts.contains(h), || {
            format!("missing expected host '{h}'")
        });
    }
    if let Some(scale) = &spec.benchmark_scale {
        c.check(inv.hosts.len() == scale.hosts, || {
            format!(
                "scale inventory expected {} hosts, got {}",
                scale.hosts,
                inv.hosts.len()
            )
        });
    }

    // 3. Check expected groups
    for (group, exp_members) in &spec.expected_groups {
        let actual: Vec<String> = inv.hosts_in_group(group).into_iter().collect();
        c.check(&actual == exp_members, || {
            format!("group '{group}': expected {exp_members:?}, got {actual:?}")
        });
    }

    // 4. Check expected inventory vars
    for (host, exp_map) in &spec.expected_vars {
        let actual_vars = inv.inventory_vars_for_host(host);
        for (k, exp_v) in exp_map {
            let got = actual_vars.get(k);
            c.check(got == Some(exp_v), || {
                format!("host '{host}' var '{k}': expected {exp_v}, got {got:?}")
            });
        }
    }

    // 5. Check `ansible-inventory --list` JSON schema
    if spec.verify_inventory_json {
        let inv_json = inv.to_ansible_inventory_json();
        c.check(
            inv_json
                .get("_meta")
                .and_then(|m| m.get("hostvars"))
                .is_some(),
            || "inventory JSON missing _meta.hostvars".to_string(),
        );
        c.check(inv_json.get("all").is_some(), || {
            "inventory JSON missing 'all' group".to_string()
        });
        for h in &spec.expected_hosts {
            if inv.inventory_vars_for_host(h).is_empty() {
                continue;
            }
            let present = inv_json
                .get("_meta")
                .and_then(|m| m.get("hostvars"))
                .and_then(|hv| hv.get(h))
                .is_some();
            c.check(present, || {
                format!("inventory JSON _meta.hostvars missing host '{h}'")
            });
        }
    }

    // 6. Pattern algebra checks
    for (pat, exp_hosts) in &spec.pattern_checks {
        let actual = inv.match_hosts(pat)?;
        c.check(&actual == exp_hosts, || {
            format!("pattern '{pat}': expected {exp_hosts:?}, got {actual:?}")
        });
    }

    // 7. Jinja2 template filter checks
    if !spec.template_checks.is_empty() {
        let engine = TemplateEngine::new();
        for tc in &spec.template_checks {
            let mut vars = match &tc.host {
                Some(h) => inv.inventory_vars_for_host(h),
                None => BTreeMap::new(),
            };
            for (k, v) in &tc.vars {
                vars.insert(k.clone(), v.clone());
            }
            let rendered = engine.render_str(&tc.template, &vars)?;
            c.check(rendered == tc.expected, || {
                format!(
                    "template '{}' expected {:?}, got {:?}",
                    tc.template, tc.expected, rendered
                )
            });
        }
    }

    // 8. Vault roundtrip & live cross-interop against real `ansible-vault`
    let mut summary_parts = vec![format!("{} hosts", inv.hosts.len())];
    if !spec.vault_roundtrip_payloads.is_empty() {
        let pw = vault_pw.unwrap_or("default-vault-pass");
        let mut vault_rs_ms = 0.0f64;
        let mut vault_py_ms = 0.0f64;
        let rs_bin_opt = find_ansible_rs_binary();
        for (idx, payload) in spec.vault_roundtrip_payloads.iter().enumerate() {
            let t_rs = Instant::now();
            let enc = encrypt_bytes(payload.as_bytes(), pw)?;
            let dec = decrypt_bytes(&enc, pw)?;
            let lib_ms = t_rs.elapsed().as_secs_f64() * 1000.0;
            c.check(dec == payload.as_bytes(), || {
                format!("vault roundtrip #{idx} mismatch")
            });
            c.check(decrypt_bytes(&enc, "wrong-pass-xyz").is_err(), || {
                format!("vault #{idx} accepted wrong password")
            });

            if let Some(OracleBackend::HostBinaries { vault_bin, .. }) = oracle {
                let tmp_v = TempDir::new()?;
                let pw_file = tmp_v.path().join("vault.pass");
                fs::write(&pw_file, format!("{pw}\n"))?;

                if let Some(rs_bin) = &rs_bin_opt {
                    let rs_cli_file = tmp_v.path().join("rs_cli.txt");
                    fs::write(&rs_cli_file, payload.as_bytes())?;
                    let t_cli = Instant::now();
                    let _ = Command::new(rs_bin)
                        .args(["vault", "encrypt", "--vault-password-file"])
                        .arg(&pw_file)
                        .arg(&rs_cli_file)
                        .output()?;
                    let _ = Command::new(rs_bin)
                        .args(["vault", "decrypt", "--vault-password-file"])
                        .arg(&pw_file)
                        .arg(&rs_cli_file)
                        .output()?;
                    vault_rs_ms += t_cli.elapsed().as_secs_f64() * 1000.0;
                } else {
                    vault_rs_ms += lib_ms;
                }

                // Direction A: ansible-rs encrypt -> upstream ansible-vault decrypt --output - (exact raw bytes)
                let rs_enc_file = tmp_v.path().join("rs_enc.txt");
                fs::write(&rs_enc_file, &enc)?;
                let t_py = Instant::now();
                let py_dec = Command::new(vault_bin)
                    .args(["decrypt", "--output", "-", "--vault-password-file"])
                    .arg(&pw_file)
                    .arg(&rs_enc_file)
                    .output()?;
                vault_py_ms += t_py.elapsed().as_secs_f64() * 1000.0;
                c.check(
                    py_dec.status.success() && py_dec.stdout == payload.as_bytes(),
                    || {
                        format!(
                            "live ansible-vault failed to decrypt ansible-rs payload #{idx}: rc={:?} stdout={:?} expected={:?}",
                            py_dec.status.code(),
                            String::from_utf8_lossy(&py_dec.stdout),
                            payload
                        )
                    },
                );

                // Direction B: upstream ansible-vault encrypt -> ansible-rs decrypt
                let py_enc_file = tmp_v.path().join("py_enc.txt");
                fs::write(&py_enc_file, payload.as_bytes())?;
                let t_py2 = Instant::now();
                let py_enc = Command::new(vault_bin)
                    .args(["encrypt", "--vault-password-file"])
                    .arg(&pw_file)
                    .arg(&py_enc_file)
                    .output()?;
                vault_py_ms += t_py2.elapsed().as_secs_f64() * 1000.0;
                c.check(py_enc.status.success(), || {
                    format!(
                        "live ansible-vault encrypt failed #{idx}: {}",
                        String::from_utf8_lossy(&py_enc.stderr)
                    )
                });
                if py_enc.status.success() {
                    let py_vault_str = fs::read_to_string(&py_enc_file)?;
                    let rs_dec = decrypt_bytes(&py_vault_str, pw)?;
                    c.check(rs_dec == payload.as_bytes(), || {
                        format!(
                            "ansible-rs failed to match upstream ansible-vault plaintext #{idx}"
                        )
                    });
                }
                live_verified = true;
            } else {
                vault_rs_ms += lib_ms;
            }
        }
        rust_ms = Some(vault_rs_ms);
        if vault_py_ms > 0.0 {
            oracle_ms = Some(vault_py_ms);
        }
        summary_parts.push(if live_verified {
            "vault cross-interop OK".to_string()
        } else {
            "vault AES256 OK".to_string()
        });
    }

    // 8b. Multi-vault `--vault-id` (v1.2) + `vault rekey` live cross-interop
    if !spec.vault_rekey_checks.is_empty() {
        let mut rk_rs_ms = 0.0f64;
        let mut rk_py_ms = 0.0f64;
        let rs_bin_opt = find_ansible_rs_binary();
        for (idx, rk) in spec.vault_rekey_checks.iter().enumerate() {
            let mut kr_from = VaultKeyring::new();
            kr_from.add(&rk.from_id, &rk.from_password);
            let mut kr_to = VaultKeyring::new();
            kr_to.add(&rk.to_id, &rk.to_password);

            let t0 = Instant::now();
            let enc_v12 = kr_from.encrypt_bytes(rk.payload.as_bytes(), Some(&rk.from_id))?;
            c.check(
                enc_v12.starts_with(&format!("$ANSIBLE_VAULT;1.2;AES256;{}\n", rk.from_id)),
                || format!("rekey #{idx}: expected 1.2 header for '{}'", rk.from_id),
            );
            let rekeyed = kr_from.rekey_bytes(&enc_v12, &kr_to, Some(&rk.to_id))?;
            c.check(
                rekeyed.starts_with(&format!("$ANSIBLE_VAULT;1.2;AES256;{}\n", rk.to_id)),
                || format!("rekey #{idx}: expected 1.2 header for '{}'", rk.to_id),
            );
            let dec = kr_to.decrypt_bytes(&rekeyed)?;
            let lib_ms = t0.elapsed().as_secs_f64() * 1000.0;
            c.check(dec == rk.payload.as_bytes(), || {
                format!("rekey #{idx}: decrypted payload mismatch")
            });
            c.check(kr_from.decrypt_bytes(&rekeyed).is_err(), || {
                format!("rekey #{idx}: old secret unexpectedly decrypted rekeyed file")
            });

            if let Some(OracleBackend::HostBinaries { vault_bin, .. }) = oracle {
                let tmp_v = TempDir::new()?;
                let p_from = tmp_v.path().join("from.pass");
                let p_to = tmp_v.path().join("to.pass");
                fs::write(&p_from, format!("{}\n", rk.from_password))?;
                fs::write(&p_to, format!("{}\n", rk.to_password))?;
                let from_spec = format!("{}@{}", rk.from_id, p_from.display());
                let to_spec = format!("{}@{}", rk.to_id, p_to.display());

                // Direction A: ansible-rs encrypt (v1.2) + rekey -> upstream ansible-vault view
                let rs_file = tmp_v.path().join("rs_rekey.txt");
                if let Some(rs_bin) = &rs_bin_opt {
                    fs::write(&rs_file, rk.payload.as_bytes())?;
                    let t_cli = Instant::now();
                    let r1 = Command::new(rs_bin)
                        .args([
                            "vault",
                            "encrypt",
                            "--vault-id",
                            &from_spec,
                            "--encrypt-vault-id",
                            &rk.from_id,
                        ])
                        .arg(&rs_file)
                        .output()?;
                    let r2 = Command::new(rs_bin)
                        .args([
                            "vault",
                            "rekey",
                            "--vault-id",
                            &from_spec,
                            "--new-vault-id",
                            &to_spec,
                        ])
                        .arg(&rs_file)
                        .output()?;
                    rk_rs_ms += t_cli.elapsed().as_secs_f64() * 1000.0;
                    c.check(r1.status.success() && r2.status.success(), || {
                        format!(
                            "ansible-rs CLI vault encrypt/rekey #{idx} failed: {} / {}",
                            String::from_utf8_lossy(&r1.stderr),
                            String::from_utf8_lossy(&r2.stderr)
                        )
                    });
                } else {
                    fs::write(&rs_file, &rekeyed)?;
                    rk_rs_ms += lib_ms;
                }

                let t_py = Instant::now();
                let py_view = Command::new(vault_bin)
                    .args(["decrypt", "--output", "-", "--vault-id", &to_spec])
                    .arg(&rs_file)
                    .output()?;
                rk_py_ms += t_py.elapsed().as_secs_f64() * 1000.0;
                c.check(
                    py_view.status.success() && py_view.stdout == rk.payload.as_bytes(),
                    || {
                        format!(
                            "upstream ansible-vault failed to decrypt ansible-rs rekeyed #{idx}: rc={:?} stdout={:?} stderr={}",
                            py_view.status.code(),
                            String::from_utf8_lossy(&py_view.stdout),
                            String::from_utf8_lossy(&py_view.stderr)
                        )
                    },
                );

                // Direction B: upstream ansible-vault encrypt + rekey -> ansible-rs decrypt
                let py_file = tmp_v.path().join("py_rekey.txt");
                fs::write(&py_file, rk.payload.as_bytes())?;
                let t_py2 = Instant::now();
                let pe1 = Command::new(vault_bin)
                    .args([
                        "encrypt",
                        "--vault-id",
                        &from_spec,
                        "--encrypt-vault-id",
                        &rk.from_id,
                    ])
                    .arg(&py_file)
                    .output()?;
                let pe2 = Command::new(vault_bin)
                    .args([
                        "rekey",
                        "--vault-id",
                        &from_spec,
                        "--new-vault-id",
                        &to_spec,
                    ])
                    .arg(&py_file)
                    .output()?;
                rk_py_ms += t_py2.elapsed().as_secs_f64() * 1000.0;
                c.check(pe1.status.success() && pe2.status.success(), || {
                    format!("upstream ansible-vault encrypt/rekey #{idx} failed")
                });
                if pe2.status.success() {
                    let py_rekeyed = fs::read_to_string(&py_file)?;
                    let rs_dec = kr_to.decrypt_bytes(&py_rekeyed)?;
                    c.check(rs_dec == rk.payload.as_bytes(), || {
                        format!("ansible-rs failed to decrypt upstream rekeyed #{idx}")
                    });
                }
                live_verified = true;
            } else {
                rk_rs_ms += lib_ms;
            }
        }
        rust_ms = Some(rust_ms.unwrap_or(0.0) + rk_rs_ms);
        if rk_py_ms > 0.0 {
            oracle_ms = Some(oracle_ms.unwrap_or(0.0) + rk_py_ms);
        }
        summary_parts.push(if live_verified {
            "vault-id + rekey cross-interop OK".to_string()
        } else {
            "vault-id + rekey OK".to_string()
        });
    }

    // 8c. Static playbook lint verification (`ansible-rs lint`)
    if !spec.lint_checks.is_empty() {
        let rs_bin_opt = find_ansible_rs_binary();
        let t_lint = Instant::now();
        for (idx, lc) in spec.lint_checks.iter().enumerate() {
            let rep = lint_playbook_str(&lc.yaml, &format!("lint_case_{idx}.yml"));
            c.check(rep.passed == lc.expect_passed, || {
                format!(
                    "lint #{idx} passed expected {}, got {} (findings={:?})",
                    lc.expect_passed, rep.passed, rep.findings
                )
            });
            let found_rules: std::collections::BTreeSet<&str> =
                rep.findings.iter().map(|f| f.rule.as_str()).collect();
            for er in &lc.expected_rules {
                c.check(found_rules.contains(er.as_str()), || {
                    format!("lint #{idx} missing expected rule '{er}' (found={found_rules:?})")
                });
            }
            for fr in &lc.forbidden_rules {
                c.check(!found_rules.contains(fr.as_str()), || {
                    format!("lint #{idx} triggered forbidden rule '{fr}'")
                });
            }
            if let Some(rs_bin) = &rs_bin_opt {
                let tmp_l = TempDir::new()?;
                let pb_p = tmp_l.path().join("pb.yml");
                fs::write(&pb_p, &lc.yaml)?;
                let out = Command::new(rs_bin).arg("lint").arg(&pb_p).output()?;
                if let Some(exp_rc) = lc.expected_exit_code {
                    c.check(out.status.code() == Some(exp_rc), || {
                        format!(
                            "lint CLI #{idx} exit expected {exp_rc}, got {:?}",
                            out.status.code()
                        )
                    });
                }
                let parsed_json: Result<Value, _> = serde_json::from_slice(&out.stdout);
                c.check(parsed_json.is_ok(), || {
                    format!(
                        "lint CLI #{idx} emitted invalid JSON: {}",
                        String::from_utf8_lossy(&out.stdout)
                    )
                });
            }
        }
        rust_ms = Some(t_lint.elapsed().as_secs_f64() * 1000.0);
        summary_parts.push(format!("{} lint checks", spec.lint_checks.len()));
    }

    // 8d. Galaxy `requirements.yml` & role DAG checks (`ansible-rs galaxy list/check`)
    if !spec.galaxy_checks.is_empty() {
        let rs_bin_opt = find_ansible_rs_binary();
        let t_gal = Instant::now();
        for (idx, gc) in spec.galaxy_checks.iter().enumerate() {
            let tmp_g = TempDir::new()?;
            let roles_dir = tmp_g.path().join("roles");
            fs::create_dir_all(&roles_dir)?;
            for (rel, content) in &gc.role_files {
                let p = tmp_g.path().join(rel.trim_start_matches('/'));
                if let Some(parent) = p.parent() {
                    fs::create_dir_all(parent)?;
                }
                fs::write(&p, content)?;
            }
            let reqs_opt = match &gc.requirements_yaml {
                Some(y) => Some(parse_requirements_yaml(y)?),
                None => None,
            };
            if let (Some(exp_cnt), Some(r)) = (gc.expected_collection_count, &reqs_opt) {
                c.check(r.collections.len() == exp_cnt, || {
                    format!(
                        "galaxy #{idx} collection count expected {exp_cnt}, got {}",
                        r.collections.len()
                    )
                });
            }
            let rep =
                check_galaxy_requirements(reqs_opt.as_ref(), std::slice::from_ref(&roles_dir))?;
            c.check(rep.passed == gc.expect_passed, || {
                format!(
                    "galaxy #{idx} passed expected {}, got {} (errors={:?})",
                    gc.expect_passed, rep.passed, rep.errors
                )
            });
            if let Some(exp_rc) = gc.expected_role_count {
                c.check(rep.installed_roles.len() == exp_rc, || {
                    format!(
                        "galaxy #{idx} installed roles expected {exp_rc}, got {}",
                        rep.installed_roles.len()
                    )
                });
            }
            if !gc.expected_missing_roles.is_empty() {
                c.check(rep.missing_roles == gc.expected_missing_roles, || {
                    format!(
                        "galaxy #{idx} missing roles expected {:?}, got {:?}",
                        gc.expected_missing_roles, rep.missing_roles
                    )
                });
            }
            c.check(!rep.cycles.is_empty() == gc.expect_cycle, || {
                format!(
                    "galaxy #{idx} expect_cycle={} got cycles={:?}",
                    gc.expect_cycle, rep.cycles
                )
            });
            if let Some(rs_bin) = &rs_bin_opt {
                let mut cmd = Command::new(rs_bin);
                cmd.args(["galaxy", "check", "-p"])
                    .arg(&roles_dir)
                    .arg("--json");
                if let Some(y) = &gc.requirements_yaml {
                    let req_p = tmp_g.path().join("requirements.yml");
                    fs::write(&req_p, y)?;
                    cmd.arg("-r").arg(&req_p);
                }
                let cli_out = cmd.output()?;
                let expected_code = if gc.expect_passed { 0 } else { 2 };
                c.check(cli_out.status.code() == Some(expected_code), || {
                    format!(
                        "galaxy CLI #{idx} exit expected {expected_code}, got {:?}",
                        cli_out.status.code()
                    )
                });
                let parsed: Result<Value, _> = serde_json::from_slice(&cli_out.stdout);
                c.check(parsed.is_ok(), || {
                    format!("galaxy CLI #{idx} returned invalid JSON")
                });
            }
        }
        rust_ms = Some(rust_ms.unwrap_or(0.0) + t_gal.elapsed().as_secs_f64() * 1000.0);
        summary_parts.push(format!("{} galaxy checks", spec.galaxy_checks.len()));
    }

    // 8d-ii. OASIS SARIF 2.1.0 lint verification (`ansible-rs lint --format sarif`)
    if !spec.sarif_lint_checks.is_empty() {
        let rs_bin_opt = find_ansible_rs_binary();
        let t_sarif = Instant::now();
        for (idx, sc) in spec.sarif_lint_checks.iter().enumerate() {
            let label = sc
                .file_name
                .clone()
                .unwrap_or_else(|| format!("sarif_case_{idx}.yml"));
            let rep = lint_playbook_str(&sc.yaml, &label);
            c.check(rep.passed == sc.expect_passed, || {
                format!(
                    "sarif #{idx} passed expected {}, got {} (findings={:?})",
                    sc.expect_passed, rep.passed, rep.findings
                )
            });
            if let Some(exp_strict) = sc.expect_strict_passed {
                c.check(rep.passed_strict() == exp_strict, || {
                    format!(
                        "sarif #{idx} strict_passed expected {exp_strict}, got {} (notes={})",
                        rep.passed_strict(),
                        rep.note_count
                    )
                });
            }

            let sarif = render_lint_sarif(&rep);
            // Validate OASIS SARIF 2.1.0 schema invariants.
            c.check(
                sarif.get("version").and_then(Value::as_str) == Some("2.1.0"),
                || format!("sarif #{idx} missing version=2.1.0"),
            );
            c.check(
                sarif
                    .get("$schema")
                    .and_then(Value::as_str)
                    .is_some_and(|s| s.contains("sarif-2.1.0")),
                || format!("sarif #{idx} missing OASIS SARIF 2.1.0 $schema"),
            );
            let runs = sarif.get("runs").and_then(Value::as_array);
            c.check(runs.is_some_and(|r| r.len() == 1), || {
                format!("sarif #{idx} expected exactly 1 run")
            });
            if let Some(run0) = runs.and_then(|r| r.first()) {
                let rules = run0.pointer("/tool/driver/rules").and_then(Value::as_array);
                let results = run0.get("results").and_then(Value::as_array);
                c.check(rules.is_some_and(|r| !r.is_empty()), || {
                    format!("sarif #{idx} tool.driver.rules must be non-empty")
                });
                c.check(results.is_some(), || {
                    format!("sarif #{idx} missing results array")
                });
                if let (Some(rules_arr), Some(res_arr)) = (rules, results) {
                    let mut found_rule_ids = std::collections::BTreeSet::new();
                    let mut level_by_rule: BTreeMap<String, String> = BTreeMap::new();
                    for r in res_arr {
                        let rid = r.get("ruleId").and_then(Value::as_str).unwrap_or("");
                        let ridx = r
                            .get("ruleIndex")
                            .and_then(Value::as_u64)
                            .unwrap_or(u64::MAX) as usize;
                        let lvl = r.get("level").and_then(Value::as_str).unwrap_or("");
                        let start_line = r
                            .pointer("/locations/0/physicalLocation/region/startLine")
                            .and_then(Value::as_u64)
                            .unwrap_or(0);
                        let fp = r
                            .pointer("/partialFingerprints/primaryLocationLineHash")
                            .and_then(Value::as_str)
                            .unwrap_or("");
                        let rule_matches_idx = rules_arr
                            .get(ridx)
                            .and_then(|rd| rd.get("id"))
                            .and_then(Value::as_str)
                            == Some(rid);
                        c.check(rule_matches_idx, || {
                            format!(
                                "sarif #{idx} result ruleId '{rid}' does not match rules[{ridx}]"
                            )
                        });
                        c.check(matches!(lvl, "error" | "warning" | "note"), || {
                            format!("sarif #{idx} invalid SARIF level '{lvl}'")
                        });
                        c.check(start_line >= 1, || {
                            format!("sarif #{idx} invalid startLine {start_line}")
                        });
                        c.check(fp.len() >= 16, || {
                            format!("sarif #{idx} missing/short primaryLocationLineHash")
                        });
                        found_rule_ids.insert(rid.to_string());
                        level_by_rule.insert(rid.to_string(), lvl.to_string());
                    }
                    for er in &sc.expected_rules {
                        c.check(found_rule_ids.contains(er), || {
                            format!(
                                "sarif #{idx} missing expected ruleId '{er}' (found={found_rule_ids:?})"
                            )
                        });
                    }
                    for fr in &sc.forbidden_rules {
                        c.check(!found_rule_ids.contains(fr), || {
                            format!("sarif #{idx} triggered forbidden ruleId '{fr}'")
                        });
                    }
                    for (rule_k, exp_lvl) in &sc.expected_levels {
                        c.check(
                            level_by_rule.get(rule_k).map(String::as_str)
                                == Some(exp_lvl.as_str()),
                            || {
                                format!(
                                    "sarif #{idx} rule '{rule_k}' expected level '{exp_lvl}', got {:?}",
                                    level_by_rule.get(rule_k)
                                )
                            },
                        );
                    }
                }
            }

            if let Some(rs_bin) = &rs_bin_opt {
                let tmp_s = TempDir::new()?;
                let pb_p = tmp_s.path().join(&label);
                fs::write(&pb_p, &sc.yaml)?;
                let out = Command::new(rs_bin)
                    .args(["lint", "--format", "sarif"])
                    .arg(&pb_p)
                    .output()?;
                if let Some(exp_rc) = sc.expected_exit_code {
                    c.check(out.status.code() == Some(exp_rc), || {
                        format!(
                            "sarif CLI #{idx} exit expected {exp_rc}, got {:?}",
                            out.status.code()
                        )
                    });
                }
                let parsed: Result<Value, _> = serde_json::from_slice(&out.stdout);
                c.check(
                    parsed
                        .as_ref()
                        .is_ok_and(|v| v.get("version").and_then(Value::as_str) == Some("2.1.0")),
                    || format!("sarif CLI #{idx} emitted invalid SARIF 2.1.0 JSON"),
                );
                if let Some(exp_strict_rc) = sc.expected_strict_exit_code {
                    let strict_out = Command::new(rs_bin)
                        .args(["lint", "--format", "sarif", "--strict"])
                        .arg(&pb_p)
                        .output()?;
                    c.check(strict_out.status.code() == Some(exp_strict_rc), || {
                        format!(
                            "sarif CLI --strict #{idx} exit expected {exp_strict_rc}, got {:?}",
                            strict_out.status.code()
                        )
                    });
                }
            }
        }
        rust_ms = Some(rust_ms.unwrap_or(0.0) + t_sarif.elapsed().as_secs_f64() * 1000.0);
        summary_parts.push(format!(
            "{} SARIF 2.1.0 lint checks",
            spec.sarif_lint_checks.len()
        ));
    }

    // 8d-iii. Galaxy SemVer dependency resolver & lockfile verification (`ansible-rs galaxy resolve`)
    if !spec.galaxy_resolve_checks.is_empty() {
        let rs_bin_opt = find_ansible_rs_binary();
        let t_gres = Instant::now();
        for (idx, gr) in spec.galaxy_resolve_checks.iter().enumerate() {
            let tmp_g = TempDir::new()?;
            let roles_dir = tmp_g.path().join("roles");
            let cols_dir = tmp_g.path().join("collections");
            fs::create_dir_all(&roles_dir)?;
            fs::create_dir_all(&cols_dir)?;

            for (rel, content) in &gr.collection_files {
                let p = tmp_g.path().join(rel.trim_start_matches('/'));
                if let Some(parent) = p.parent() {
                    fs::create_dir_all(parent)?;
                }
                fs::write(&p, content)?;
            }
            for (rel, content) in &gr.role_files {
                let p = tmp_g.path().join(rel.trim_start_matches('/'));
                if let Some(parent) = p.parent() {
                    fs::create_dir_all(parent)?;
                }
                fs::write(&p, content)?;
            }

            let reqs = parse_requirements_yaml(&gr.requirements_yaml)?;
            let cat_opt = match &gr.catalog_yaml {
                Some(cy) => Some(parse_galaxy_catalog_yaml(cy)?),
                None => None,
            };

            let m1 = resolve_galaxy_dependencies(
                &reqs,
                std::slice::from_ref(&cols_dir),
                std::slice::from_ref(&roles_dir),
                cat_opt.as_ref(),
            )?;
            let m2 = resolve_galaxy_dependencies(
                &reqs,
                std::slice::from_ref(&cols_dir),
                std::slice::from_ref(&roles_dir),
                cat_opt.as_ref(),
            )?;
            c.check(m1 == m2, || {
                format!("galaxy resolve #{idx} lock manifest is non-deterministic")
            });
            c.check(m1.passed == gr.expect_passed, || {
                format!(
                    "galaxy resolve #{idx} passed expected {}, got {} (errors={:?})",
                    gr.expect_passed, m1.passed, m1.errors
                )
            });
            for (col_name, exp_ver) in &gr.expected_collections {
                let actual = m1
                    .resolved_collections
                    .get(col_name)
                    .map(|lc| lc.version.as_str());
                c.check(actual == Some(exp_ver.as_str()), || {
                    format!(
                        "galaxy resolve #{idx} collection '{col_name}' expected {exp_ver}, got {actual:?}"
                    )
                });
            }
            for (role_name, exp_ver) in &gr.expected_roles {
                let actual = m1
                    .resolved_roles
                    .get(role_name)
                    .map(|lr| lr.version.as_str());
                c.check(actual == Some(exp_ver.as_str()), || {
                    format!(
                        "galaxy resolve #{idx} role '{role_name}' expected {exp_ver}, got {actual:?}"
                    )
                });
            }
            for [before, after] in &gr.expected_install_order_before {
                let pb = m1.install_order.iter().position(|x| x == before);
                let pa = m1.install_order.iter().position(|x| x == after);
                c.check(
                    matches!((pb, pa), (Some(i), Some(j)) if i < j),
                    || {
                        format!(
                            "galaxy resolve #{idx} expected '{before}' before '{after}' in install_order={:?}",
                            m1.install_order
                        )
                    },
                );
            }
            c.check(!m1.conflicts.is_empty() == gr.expect_conflict, || {
                format!(
                    "galaxy resolve #{idx} expect_conflict={} got conflicts={:?}",
                    gr.expect_conflict, m1.conflicts
                )
            });
            for cpkg in &gr.expected_conflict_packages {
                let found = m1.conflicts.iter().any(|cf| cf.package == *cpkg);
                c.check(found, || {
                    format!(
                        "galaxy resolve #{idx} missing expected conflict for '{cpkg}' (conflicts={:?})",
                        m1.conflicts
                    )
                });
            }
            c.check(!m1.cycles.is_empty() == gr.expect_cycle, || {
                format!(
                    "galaxy resolve #{idx} expect_cycle={} got cycles={:?}",
                    gr.expect_cycle, m1.cycles
                )
            });

            if let Some(rs_bin) = &rs_bin_opt {
                let req_p = tmp_g.path().join("requirements.yml");
                fs::write(&req_p, &gr.requirements_yaml)?;
                let lock_p = tmp_g.path().join("galaxy.lock.json");
                let mut cmd = Command::new(rs_bin);
                cmd.args(["galaxy", "resolve", "-r"])
                    .arg(&req_p)
                    .arg("-p")
                    .arg(&roles_dir)
                    .arg("-c")
                    .arg(&cols_dir)
                    .arg("--lockfile")
                    .arg(&lock_p)
                    .arg("--json");
                if let Some(cy) = &gr.catalog_yaml {
                    let cat_p = tmp_g.path().join("catalog.yml");
                    fs::write(&cat_p, cy)?;
                    cmd.arg("--catalog").arg(&cat_p);
                }
                let cli_out = cmd.output()?;
                let expected_code = if gr.expect_passed { 0 } else { 2 };
                c.check(cli_out.status.code() == Some(expected_code), || {
                    format!(
                        "galaxy resolve CLI #{idx} exit expected {expected_code}, got {:?} (stderr={})",
                        cli_out.status.code(),
                        String::from_utf8_lossy(&cli_out.stderr)
                    )
                });
                let parsed: Result<Value, _> = serde_json::from_slice(&cli_out.stdout);
                c.check(parsed.is_ok() && lock_p.is_file(), || {
                    format!("galaxy resolve CLI #{idx} invalid JSON or missing lockfile")
                });
            }
        }
        rust_ms = Some(rust_ms.unwrap_or(0.0) + t_gres.elapsed().as_secs_f64() * 1000.0);
        summary_parts.push(format!(
            "{} galaxy resolve checks",
            spec.galaxy_resolve_checks.len()
        ));
    }

    // 8e. Ad-Hoc CLI & Core checks (`ansible-rs adhoc` + LIVE diff vs upstream `ansible`!)
    if !spec.adhoc_checks.is_empty() {
        let mut adhoc_rs_ms = 0.0f64;
        let mut adhoc_py_ms = 0.0f64;
        let rs_bin_opt = find_ansible_rs_binary();
        let rs_sandbox = TempDir::new()?;
        seed_sandbox(
            rs_sandbox.path(),
            &spec.preseed_dirs,
            &spec.preseed_files,
            &spec.preseed_binary_files_b64,
            &spec.preseed_modes,
            &spec.preseed_symlinks,
            false,
        )?;
        let py_sandbox = TempDir::new()?;
        seed_sandbox(
            py_sandbox.path(),
            &spec.preseed_dirs,
            &spec.preseed_files,
            &spec.preseed_binary_files_b64,
            &spec.preseed_modes,
            &spec.preseed_symlinks,
            false,
        )?;
        let inv_tmp = TempDir::new()?;
        let inv_ext = match spec.inventory_format.as_deref() {
            Some("yaml") => "yml",
            _ => "ini",
        };
        let inv_file_path = inv_tmp.path().join(format!("inv.{inv_ext}"));
        fs::write(&inv_file_path, &inventory_text)?;

        for (idx, ac) in spec.adhoc_checks.iter().enumerate() {
            let rs_args_rendered = ac.args.as_deref().map(|a| a.replace("$SANDBOX", ""));
            let opts = RunOptions {
                check_mode: ac.check_mode,
                diff_mode: ac.diff_mode,
                limit: ac.limit.clone(),
                target_root: Some(rs_sandbox.path().to_path_buf()),
                base_dir: Some(rs_sandbox.path().to_path_buf()),
                allow_commands: true,
                forks: ac.forks.unwrap_or(5),
                vault_keyring: vault_kr.clone(),
                extra_vars: spec.options.extra_vars.clone(),
                ..Default::default()
            };

            let t_lib = Instant::now();
            let rep = run_adhoc(
                &inv,
                &ac.pattern,
                &ac.module,
                rs_args_rendered.as_deref(),
                &opts,
            )?;
            let lib_ms = t_lib.elapsed().as_secs_f64() * 1000.0;

            c.check(rep.succeeded == ac.expect_succeeded, || {
                format!(
                    "adhoc #{idx} succeeded expected {}, got {}",
                    ac.expect_succeeded, rep.succeeded
                )
            });
            if !ac.expected_hosts.is_empty() {
                c.check(rep.matched_hosts == ac.expected_hosts, || {
                    format!(
                        "adhoc #{idx} matched_hosts expected {:?}, got {:?}",
                        ac.expected_hosts, rep.matched_hosts
                    )
                });
            }
            if let Some(exp_st) = &ac.expected_status {
                for (h, hr) in &rep.hosts {
                    let got = match hr.status {
                        TaskStatus::Ok => "ok",
                        TaskStatus::Changed => "changed",
                        TaskStatus::Skipped => "skipped",
                        TaskStatus::Failed | TaskStatus::Ignored => "failed",
                    };
                    c.check(got == exp_st.as_str(), || {
                        format!("adhoc #{idx} host '{h}' status expected '{exp_st}', got '{got}'")
                    });
                }
            }
            let rep_json_str = serde_json::to_string(&rep)?;
            for needle in &ac.expected_stdout_contains {
                c.check(rep_json_str.contains(needle), || {
                    format!("adhoc #{idx} output missing {needle:?}")
                });
            }
            for dk in &ac.expected_data_keys {
                for (h, hr) in &rep.hosts {
                    c.check(hr.data.contains_key(dk), || {
                        format!("adhoc #{idx} host '{h}' missing data key '{dk}'")
                    });
                }
            }
            if !ac.expected_files.is_empty() {
                verify_sandbox_files(rs_sandbox.path(), &ac.expected_files, &mut c)?;
            }

            // CLI + Live upstream `ansible` ad-hoc comparison!
            if let Some(OracleBackend::HostBinaries { ansible_bin, .. }) = oracle {
                if let Some(rs_bin) = &rs_bin_opt {
                    let mut rs_cmd = Command::new(rs_bin);
                    rs_cmd
                        .arg("adhoc")
                        .arg(&ac.pattern)
                        .arg("-i")
                        .arg(&inv_file_path)
                        .args(["-c", "local", "-m", &ac.module, "--json", "--sandbox"])
                        .arg(rs_sandbox.path());
                    if let Some(a) = &rs_args_rendered {
                        rs_cmd.arg("-a").arg(a);
                    }
                    if ac.check_mode {
                        rs_cmd.arg("--check");
                    }
                    if ac.diff_mode {
                        rs_cmd.arg("--diff");
                    }
                    if let Some(f) = ac.forks {
                        rs_cmd.arg("-f").arg(f.to_string());
                    }
                    if let Some(lim) = &ac.limit {
                        rs_cmd.arg("-l").arg(lim);
                    }
                    let t_cli = Instant::now();
                    let rs_cli_out = rs_cmd.output()?;
                    adhoc_rs_ms += t_cli.elapsed().as_secs_f64() * 1000.0;
                    c.check(rs_cli_out.status.success() == ac.expect_succeeded, || {
                        format!(
                            "adhoc CLI #{idx} exit expected success={}, got {:?}",
                            ac.expect_succeeded,
                            rs_cli_out.status.code()
                        )
                    });
                } else {
                    adhoc_rs_ms += lib_ms;
                }

                let py_sb_str = py_sandbox.path().display().to_string();
                let py_args_rendered = ac.args.as_deref().map(|a| {
                    let replaced = a.replace("$SANDBOX", py_sb_str.trim_end_matches('/'));
                    rewrite_sandbox_paths_for_oracle(&replaced, py_sandbox.path())
                });
                let mut py_cmd = Command::new(ansible_bin);
                py_cmd
                    .arg(&ac.pattern)
                    .arg("-i")
                    .arg(&inv_file_path)
                    .args(["-c", "local", "-m", &ac.module])
                    .env("ANSIBLE_LOCALHOST_WARNING", "False")
                    .env("ANSIBLE_PYTHON_INTERPRETER", "auto_silent")
                    .env("ANSIBLE_NOCOLOR", "True")
                    .env("ANSIBLE_FORCE_COLOR", "False")
                    .env("ANSIBLE_DEPRECATION_WARNINGS", "False");
                if let Some(a) = &py_args_rendered {
                    py_cmd.arg("-a").arg(a);
                }
                if ac.check_mode {
                    py_cmd.arg("--check");
                }
                if ac.diff_mode {
                    py_cmd.arg("--diff");
                }
                if let Some(f) = ac.forks {
                    py_cmd.arg("-f").arg(f.to_string());
                }
                if let Some(lim) = &ac.limit {
                    py_cmd.arg("-l").arg(lim);
                }
                let t_py = Instant::now();
                let py_out = py_cmd.output()?;
                adhoc_py_ms += t_py.elapsed().as_secs_f64() * 1000.0;

                let py_stdout = String::from_utf8_lossy(&py_out.stdout);
                let py_stderr = String::from_utf8_lossy(&py_out.stderr);
                c.check(py_out.status.success() == rep.succeeded, || {
                    format!(
                        "live ansible adhoc #{idx} exit mismatch: oracle_ok={}, rust_ok={}\nstdout={py_stdout}\nstderr={py_stderr}",
                        py_out.status.success(),
                        rep.succeeded
                    )
                });
                let py_hosts = parse_adhoc_hosts_from_stdout(&py_stdout);
                c.check(py_hosts == rep.matched_hosts, || {
                    format!(
                        "live ansible adhoc #{idx} matched hosts mismatch: oracle={py_hosts:?}, rust={:?}\nstdout={py_stdout}",
                        rep.matched_hosts
                    )
                });
                for needle in &ac.expected_stdout_contains {
                    c.check(py_stdout.contains(needle), || {
                        format!("live ansible adhoc #{idx} stdout missing {needle:?}: {py_stdout}")
                    });
                }
                live_verified = true;
            } else {
                adhoc_rs_ms += lib_ms;
            }
        }

        if oracle.is_some() && !spec.skip_live_oracle_fs {
            let rs_tree = snapshot_tree_with_modes(rs_sandbox.path(), rs_sandbox.path())?;
            let py_tree = snapshot_tree_with_modes(py_sandbox.path(), py_sandbox.path())?;
            c.check(rs_tree == py_tree, || {
                format!(
                    "live ansible adhoc filesystem mismatch: {}",
                    describe_tree_diff(&py_tree, &rs_tree)
                )
            });
        }

        rust_ms = Some(rust_ms.unwrap_or(0.0) + adhoc_rs_ms);
        if adhoc_py_ms > 0.0 {
            oracle_ms = Some(oracle_ms.unwrap_or(0.0) + adhoc_py_ms);
        }
        summary_parts.push(if live_verified {
            format!(
                "{} adhoc checks, live-oracle {:.1}x ({:.1}ms vs {:.0}ms)",
                spec.adhoc_checks.len(),
                adhoc_py_ms / adhoc_rs_ms.max(0.1),
                adhoc_rs_ms,
                adhoc_py_ms
            )
        } else {
            format!("{} adhoc checks", spec.adhoc_checks.len())
        });
    }

    // 8f. `ansible.cfg` configuration parser & live `ansible-config dump` parity checks
    if let Some(cfg_text) = &spec.ansible_cfg {
        let cfg_tmp = TempDir::new()?;
        let cfg_path = cfg_tmp.path().join("ansible.cfg");
        fs::write(&cfg_path, cfg_text)?;
        let mut cfg_env: BTreeMap<String, String> = std::env::vars().collect();
        cfg_env.insert("ANSIBLE_CONFIG".to_string(), cfg_path.display().to_string());
        for (k, v) in &spec.env_vars {
            cfg_env.insert(k.clone(), v.clone());
        }
        let t_cfg = Instant::now();
        let parsed_cfg = AnsibleConfig::load_with_env(Some(cfg_tmp.path()), &cfg_env)?;
        let cfg_rs_ms = t_cfg.elapsed().as_secs_f64() * 1000.0;
        rust_ms = Some(rust_ms.unwrap_or(0.0) + cfg_rs_ms);

        if let Some(exp) = &spec.expected_config {
            if let Some(f) = exp.forks {
                c.check(parsed_cfg.forks == f, || {
                    format!("config forks: expected {f}, got {}", parsed_cfg.forks)
                });
            }
            if let Some(t) = exp.timeout {
                c.check(parsed_cfg.timeout == t, || {
                    format!("config timeout: expected {t}, got {}", parsed_cfg.timeout)
                });
            }
            if let Some(ref cb) = exp.stdout_callback {
                c.check(&parsed_cfg.stdout_callback == cb, || {
                    format!(
                        "config stdout_callback: expected {cb:?}, got {:?}",
                        parsed_cfg.stdout_callback
                    )
                });
            }
            if let Some(ref g) = exp.gathering {
                c.check(parsed_cfg.gathering.as_str() == g.as_str(), || {
                    format!(
                        "config gathering: expected {g:?}, got {:?}",
                        parsed_cfg.gathering.as_str()
                    )
                });
            }
            if let Some(hkc) = exp.host_key_checking {
                c.check(parsed_cfg.host_key_checking == hkc, || {
                    format!(
                        "config host_key_checking: expected {hkc}, got {}",
                        parsed_cfg.host_key_checking
                    )
                });
            }
            if let Some(ref fp_sub) = exp.fact_path_contains {
                let got_fp = parsed_cfg
                    .fact_path
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_default();
                c.check(got_fp.contains(fp_sub), || {
                    format!("config fact_path '{got_fp}' missing '{fp_sub}'")
                });
            }
            if let Some(rc) = exp.roles_path_count {
                c.check(parsed_cfg.roles_path.len() == rc, || {
                    format!(
                        "config roles_path len: expected {rc}, got {}",
                        parsed_cfg.roles_path.len()
                    )
                });
            }
            if let Some(hi) = exp.has_inventory {
                c.check(parsed_cfg.inventory.is_some() == hi, || {
                    format!("config has_inventory expected {hi}")
                });
            }
            if let Some(hv) = exp.has_vault_password_file {
                c.check(parsed_cfg.vault_password_file.is_some() == hv, || {
                    format!("config has_vault_password_file expected {hv}")
                });
            }
            if let Some(vc) = exp.vault_identity_count {
                c.check(parsed_cfg.vault_identity_list.len() == vc, || {
                    format!(
                        "config vault_identity_list len expected {vc}, got {}",
                        parsed_cfg.vault_identity_list.len()
                    )
                });
            }
            if let Some(pp) = exp.ssh_pipelining {
                c.check(parsed_cfg.ssh_connection.pipelining == pp, || {
                    format!(
                        "config ssh_connection.pipelining expected {pp}, got {}",
                        parsed_cfg.ssh_connection.pipelining
                    )
                });
            }
            if let Some(ref sa) = exp.ssh_args {
                c.check(
                    parsed_cfg.ssh_connection.ssh_args.as_deref() == Some(sa.as_str()),
                    || {
                        format!(
                            "config ssh_args expected {sa:?}, got {:?}",
                            parsed_cfg.ssh_connection.ssh_args
                        )
                    },
                );
            }
            if let Some(ref cp) = exp.control_path {
                c.check(
                    parsed_cfg.ssh_connection.control_path.as_deref() == Some(cp.as_str()),
                    || {
                        format!(
                            "config control_path expected {cp:?}, got {:?}",
                            parsed_cfg.ssh_connection.control_path
                        )
                    },
                );
            }
            if let Some(sr) = exp.ssh_retries {
                c.check(parsed_cfg.ssh_connection.retries == sr, || {
                    format!(
                        "config ssh_retries expected {sr}, got {}",
                        parsed_cfg.ssh_connection.retries
                    )
                });
            }
        }

        // Live oracle `ansible-config dump --only-changed` cross-verification!
        if let Some(OracleBackend::HostBinaries { playbook_bin, .. }) = oracle {
            if let Some(ac_bin) = playbook_bin.parent().map(|d| d.join("ansible-config")) {
                if ac_bin.is_file() {
                    let mut py_ac = Command::new(&ac_bin);
                    py_ac
                        .args(["dump", "--only-changed"])
                        .current_dir(cfg_tmp.path())
                        .env("ANSIBLE_CONFIG", &cfg_path)
                        .env("ANSIBLE_DEPRECATION_WARNINGS", "False")
                        .env("ANSIBLE_NOCOLOR", "True");
                    for (k, v) in &spec.env_vars {
                        py_ac.env(k, v);
                    }
                    let t_py = Instant::now();
                    let py_out = py_ac.output()?;
                    let py_ms = t_py.elapsed().as_secs_f64() * 1000.0;
                    oracle_ms = Some(oracle_ms.unwrap_or(0.0) + py_ms);
                    live_verified = true;
                    let py_stdout = String::from_utf8_lossy(&py_out.stdout);
                    c.check(py_out.status.success(), || {
                        format!(
                            "live ansible-config dump failed: {}",
                            String::from_utf8_lossy(&py_out.stderr)
                        )
                    });
                    if let Some(exp) = &spec.expected_config {
                        if let Some(f) = exp.forks {
                            c.check(py_stdout.contains(&format!("= {f}")), || {
                                format!("live ansible-config dump missing forks={f}:\n{py_stdout}")
                            });
                        }
                        if let Some(t) = exp.timeout {
                            c.check(py_stdout.contains(&format!("= {t}")), || {
                                format!(
                                    "live ansible-config dump missing timeout={t}:\n{py_stdout}"
                                )
                            });
                        }
                        if let Some(ref g) = exp.gathering {
                            c.check(py_stdout.contains(&format!("= {g}")), || {
                                format!(
                                    "live ansible-config dump missing gathering={g}:\n{py_stdout}"
                                )
                            });
                        }
                        if let Some(hkc) = exp.host_key_checking {
                            let py_bool = if hkc { "True" } else { "False" };
                            c.check(py_stdout.contains(&format!("= {py_bool}")), || {
                                format!(
                                    "live ansible-config dump missing host_key_checking={py_bool}:\n{py_stdout}"
                                )
                            });
                        }
                        if let Some(pp) = exp.ssh_pipelining {
                            let py_bool = if pp { "True" } else { "False" };
                            c.check(py_stdout.contains(&format!("= {py_bool}")), || {
                                format!(
                                    "live ansible-config dump missing pipelining={py_bool}:\n{py_stdout}"
                                )
                            });
                        }
                        if let Some(sr) = exp.ssh_retries {
                            c.check(py_stdout.contains(&format!("= {sr}")), || {
                                format!(
                                    "live ansible-config dump missing retries={sr}:\n{py_stdout}"
                                )
                            });
                        }
                    }
                }
            }
        }
        summary_parts.push("ansible.cfg OK".to_string());
    }

    // 9. Playbook execution (Rust engine + optional check/diff + idempotency)
    let mut rs_sandbox_snapshot: Option<BTreeMap<String, TreeEntry>> = None;
    let mut rs_recap_run1: Option<BTreeMap<String, HostRecap>> = None;
    let mut rs_check_changed: Option<usize> = None;

    if let Some(pb_yaml) = &playbook_text_opt {
        let playbook = parse_playbook_with_keyring(pb_yaml, kr_opt)?;
        let tmp = TempDir::new()?;
        seed_sandbox(
            tmp.path(),
            &spec.preseed_dirs,
            &spec.preseed_files,
            &spec.preseed_binary_files_b64,
            &spec.preseed_modes,
            &spec.preseed_symlinks,
            false,
        )?;
        seed_archives(tmp.path(), &spec.preseed_archives)?;
        seed_raw_archives(tmp.path(), &spec.preseed_raw_archives)?;
        seed_git_repos(tmp.path(), &spec.preseed_git_repos)?;

        let mut extra_vars = spec.options.extra_vars.clone();
        if let Some(srv) = &mock_http {
            extra_vars.insert(
                "mock_http_url".to_string(),
                Value::String(srv.base_url.clone()),
            );
            extra_vars.insert("mock_http_port".to_string(), Value::Number(srv.port.into()));
        }

        let cfg_work_dir = if spec.ansible_cfg.is_some() {
            let wd = TempDir::new()?;
            for (rel, content) in &spec.inline_files {
                let p = wd.path().join(rel.trim_start_matches('/'));
                if let Some(parent) = p.parent() {
                    fs::create_dir_all(parent)?;
                }
                fs::write(&p, content)?;
            }
            Some(wd)
        } else {
            None
        };

        let mut base_opts = RunOptions {
            check_mode: spec.options.check_mode,
            diff_mode: spec.options.diff_mode,
            limit: spec.options.limit.clone(),
            tags: spec.options.tags.clone(),
            skip_tags: spec.options.skip_tags.clone(),
            start_at_task: spec.options.start_at_task.clone(),
            extra_vars: extra_vars.clone(),
            target_root: Some(tmp.path().to_path_buf()),
            base_dir: Some(
                cfg_work_dir
                    .as_ref()
                    .map(|d| d.path().to_path_buf())
                    .unwrap_or_else(|| tmp.path().to_path_buf()),
            ),
            allow_commands: spec.options.allow_commands,
            forks: spec.options.forks.unwrap_or(5),
            vault_password: spec.vault_password.clone(),
            vault_keyring: vault_kr.clone(),
            inline_files: spec.inline_files.clone(),
            ..Default::default()
        };
        if let (Some(cfg_text), Some(wd)) = (&spec.ansible_cfg, &cfg_work_dir) {
            let cfg_file = wd.path().join("ansible.cfg");
            fs::write(&cfg_file, cfg_text)?;
            let mut cfg_env: BTreeMap<String, String> = std::env::vars().collect();
            cfg_env.insert("ANSIBLE_CONFIG".to_string(), cfg_file.display().to_string());
            for (k, v) in &spec.env_vars {
                cfg_env.insert(k.clone(), v.clone());
            }
            let cfg = AnsibleConfig::load_with_env(Some(wd.path()), &cfg_env)?;
            base_opts.apply_config(&cfg);
            if let Some(f) = spec.options.forks {
                base_opts.forks = f;
            }
        }

        // Optional `--check --diff` pre-flight verification
        if spec.verify_check_diff {
            let mut check_opts = base_opts.clone();
            check_opts.check_mode = true;
            check_opts.diff_mode = true;
            let before_snapshot = snapshot_tree_with_modes(tmp.path(), tmp.path())?;
            let check_report = run_playbook(&inv, &playbook, &check_opts)?;
            let after_snapshot = snapshot_tree_with_modes(tmp.path(), tmp.path())?;

            c.check(check_report.succeeded(), || {
                "check-mode run failed unexpectedly".to_string()
            });
            c.check(check_report.total_changed() > 0, || {
                "check-mode run predicted 0 changes on un-converged sandbox".to_string()
            });
            let any_diff = check_report
                .tasks
                .iter()
                .any(|t| t.diff.is_some() || t.item_results.iter().any(|ir| ir.diff.is_some()));
            if spec.forbidden_in_report_and_stdout.is_empty() {
                c.check(any_diff, || {
                    "check+diff mode produced no unified diff".to_string()
                });
            } else {
                let check_json = serde_json::to_string(&check_report).unwrap_or_default();
                for secret in &spec.forbidden_in_report_and_stdout {
                    c.check(!check_json.contains(secret), || {
                        format!("secret {secret:?} leaked into --check --diff report!")
                    });
                }
            }
            c.check(before_snapshot == after_snapshot, || {
                "check-mode mutated the target filesystem!".to_string()
            });
            rs_check_changed = Some(check_report.total_changed());
            summary_parts.push("check+diff clean".to_string());
        }

        // Primary playbook run
        let t_rs = Instant::now();
        let run_res = run_playbook(&inv, &playbook, &base_opts);
        let elapsed_rs_ms = t_rs.elapsed().as_secs_f64() * 1000.0;
        rust_ms = Some(elapsed_rs_ms);

        if spec.expect_playbook_error {
            match run_res {
                Err(err) => {
                    let msg = err.to_string();
                    c.check(true, String::new);
                    if let Some(needle) = &spec.expected_error_contains {
                        c.check(msg.contains(needle), || {
                            format!("expected playbook error containing {needle:?}, got {msg:?}")
                        });
                    }
                    summary_parts.push("rejected playbook error cleanly".to_string());
                }
                Ok(rep) => {
                    c.check(false, || {
                        format!("expected playbook error, but succeeded: {rep:?}")
                    });
                }
            }
        } else {
            let report = run_res?;

            verify_playbook_report(&report, spec, &mut c);
            if !spec.forbidden_in_report_and_stdout.is_empty() {
                let report_json = serde_json::to_string(&report).unwrap_or_default();
                for secret in &spec.forbidden_in_report_and_stdout {
                    c.check(!report_json.contains(secret), || {
                        format!("secret {secret:?} leaked into PlaybookReport JSON!")
                    });
                }
            }
            verify_sandbox_files(tmp.path(), &spec.expected_files, &mut c)?;
            if let Some(scale) = &spec.benchmark_scale {
                let expected_total_tasks = scale.hosts * scale.tasks;
                c.check(report.succeeded(), || {
                    "scale benchmark playbook failed".to_string()
                });
                c.check(report.tasks.len() == expected_total_tasks, || {
                    format!(
                        "scale benchmark expected {} task records, got {}",
                        expected_total_tasks,
                        report.tasks.len()
                    )
                });
            }
            rs_sandbox_snapshot = Some(snapshot_tree_with_modes(tmp.path(), tmp.path())?);
            rs_recap_run1 = Some(report.recap.clone());

            summary_parts.push(format!("{} tasks", report.tasks.len()));
            if !report.handlers_executed.is_empty() {
                summary_parts.push(format!("{} handlers", report.handlers_executed.len()));
            }

            // Optional static execution plan verification (`plan_playbook`)
            if let Some(exp_plan) = &spec.expected_plan {
                let plan = plan_playbook(&inv, &playbook, &base_opts)?;
                if let Some(ep) = exp_plan.total_plays {
                    c.check(plan.total_plays == ep, || {
                        format!("plan total_plays: expected {ep}, got {}", plan.total_plays)
                    });
                }
                if let Some(eh) = exp_plan.total_unique_hosts {
                    c.check(plan.total_unique_hosts == eh, || {
                        format!(
                            "plan total_unique_hosts: expected {eh}, got {}",
                            plan.total_unique_hosts
                        )
                    });
                }
                if let Some(er) = exp_plan.total_roles {
                    c.check(plan.total_roles == er, || {
                        format!("plan total_roles: expected {er}, got {}", plan.total_roles)
                    });
                }
                if let Some(et) = exp_plan.total_tasks {
                    c.check(plan.total_tasks == et, || {
                        format!("plan total_tasks: expected {et}, got {}", plan.total_tasks)
                    });
                }
                if let Some(ea) = exp_plan.total_active_tasks {
                    c.check(plan.total_active_tasks == ea, || {
                        format!(
                            "plan total_active_tasks: expected {ea}, got {}",
                            plan.total_active_tasks
                        )
                    });
                }
                if let Some(ex) = exp_plan.total_host_task_executions {
                    c.check(plan.total_host_task_executions == ex, || {
                        format!(
                            "plan total_host_task_executions: expected {ex}, got {}",
                            plan.total_host_task_executions
                        )
                    });
                }
                if let Some(ehand) = exp_plan.total_handlers {
                    c.check(plan.total_handlers == ehand, || {
                        format!(
                            "plan total_handlers: expected {ehand}, got {}",
                            plan.total_handlers
                        )
                    });
                }
                if !exp_plan.expected_role_order.is_empty() {
                    let actual_roles: Vec<String> = plan
                        .plays
                        .iter()
                        .flat_map(|p| p.roles.iter().map(|r| r.name.clone()))
                        .collect();
                    c.check(actual_roles == exp_plan.expected_role_order, || {
                        format!(
                            "plan role order mismatch: expected {:?}, got {:?}",
                            exp_plan.expected_role_order, actual_roles
                        )
                    });
                }
                summary_parts.push("plan OK".to_string());
            }

            // Optional JUnit XML CI report verification (`render_junit_xml`)
            if let Some(exp_junit) = &spec.expected_junit {
                let xml = render_junit_xml(&report);
                c.check(
                    xml.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>"),
                    || "JUnit XML missing XML declaration".to_string(),
                );
                c.check(
                    xml.contains("<testsuites ") && xml.contains("</testsuites>"),
                    || "JUnit XML missing <testsuites> envelope".to_string(),
                );
                for needle in &exp_junit.contains {
                    c.check(xml.contains(needle), || {
                        format!("JUnit XML missing expected snippet '{needle}'\nXML:\n{xml}")
                    });
                }
                for forbidden in &exp_junit.forbidden {
                    c.check(!xml.contains(forbidden), || {
                        format!("JUnit XML LEAKED forbidden string '{forbidden}'")
                    });
                }
                summary_parts.push("junit-xml OK".to_string());
            }

            // Idempotency invariant verification: run 2 MUST have changed == 0 and 0 handlers!
            if spec.verify_idempotent {
                let report2 = run_playbook(&inv, &playbook, &base_opts)?;
                c.check(report2.succeeded(), || {
                    "second (idempotency) run failed".to_string()
                });
                c.check(report2.total_changed() == 0, || {
                    format!(
                        "idempotency violation: second run had changed={} (expected 0)",
                        report2.total_changed()
                    )
                });
                c.check(report2.handlers_executed.is_empty(), || {
                    format!(
                        "idempotency violation: second run executed {} handler(s)",
                        report2.handlers_executed.len()
                    )
                });
                summary_parts.push("idempotent (run2=0)".to_string());
            }
        }
    }

    // 10. LIVE UPSTREAM ORACLE DIFFERENTIAL VERIFICATION
    if let Some(OracleBackend::HostBinaries {
        playbook_bin,
        inventory_bin,
        ..
    }) = oracle
    {
        // 10a. Live `ansible-inventory --list` / `--graph` / `--host` comparison
        if spec.verify_inventory_json
            || spec.verify_inventory_graph
            || !spec.verify_inventory_hosts.is_empty()
        {
            let tmp = TempDir::new()?;
            for (rel, content) in &spec.inventory_extra_files {
                let p = tmp.path().join(rel.trim_start_matches('/'));
                if let Some(parent) = p.parent() {
                    fs::create_dir_all(parent)?;
                }
                fs::write(&p, content)?;
            }
            let inv_file = if let Some(script) = &spec.inventory_script {
                let p = tmp.path().join("dynamic_inventory.py");
                fs::write(&p, script)?;
                #[cfg(unix)]
                fs::set_permissions(&p, fs::Permissions::from_mode(0o755))?;
                p
            } else {
                let ext = match spec.inventory_format.as_deref() {
                    Some("yaml") => "yml",
                    _ => "ini",
                };
                let p = tmp.path().join(format!("inv.{ext}"));
                fs::write(&p, &inventory_text)?;
                p
            };

            let mut vault_args: Vec<String> = Vec::new();
            for (lbl, pw) in &spec.vault_ids {
                let pf = tmp.path().join(format!("vault_{lbl}.pass"));
                fs::write(&pf, format!("{pw}\n"))?;
                vault_args.push("--vault-id".to_string());
                vault_args.push(format!("{lbl}@{}", pf.display()));
            }
            if let Some(pw) = vault_pw {
                let pw_file = tmp.path().join("vault.pass");
                fs::write(&pw_file, format!("{pw}\n"))?;
                vault_args.push("--vault-password-file".to_string());
                vault_args.push(pw_file.display().to_string());
            }

            let mut cmd = Command::new(inventory_bin);
            cmd.arg("-i").arg(&inv_file).arg("--list").args(&vault_args);
            let t_py_inv = Instant::now();
            let out = cmd.output()?;
            let py_inv_ms = t_py_inv.elapsed().as_secs_f64() * 1000.0;
            if playbook_text_opt.is_none() {
                oracle_ms = Some(py_inv_ms);
                if let Some(rs_bin) = find_ansible_rs_binary() {
                    let mut rs_inv_cmd = Command::new(&rs_bin);
                    rs_inv_cmd
                        .args(["inventory", "-i"])
                        .arg(&inv_file)
                        .arg("--list")
                        .args(&vault_args);
                    let t_rs_inv = Instant::now();
                    let _ = rs_inv_cmd.output();
                    rust_ms = Some(t_rs_inv.elapsed().as_secs_f64() * 1000.0);
                }
            }
            c.check(out.status.success(), || {
                format!(
                    "live ansible-inventory --list failed: {}",
                    String::from_utf8_lossy(&out.stderr)
                )
            });
            if out.status.success() {
                let oracle_json: Value = serde_json::from_slice(&out.stdout)?;
                let rs_json = inv.to_ansible_inventory_json();
                let oracle_hv_norm = oracle_json
                    .pointer("/_meta/hostvars")
                    .map(|v| decrypt_oracle_vault_markers_keyring(v, kr_opt));
                let rs_hv = rs_json.pointer("/_meta/hostvars").cloned();
                c.check(oracle_hv_norm == rs_hv, || {
                    format!(
                        "live oracle hostvars mismatch: oracle={oracle_hv_norm:?}, rs={rs_hv:?}"
                    )
                });
                for group in inv.group_hosts.keys() {
                    let rs_members: Vec<String> = inv.hosts_in_group(group).into_iter().collect();
                    let py_members = resolve_oracle_inventory_group(&oracle_json, group);
                    c.check(rs_members == py_members, || {
                        format!(
                            "live oracle group '{group}' mismatch: oracle={py_members:?}, rs={rs_members:?}"
                        )
                    });
                }
                live_verified = true;
            }

            if spec.verify_inventory_graph {
                let g_out = Command::new(inventory_bin)
                    .arg("-i")
                    .arg(&inv_file)
                    .arg("--graph")
                    .args(&vault_args)
                    .output()?;
                c.check(g_out.status.success(), || {
                    format!(
                        "live ansible-inventory --graph failed: {}",
                        String::from_utf8_lossy(&g_out.stderr)
                    )
                });
                if g_out.status.success() {
                    let py_graph = String::from_utf8_lossy(&g_out.stdout).to_string();
                    let rs_graph = inv.to_ansible_inventory_graph("all", false);
                    let mut py_lines: Vec<&str> = py_graph.lines().collect();
                    let mut rs_lines: Vec<&str> = rs_graph.lines().collect();
                    py_lines.sort();
                    rs_lines.sort();
                    c.check(py_lines == rs_lines, || {
                        format!(
                            "live oracle --graph mismatch:\noracle:\n{py_graph}\nrust:\n{rs_graph}"
                        )
                    });
                    live_verified = true;
                }
            }

            for host in &spec.verify_inventory_hosts {
                let h_out = Command::new(inventory_bin)
                    .arg("-i")
                    .arg(&inv_file)
                    .args(["--host", host])
                    .args(&vault_args)
                    .output()?;
                c.check(h_out.status.success(), || {
                    format!(
                        "live ansible-inventory --host {host} failed: {}",
                        String::from_utf8_lossy(&h_out.stderr)
                    )
                });
                if h_out.status.success() {
                    let py_hval: Value = serde_json::from_slice(&h_out.stdout)?;
                    let py_norm = decrypt_oracle_vault_markers_keyring(&py_hval, kr_opt);
                    let rs_hmap = inv.inventory_vars_for_host_checked(host)?;
                    let rs_hval = serde_json::to_value(&rs_hmap)?;
                    c.check(py_norm == rs_hval, || {
                        format!(
                            "live oracle --host {host} mismatch: oracle={py_norm:?}, rs={rs_hval:?}"
                        )
                    });
                    live_verified = true;
                }
            }

            if spec.verify_missing_host_error {
                let py_miss = Command::new(inventory_bin)
                    .arg("-i")
                    .arg(&inv_file)
                    .args(["--host", "__nonexistent_host_xyz__"])
                    .output()?;
                c.check(!py_miss.status.success(), || {
                    "upstream ansible-inventory --host missing unexpectedly succeeded".to_string()
                });
                c.check(
                    inv.inventory_vars_for_host_checked("__nonexistent_host_xyz__")
                        .is_err(),
                    || "ansible-rs inventory --host missing unexpectedly succeeded".to_string(),
                );
            }
        }

        // 10b. Live `ansible-playbook -c local` vs `ansible-rs` sandbox execution comparison
        if let Some(pb_yaml) = &playbook_text_opt {
            if !spec.skip_live_oracle_playbook {
                let live_out = run_live_playbook_oracle(
                    playbook_bin,
                    spec,
                    &inventory_text,
                    pb_yaml,
                    mock_http.as_ref().map(|s| (s.base_url.as_str(), s.port)),
                    rs_sandbox_snapshot.as_ref(),
                    rs_recap_run1.as_ref(),
                    rs_check_changed,
                    &mut c,
                )?;
                oracle_ms = Some(live_out.oracle_ms);
                if let Some(cli_rs_ms) = live_out.rust_cli_ms {
                    rust_ms = Some(cli_rs_ms);
                }
                live_verified = true;
                if let (Some(rms), Some(oms)) = (rust_ms, oracle_ms) {
                    if rms > 0.0 {
                        summary_parts.push(format!(
                            "live-oracle {:.1}x ({:.1}ms vs {:.0}ms)",
                            oms / rms,
                            rms,
                            oms
                        ));
                    }
                }
            }
        }
    }

    let detail = if c.failures.is_empty() {
        format!(
            "{}/{} checks ({})",
            c.passed,
            c.total,
            summary_parts.join(", ")
        )
    } else {
        format!(
            "{}/{} checks — {}",
            c.passed,
            c.total,
            c.failures.join("; ")
        )
    };

    Ok(EvalResult {
        passed: c.failures.is_empty(),
        checks_passed: c.passed,
        checks_total: c.total,
        rust_ms,
        oracle_ms,
        live_verified,
        detail,
    })
}

struct LiveOracleRunMetrics {
    oracle_ms: f64,
    rust_cli_ms: Option<f64>,
}

#[allow(clippy::too_many_arguments)]
fn run_live_playbook_oracle(
    playbook_bin: &Path,
    spec: &FixtureSpec,
    inventory_text: &str,
    pb_yaml: &str,
    mock_http_info: Option<(&str, u16)>,
    rs_sandbox_snapshot: Option<&BTreeMap<String, TreeEntry>>,
    rs_recap_run1: Option<&BTreeMap<String, HostRecap>>,
    rs_check_changed: Option<usize>,
    c: &mut CheckCounter,
) -> Result<LiveOracleRunMetrics, Box<dyn std::error::Error>> {
    let py_sandbox = TempDir::new()?;
    let work_dir = py_sandbox.path();
    let mut harness_entries: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();

    // Write inventory (static file or executable dynamic script) + optional group_vars/host_vars
    for (rel, content) in &spec.inventory_extra_files {
        let rel_clean = rel.trim_start_matches('/');
        let p = work_dir.join(rel_clean);
        if let Some(parent) = p.parent() {
            fs::create_dir_all(parent)?;
        }
        harness_entries.insert(rel_clean.to_string());
        let mut anc = Path::new(rel_clean).parent();
        while let Some(a) = anc {
            if a.as_os_str().is_empty() {
                break;
            }
            harness_entries.insert(format!("{}/", a.to_string_lossy()));
            anc = a.parent();
        }
        fs::write(&p, content)?;
    }

    let inv_ext = match spec.inventory_format.as_deref() {
        Some("yaml") => "yml",
        _ => "ini",
    };
    let (inv_name, inv_path) = if let Some(script) = &spec.inventory_script {
        let name = ".oracle_dyn_inv.py".to_string();
        let p = work_dir.join(&name);
        fs::write(&p, script)?;
        #[cfg(unix)]
        fs::set_permissions(&p, fs::Permissions::from_mode(0o755))?;
        (name, p)
    } else {
        let name = format!(".oracle_inventory.{inv_ext}");
        let p = work_dir.join(&name);
        fs::write(&p, inventory_text)?;
        (name, p)
    };
    harness_entries.insert(inv_name);

    // Write inline_files (templates, files, roles/..., included tasks) into work_dir
    for (rel, content) in &spec.inline_files {
        let rel_clean = rel.trim_start_matches('/');
        let p = work_dir.join(rel_clean);
        if let Some(parent) = p.parent() {
            fs::create_dir_all(parent)?;
        }
        // Track all harness-created files and ancestor dirs so they are excluded from target tree diff
        harness_entries.insert(rel_clean.to_string());
        let mut anc = Path::new(rel_clean).parent();
        while let Some(a) = anc {
            if a.as_os_str().is_empty() {
                break;
            }
            harness_entries.insert(format!("{}/", a.to_string_lossy()));
            anc = a.parent();
        }
        let rewritten = if rel_clean.ends_with(".yml") || rel_clean.ends_with(".yaml") {
            rewrite_sandbox_paths_for_oracle(content, py_sandbox.path())
        } else {
            content.clone()
        };
        fs::write(&p, rewritten)?;
    }

    // Write optional vault password file & `--vault-id` files
    let vault_pw_file = if let Some(pw) = &spec.vault_password {
        let name = ".oracle_vault.pass".to_string();
        let p = work_dir.join(&name);
        fs::write(&p, format!("{pw}\n"))?;
        harness_entries.insert(name);
        Some(p)
    } else {
        None
    };
    let mut vault_id_specs: Vec<String> = Vec::new();
    for (lbl, pw) in &spec.vault_ids {
        let name = format!(".oracle_vault_{lbl}.pass");
        let p = work_dir.join(&name);
        fs::write(&p, format!("{pw}\n"))?;
        harness_entries.insert(name);
        vault_id_specs.push(format!("{lbl}@{}", p.display()));
    }

    let oracle_cfg_path = if let Some(cfg_text) = &spec.ansible_cfg {
        let name = ".oracle_ansible.cfg".to_string();
        let p = work_dir.join(&name);
        fs::write(&p, cfg_text)?;
        harness_entries.insert(name);
        Some(p)
    } else {
        None
    };

    // Prepare upstream playbook with sandboxed paths & explicit gather_facts default parity
    let py_pb_text = if spec.ansible_cfg.is_some() {
        rewrite_sandbox_paths_for_oracle(pb_yaml, py_sandbox.path())
    } else {
        prepare_oracle_playbook(pb_yaml, py_sandbox.path())
    };
    let pb_name = ".oracle_playbook.yml".to_string();
    let py_pb_path = work_dir.join(&pb_name);
    fs::write(&py_pb_path, &py_pb_text)?;
    harness_entries.insert(pb_name);

    // Build shared extra-vars JSON file for upstream CLI
    let mut extra_vars = spec.options.extra_vars.clone();
    if let Some((url, port)) = mock_http_info {
        extra_vars.insert("mock_http_url".to_string(), Value::String(url.to_string()));
        extra_vars.insert("mock_http_port".to_string(), Value::Number(port.into()));
    }
    let extra_vars_file = if !extra_vars.is_empty() {
        let name = ".oracle_extra_vars.json".to_string();
        let p = work_dir.join(&name);
        fs::write(&p, serde_json::to_string(&extra_vars)?)?;
        harness_entries.insert(name);
        Some(p)
    } else {
        None
    };

    // Helper closure to build an `ansible-playbook -c local` command
    let collections_dir = PathBuf::from("oracle/.venv/collections");
    let collections_path_opt = if collections_dir.is_dir() {
        collections_dir.canonicalize().ok()
    } else {
        None
    };
    let build_py_cmd = |check_mode: bool, diff_mode: bool| -> Command {
        let mut cmd = Command::new(playbook_bin);
        cmd.arg("-i")
            .arg(&inv_path)
            .arg("-c")
            .arg("local")
            .arg(&py_pb_path)
            .current_dir(py_sandbox.path())
            .env("ANSIBLE_LOCALHOST_WARNING", "False")
            .env("ANSIBLE_INVENTORY_UNPARSED_WARNING", "False")
            .env("ANSIBLE_PYTHON_INTERPRETER", "auto_silent")
            .env("ANSIBLE_NOCOLOR", "True")
            .env("ANSIBLE_FORCE_COLOR", "False")
            .env("ANSIBLE_DEPRECATION_WARNINGS", "False");
        if spec.ansible_cfg.is_none() {
            cmd.env("ANSIBLE_ROLES_PATH", work_dir.join("roles"));
        }
        if let Some(ref cdir) = collections_path_opt {
            cmd.env("ANSIBLE_COLLECTIONS_PATH", cdir);
        }
        if let Some(ref cfgp) = oracle_cfg_path {
            cmd.env("ANSIBLE_CONFIG", cfgp);
        }
        for (k, v) in &spec.env_vars {
            cmd.env(k, v);
        }
        if let Some(f) = spec.options.forks {
            cmd.arg("-f").arg(f.to_string());
        }
        if check_mode {
            cmd.arg("--check");
        }
        if diff_mode {
            cmd.arg("--diff");
        }
        if let Some(lim) = &spec.options.limit {
            cmd.arg("--limit").arg(lim);
        }
        if !spec.options.tags.is_empty() {
            cmd.arg("--tags").arg(spec.options.tags.join(","));
        }
        if !spec.options.skip_tags.is_empty() {
            cmd.arg("--skip-tags").arg(spec.options.skip_tags.join(","));
        }
        if let Some(sat) = &spec.options.start_at_task {
            cmd.arg("--start-at-task").arg(sat);
        }
        if let Some(vf) = &vault_pw_file {
            cmd.arg("--vault-password-file").arg(vf);
        }
        for vid in &vault_id_specs {
            cmd.arg("--vault-id").arg(vid);
        }
        if let Some(ef) = &extra_vars_file {
            cmd.arg("-e").arg(format!("@{}", ef.display()));
        }
        cmd
    };

    // Preseed sandbox
    seed_sandbox(
        py_sandbox.path(),
        &spec.preseed_dirs,
        &spec.preseed_files,
        &spec.preseed_binary_files_b64,
        &spec.preseed_modes,
        &spec.preseed_symlinks,
        true,
    )?;
    seed_archives(py_sandbox.path(), &spec.preseed_archives)?;
    seed_raw_archives(py_sandbox.path(), &spec.preseed_raw_archives)?;
    seed_git_repos(py_sandbox.path(), &spec.preseed_git_repos)?;
    for archive_rel in spec
        .preseed_archives
        .keys()
        .chain(spec.preseed_raw_archives.keys())
    {
        let cleaned = archive_rel.trim_start_matches('/');
        harness_entries.insert(cleaned.to_string());
    }

    // 1. Live `--check --diff` plan parity comparison
    if spec.verify_check_diff {
        let before_py = snapshot_tree_with_modes(py_sandbox.path(), py_sandbox.path())?;
        let out_check = build_py_cmd(true, true).output()?;
        let after_py = snapshot_tree_with_modes(py_sandbox.path(), py_sandbox.path())?;
        let stdout_check = String::from_utf8_lossy(&out_check.stdout);
        c.check(out_check.status.success(), || {
            format!(
                "live oracle --check --diff failed: stdout={stdout_check} stderr={}",
                String::from_utf8_lossy(&out_check.stderr)
            )
        });
        c.check(before_py == after_py, || {
            "live oracle --check mutated sandbox".to_string()
        });
        let py_check_recap = parse_ansible_recap(&stdout_check);
        let py_check_changed: usize = py_check_recap.values().map(|r| r.changed).sum();
        if let Some(rs_ch) = rs_check_changed {
            c.check(py_check_changed == rs_ch, || {
                format!(
                    "live oracle --check changed count mismatch: oracle={py_check_changed}, rs={rs_ch}"
                )
            });
        }
        if spec.forbidden_in_report_and_stdout.is_empty() {
            c.check(
                stdout_check.contains("--- before:")
                    || stdout_check.contains("@@")
                    || stdout_check.contains(">> Newly checked out")
                    || stdout_check.contains(">f")
                    || stdout_check.contains("<f")
                    || stdout_check.contains("*deleting"),
                || "live oracle --check --diff emitted no unified diff".to_string(),
            );
        } else {
            for secret in &spec.forbidden_in_report_and_stdout {
                c.check(!stdout_check.contains(secret), || {
                    format!("live oracle --check --diff leaked secret {secret:?}")
                });
            }
        }
    }

    // 2. Primary Run 1 on upstream `ansible-playbook`
    let t_py = Instant::now();
    let out1 = build_py_cmd(spec.options.check_mode, spec.options.diff_mode).output()?;
    let oracle_ms = t_py.elapsed().as_secs_f64() * 1000.0;
    let stdout1 = String::from_utf8_lossy(&out1.stdout);
    let stderr1 = String::from_utf8_lossy(&out1.stderr);

    if spec.expect_nonzero_exit || spec.expect_playbook_error {
        c.check(!out1.status.success(), || {
            format!("live oracle expected non-zero exit, got success:\n{stdout1}")
        });
    } else {
        c.check(out1.status.success(), || {
            format!(
                "live oracle ansible-playbook failed (rc={:?}):\nstdout:\n{stdout1}\nstderr:\n{stderr1}",
                out1.status.code()
            )
        });
    }
    for secret in &spec.forbidden_in_report_and_stdout {
        c.check(
            !stdout1.contains(secret) && !stderr1.contains(secret),
            || format!("live oracle leaked secret {secret:?} into stdout/stderr"),
        );
    }

    let py_recap1 = parse_ansible_recap(&stdout1);
    if !spec.skip_live_oracle_recap {
        if let Some(rs_recap) = rs_recap_run1 {
            c.check(py_recap1.len() == rs_recap.len(), || {
                format!(
                    "live oracle recap host count mismatch: oracle={py_recap1:?}, rs={rs_recap:?}"
                )
            });
            for (host, rs_r) in rs_recap {
                if let Some(py_r) = py_recap1.get(host) {
                    c.check(
                        py_r.changed == rs_r.changed
                            && py_r.failed == rs_r.failed
                            && py_r.rescued == rs_r.rescued
                            && py_r.ignored == rs_r.ignored,
                        || {
                            format!(
                                "live oracle recap[{host}] mismatch: oracle={py_r:?}, rs={rs_r:?}"
                            )
                        },
                    );
                } else {
                    c.check(false, || format!("live oracle recap missing host '{host}'"));
                }
            }
        }
    }

    // 3. Exact resulting filesystem tree comparison (files, dirs, symlinks, contents, modes!)
    if !spec.skip_live_oracle_fs {
        let mut rs_tree_norm = rs_sandbox_snapshot.cloned();
        if let Some(ref mut rt) = rs_tree_norm {
            for archive_rel in spec
                .preseed_archives
                .keys()
                .chain(spec.preseed_raw_archives.keys())
            {
                rt.remove(archive_rel.trim_start_matches('/'));
            }
            for git_rel in spec.preseed_git_repos.keys() {
                let prefix = git_rel.trim_start_matches('/').trim_end_matches('/');
                rt.retain(|k, _| k != prefix && !k.starts_with(&format!("{prefix}/")));
            }
            rt.remove("ansible.cfg");
        }
        if let Some(rs_tree) = rs_tree_norm.as_ref() {
            let mut py_tree = snapshot_tree_with_modes(py_sandbox.path(), py_sandbox.path())?;
            py_tree.retain(|k, _| !harness_entries.contains(k));
            for git_rel in spec.preseed_git_repos.keys() {
                let prefix = git_rel.trim_start_matches('/').trim_end_matches('/');
                py_tree.retain(|k, _| k != prefix && !k.starts_with(&format!("{prefix}/")));
            }
            c.check(&py_tree == rs_tree, || {
                format!(
                    "live oracle filesystem tree mismatch!\noracle keys: {:?}\nrust   keys: {:?}\ndiff: {}",
                    py_tree.keys().collect::<Vec<_>>(),
                    rs_tree.keys().collect::<Vec<_>>(),
                    describe_tree_diff(&py_tree, rs_tree)
                )
            });
        }
    }

    // 4. Live Idempotency Run 2 on upstream `ansible-playbook`: MUST have changed == 0!
    if spec.verify_idempotent {
        let out2 = build_py_cmd(spec.options.check_mode, spec.options.diff_mode).output()?;
        let stdout2 = String::from_utf8_lossy(&out2.stdout);
        c.check(out2.status.success(), || {
            format!(
                "live oracle idempotency run 2 failed: {}",
                String::from_utf8_lossy(&out2.stderr)
            )
        });
        let py_recap2 = parse_ansible_recap(&stdout2);
        let py_changed2: usize = py_recap2.values().map(|r| r.changed).sum();
        c.check(py_changed2 == 0, || {
            format!("live oracle run 2 had changed={py_changed2} (expected 0)")
        });
    }

    // 5. Measure apples-to-apples subprocess wall-clock time for `ansible-rs` CLI binary
    let rust_cli_ms = if let Some(rs_bin) = find_ansible_rs_binary() {
        let rs_work = TempDir::new()?;
        let rs_sandbox = TempDir::new()?;
        seed_sandbox(
            rs_sandbox.path(),
            &spec.preseed_dirs,
            &spec.preseed_files,
            &spec.preseed_binary_files_b64,
            &spec.preseed_modes,
            &spec.preseed_symlinks,
            false,
        )?;
        seed_sandbox(
            rs_work.path(),
            &[],
            &BTreeMap::new(),
            &spec.preseed_binary_files_b64,
            &BTreeMap::new(),
            &BTreeMap::new(),
            false,
        )?;
        seed_archives(rs_sandbox.path(), &spec.preseed_archives)?;
        seed_archives(rs_work.path(), &spec.preseed_archives)?;
        seed_raw_archives(rs_sandbox.path(), &spec.preseed_raw_archives)?;
        seed_raw_archives(rs_work.path(), &spec.preseed_raw_archives)?;
        seed_git_repos(rs_sandbox.path(), &spec.preseed_git_repos)?;
        if let Some(cfg_text) = &spec.ansible_cfg {
            fs::write(rs_work.path().join("ansible.cfg"), cfg_text)?;
        }
        for (rel, content) in &spec.inventory_extra_files {
            let p = rs_work.path().join(rel.trim_start_matches('/'));
            if let Some(parent) = p.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(&p, content)?;
        }
        let rs_inv_path = if let Some(script) = &spec.inventory_script {
            let p = rs_work.path().join("dynamic_inventory.py");
            fs::write(&p, script)?;
            #[cfg(unix)]
            fs::set_permissions(&p, fs::Permissions::from_mode(0o755))?;
            p
        } else {
            let p = rs_work.path().join(format!("inventory.{inv_ext}"));
            fs::write(&p, inventory_text)?;
            p
        };
        for (rel, content) in &spec.inline_files {
            let p = rs_work.path().join(rel.trim_start_matches('/'));
            if let Some(parent) = p.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(&p, content)?;
        }
        let rs_pb_path = rs_work.path().join("playbook.yml");
        fs::write(&rs_pb_path, pb_yaml)?;

        let mut rs_cmd = Command::new(&rs_bin);
        rs_cmd
            .arg("playbook")
            .arg("-i")
            .arg(&rs_inv_path)
            .arg(&rs_pb_path)
            .arg("--connection")
            .arg("local")
            .arg("--sandbox")
            .arg(rs_sandbox.path());
        for (k, v) in &spec.env_vars {
            rs_cmd.env(k, v);
        }
        if spec.ansible_cfg.is_some() {
            rs_cmd.env("ANSIBLE_CONFIG", rs_work.path().join("ansible.cfg"));
        }
        if let Some(f) = spec.options.forks {
            rs_cmd.arg("--forks").arg(f.to_string());
        }
        if spec.options.check_mode {
            rs_cmd.arg("--check");
        }
        if spec.options.diff_mode {
            rs_cmd.arg("--diff");
        }
        if let Some(lim) = &spec.options.limit {
            rs_cmd.arg("--limit").arg(lim);
        }
        if !spec.options.tags.is_empty() {
            rs_cmd.arg("--tags").arg(spec.options.tags.join(","));
        }
        if !spec.options.skip_tags.is_empty() {
            rs_cmd
                .arg("--skip-tags")
                .arg(spec.options.skip_tags.join(","));
        }
        if let Some(sat) = &spec.options.start_at_task {
            rs_cmd.arg("--start-at-task").arg(sat);
        }
        if let Some(vf) = &vault_pw_file {
            rs_cmd.arg("--vault-password-file").arg(vf);
        }
        for vid in &vault_id_specs {
            rs_cmd.arg("--vault-id").arg(vid);
        }
        if !extra_vars.is_empty() {
            rs_cmd.arg("-e").arg(serde_json::to_string(&extra_vars)?);
        }

        let t0 = Instant::now();
        let rs_out = rs_cmd.output()?;
        let ms = t0.elapsed().as_secs_f64() * 1000.0;
        let rs_stdout = String::from_utf8_lossy(&rs_out.stdout);
        let rs_stderr = String::from_utf8_lossy(&rs_out.stderr);
        if spec.expect_nonzero_exit || spec.expect_playbook_error {
            c.check(!rs_out.status.success(), || {
                format!("ansible-rs CLI expected non-zero exit, got success: {rs_stdout}")
            });
        } else {
            c.check(rs_out.status.success(), || {
                format!("ansible-rs CLI binary failed on fixture: stderr={rs_stderr}")
            });
        }
        for secret in &spec.forbidden_in_report_and_stdout {
            c.check(
                !rs_stdout.contains(secret) && !rs_stderr.contains(secret),
                || format!("ansible-rs CLI leaked secret {secret:?} into stdout/stderr!"),
            );
        }
        Some(ms)
    } else {
        None
    };

    Ok(LiveOracleRunMetrics {
        oracle_ms,
        rust_cli_ms,
    })
}

/// Prepare a fixture's playbook YAML for upstream `ansible-playbook -c local`:
/// 1. Rewrite sandboxed absolute paths (`/etc/`, `/opt/`, `/srv/`, `/var/`, `/out/`, `/tmp/`) into `<py_sandbox>/...`.
/// 2. Inject `gather_facts: false` into plays that do not explicitly set `gather_facts:`.
fn prepare_oracle_playbook(pb_yaml: &str, sandbox: &Path) -> String {
    let rewritten = rewrite_sandbox_paths_for_oracle(pb_yaml, sandbox);
    let has_gather_facts = rewritten.contains("gather_facts:");
    if has_gather_facts {
        return rewritten;
    }
    // Insert `gather_facts: false` right after each play's `hosts:` line.
    let mut out = String::with_capacity(rewritten.len() + 64);
    for line in rewritten.lines() {
        out.push_str(line);
        out.push('\n');
        let trimmed = line.trim_start();
        let indent = line.len() - trimmed.len();
        if trimmed.starts_with("hosts:") && indent <= 2 {
            out.push_str(&" ".repeat(indent));
            out.push_str("gather_facts: false\n");
        }
    }
    out
}

fn rewrite_sandbox_paths_for_oracle(yaml: &str, sandbox: &Path) -> String {
    let sb = sandbox.display().to_string();
    let sb = sb.trim_end_matches('/');
    // Single-pass regex prevents double-rewriting `/tmp/...` after prepending `/tmp/.tmpXXX`.
    let Ok(re) = Regex::new(r#"(?P<lead>"|'|: |- )(?P<path>/(?:etc|opt|srv|var|out|tmp)/)"#) else {
        return yaml.to_string();
    };
    re.replace_all(yaml, |caps: &regex::Captures<'_>| {
        format!("{}{sb}{}", &caps["lead"], &caps["path"])
    })
    .into_owned()
}

fn parse_adhoc_hosts_from_stdout(stdout: &str) -> Vec<String> {
    let mut hosts = std::collections::BTreeSet::new();
    for line in stdout.lines() {
        if let Some((left, rest)) = line.split_once(" | ") {
            let h = left.trim();
            if !h.is_empty()
                && !h.contains(' ')
                && (rest.starts_with("SUCCESS")
                    || rest.starts_with("CHANGED")
                    || rest.starts_with("FAILED")
                    || rest.starts_with("SKIPPED")
                    || rest.starts_with("UNREACHABLE"))
            {
                hosts.insert(h.to_string());
            }
        }
    }
    hosts.into_iter().collect()
}

fn parse_ansible_recap(stdout: &str) -> BTreeMap<String, HostRecap> {
    let mut out = BTreeMap::new();
    let Ok(re) = Regex::new(
        r"^(\S+)\s*:\s*ok=(\d+)\s+changed=(\d+)\s+unreachable=(\d+)\s+failed=(\d+)\s+skipped=(\d+)\s+rescued=(\d+)\s+ignored=(\d+)",
    ) else {
        return out;
    };
    let mut in_recap = false;
    for line in stdout.lines() {
        if line.starts_with("PLAY RECAP") {
            in_recap = true;
            continue;
        }
        if !in_recap {
            continue;
        }
        if let Some(caps) = re.captures(line.trim()) {
            let host = caps[1].to_string();
            let recap = HostRecap {
                ok: caps[2].parse().unwrap_or(0),
                changed: caps[3].parse().unwrap_or(0),
                unreachable: caps[4].parse().unwrap_or(0),
                failed: caps[5].parse().unwrap_or(0),
                skipped: caps[6].parse().unwrap_or(0),
                rescued: caps[7].parse().unwrap_or(0),
                ignored: caps[8].parse().unwrap_or(0),
            };
            out.insert(host, recap);
        }
    }
    out
}

fn decrypt_oracle_vault_markers_keyring(val: &Value, keyring: Option<&VaultKeyring>) -> Value {
    match val {
        Value::Object(map) => {
            if map.len() == 1 {
                if let Some(Value::String(ct)) = map.get("__ansible_vault") {
                    if let Some(kr) = keyring {
                        if let Ok(plain) = kr.decrypt_string(ct) {
                            return Value::String(plain);
                        }
                    }
                }
            }
            let mut out = serde_json::Map::new();
            for (k, v) in map {
                out.insert(k.clone(), decrypt_oracle_vault_markers_keyring(v, keyring));
            }
            Value::Object(out)
        }
        Value::Array(arr) => Value::Array(
            arr.iter()
                .map(|v| decrypt_oracle_vault_markers_keyring(v, keyring))
                .collect(),
        ),
        other => other.clone(),
    }
}

fn resolve_oracle_inventory_group(oracle_json: &Value, group: &str) -> Vec<String> {
    let mut hosts = std::collections::BTreeSet::new();
    let mut stack = vec![group.to_string()];
    let mut visited = std::collections::BTreeSet::new();
    while let Some(g) = stack.pop() {
        if !visited.insert(g.clone()) {
            continue;
        }
        if let Some(gobj) = oracle_json.get(&g) {
            if let Some(arr) = gobj.get("hosts").and_then(|v| v.as_array()) {
                for h in arr {
                    if let Some(s) = h.as_str() {
                        hosts.insert(s.to_string());
                    }
                }
            }
            if let Some(arr) = gobj.get("children").and_then(|v| v.as_array()) {
                for c in arr {
                    if let Some(s) = c.as_str() {
                        stack.push(s.to_string());
                    }
                }
            }
        }
    }
    hosts.into_iter().collect()
}

fn describe_tree_diff(
    py_tree: &BTreeMap<String, TreeEntry>,
    rs_tree: &BTreeMap<String, TreeEntry>,
) -> String {
    let mut diffs = Vec::new();
    for (k, pv) in py_tree {
        match rs_tree.get(k) {
            None => diffs.push(format!("missing in rust: {k}")),
            Some(rv) if rv != pv => diffs.push(format!("diff on '{k}': oracle={pv:?}, rs={rv:?}")),
            _ => {}
        }
    }
    for k in rs_tree.keys() {
        if !py_tree.contains_key(k) {
            diffs.push(format!("extra in rust: {k}"));
        }
    }
    diffs.join("; ")
}

fn verify_playbook_report(report: &PlaybookReport, spec: &FixtureSpec, c: &mut CheckCounter) {
    for (host, exp) in &spec.expected_recap {
        let Some(actual) = report.recap.get(host) else {
            c.check(false, || format!("recap missing host '{host}'"));
            continue;
        };
        if let Some(v) = exp.ok {
            c.check(actual.ok == v, || {
                format!("recap[{host}].ok expected {v}, got {}", actual.ok)
            });
        }
        if let Some(v) = exp.changed {
            c.check(actual.changed == v, || {
                format!("recap[{host}].changed expected {v}, got {}", actual.changed)
            });
        }
        if let Some(v) = exp.failed {
            c.check(actual.failed == v, || {
                format!("recap[{host}].failed expected {v}, got {}", actual.failed)
            });
        }
        if let Some(v) = exp.skipped {
            c.check(actual.skipped == v, || {
                format!("recap[{host}].skipped expected {v}, got {}", actual.skipped)
            });
        }
        if let Some(v) = exp.rescued {
            c.check(actual.rescued == v, || {
                format!("recap[{host}].rescued expected {v}, got {}", actual.rescued)
            });
        }
        if let Some(v) = exp.ignored {
            c.check(actual.ignored == v, || {
                format!("recap[{host}].ignored expected {v}, got {}", actual.ignored)
            });
        }
    }

    for exp_t in &spec.expected_tasks {
        let found = report.tasks.iter().find(|t| {
            t.task == exp_t.task && exp_t.host.as_deref().is_none_or(|h| t.host.as_str() == h)
        });
        let Some(rec) = found else {
            c.check(false, || {
                format!(
                    "expected task '{}' (host={:?}) not found in report",
                    exp_t.task, exp_t.host
                )
            });
            continue;
        };
        if let Some(st) = &exp_t.status {
            let actual_st = match rec.status {
                TaskStatus::Ok => "ok",
                TaskStatus::Changed => "changed",
                TaskStatus::Skipped => "skipped",
                TaskStatus::Failed => "failed",
                TaskStatus::Ignored => "ignored",
            };
            c.check(actual_st == st.as_str(), || {
                format!(
                    "task '{}' status expected '{st}', got '{actual_st}'",
                    exp_t.task
                )
            });
        }
        if let Some(ch) = exp_t.changed {
            c.check(rec.changed == ch, || {
                format!(
                    "task '{}' changed expected {ch}, got {}",
                    exp_t.task, rec.changed
                )
            });
        }
        if let Some(needle) = &exp_t.diff_contains {
            let ok = rec.diff.as_deref().is_some_and(|d| d.contains(needle));
            c.check(ok, || {
                format!(
                    "task '{}' diff did not contain {:?} (got {:?})",
                    exp_t.task, needle, rec.diff
                )
            });
        }
        if let Some(m) = &exp_t.msg {
            c.check(rec.msg.as_deref() == Some(m.as_str()), || {
                format!(
                    "task '{}' msg expected {:?}, got {:?}",
                    exp_t.task, m, rec.msg
                )
            });
        }
    }

    if !spec.expected_task_order.is_empty() {
        let actual_order: Vec<[String; 2]> = report
            .tasks
            .iter()
            .map(|t| [t.task.clone(), t.host.clone()])
            .collect();
        c.check(actual_order == spec.expected_task_order, || {
            format!(
                "task execution order mismatch:\n  expected: {:?}\n  actual:   {:?}",
                spec.expected_task_order, actual_order
            )
        });
    }

    if let Some(exp_handlers) = &spec.expected_handlers {
        let actual_handlers: Vec<String> = report
            .handlers_executed
            .iter()
            .map(|h| h.task.clone())
            .collect();
        c.check(&actual_handlers == exp_handlers, || {
            format!("handlers expected {exp_handlers:?}, got {actual_handlers:?}")
        });
    }

    for (host, facts_map) in &spec.expected_facts {
        let actual_facts = report.host_facts.get(host);
        for (k, exp_v) in facts_map {
            let got = actual_facts.and_then(|m| m.get(k));
            c.check(got == Some(exp_v), || {
                format!("host '{host}' fact '{k}' expected {exp_v}, got {got:?}")
            });
        }
    }
}

fn seed_sandbox(
    root: &Path,
    preseed_dirs: &[String],
    preseed: &BTreeMap<String, String>,
    preseed_binary_b64: &BTreeMap<String, String>,
    preseed_modes: &BTreeMap<String, String>,
    preseed_symlinks: &BTreeMap<String, String>,
    rewrite_symlink_abs_to_root: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    for rel in preseed_dirs {
        let cleaned = rel.trim_start_matches('/');
        fs::create_dir_all(root.join(cleaned))?;
    }
    for (rel, content) in preseed {
        let cleaned = rel.trim_start_matches('/');
        let path = root.join(cleaned);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&path, content)?;
    }
    for (rel, b64) in preseed_binary_b64 {
        let cleaned = rel.trim_start_matches('/');
        let path = root.join(cleaned);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let bytes = BASE64_STD.decode(b64.trim())?;
        fs::write(&path, bytes)?;
    }
    #[cfg(unix)]
    for (rel, mode_str) in preseed_modes {
        let cleaned = rel.trim_start_matches('/');
        let path = root.join(cleaned);
        let parsed = u32::from_str_radix(mode_str.trim(), 8)?;
        fs::set_permissions(&path, fs::Permissions::from_mode(parsed))?;
    }
    #[cfg(unix)]
    for (rel, target_raw) in preseed_symlinks {
        let cleaned = rel.trim_start_matches('/');
        let path = root.join(cleaned);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let target = if rewrite_symlink_abs_to_root && target_raw.starts_with('/') {
            root.join(target_raw.trim_start_matches('/'))
        } else {
            PathBuf::from(target_raw)
        };
        std::os::unix::fs::symlink(target, path)?;
    }
    let _ = rewrite_symlink_abs_to_root;
    Ok(())
}

fn verify_sandbox_files(
    root: &Path,
    checks: &BTreeMap<String, ExpectedFileCheck>,
    c: &mut CheckCounter,
) -> Result<(), Box<dyn std::error::Error>> {
    for (rel, exp) in checks {
        let cleaned = rel.trim_start_matches('/');
        let path = root.join(cleaned);
        let meta = fs::symlink_metadata(&path).ok();
        let exists = meta.is_some();
        c.check(exists == exp.exists, || {
            format!("file '{rel}': expected exists={}, got {exists}", exp.exists)
        });
        if !exists {
            continue;
        }
        if let Some(exp_sym) = exp.is_symlink {
            let is_sym = meta.as_ref().is_some_and(|m| m.file_type().is_symlink());
            c.check(is_sym == exp_sym, || {
                format!("file '{rel}': expected is_symlink={exp_sym}, got {is_sym}")
            });
        }
        if let Some(exp_mode) = &exp.mode {
            #[cfg(unix)]
            if let Some(m) = &meta {
                let actual_mode = format!("{:04o}", m.permissions().mode() & 0o7777);
                c.check(&actual_mode == exp_mode, || {
                    format!("file '{rel}': expected mode {exp_mode}, got {actual_mode}")
                });
            }
        }
        if let Some(exp_b64) = &exp.content_b64 {
            let expected_bytes = BASE64_STD.decode(exp_b64.trim())?;
            let actual_bytes = fs::read(&path).unwrap_or_default();
            c.check(actual_bytes == expected_bytes, || {
                format!(
                    "file '{rel}': expected binary bytes len={}, got len={}",
                    expected_bytes.len(),
                    actual_bytes.len()
                )
            });
        }
        if exp.content.is_some() || !exp.contains.is_empty() {
            let text = fs::read_to_string(&path).unwrap_or_default();
            if let Some(exp_content) = &exp.content {
                let expected = if exp_content.contains("${UNAME_S}") {
                    let output = Command::new("uname").arg("-s").output()?;
                    if !output.status.success() || output.stdout.is_empty() {
                        return Err("could not determine the local kernel name".into());
                    }
                    exp_content.replace("${UNAME_S}", std::str::from_utf8(&output.stdout)?.trim())
                } else {
                    exp_content.clone()
                };
                c.check(text == expected, || {
                    format!("file '{rel}': expected content {expected:?}, got {text:?}")
                });
            }
            for sub in &exp.contains {
                c.check(text.contains(sub), || {
                    format!("file '{rel}': content did not contain {sub:?}")
                });
            }
        }
    }
    Ok(())
}

fn snapshot_tree_with_modes(
    base: &Path,
    dir: &Path,
) -> Result<BTreeMap<String, TreeEntry>, Box<dyn std::error::Error>> {
    let mut snap = BTreeMap::new();
    let base_prefix = base.display().to_string();
    collect_tree_snapshot(base, dir, &base_prefix, &mut snap)?;
    Ok(snap)
}

fn collect_tree_snapshot(
    base: &Path,
    dir: &Path,
    base_prefix: &str,
    out: &mut BTreeMap<String, TreeEntry>,
) -> Result<(), Box<dyn std::error::Error>> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let p = entry.path();
        let rel = p.strip_prefix(base)?.to_string_lossy().into_owned();
        let meta = fs::symlink_metadata(&p)?;
        #[cfg(unix)]
        let mode = meta.permissions().mode() & 0o7777;
        #[cfg(not(unix))]
        let mode = 0o644;

        if meta.file_type().is_dir() {
            if entry.file_name() == ".git" {
                continue;
            }
            out.insert(format!("{rel}/"), TreeEntry::Dir { mode });
            collect_tree_snapshot(base, &p, base_prefix, out)?;
        } else if meta.file_type().is_file() {
            out.insert(
                rel,
                TreeEntry::File {
                    content: fs::read(&p)?,
                    mode,
                },
            );
        } else if meta.file_type().is_symlink() {
            let target_raw = fs::read_link(&p)?.to_string_lossy().into_owned();
            let normalized = target_raw
                .strip_prefix(base_prefix)
                .unwrap_or(&target_raw)
                .to_string();
            out.insert(rel, TreeEntry::Symlink { target: normalized });
        }
    }
    Ok(())
}

fn run_verify(
    strict: bool,
    live_oracle: bool,
    write_outputs: bool,
    filter: Option<&str>,
    jobs: Option<usize>,
) -> Result<ParityReport, Box<dyn std::error::Error>> {
    let manifest_path = PathBuf::from("parity/manifest.json");
    let manifest: Manifest = serde_json::from_str(&fs::read_to_string(&manifest_path)?)?;

    let detected_oracle = if live_oracle {
        Some(OracleBackend::detect())
    } else {
        None
    };
    let oracle_status = match &detected_oracle {
        Some(b) => b.description(),
        None => {
            let probe = OracleBackend::detect();
            format!("not requested ({})", probe.description())
        }
    };

    let mut selected: Vec<(usize, &ManifestCase, FixtureSpec)> = Vec::new();
    for c in &manifest.cases {
        if let Some(f) = filter {
            if !c.id.contains(f) {
                continue;
            }
        }
        let fixture_str = fs::read_to_string(PathBuf::from("parity").join(&c.fixture))?;
        let spec: FixtureSpec = serde_json::from_str(&fixture_str)?;
        let idx = selected.len();
        selected.push((idx, c, spec));
    }

    let worker_count = jobs
        .or_else(|| {
            std::env::var("ANSIBLE_PARITY_JOBS")
                .ok()
                .and_then(|v| v.parse::<usize>().ok())
        })
        .unwrap_or(if live_oracle { 4 } else { 1 })
        .max(1);

    let total_selected = selected.len();
    let mut serial_items: Vec<usize> = Vec::new();
    let mut parallel_items: Vec<usize> = Vec::new();
    for (idx, c, spec) in &selected {
        if worker_count == 1 || !spec.env_vars.is_empty() || c.category == "config" {
            serial_items.push(*idx);
        } else {
            parallel_items.push(*idx);
        }
    }
    // Schedule heavy scale cases first (longest processing time first) to minimize tail latency.
    parallel_items.sort_by_key(|&idx| {
        let cat = selected[idx].1.category.as_str();
        let rank = match cat {
            "scale" => 0usize,
            "ssh" => 1usize,
            _ => 2usize,
        };
        (rank, idx)
    });

    type EvalOutcome = (CaseReport, bool, Option<f64>, Option<f64>);
    let mut outcomes: Vec<Option<EvalOutcome>> = (0..total_selected).map(|_| None).collect();
    let completed = AtomicUsize::new(0);

    let eval_one = |idx: usize| -> Result<EvalOutcome, String> {
        let (_, c, spec) = &selected[idx];
        let t0 = Instant::now();
        let eval =
            eval_fixture(spec, detected_oracle.as_ref()).map_err(|e| format!("{}: {e}", c.id))?;
        let elapsed_us = t0.elapsed().as_micros();
        let speedup = match (eval.rust_ms, eval.oracle_ms) {
            (Some(r), Some(o)) if r > 0.0 => Some(o / r),
            _ => None,
        };
        let done = completed.fetch_add(1, Ordering::Relaxed) + 1;
        if live_oracle && (done.is_multiple_of(20) || done == total_selected || !eval.passed) {
            eprintln!(
                "[parity] {done}/{total_selected} {} ({})",
                c.id,
                if eval.passed { "PASS" } else { "FAIL" }
            );
        }
        let report = CaseReport {
            id: c.id.clone(),
            category: c.category.clone(),
            description: c.description.clone(),
            passed: eval.passed,
            elapsed_us,
            rust_ms: eval.rust_ms,
            oracle_ms: eval.oracle_ms,
            speedup,
            checks_passed: eval.checks_passed,
            checks_total: eval.checks_total,
            detail: eval.detail,
        };
        Ok((report, eval.live_verified, eval.rust_ms, eval.oracle_ms))
    };

    for idx in serial_items {
        let out = eval_one(idx).map_err(Box::<dyn std::error::Error>::from)?;
        outcomes[idx] = Some(out);
    }

    if !parallel_items.is_empty() {
        let queue = Mutex::new(parallel_items.into_iter());
        let results_slot = Mutex::new(outcomes);
        let first_err: Mutex<Option<String>> = Mutex::new(None);
        let eval_ref = &eval_one;
        let queue_ref = &queue;
        let results_ref = &results_slot;
        let err_ref = &first_err;

        std::thread::scope(|s| {
            let n = worker_count.min(total_selected.max(1));
            for _ in 0..n {
                s.spawn(move || loop {
                    if err_ref.lock().map(|g| g.is_some()).unwrap_or(true) {
                        break;
                    }
                    let next_idx = queue_ref.lock().ok().and_then(|mut q| q.next());
                    let Some(idx) = next_idx else {
                        break;
                    };
                    match eval_ref(idx) {
                        Ok(out) => {
                            if let Ok(mut slots) = results_ref.lock() {
                                slots[idx] = Some(out);
                            }
                        }
                        Err(e) => {
                            if let Ok(mut g) = err_ref.lock() {
                                if g.is_none() {
                                    *g = Some(e);
                                }
                            }
                            break;
                        }
                    }
                });
            }
        });

        if let Some(err_msg) = first_err.into_inner().ok().flatten() {
            return Err(err_msg.into());
        }
        outcomes = results_slot
            .into_inner()
            .map_err(|_| "parity worker mutex poisoned")?;
    }

    let mut results = Vec::with_capacity(total_selected);
    let mut passed = 0usize;
    let mut checks_passed = 0usize;
    let mut checks_total = 0usize;
    let mut live_oracle_cases_verified = 0usize;
    let mut total_rust_ms = 0.0f64;
    let mut total_oracle_ms = 0.0f64;

    for slot in outcomes {
        let (case_rep, live_verified, rust_ms, oracle_ms) =
            slot.ok_or("missing fixture outcome after parallel execution")?;
        if case_rep.passed {
            passed += 1;
        }
        if live_verified {
            live_oracle_cases_verified += 1;
        }
        checks_passed += case_rep.checks_passed;
        checks_total += case_rep.checks_total;
        if let (Some(r), Some(o)) = (rust_ms, oracle_ms) {
            if r > 0.0 {
                total_rust_ms += r;
                total_oracle_ms += o;
            }
        }
        results.push(case_rep);
    }

    let total = results.len();
    let pass_rate_pct = if total == 0 {
        100.0
    } else {
        (passed as f64) * 100.0 / (total as f64)
    };
    let overall_speedup = if total_rust_ms > 0.0 && total_oracle_ms > 0.0 {
        Some(total_oracle_ms / total_rust_ms)
    } else {
        None
    };

    let report = ParityReport {
        repo: manifest.repo.clone(),
        upstream: manifest.upstream.clone(),
        oracle_cmd: manifest.oracle_cmd.clone(),
        passed,
        total,
        pass_rate_pct,
        checks_passed,
        checks_total,
        live_oracle_requested: live_oracle,
        live_oracle_status: oracle_status,
        live_oracle_cases_verified,
        total_rust_ms,
        total_oracle_ms,
        overall_speedup,
        cases: results,
    };

    if write_outputs && filter.is_none() {
        fs::write(
            "parity/parity-report.json",
            serde_json::to_string_pretty(&report)?,
        )?;
        fs::write("PARITY.md", render_parity_markdown(&report))?;
    }

    if strict && passed != total {
        for r in &report.cases {
            if !r.passed {
                eprintln!("FAIL [{}]: {}", r.id, r.detail);
            }
        }
        return Err(format!("parity gate failed: {}/{}", passed, total).into());
    }
    Ok(report)
}

fn render_parity_markdown(report: &ParityReport) -> String {
    let mut md = format!(
        "# Parity Scoreboard — {}\n\n\
        Upstream target: `{}`  \n\
        Oracle command: `{}`  \n\
        Live oracle status: {}\n\n\
        **Recorded Corpus Score:** `{}/{}` ({:.1}%) — `{}/{}` individual behavioral assertions passed",
        report.repo,
        report.upstream,
        report.oracle_cmd,
        report.live_oracle_status,
        report.passed,
        report.total,
        report.pass_rate_pct,
        report.checks_passed,
        report.checks_total,
    );

    if let Some(spd) = report.overall_speedup {
        md.push_str(&format!(
            "  \n**Live Upstream Oracle Diff:** `{}` cases verified live — total Rust `{:.1} ms` vs Python `ansible-playbook` `{:.0} ms` (**`{:.1}x` speedup**)",
            report.live_oracle_cases_verified,
            report.total_rust_ms,
            report.total_oracle_ms,
            spd
        ));
    }

    md.push_str(
        "\n\n| Case | Category | Status | Assertions | Rust (ms) | Oracle (ms) | Speedup | Detail |\n\
         |---|---|---|---:|---:|---:|---:|---|\n",
    );

    for c in &report.cases {
        let icon = if c.passed { "PASS" } else { "FAIL" };
        let rust_col = c
            .rust_ms
            .map(|v| format!("{v:.2}"))
            .unwrap_or_else(|| format!("{:.2}", (c.elapsed_us as f64) / 1000.0));
        let oracle_col = c
            .oracle_ms
            .map(|v| format!("{v:.0}"))
            .unwrap_or_else(|| "-".to_string());
        let spd_col = c
            .speedup
            .map(|v| format!("{v:.1}x"))
            .unwrap_or_else(|| "-".to_string());
        md.push_str(&format!(
            "| `{}` | {} | {icon} | {}/{} | {} | {} | {} | {} |\n",
            c.id,
            c.category,
            c.checks_passed,
            c.checks_total,
            rust_col,
            oracle_col,
            spd_col,
            c.detail.replace('|', "\\|")
        ));
    }

    md.push_str(
        "\n## Running with Live Upstream Oracle\n\n\
        To diff `ansible-rs` live against upstream `ansible/ansible` (`ansible-playbook`, `ansible-inventory`, `ansible-vault`):\n\n\
        ```bash\n\
        # Option 1: with local oracle/.venv or host ansible-core installed\n\
        cargo run -p ansible_rs-parity -- verify --strict --live-oracle\n\n\
        # Option 2: with a local Docker image containing ansible-core\n\
        ANSIBLE_ORACLE_IMAGE=cytopia/ansible:latest cargo run -p ansible_rs-parity -- verify --live-oracle\n\
        ```\n",
    );
    md
}

struct EphemeralSshContainer {
    container_name: String,
    port: u16,
    key_path: PathBuf,
    _key_dir: TempDir,
}

static SSH_CONTAINER_SEQ: AtomicU64 = AtomicU64::new(1);

impl EphemeralSshContainer {
    fn start() -> Result<Self, Box<dyn std::error::Error>> {
        let mut last_err: Option<Box<dyn std::error::Error>> = None;
        for _attempt in 0..2 {
            match Self::start_once() {
                Ok(c) => return Ok(c),
                Err(e) => last_err = Some(e),
            }
        }
        Err(last_err.unwrap_or_else(|| "SSH container failed to start".into()))
    }

    fn start_once() -> Result<Self, Box<dyn std::error::Error>> {
        let key_dir = TempDir::new()?;
        let key_path = key_dir.path().join("id_ed25519");
        let kg = Command::new("ssh-keygen")
            .args(["-t", "ed25519", "-N", "", "-q", "-f"])
            .arg(&key_path)
            .output()?;
        if !kg.status.success() {
            return Err(
                format!("ssh-keygen failed: {}", String::from_utf8_lossy(&kg.stderr)).into(),
            );
        }
        let pubkey = fs::read_to_string(key_dir.path().join("id_ed25519.pub"))?
            .trim()
            .to_string();

        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        let seq = SSH_CONTAINER_SEQ.fetch_add(1, Ordering::Relaxed);
        let container_name = format!("ansible-rs-ssh-oracle-{}-{seq}-{ts}", std::process::id());

        let bootstrap = "\
set -e
apk add --no-cache -q openssh-server python3 sudo tar git rsync bzip2 xz unzip
mkdir -p /etc/cron.d /var/spool/cron/crontabs
ssh-keygen -A >/dev/null 2>&1
adduser -D -s /bin/sh deploy
adduser -D -s /bin/sh cron_ssh_rs
adduser -D -s /bin/sh cron_ssh_py
sed -i 's/^deploy:!/deploy:*/' /etc/shadow
echo 'deploy ALL=(ALL) NOPASSWD: ALL' > /etc/sudoers.d/deploy
chmod 0440 /etc/sudoers.d/deploy
mkdir -p /home/deploy/.ssh /root/.ssh
printf '%s\\n' \"$TEST_SSH_PUBKEY\" > /home/deploy/.ssh/authorized_keys
printf '%s\\n' \"$TEST_SSH_PUBKEY\" > /root/.ssh/authorized_keys
chown -R deploy:deploy /home/deploy/.ssh
chmod 700 /home/deploy/.ssh /root/.ssh
chmod 600 /home/deploy/.ssh/authorized_keys /root/.ssh/authorized_keys
sed -i 's/^#*PubkeyAuthentication.*/PubkeyAuthentication yes/' /etc/ssh/sshd_config
sed -i 's/^#*PasswordAuthentication.*/PasswordAuthentication no/' /etc/ssh/sshd_config
sed -i 's/^#*PermitRootLogin.*/PermitRootLogin prohibit-password/' /etc/ssh/sshd_config
exec /usr/sbin/sshd -D -e
";

        let run_out = Command::new("docker")
            .args([
                "run",
                "-d",
                "--name",
                &container_name,
                "-p",
                "127.0.0.1:0:22",
                "-e",
                &format!("TEST_SSH_PUBKEY={pubkey}"),
                "alpine:3.20",
                "sh",
                "-c",
                bootstrap,
            ])
            .output()?;
        if !run_out.status.success() {
            return Err(format!(
                "docker run alpine SSH container failed: {}",
                String::from_utf8_lossy(&run_out.stderr)
            )
            .into());
        }

        let mut guard = Self {
            container_name: container_name.clone(),
            port: 0,
            key_path: key_path.clone(),
            _key_dir: key_dir,
        };

        let port_out = Command::new("docker")
            .args(["port", &container_name, "22/tcp"])
            .output()?;
        if !port_out.status.success() {
            return Err(format!(
                "docker port failed: {}",
                String::from_utf8_lossy(&port_out.stderr)
            )
            .into());
        }
        let port_line = String::from_utf8_lossy(&port_out.stdout);
        let port: u16 = port_line
            .lines()
            .next()
            .and_then(|l| l.trim().rsplit_once(':'))
            .and_then(|(_, p)| p.parse::<u16>().ok())
            .ok_or_else(|| format!("unable to parse docker mapped port from '{port_line}'"))?;

        let mut ready = false;
        for _ in 0..240 {
            let probe = Command::new("ssh")
                .args([
                    "-i",
                    &key_path.display().to_string(),
                    "-p",
                    &port.to_string(),
                    "-o",
                    "StrictHostKeyChecking=no",
                    "-o",
                    "UserKnownHostsFile=/dev/null",
                    "-o",
                    "BatchMode=yes",
                    "-o",
                    "ConnectTimeout=5",
                    "deploy@127.0.0.1",
                    "echo ssh_ready",
                ])
                .output();
            if let Ok(o) = probe {
                if o.status.success() && String::from_utf8_lossy(&o.stdout).contains("ssh_ready") {
                    ready = true;
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(500));
        }

        if !ready {
            let logs = Command::new("docker")
                .args(["logs", &container_name])
                .output()
                .ok()
                .map(|o| {
                    format!(
                        "{}{}",
                        String::from_utf8_lossy(&o.stdout),
                        String::from_utf8_lossy(&o.stderr)
                    )
                })
                .unwrap_or_default();
            return Err(
                format!("SSH container did not become ready in time. Logs:\n{logs}").into(),
            );
        }

        guard.port = port;
        Ok(guard)
    }

    fn snapshot_remote_tree(&self, remote_root: &str) -> Result<Value, Box<dyn std::error::Error>> {
        let py_script = "\
import os, sys, stat, json, base64
root = sys.argv[1]
out = {}
for dirpath, dirnames, filenames in os.walk(root):
    dirnames[:] = sorted(d for d in dirnames if d != '.git' and not d.endswith('.git'))
    filenames.sort()
    for d in dirnames:
        p = os.path.join(dirpath, d)
        rel = os.path.relpath(p, root) + '/'
        st = os.lstat(p)
        if stat.S_ISLNK(st.st_mode):
            out[rel] = {'type': 'symlink', 'target': os.readlink(p).replace(root, '')}
        else:
            out[rel] = {'type': 'dir', 'mode': f'{stat.S_IMODE(st.st_mode):04o}'}
    for f in filenames:
        p = os.path.join(dirpath, f)
        rel = os.path.relpath(p, root)
        st = os.lstat(p)
        if stat.S_ISLNK(st.st_mode):
            out[rel] = {'type': 'symlink', 'target': os.readlink(p).replace(root, '')}
        elif stat.S_ISREG(st.st_mode):
            with open(p, 'rb') as fh:
                b64 = base64.b64encode(fh.read()).decode('ascii')
            out[rel] = {'type': 'file', 'mode': f'{stat.S_IMODE(st.st_mode):04o}', 'content_b64': b64}
print(json.dumps(out, sort_keys=True))
";
        let out = Command::new("docker")
            .args([
                "exec",
                &self.container_name,
                "python3",
                "-c",
                py_script,
                remote_root,
            ])
            .output()?;
        if !out.status.success() {
            return Err(format!(
                "remote snapshot failed for '{remote_root}': {}",
                String::from_utf8_lossy(&out.stderr)
            )
            .into());
        }
        let val: Value = serde_json::from_slice(&out.stdout)?;
        Ok(val)
    }
}

impl Drop for EphemeralSshContainer {
    fn drop(&mut self) {
        let _ = Command::new("docker")
            .args(["rm", "-f", &self.container_name])
            .output();
    }
}

fn eval_live_ssh_fixture(
    spec: &FixtureSpec,
    oracle: Option<&OracleBackend>,
) -> Result<EvalResult, Box<dyn std::error::Error>> {
    let mut c = CheckCounter::new();
    let pb_yaml = spec
        .playbook
        .as_deref()
        .ok_or("live_ssh_container fixture requires playbook")?;
    let mut vault_kr = VaultKeyring::new();
    for (lbl, pw) in &spec.vault_ids {
        vault_kr.add(lbl.clone(), pw.clone());
    }
    if let Some(pw) = &spec.vault_password {
        vault_kr.add("default", pw.clone());
    }
    let kr_opt = if vault_kr.is_empty() {
        None
    } else {
        Some(&vault_kr)
    };
    let inv = parse_inventory_with_keyring(&spec.inventory, kr_opt)?;
    let playbook = parse_playbook_with_keyring(pb_yaml, kr_opt)?;

    // Offline / deterministic CI mode: run full multi-task playbook through MockSshTransport (or local sandbox when git repos are preseeded)!
    if oracle.is_none() {
        let tmp = TempDir::new()?;
        seed_archives(tmp.path(), &spec.preseed_archives)?;
        seed_git_repos(tmp.path(), &spec.preseed_git_repos)?;
        for (rel, content) in &spec.inline_files {
            let p = tmp.path().join(rel.trim_start_matches('/'));
            if let Some(parent) = p.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(&p, content)?;
        }
        if !spec.preseed_git_repos.is_empty() || pb_yaml.contains("validate:") {
            let mut extra_vars = spec.options.extra_vars.clone();
            extra_vars.insert(
                "ssh_root".to_string(),
                Value::String("/srv/app".to_string()),
            );
            extra_vars.insert(
                "ssh_repos".to_string(),
                Value::String(tmp.path().join("repos").display().to_string()),
            );
            extra_vars.insert(
                "local_base".to_string(),
                Value::String(tmp.path().display().to_string()),
            );
            extra_vars.insert(
                "sync_pull_dir".to_string(),
                Value::String(tmp.path().join("sync_pulled").display().to_string()),
            );
            let opts = RunOptions {
                target_root: Some(tmp.path().to_path_buf()),
                base_dir: Some(tmp.path().to_path_buf()),
                allow_commands: true,
                connection: "local".to_string(),
                extra_vars,
                vault_password: spec.vault_password.clone(),
                vault_keyring: vault_kr.clone(),
                inline_files: spec.inline_files.clone(),
                ..Default::default()
            };
            let t0 = Instant::now();
            let report1 = run_playbook(&inv, &playbook, &opts)?;
            let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
            c.check(report1.succeeded(), || {
                format!("offline git-ssh run 1 failed: {report1:?}")
            });
            verify_playbook_report(&report1, spec, &mut c);
            let report2 = run_playbook(&inv, &playbook, &opts)?;
            c.check(report2.succeeded() && report2.total_changed() == 0, || {
                format!(
                    "offline git-ssh run 2 not idempotent: changed={}",
                    report2.total_changed()
                )
            });
            let detail = if c.failures.is_empty() {
                format!(
                    "{}/{} checks (offline local git fallback, {} tasks, idempotent (run2=0))",
                    c.passed,
                    c.total,
                    report1.tasks.len()
                )
            } else {
                format!(
                    "{}/{} checks — {}",
                    c.passed,
                    c.total,
                    c.failures.join("; ")
                )
            };
            return Ok(EvalResult {
                passed: c.failures.is_empty(),
                checks_passed: c.passed,
                checks_total: c.total,
                rust_ms: Some(elapsed_ms),
                oracle_ms: None,
                live_verified: false,
                detail,
            });
        }
        let mock = Arc::new(MockSshTransport::new());
        let mut extra_vars = spec.options.extra_vars.clone();
        extra_vars.insert(
            "ssh_root".to_string(),
            Value::String("/srv/app".to_string()),
        );
        extra_vars.insert(
            "fetch_dest".to_string(),
            Value::String("/fetched/app.conf".to_string()),
        );
        extra_vars.insert(
            "fetch_dir".to_string(),
            Value::String("/fetched_tree".to_string()),
        );
        extra_vars.insert(
            "local_base".to_string(),
            Value::String(tmp.path().display().to_string()),
        );
        extra_vars.insert(
            "sync_pull_dir".to_string(),
            Value::String(tmp.path().join("sync_pulled").display().to_string()),
        );
        extra_vars.insert("cron_user".to_string(), Value::String("deploy".to_string()));

        let opts = RunOptions {
            target_root: Some(tmp.path().to_path_buf()),
            base_dir: Some(tmp.path().to_path_buf()),
            allow_commands: true,
            connection: "ssh".to_string(),
            extra_vars,
            vault_password: spec.vault_password.clone(),
            vault_keyring: vault_kr.clone(),
            inline_files: spec.inline_files.clone(),
            mock_ssh: Some(Arc::clone(&mock)),
            ..Default::default()
        };

        let t0 = Instant::now();
        let report1 = run_playbook(&inv, &playbook, &opts)?;
        let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;

        c.check(report1.succeeded(), || {
            format!("mock-ssh run 1 failed: {report1:?}")
        });
        verify_playbook_report(&report1, spec, &mut c);
        verify_sandbox_files(tmp.path(), &spec.expected_files, &mut c)?;

        let recorded = mock.recorded();
        c.check(!recorded.is_empty(), || {
            "mock-ssh recorded 0 SSH commands".to_string()
        });
        c.check(
            !spec
                .playbook
                .as_deref()
                .unwrap_or("")
                .contains("become: true")
                || recorded.iter().any(|cmd| cmd.contains("sudo -n")),
            || "mock-ssh never emitted sudo -n for become: true task".to_string(),
        );

        let files = mock.file_contents();
        let expected_remote: Vec<&str> = if spec.expected_mock_ssh_files.is_empty() {
            vec![
                "/srv/app/app.conf",
                "/srv/app/static.env",
                "/srv/app/lines.env",
                "/srv/app/block.env",
            ]
        } else {
            spec.expected_mock_ssh_files
                .iter()
                .map(String::as_str)
                .collect()
        };
        for fpath in expected_remote {
            c.check(files.contains_key(&PathBuf::from(fpath)), || {
                format!("mock-ssh missing expected file '{fpath}'")
            });
        }

        // Run 2 idempotency over MockSshTransport: MUST have changed == 0!
        let report2 = run_playbook(&inv, &playbook, &opts)?;
        c.check(report2.succeeded(), || {
            "mock-ssh idempotency run 2 failed".to_string()
        });
        c.check(report2.total_changed() == 0, || {
            format!(
                "mock-ssh idempotency violation: run 2 changed={} (expected 0)",
                report2.total_changed()
            )
        });

        let detail = if c.failures.is_empty() {
            format!(
                "{}/{} checks (mock-ssh transport, {} tasks, {} remote cmds, idempotent (run2=0))",
                c.passed,
                c.total,
                report1.tasks.len(),
                recorded.len()
            )
        } else {
            format!(
                "{}/{} checks — {}",
                c.passed,
                c.total,
                c.failures.join("; ")
            )
        };
        return Ok(EvalResult {
            passed: c.failures.is_empty(),
            checks_passed: c.passed,
            checks_total: c.total,
            rust_ms: Some(elapsed_ms),
            oracle_ms: None,
            live_verified: false,
            detail,
        });
    }

    // Live Docker OpenSSH container parity proof: BOTH ansible-rs AND real ansible-playbook over SSH!
    let Some(OracleBackend::HostBinaries { playbook_bin, .. }) = oracle else {
        return Err("live SSH parity test requires host ansible-playbook binary".into());
    };

    let container = EphemeralSshContainer::start()?;
    if !spec.preseed_git_repos.is_empty() {
        let host_repos = TempDir::new()?;
        seed_git_repos(host_repos.path(), &spec.preseed_git_repos)?;
        let cp_out = Command::new("docker")
            .args([
                "cp",
                &format!("{}/repos", host_repos.path().display()),
                &format!("{}:/tmp/ssh_repos", container.container_name),
            ])
            .output()?;
        if !cp_out.status.success() {
            return Err(format!(
                "docker cp ssh_repos failed: {}",
                String::from_utf8_lossy(&cp_out.stderr)
            )
            .into());
        }
        let _ = Command::new("docker")
            .args([
                "exec",
                &container.container_name,
                "chown",
                "-R",
                "deploy:deploy",
                "/tmp/ssh_repos",
            ])
            .output();
    }
    let ssh_common_args = "-o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null";
    let live_inv_text = format!(
        "[targets]\nsshnode ansible_host=127.0.0.1 ansible_port={} ansible_user=deploy ansible_ssh_private_key_file={} ansible_ssh_common_args=\"{}\"\n",
        container.port,
        container.key_path.display(),
        ssh_common_args
    );
    let live_inv = parse_ini_inventory_full(&live_inv_text)?;

    // 1. Run real `ansible-rs` over live ControlMaster SSH against `/tmp/ssh_rs`
    let rs_local = TempDir::new()?;
    seed_archives(rs_local.path(), &spec.preseed_archives)?;
    for (rel, content) in &spec.inline_files {
        let p = rs_local.path().join(rel.trim_start_matches('/'));
        if let Some(parent) = p.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&p, content)?;
    }
    let rs_fetch_dest = rs_local.path().join("fetched_app.conf");
    let rs_fetch_dir = rs_local.path().join("fetched_tree");
    let rs_sync_pull_dir = rs_local.path().join("sync_pulled");
    let mut rs_extra = spec.options.extra_vars.clone();
    rs_extra.insert(
        "ssh_root".to_string(),
        Value::String("/tmp/ssh_rs".to_string()),
    );
    rs_extra.insert(
        "ssh_repos".to_string(),
        Value::String("/tmp/ssh_repos".to_string()),
    );
    rs_extra.insert(
        "fetch_dest".to_string(),
        Value::String(rs_fetch_dest.display().to_string()),
    );
    rs_extra.insert(
        "fetch_dir".to_string(),
        Value::String(rs_fetch_dir.display().to_string()),
    );
    rs_extra.insert(
        "local_base".to_string(),
        Value::String(rs_local.path().display().to_string()),
    );
    rs_extra.insert(
        "sync_pull_dir".to_string(),
        Value::String(rs_sync_pull_dir.display().to_string()),
    );
    rs_extra.insert(
        "cron_user".to_string(),
        Value::String("cron_ssh_rs".to_string()),
    );

    let rs_opts = RunOptions {
        target_root: None,
        base_dir: Some(rs_local.path().to_path_buf()),
        allow_commands: true,
        connection: "ssh".to_string(),
        extra_vars: rs_extra,
        vault_password: spec.vault_password.clone(),
        vault_keyring: vault_kr.clone(),
        inline_files: spec.inline_files.clone(),
        ..Default::default()
    };

    let t_rs = Instant::now();
    let rs_rep1 = run_playbook(&live_inv, &playbook, &rs_opts)?;
    let rs_ms = t_rs.elapsed().as_secs_f64() * 1000.0;
    c.check(rs_rep1.succeeded(), || {
        format!("live SSH ansible-rs run 1 failed: {rs_rep1:?}")
    });
    verify_playbook_report(&rs_rep1, spec, &mut c);

    // Run 2 idempotency on live SSH container for ansible-rs!
    let rs_rep2 = run_playbook(&live_inv, &playbook, &rs_opts)?;
    c.check(rs_rep2.succeeded(), || {
        format!("live SSH ansible-rs run 2 failed: {rs_rep2:?}")
    });
    c.check(rs_rep2.total_changed() == 0, || {
        format!(
            "live SSH ansible-rs idempotency violation: run 2 changed={}",
            rs_rep2.total_changed()
        )
    });

    // 2. Run real upstream `ansible-playbook` over live SSH against `/tmp/ssh_py`
    let py_work = TempDir::new()?;
    seed_archives(py_work.path(), &spec.preseed_archives)?;
    let py_inv_path = py_work.path().join("inv.ini");
    let py_pb_path = py_work.path().join("playbook.yml");
    let py_fetch_dest = py_work.path().join("fetched_app.conf");
    let py_fetch_dir = py_work.path().join("fetched_tree");
    let py_sync_pull_dir = py_work.path().join("sync_pulled");
    fs::write(&py_inv_path, &live_inv_text)?;
    fs::write(&py_pb_path, pb_yaml)?;
    for (rel, content) in &spec.inline_files {
        let p = py_work.path().join(rel.trim_start_matches('/'));
        if let Some(parent) = p.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&p, content)?;
    }

    let mut py_extra = spec.options.extra_vars.clone();
    py_extra.insert(
        "ssh_root".to_string(),
        Value::String("/tmp/ssh_py".to_string()),
    );
    py_extra.insert(
        "ssh_repos".to_string(),
        Value::String("/tmp/ssh_repos".to_string()),
    );
    py_extra.insert(
        "fetch_dest".to_string(),
        Value::String(py_fetch_dest.display().to_string()),
    );
    py_extra.insert(
        "fetch_dir".to_string(),
        Value::String(py_fetch_dir.display().to_string()),
    );
    py_extra.insert(
        "local_base".to_string(),
        Value::String(py_work.path().display().to_string()),
    );
    py_extra.insert(
        "sync_pull_dir".to_string(),
        Value::String(py_sync_pull_dir.display().to_string()),
    );
    py_extra.insert(
        "cron_user".to_string(),
        Value::String("cron_ssh_py".to_string()),
    );
    let py_extra_path = py_work.path().join("extra.json");
    fs::write(&py_extra_path, serde_json::to_string(&py_extra)?)?;

    let ssh_collections_dir = PathBuf::from("oracle/.venv/collections");
    let ssh_collections_opt = if ssh_collections_dir.is_dir() {
        ssh_collections_dir.canonicalize().ok()
    } else {
        None
    };
    let build_py_ssh = || -> Command {
        let mut cmd = Command::new(playbook_bin);
        cmd.arg("-i")
            .arg(&py_inv_path)
            .arg(&py_pb_path)
            .arg("-e")
            .arg(format!("@{}", py_extra_path.display()))
            .current_dir(py_work.path())
            .env("ANSIBLE_HOST_KEY_CHECKING", "False")
            .env("ANSIBLE_PYTHON_INTERPRETER", "auto_silent")
            .env("ANSIBLE_NOCOLOR", "True")
            .env("ANSIBLE_FORCE_COLOR", "False")
            .env("ANSIBLE_DEPRECATION_WARNINGS", "False");
        if let Some(ref cdir) = ssh_collections_opt {
            cmd.env("ANSIBLE_COLLECTIONS_PATH", cdir);
        }
        cmd
    };

    let t_py = Instant::now();
    let py_out1 = build_py_ssh().output()?;
    let py_ms = t_py.elapsed().as_secs_f64() * 1000.0;
    let py_stdout1 = String::from_utf8_lossy(&py_out1.stdout);
    let py_stderr1 = String::from_utf8_lossy(&py_out1.stderr);
    c.check(py_out1.status.success(), || {
        format!("live SSH ansible-playbook run 1 failed:\n{py_stdout1}\n{py_stderr1}")
    });

    let py_recap1 = parse_ansible_recap(&py_stdout1);
    if let (Some(rs_r), Some(py_r)) = (rs_rep1.recap.get("sshnode"), py_recap1.get("sshnode")) {
        c.check(
            rs_r.changed == py_r.changed && rs_r.failed == py_r.failed,
            || format!("live SSH recap mismatch: oracle={py_r:?}, rs={rs_r:?}"),
        );
    } else {
        c.check(false, || {
            format!("live SSH recap missing sshnode: oracle={py_recap1:?}")
        });
    }

    // Run 2 idempotency on live SSH container for upstream ansible-playbook!
    let py_out2 = build_py_ssh().output()?;
    let py_stdout2 = String::from_utf8_lossy(&py_out2.stdout);
    c.check(py_out2.status.success(), || {
        format!("live SSH ansible-playbook run 2 failed:\n{py_stdout2}")
    });
    let py_recap2 = parse_ansible_recap(&py_stdout2);
    let py_ch2: usize = py_recap2.values().map(|r| r.changed).sum();
    c.check(py_ch2 == 0, || {
        format!("live SSH ansible-playbook run 2 changed={py_ch2} (expected 0)")
    });

    // 3. Compare exact remote container filesystem trees (`/tmp/ssh_rs` vs `/tmp/ssh_py`)
    let rs_remote_snap = container.snapshot_remote_tree("/tmp/ssh_rs")?;
    let py_remote_snap = container.snapshot_remote_tree("/tmp/ssh_py")?;
    c.check(rs_remote_snap == py_remote_snap, || {
        format!(
            "live SSH remote filesystem tree mismatch!\noracle={py_remote_snap}\nrust={rs_remote_snap}"
        )
    });

    // 4. Compare fetched local files pulled over SSH (when playbook uses `fetch_dest` or `fetch_dir`)!
    if pb_yaml.contains("fetch_dest") {
        let rs_fetched = fs::read_to_string(&rs_fetch_dest).unwrap_or_default();
        let py_fetched = fs::read_to_string(&py_fetch_dest).unwrap_or_default();
        c.check(!rs_fetched.is_empty() && rs_fetched == py_fetched, || {
            format!("live SSH fetched file mismatch: oracle={py_fetched:?}, rs={rs_fetched:?}")
        });
    }
    if pb_yaml.contains("fetch_dir") {
        let normalize_fetch_tree = |root: &Path, tag: &str| -> BTreeMap<String, Vec<u8>> {
            let mut out = BTreeMap::new();
            let mut stack = vec![root.to_path_buf()];
            while let Some(d) = stack.pop() {
                if let Ok(rd) = fs::read_dir(&d) {
                    for ent in rd.flatten() {
                        let p = ent.path();
                        if p.is_dir() {
                            stack.push(p);
                        } else if p.is_file() {
                            if let (Ok(rel), Ok(bytes)) = (p.strip_prefix(root), fs::read(&p)) {
                                let key = rel
                                    .to_string_lossy()
                                    .replace(&format!("/{tag}/"), "/SSH_ROOT/");
                                out.insert(key, bytes);
                            }
                        }
                    }
                }
            }
            out
        };
        let rs_tree = normalize_fetch_tree(&rs_fetch_dir, "ssh_rs");
        let py_tree = normalize_fetch_tree(&py_fetch_dir, "ssh_py");
        c.check(!rs_tree.is_empty() && rs_tree == py_tree, || {
            format!(
                "live SSH fetch_dir (flat=false) tree mismatch: oracle={:?}, rs={:?}",
                py_tree.keys().collect::<Vec<_>>(),
                rs_tree.keys().collect::<Vec<_>>()
            )
        });
    }
    if pb_yaml.contains("sync_pull_dir") {
        let rs_pull = snapshot_tree_with_modes(&rs_sync_pull_dir, &rs_sync_pull_dir)?;
        let py_pull = snapshot_tree_with_modes(&py_sync_pull_dir, &py_sync_pull_dir)?;
        c.check(!rs_pull.is_empty() && rs_pull == py_pull, || {
            format!(
                "live SSH sync_pull_dir tree mismatch!\noracle={:?}\nrust={:?}\ndiff={}",
                py_pull.keys().collect::<Vec<_>>(),
                rs_pull.keys().collect::<Vec<_>>(),
                describe_tree_diff(&py_pull, &rs_pull)
            )
        });
    }

    let detail = if c.failures.is_empty() {
        format!(
            "{}/{} checks (LIVE Docker OpenSSH parity, {} tasks, idempotent (run2=0), live-oracle {:.1}x ({:.1}ms vs {:.0}ms))",
            c.passed,
            c.total,
            rs_rep1.tasks.len(),
            py_ms / rs_ms.max(0.1),
            rs_ms,
            py_ms
        )
    } else {
        format!(
            "{}/{} checks — {}",
            c.passed,
            c.total,
            c.failures.join("; ")
        )
    };

    Ok(EvalResult {
        passed: c.failures.is_empty(),
        checks_passed: c.passed,
        checks_total: c.total,
        rust_ms: Some(rs_ms),
        oracle_ms: Some(py_ms),
        live_verified: true,
        detail,
    })
}

fn run_bench() -> Result<(), Box<dyn std::error::Error>> {
    let iterations = 10usize;
    let t0 = Instant::now();
    let mut total_cases = 0usize;
    for _ in 0..iterations {
        let rep = run_verify(true, false, false, None, Some(1))?;
        total_cases = rep.total;
    }
    let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
    println!(
        "{iterations} full parity iterations ({total_cases} fixtures/iter = {} fixture runs) completed in {:.2} ms ({:.2} ms/iter)",
        iterations * total_cases,
        elapsed_ms,
        elapsed_ms / (iterations as f64)
    );

    // Head-to-head fleet benchmarks (Rust release binary vs Python ansible-playbook)
    let bench_cases = [
        (
            "500 hosts x 50 tasks = 25,000 task-host evals",
            BenchmarkScaleSpec {
                hosts: 500,
                tasks: 50,
                mode: None,
            },
        ),
        (
            "1,000 hosts x 10 template tasks = 10,000 Jinja2 fleet evals",
            BenchmarkScaleSpec {
                hosts: 1000,
                tasks: 10,
                mode: Some("template_fleet".to_string()),
            },
        ),
    ];

    if let Some(rs_bin) = find_ansible_rs_binary() {
        let oracle = OracleBackend::detect();
        for (label, scale) in bench_cases {
            let (inv_s, pb_s) = generate_scale_fixture(&scale);
            let tmp = TempDir::new()?;
            let inv_p = tmp.path().join("fleet.ini");
            let pb_p = tmp.path().join("plan.yml");
            fs::write(&inv_p, &inv_s)?;
            fs::write(&pb_p, &pb_s)?;

            let t_rs = Instant::now();
            let rs_out = Command::new(&rs_bin)
                .args(["playbook", "-i"])
                .arg(&inv_p)
                .arg(&pb_p)
                .args(["--connection", "local", "--forks", "32", "--json"])
                .output()?;
            let rs_ms = t_rs.elapsed().as_secs_f64() * 1000.0;
            if rs_out.status.success() {
                println!("Fleet benchmark ({label}): ansible-rs = {:.2} ms", rs_ms);
                if let OracleBackend::HostBinaries {
                    ref playbook_bin, ..
                } = oracle
                {
                    let t_py = Instant::now();
                    let py_out = Command::new(playbook_bin)
                        .args(["-i"])
                        .arg(&inv_p)
                        .arg("-c")
                        .arg("local")
                        .arg("-f")
                        .arg("32")
                        .arg(&pb_p)
                        .env("ANSIBLE_LOCALHOST_WARNING", "False")
                        .env("ANSIBLE_PYTHON_INTERPRETER", "auto_silent")
                        .env("ANSIBLE_NOCOLOR", "True")
                        .output()?;
                    let py_ms = t_py.elapsed().as_secs_f64() * 1000.0;
                    if py_out.status.success() {
                        println!(
                            "Fleet benchmark ({label}): ansible-playbook (Python) = {:.2} ms  -->  {:.1}x speedup!",
                            py_ms,
                            py_ms / rs_ms
                        );
                    }
                }
            }
        }
    }

    // Head-to-head Live Docker OpenSSH ControlMaster benchmark (multiplexing OFF vs ON)
    if let Ok(container) = EphemeralSshContainer::start() {
        let mut vars = BTreeMap::new();
        vars.insert(
            "ansible_host".to_string(),
            Value::String("127.0.0.1".to_string()),
        );
        vars.insert(
            "ansible_port".to_string(),
            Value::Number(container.port.into()),
        );
        vars.insert(
            "ansible_user".to_string(),
            Value::String("deploy".to_string()),
        );
        vars.insert(
            "ansible_ssh_private_key_file".to_string(),
            Value::String(container.key_path.display().to_string()),
        );
        vars.insert(
            "ansible_ssh_common_args".to_string(),
            Value::String(
                "-o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null".to_string(),
            ),
        );

        let cmd_count = 20usize;
        let no_mux_dir = TempDir::new()?;
        let no_mux_cfg = SshConfig::from_host_vars("sshnode", &vars, no_mux_dir.path())
            .with_control_master(false);
        let no_mux = SshTransport::new(no_mux_cfg);
        let t_off = Instant::now();
        for i in 0..cmd_count {
            let _ = no_mux.exec_command(&format!("echo step-{i}"), None, false, None)?;
        }
        let off_ms = t_off.elapsed().as_secs_f64() * 1000.0;

        let mux = SshTransport::for_host("sshnode", &vars);
        let t_on = Instant::now();
        for i in 0..cmd_count {
            let _ = mux.exec_command(&format!("echo step-{i}"), None, false, None)?;
        }
        let on_ms = t_on.elapsed().as_secs_f64() * 1000.0;
        let reuses = mux.mux_reuses();
        let master_alive = mux.is_master_running();
        let sock_path = mux.config.control_path.clone();
        drop(mux);
        let cleaned = !sock_path.exists();
        println!(
            "Live Docker OpenSSH ControlMaster benchmark ({cmd_count} sequential SSH cmds): OFF = {:.2} ms vs ON = {:.2} ms ({:.2}x speedup, mux_reuses={reuses}/{}, master_alive_before_drop={master_alive}, clean_drop_exit={cleaned})",
            off_ms,
            on_ms,
            off_ms / on_ms.max(0.1),
            cmd_count - 1
        );
    }

    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cli = Cli::parse();
    match cli.command {
        CommandArg::Verify {
            strict,
            live_oracle,
            filter,
            jobs,
        } => {
            let report = run_verify(strict, live_oracle, true, filter.as_deref(), jobs)?;
            println!(
                "Parity: {}/{} cases ({:.1}%), {}/{} assertions{}",
                report.passed,
                report.total,
                report.pass_rate_pct,
                report.checks_passed,
                report.checks_total,
                report
                    .overall_speedup
                    .map(|s| format!(
                        ", live-oracle {live} cases: Rust {:.1}ms vs Python {:.0}ms ({s:.1}x speedup)",
                        report.total_rust_ms,
                        report.total_oracle_ms,
                        live = report.live_oracle_cases_verified
                    ))
                    .unwrap_or_default()
            );
            Ok(())
        }
        CommandArg::Bench => run_bench(),
    }
}
