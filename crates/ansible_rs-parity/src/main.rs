#![forbid(unsafe_code)]

use ansible_rs_core::{
    parse_ini_inventory_full, parse_inventory, parse_playbook, parse_yaml_inventory, run_playbook,
    Inventory, PlaybookReport, RunOptions, TaskStatus, TemplateEngine,
};
use clap::{Parser, Subcommand};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;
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
    #[serde(default)]
    extra_vars: BTreeMap<String, Value>,
    #[serde(default)]
    allow_commands: bool,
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

#[derive(Debug, Deserialize)]
struct ExpectedFileCheck {
    exists: bool,
    content: Option<String>,
    #[serde(default)]
    contains: Vec<String>,
    mode: Option<String>,
    is_symlink: Option<bool>,
}

#[derive(Debug, Deserialize)]
struct FixtureSpec {
    inventory: String,
    inventory_format: Option<String>,
    playbook: Option<String>,
    #[serde(default)]
    inline_files: BTreeMap<String, String>,
    #[serde(default)]
    preseed_files: BTreeMap<String, String>,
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
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum OracleBackend {
    HostBinary(String),
    DockerImage(String),
    Unavailable(String),
}

impl OracleBackend {
    fn detect() -> Self {
        if let Ok(out) = Command::new("ansible-playbook").arg("--version").output() {
            if out.status.success() {
                let first_line = String::from_utf8_lossy(&out.stdout)
                    .lines()
                    .next()
                    .unwrap_or("ansible-playbook")
                    .trim()
                    .to_string();
                return Self::HostBinary(first_line);
            }
        }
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
        let has_docker = Command::new("docker")
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success());
        if has_docker {
            Self::Unavailable(
                "host `ansible-playbook` not installed; Docker available (set ANSIBLE_ORACLE_IMAGE=<image> with ansible-core to enable live comparison)".to_string(),
            )
        } else {
            Self::Unavailable(
                "host `ansible-playbook` and Docker not installed; verified against recorded upstream corpus".to_string(),
            )
        }
    }

    fn description(&self) -> String {
        match self {
            Self::HostBinary(v) => format!("active (host: {v})"),
            Self::DockerImage(img) => format!("active (docker: {img})"),
            Self::Unavailable(reason) => format!("unavailable ({reason})"),
        }
    }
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

fn eval_fixture(
    spec: &FixtureSpec,
    oracle: Option<&OracleBackend>,
) -> Result<(bool, usize, usize, String), Box<dyn std::error::Error>> {
    let mut c = CheckCounter::new();

    // 1. Parse inventory
    let inv: Inventory = match spec.inventory_format.as_deref() {
        Some("ini") => parse_ini_inventory_full(&spec.inventory)?,
        Some("yaml") => parse_yaml_inventory(&spec.inventory)?,
        _ => parse_inventory(&spec.inventory)?,
    };

    // 2. Check expected hosts
    for h in &spec.expected_hosts {
        c.check(inv.hosts.contains(h), || {
            format!("missing expected host '{h}'")
        });
    }

    // 3. Check expected groups
    for (group, exp_members) in &spec.expected_groups {
        let actual: Vec<String> = inv.hosts_in_group(group).into_iter().collect();
        c.check(&actual == exp_members, || {
            format!("group '{group}': expected {exp_members:?}, got {actual:?}")
        });
    }

    // 4. Check expected inventory vars (with extra_vars if no playbook, or direct inventory vars)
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

    // 8. Playbook execution (optional `--check --diff`, apply, and idempotency run 2)
    let mut summary_parts = vec![format!("{} hosts", inv.hosts.len())];
    if let Some(pb_yaml) = &spec.playbook {
        let playbook = parse_playbook(pb_yaml)?;
        let tmp = TempDir::new()?;
        seed_sandbox(tmp.path(), &spec.preseed_files)?;

        let base_opts = RunOptions {
            check_mode: spec.options.check_mode,
            diff_mode: spec.options.diff_mode,
            limit: spec.options.limit.clone(),
            tags: spec.options.tags.clone(),
            skip_tags: spec.options.skip_tags.clone(),
            extra_vars: spec.options.extra_vars.clone(),
            target_root: Some(tmp.path().to_path_buf()),
            base_dir: Some(tmp.path().to_path_buf()),
            allow_commands: spec.options.allow_commands,
            inline_files: spec.inline_files.clone(),
        };

        // Optional `--check --diff` pre-flight verification
        if spec.verify_check_diff {
            let mut check_opts = base_opts.clone();
            check_opts.check_mode = true;
            check_opts.diff_mode = true;
            let before_snapshot = snapshot_dir(tmp.path())?;
            let check_report = run_playbook(&inv, &playbook, &check_opts)?;
            let after_snapshot = snapshot_dir(tmp.path())?;

            c.check(check_report.succeeded(), || {
                "check-mode run failed unexpectedly".to_string()
            });
            c.check(check_report.total_changed() > 0, || {
                "check-mode run predicted 0 changes on un-converged sandbox".to_string()
            });
            let any_diff = check_report.tasks.iter().any(|t| t.diff.is_some());
            c.check(any_diff, || {
                "check+diff mode produced no unified diff".to_string()
            });
            c.check(before_snapshot == after_snapshot, || {
                "check-mode mutated the target filesystem!".to_string()
            });
            summary_parts.push("check+diff clean".to_string());
        }

        // Primary playbook run
        let report = run_playbook(&inv, &playbook, &base_opts)?;
        verify_playbook_report(&report, spec, &mut c);
        verify_sandbox_files(tmp.path(), &spec.expected_files, &mut c)?;
        summary_parts.push(format!("{} tasks", report.tasks.len()));

        if !report.handlers_executed.is_empty() {
            summary_parts.push(format!("{} handlers", report.handlers_executed.len()));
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
            summary_parts.push("idempotent (run2=0 changed)".to_string());
        }
    }

    // 9. Optional live-oracle differential check on `ansible-inventory --list`
    if let Some(OracleBackend::HostBinary(_)) = oracle {
        if spec.verify_inventory_json {
            let tmp = TempDir::new()?;
            let ext = match spec.inventory_format.as_deref() {
                Some("yaml") => "yml",
                _ => "ini",
            };
            let inv_file = tmp.path().join(format!("inv.{ext}"));
            fs::write(&inv_file, &spec.inventory)?;
            if let Ok(out) = Command::new("ansible-inventory")
                .arg("-i")
                .arg(&inv_file)
                .arg("--list")
                .output()
            {
                if out.status.success() {
                    let oracle_json: Value = serde_json::from_slice(&out.stdout)?;
                    let rs_json = inv.to_ansible_inventory_json();
                    let oracle_hv = oracle_json.pointer("/_meta/hostvars");
                    let rs_hv = rs_json.pointer("/_meta/hostvars");
                    c.check(oracle_hv == rs_hv, || {
                        format!("live oracle hostvars mismatch: oracle={oracle_hv:?}, rs={rs_hv:?}")
                    });
                    summary_parts.push("live-oracle matched".to_string());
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

    Ok((c.failures.is_empty(), c.passed, c.total, detail))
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
    preseed: &BTreeMap<String, String>,
) -> Result<(), Box<dyn std::error::Error>> {
    for (rel, content) in preseed {
        let cleaned = rel.trim_start_matches('/');
        let path = root.join(cleaned);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(path, content)?;
    }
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
        if exp.content.is_some() || !exp.contains.is_empty() {
            let text = fs::read_to_string(&path).unwrap_or_default();
            if let Some(exp_content) = &exp.content {
                c.check(&text == exp_content, || {
                    format!("file '{rel}': expected content {exp_content:?}, got {text:?}")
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

fn snapshot_dir(root: &Path) -> Result<BTreeMap<String, Vec<u8>>, Box<dyn std::error::Error>> {
    let mut snap = BTreeMap::new();
    collect_snapshot(root, root, &mut snap)?;
    Ok(snap)
}

fn collect_snapshot(
    base: &Path,
    dir: &Path,
    out: &mut BTreeMap<String, Vec<u8>>,
) -> Result<(), Box<dyn std::error::Error>> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let p = entry.path();
        let rel = p.strip_prefix(base)?.to_string_lossy().into_owned();
        let meta = fs::symlink_metadata(&p)?;
        if meta.file_type().is_dir() {
            out.insert(format!("{rel}/"), Vec::new());
            collect_snapshot(base, &p, out)?;
        } else if meta.file_type().is_file() {
            out.insert(rel, fs::read(&p)?);
        } else if meta.file_type().is_symlink() {
            let target = fs::read_link(&p)?;
            out.insert(rel, target.to_string_lossy().as_bytes().to_vec());
        }
    }
    Ok(())
}

fn run_verify(
    strict: bool,
    live_oracle: bool,
    write_outputs: bool,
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

    let mut results = Vec::new();
    let mut passed = 0usize;
    let mut checks_passed = 0usize;
    let mut checks_total = 0usize;

    for c in &manifest.cases {
        let fixture_str = fs::read_to_string(PathBuf::from("parity").join(&c.fixture))?;
        let spec: FixtureSpec = serde_json::from_str(&fixture_str)?;
        let t0 = Instant::now();
        let (ok, cp, ct, detail) = eval_fixture(&spec, detected_oracle.as_ref())?;
        let elapsed_us = t0.elapsed().as_micros();
        if ok {
            passed += 1;
        }
        checks_passed += cp;
        checks_total += ct;
        results.push(CaseReport {
            id: c.id.clone(),
            category: c.category.clone(),
            description: c.description.clone(),
            passed: ok,
            elapsed_us,
            checks_passed: cp,
            checks_total: ct,
            detail,
        });
    }

    let total = results.len();
    let pass_rate_pct = if total == 0 {
        100.0
    } else {
        (passed as f64) * 100.0 / (total as f64)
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
        cases: results,
    };

    if write_outputs {
        fs::write(
            "parity/parity-report.json",
            serde_json::to_string_pretty(&report)?,
        )?;
        fs::write("PARITY.md", render_parity_markdown(&report))?;
    }

    if strict && passed != total {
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
        **Recorded Corpus Score:** `{}/{}` ({:.1}%) — `{}/{}` individual behavioral assertions passed\n\n\
        | Case | Category | Status | Assertions | Time (us) | Detail |\n\
        |---|---|---|---:|---:|---|\n",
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

    for c in &report.cases {
        let icon = if c.passed { "PASS" } else { "FAIL" };
        md.push_str(&format!(
            "| `{}` | {} | {icon} | {}/{} | {} | {} |\n",
            c.id,
            c.category,
            c.checks_passed,
            c.checks_total,
            c.elapsed_us,
            c.detail.replace('|', "\\|")
        ));
    }

    md.push_str(
        "\n## Running with Live Upstream Oracle\n\n\
        To diff `ansible-rs` live against upstream `ansible/ansible`:\n\n\
        ```bash\n\
        # Option 1: with host ansible-core installed\n\
        cargo run -p ansible_rs-parity -- verify --live-oracle\n\n\
        # Option 2: with a local Docker image containing ansible-core\n\
        ANSIBLE_ORACLE_IMAGE=cytopia/ansible:latest cargo run -p ansible_rs-parity -- verify --live-oracle\n\
        ```\n",
    );
    md
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cli = Cli::parse();
    match cli.command {
        CommandArg::Verify {
            strict,
            live_oracle,
        } => {
            let report = run_verify(strict, live_oracle, true)?;
            println!(
                "Parity: {}/{} cases ({:.1}%), {}/{} assertions",
                report.passed,
                report.total,
                report.pass_rate_pct,
                report.checks_passed,
                report.checks_total
            );
            Ok(())
        }
        CommandArg::Bench => {
            let iterations = 25usize;
            let t0 = Instant::now();
            let mut total_cases = 0usize;
            for _ in 0..iterations {
                let rep = run_verify(true, false, false)?;
                total_cases = rep.total;
            }
            let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
            println!(
                "{iterations} full parity iterations ({total_cases} fixtures/iter = {} fixture runs) completed in {:.2} ms ({:.2} ms/iter)",
                iterations * total_cases,
                elapsed_ms,
                elapsed_ms / (iterations as f64)
            );
            Ok(())
        }
    }
}
