use crate::error::AnsibleError;
use crate::playbook::normalize_module_name;
use serde::{Deserialize, Serialize};
use serde_yaml::Value as YamlValue;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

/// Severity level of a static playbook lint finding.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
pub enum LintSeverity {
    Error,
    Warning,
}

/// A single finding reported by `ansible-rs lint`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LintFinding {
    pub rule: String,
    pub severity: LintSeverity,
    pub line: Option<usize>,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub task: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub suggestion: Option<String>,
}

/// Structured report emitted by `ansible-rs lint <playbook.yml>`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LintReport {
    pub file: String,
    pub passed: bool,
    pub error_count: usize,
    pub warning_count: usize,
    pub findings: Vec<LintFinding>,
}

impl LintReport {
    fn from_findings(file: impl Into<String>, mut findings: Vec<LintFinding>) -> Self {
        findings.sort_by(|a, b| {
            a.line
                .unwrap_or(usize::MAX)
                .cmp(&b.line.unwrap_or(usize::MAX))
                .then_with(|| a.severity.cmp(&b.severity))
                .then_with(|| a.rule.cmp(&b.rule))
                .then_with(|| a.message.cmp(&b.message))
        });
        let error_count = findings
            .iter()
            .filter(|f| f.severity == LintSeverity::Error)
            .count();
        let warning_count = findings
            .iter()
            .filter(|f| f.severity == LintSeverity::Warning)
            .count();
        let passed = error_count == 0 && warning_count == 0;
        Self {
            file: file.into(),
            passed,
            error_count,
            warning_count,
            findings,
        }
    }
}

/// Static lint a playbook YAML file on disk.
pub fn lint_playbook_file(path: &Path) -> Result<LintReport, AnsibleError> {
    let raw =
        fs::read_to_string(path).map_err(|e| AnsibleError::io(path.display().to_string(), e))?;
    Ok(lint_playbook_str(&raw, &path.display().to_string()))
}

/// Static lint a playbook YAML string.
///
/// Rules implemented:
/// - `syntax-error` (error): invalid YAML syntax or invalid playbook structure (root not a list, play missing `hosts`/`import_playbook`).
/// - `duplicate-key` (error): duplicate mapping key at the same indentation/scope in YAML.
/// - `when-truthy` (warning): bare unquoted YAML boolean (`when: true`/`false`/`yes`/`no`) or Jinja2 delimiters `{{ ... }}` inside `when`.
/// - `risky-file-permissions` (warning): missing `mode` on file-creating/writing modules (`file` with file/directory/touch, `copy`, `template`, `assemble`, `get_url`, `lineinfile`, `blockinfile`, `ini_file`, `replace`).
/// - `command-instead-of-shell` (warning): using `shell` module when command uses no shell metacharacters.
/// - `hardcoded-secret` (error): plaintext secret-like variable or argument (`password`, `secret`, `api_key`, `token`, `private_key`, etc.) not using Jinja2 `{{ ... }}` or `!vault`.
/// - `unnamed-task` (warning): task missing a `name:` field (excluding `meta` / `block`).
pub fn lint_playbook_str(yaml_src: &str, file_label: &str) -> LintReport {
    let mut findings: Vec<LintFinding> = Vec::new();

    // 1. Line-oriented static checks that serde_yaml would reject or normalize:
    //    - Duplicate keys in YAML mappings (also produces a deduped copy so AST lint rules still run!)
    //    - Unquoted truthy/falsy `when:` values (e.g. `when: yes`, `when: true`)
    //    - Line numbers for task names & keys
    let (line_index, deduped_yaml) = scan_raw_yaml_lines(yaml_src, &mut findings);

    // 2. Parse YAML AST (preserving `!vault` tags so vaulted secrets are never flagged as hardcoded!)
    let parsed: YamlValue = match serde_yaml::from_str(yaml_src) {
        Ok(v) => v,
        Err(err) => {
            // If `serde_yaml` rejected the document solely due to duplicate mapping keys that we
            // already reported as `duplicate-key`, fall back to parsing the deduplicated YAML so
            // all remaining semantic lint rules still execute.
            let has_dup_findings = findings.iter().any(|f| f.rule == "duplicate-key");
            if has_dup_findings {
                if let Ok(v) = serde_yaml::from_str(&deduped_yaml) {
                    v
                } else {
                    let line = err.location().map(|loc| loc.line());
                    findings.push(LintFinding {
                        rule: "syntax-error".to_string(),
                        severity: LintSeverity::Error,
                        line,
                        message: format!("YAML syntax error: {err}"),
                        task: None,
                        suggestion: Some(
                            "Fix the YAML syntax error before running the playbook".to_string(),
                        ),
                    });
                    return LintReport::from_findings(file_label, findings);
                }
            } else {
                let line = err.location().map(|loc| loc.line());
                findings.push(LintFinding {
                    rule: "syntax-error".to_string(),
                    severity: LintSeverity::Error,
                    line,
                    message: format!("YAML syntax error: {err}"),
                    task: None,
                    suggestion: Some(
                        "Fix the YAML syntax error before running the playbook".to_string(),
                    ),
                });
                return LintReport::from_findings(file_label, findings);
            }
        }
    };

    let YamlValue::Sequence(plays) = parsed else {
        findings.push(LintFinding {
            rule: "syntax-error".to_string(),
            severity: LintSeverity::Error,
            line: Some(1),
            message: "Playbook root must be a YAML list of plays".to_string(),
            task: None,
            suggestion: Some("Start the playbook with `- hosts: ...`".to_string()),
        });
        return LintReport::from_findings(file_label, findings);
    };

    for (play_idx, play_val) in plays.iter().enumerate() {
        let YamlValue::Mapping(play_map) = play_val else {
            findings.push(LintFinding {
                rule: "syntax-error".to_string(),
                severity: LintSeverity::Error,
                line: None,
                message: format!("Play #{} must be a YAML mapping", play_idx + 1),
                task: None,
                suggestion: None,
            });
            continue;
        };

        let has_hosts = yaml_map_get(play_map, "hosts").is_some();
        let has_import = yaml_map_get(play_map, "import_playbook").is_some()
            || yaml_map_get(play_map, "ansible.builtin.import_playbook").is_some();
        if !has_hosts && !has_import {
            findings.push(LintFinding {
                rule: "syntax-error".to_string(),
                severity: LintSeverity::Error,
                line: None,
                message: format!("Play #{} is missing required 'hosts' key", play_idx + 1),
                task: None,
                suggestion: Some("Add `hosts: <pattern>` to the play".to_string()),
            });
        }

        // Check play-level `vars:` for hardcoded secrets.
        if let Some(vars_val) = yaml_map_get(play_map, "vars") {
            check_hardcoded_secrets_in_value(vars_val, None, &line_index, &mut findings);
        }

        // Check play-level `when:`.
        if let Some(when_val) = yaml_map_get(play_map, "when") {
            check_when_value(when_val, None, &line_index, &mut findings);
        }

        // Check all task lists on the play.
        for section in ["pre_tasks", "tasks", "post_tasks", "handlers"] {
            if let Some(YamlValue::Sequence(task_list)) = yaml_map_get(play_map, section) {
                for task_val in task_list {
                    lint_task_node(task_val, &line_index, &mut findings);
                }
            }
        }
    }

    LintReport::from_findings(file_label, findings)
}

#[derive(Debug, Default)]
struct RawLineIndex {
    task_name_lines: BTreeMap<String, usize>,
    key_lines: BTreeMap<String, Vec<usize>>,
    when_lines_already_flagged: BTreeSet<usize>,
}

fn scan_raw_yaml_lines(yaml_src: &str, findings: &mut Vec<LintFinding>) -> (RawLineIndex, String) {
    let mut idx = RawLineIndex::default();
    let mut deduped_lines: Vec<String> = Vec::new();
    let mut skip_dup_block_indent: Option<usize> = None;
    // Track open mapping scopes as `(indent, seen_keys)` to detect duplicate keys in the same mapping.
    // A `- ` list item resets mapping scope at `indent + 2` (or wherever its inline key sits).
    let mut scopes: Vec<(usize, BTreeSet<String>)> = Vec::new();
    let mut in_block_scalar_indent: Option<usize> = None;

    for (i, raw_line) in yaml_src.lines().enumerate() {
        let line_no = i + 1;
        let trimmed_end = raw_line.trim_end();
        let trimmed = trimmed_end.trim_start();

        if trimmed.is_empty() || trimmed.starts_with('#') {
            deduped_lines.push(raw_line.to_string());
            continue;
        }
        if trimmed == "---" || trimmed == "..." {
            scopes.clear();
            in_block_scalar_indent = None;
            skip_dup_block_indent = None;
            deduped_lines.push(raw_line.to_string());
            continue;
        }

        let indent = raw_line.len() - trimmed.len();

        // Skip lines belonging to a commented-out duplicate key's nested value block.
        if let Some(dup_ind) = skip_dup_block_indent {
            if indent > dup_ind {
                deduped_lines.push(format!("# {raw_line}"));
                continue;
            }
            skip_dup_block_indent = None;
        }

        // Skip lines belonging to an indented block scalar (`|`, `>`, `!vault |`, etc.).
        if let Some(block_indent) = in_block_scalar_indent {
            if indent > block_indent {
                deduped_lines.push(raw_line.to_string());
                continue;
            }
            in_block_scalar_indent = None;
        }

        // Check if this line begins a YAML sequence item (`- ...`).
        let (effective_indent, key_candidate, started_seq_item) =
            if let Some(rest) = trimmed.strip_prefix("- ") {
                let extra_ws = rest.len() - rest.trim_start().len();
                (indent + 2 + extra_ws, rest.trim_start(), true)
            } else if trimmed == "-" {
                scopes.retain(|(sc_ind, _)| *sc_ind < indent);
                deduped_lines.push(raw_line.to_string());
                continue;
            } else {
                (indent, trimmed, false)
            };

        if started_seq_item {
            // Sequence item starts a fresh mapping scope at `>= indent`.
            scopes.retain(|(sc_ind, _)| *sc_ind < indent);
        } else {
            // Pop scopes strictly deeper than current indentation.
            scopes.retain(|(sc_ind, _)| *sc_ind <= effective_indent);
        }

        let mut is_dup_line = false;
        if let Some((key, val_part)) = extract_yaml_mapping_key(key_candidate) {
            idx.key_lines
                .entry(key.to_string())
                .or_default()
                .push(line_no);

            if key == "name" {
                let clean_name = val_part
                    .trim()
                    .trim_matches('"')
                    .trim_matches('\'')
                    .to_string();
                if !clean_name.is_empty() {
                    idx.task_name_lines.entry(clean_name).or_insert(line_no);
                }
            }

            // Detect duplicate key in the active mapping at `effective_indent`.
            let needs_new_scope = scopes
                .last()
                .is_none_or(|(sc_ind, _)| *sc_ind != effective_indent);
            if needs_new_scope {
                let mut set = BTreeSet::new();
                set.insert(key.to_string());
                scopes.push((effective_indent, set));
            } else if let Some((_, set)) = scopes.last_mut() {
                if !set.insert(key.to_string()) {
                    is_dup_line = true;
                    skip_dup_block_indent = Some(effective_indent);
                    findings.push(LintFinding {
                        rule: "duplicate-key".to_string(),
                        severity: LintSeverity::Error,
                        line: Some(line_no),
                        message: format!("Duplicate YAML mapping key '{key}'"),
                        task: None,
                        suggestion: Some(format!(
                            "Remove or rename the duplicate '{key}' key; earlier values are silently overwritten"
                        )),
                    });
                }
            }

            // Detect unquoted YAML truthy/falsy scalars on `when:` (e.g., `when: yes`, `when: no`,
            // `when: on`, `when: off`, `when: true`, `when: false`).
            if key == "when" {
                let v = strip_yaml_inline_comment(val_part).trim();
                let lower = v.to_ascii_lowercase();
                if matches!(
                    lower.as_str(),
                    "yes" | "no" | "on" | "off" | "true" | "false"
                ) {
                    idx.when_lines_already_flagged.insert(line_no);
                    findings.push(LintFinding {
                        rule: "when-truthy".to_string(),
                        severity: LintSeverity::Warning,
                        line: Some(line_no),
                        message: format!(
                            "Unquoted truthy/boolean literal '{v}' in `when:` condition"
                        ),
                        task: None,
                        suggestion: Some(
                            "Use an explicit conditional expression (or quote string values; avoid YAML 1.1 yes/no/on/off)".to_string(),
                        ),
                    });
                }
            }

            // Detect block scalar header so inner lines aren't parsed as YAML keys.
            let v_clean = strip_yaml_inline_comment(val_part).trim();
            if is_block_scalar_indicator(v_clean) {
                in_block_scalar_indent = Some(effective_indent);
            }
        }

        if is_dup_line {
            deduped_lines.push(format!("# {raw_line}"));
        } else {
            deduped_lines.push(raw_line.to_string());
        }
    }

    (idx, deduped_lines.join("\n"))
}

fn is_block_scalar_indicator(val: &str) -> bool {
    let tail = if let Some(rest) = val.strip_prefix("!vault") {
        rest.trim()
    } else {
        val
    };
    matches!(
        tail,
        "|" | "|-" | "|+" | ">" | ">-" | ">+" | "|2" | "|2-" | ">2" | ">2-"
    ) || tail.starts_with("| ")
        || tail.starts_with("> ")
}

fn strip_yaml_inline_comment(s: &str) -> &str {
    let mut in_single = false;
    let mut in_double = false;
    let mut prev_ws = true;
    for (idx, ch) in s.char_indices() {
        if ch == '\'' && !in_double {
            in_single = !in_single;
            prev_ws = false;
            continue;
        }
        if ch == '"' && !in_single {
            in_double = !in_double;
            prev_ws = false;
            continue;
        }
        if !in_single && !in_double && ch == '#' && prev_ws {
            return &s[..idx];
        }
        prev_ws = ch.is_whitespace();
    }
    s
}

fn extract_yaml_mapping_key(line: &str) -> Option<(&str, &str)> {
    // Ignore flow mappings/sequences on the line.
    if line.starts_with('{') || line.starts_with('[') {
        return None;
    }
    let bytes = line.as_bytes();
    let mut in_single = false;
    let mut in_double = false;
    for (i, &b) in bytes.iter().enumerate() {
        match b {
            b'\'' if !in_double => in_single = !in_single,
            b'"' if !in_single => in_double = !in_double,
            b':' if !in_single && !in_double => {
                let next_is_boundary = bytes.get(i + 1).is_none_or(|&nb| nb == b' ' || nb == b'\t');
                if next_is_boundary {
                    let raw_key = line[..i].trim().trim_matches('"').trim_matches('\'');
                    if !raw_key.is_empty() && !raw_key.contains('\n') {
                        let rest = line.get(i + 1..).unwrap_or("").trim_start();
                        return Some((raw_key, rest));
                    }
                    return None;
                }
            }
            _ => {}
        }
    }
    None
}

fn lint_task_node(
    task_val: &YamlValue,
    line_index: &RawLineIndex,
    findings: &mut Vec<LintFinding>,
) {
    let YamlValue::Mapping(map) = task_val else {
        findings.push(LintFinding {
            rule: "syntax-error".to_string(),
            severity: LintSeverity::Error,
            line: None,
            message: "Task entry must be a YAML mapping".to_string(),
            task: None,
            suggestion: None,
        });
        return;
    };

    let task_name = yaml_map_get(map, "name")
        .and_then(YamlValue::as_str)
        .map(String::from);
    let task_line = task_name
        .as_deref()
        .and_then(|n| line_index.task_name_lines.get(n).copied());

    // Recursively lint `block` / `rescue` / `always`.
    let is_block = yaml_map_get(map, "block").is_some();
    if is_block {
        for sub_key in ["block", "rescue", "always"] {
            if let Some(YamlValue::Sequence(sub_tasks)) = yaml_map_get(map, sub_key) {
                for st in sub_tasks {
                    lint_task_node(st, line_index, findings);
                }
            }
        }
        if let Some(when_val) = yaml_map_get(map, "when") {
            check_when_value(when_val, task_name.as_deref(), line_index, findings);
        }
        if let Some(vars_val) = yaml_map_get(map, "vars") {
            check_hardcoded_secrets_in_value(vars_val, task_name.as_deref(), line_index, findings);
        }
        return;
    }

    // Identify the module key on the task.
    let module_entry = find_task_module(map);

    let module_norm = module_entry
        .as_ref()
        .map(|(k, _)| normalize_module_name(k))
        .unwrap_or_default();

    // Unnamed task check (skip `meta` which is idiomatically unnamed).
    if task_name.is_none() && module_norm != "meta" {
        findings.push(LintFinding {
            rule: "unnamed-task".to_string(),
            severity: LintSeverity::Warning,
            line: None,
            message: format!(
                "Task invoking '{}' is missing a descriptive `name:`",
                if module_norm.is_empty() {
                    "unknown"
                } else {
                    &module_norm
                }
            ),
            task: None,
            suggestion: Some("Add a clear `name:` field to every task".to_string()),
        });
    }

    // Check `when:` conditions.
    if let Some(when_val) = yaml_map_get(map, "when") {
        check_when_value(when_val, task_name.as_deref(), line_index, findings);
    }

    // Check `vars:` on the task for hardcoded secrets.
    if let Some(vars_val) = yaml_map_get(map, "vars") {
        check_hardcoded_secrets_in_value(vars_val, task_name.as_deref(), line_index, findings);
    }

    // Module-specific rules.
    if let Some((_, mod_args)) = module_entry {
        // Hardcoded secrets inside module arguments (e.g., `set_fact`, `uri`, `copy`, etc.).
        check_hardcoded_secrets_in_value(mod_args, task_name.as_deref(), line_index, findings);

        // Missing file `mode` (`risky-file-permissions`).
        check_missing_file_mode(
            &module_norm,
            mod_args,
            task_name.as_deref(),
            task_line,
            findings,
        );

        // `shell` vs `command` (`command-instead-of-shell`).
        if module_norm == "shell" {
            check_shell_vs_command(mod_args, task_name.as_deref(), task_line, findings);
        }
    }
}

fn check_when_value(
    when_val: &YamlValue,
    task_name: Option<&str>,
    line_index: &RawLineIndex,
    findings: &mut Vec<LintFinding>,
) {
    match when_val {
        YamlValue::Sequence(items) => {
            for item in items {
                check_when_value(item, task_name, line_index, findings);
            }
        }
        YamlValue::Bool(b) => {
            // Avoid double-reporting if raw line scanner already flagged `when: true/false/yes/no`.
            if line_index.when_lines_already_flagged.is_empty() {
                findings.push(LintFinding {
                    rule: "when-truthy".to_string(),
                    severity: LintSeverity::Warning,
                    line: task_name.and_then(|n| line_index.task_name_lines.get(n).copied()),
                    message: format!("Constant unquoted boolean `{b}` in `when:` condition"),
                    task: task_name.map(String::from),
                    suggestion: Some(
                        "Replace constant boolean `when:` with a real condition or remove it"
                            .to_string(),
                    ),
                });
            }
        }
        YamlValue::String(s) => {
            let trimmed = s.trim();
            if trimmed.contains("{{") && trimmed.contains("}}") {
                findings.push(LintFinding {
                    rule: "when-truthy".to_string(),
                    severity: LintSeverity::Warning,
                    line: task_name.and_then(|n| line_index.task_name_lines.get(n).copied()),
                    message: format!(
                        "`when:` expression '{trimmed}' should not include Jinja2 `{{{{ ... }}}}` delimiters"
                    ),
                    task: task_name.map(String::from),
                    suggestion: Some(
                        "Remove `{{` and `}}` from `when:`; Ansible evaluates `when:` as Jinja2 implicitly"
                            .to_string(),
                    ),
                });
            } else {
                let lower = trimmed.to_ascii_lowercase();
                if matches!(lower.as_str(), "yes" | "no" | "on" | "off")
                    && line_index.when_lines_already_flagged.is_empty()
                {
                    findings.push(LintFinding {
                        rule: "when-truthy".to_string(),
                        severity: LintSeverity::Warning,
                        line: task_name.and_then(|n| line_index.task_name_lines.get(n).copied()),
                        message: format!("Truthy string literal '{trimmed}' in `when:` condition"),
                        task: task_name.map(String::from),
                        suggestion: Some(
                            "Avoid YAML 1.1 truthy strings (`yes`/`no`/`on`/`off`) in `when:`"
                                .to_string(),
                        ),
                    });
                }
            }
        }
        _ => {}
    }
}

fn check_missing_file_mode(
    module_norm: &str,
    mod_args: &YamlValue,
    task_name: Option<&str>,
    task_line: Option<usize>,
    findings: &mut Vec<LintFinding>,
) {
    let requires_mode = matches!(
        module_norm,
        "copy"
            | "template"
            | "assemble"
            | "get_url"
            | "file"
            | "lineinfile"
            | "blockinfile"
            | "ini_file"
            | "replace"
    );
    if !requires_mode {
        return;
    }

    let YamlValue::Mapping(args_map) = mod_args else {
        return;
    };

    // For `file`, `state: absent` or `state: link` doesn't need `mode`.
    if module_norm == "file" {
        if let Some(st) = yaml_map_get(args_map, "state").and_then(YamlValue::as_str) {
            if matches!(st, "absent" | "link" | "hard") {
                return;
            }
        }
    }
    // For `lineinfile`/`blockinfile`/`ini_file`, `state: absent` doesn't create a file.
    if matches!(module_norm, "lineinfile" | "blockinfile" | "ini_file") {
        if let Some(st) = yaml_map_get(args_map, "state").and_then(YamlValue::as_str) {
            if st == "absent" {
                return;
            }
        }
        // Only warn if `create: true` or `mode` explicitly omitted on file-writing modules.
        if !yaml_map_get(args_map, "create")
            .and_then(YamlValue::as_bool)
            .unwrap_or(false)
        {
            return;
        }
    }
    if module_norm == "replace" {
        return;
    }

    if yaml_map_get(args_map, "mode").is_none() {
        findings.push(LintFinding {
            rule: "risky-file-permissions".to_string(),
            severity: LintSeverity::Warning,
            line: task_line,
            message: format!(
                "Module '{module_norm}' should specify an explicit `mode` (e.g. `mode: '0644'`)"
            ),
            task: task_name.map(String::from),
            suggestion: Some(
                "Set an explicit quoted octal `mode` (such as `'0644'` or `'0600'`) or `mode: preserve`"
                    .to_string(),
            ),
        });
    }
}

fn check_shell_vs_command(
    mod_args: &YamlValue,
    task_name: Option<&str>,
    task_line: Option<usize>,
    findings: &mut Vec<LintFinding>,
) {
    let cmd_str = match mod_args {
        YamlValue::String(s) => Some(s.as_str()),
        YamlValue::Mapping(map) => yaml_map_get(map, "cmd")
            .or_else(|| yaml_map_get(map, "_raw_params"))
            .and_then(YamlValue::as_str),
        _ => None,
    };
    let Some(cmd) = cmd_str else {
        return;
    };
    let trimmed = cmd.trim();
    if trimmed.is_empty() {
        return;
    }
    if !uses_shell_features(trimmed) {
        findings.push(LintFinding {
            rule: "command-instead-of-shell".to_string(),
            severity: LintSeverity::Warning,
            line: task_line,
            message: format!(
                "Use `ansible.builtin.command` instead of `shell` when no shell features are needed: `{trimmed}`"
            ),
            task: task_name.map(String::from),
            suggestion: Some(
                "Replace `shell` with `ansible.builtin.command` to avoid shell injection and subshell overhead"
                    .to_string(),
            ),
        });
    }
}

fn uses_shell_features(cmd: &str) -> bool {
    cmd.contains('|')
        || cmd.contains('>')
        || cmd.contains('<')
        || cmd.contains(';')
        || cmd.contains("&&")
        || cmd.contains("||")
        || cmd.contains('$')
        || cmd.contains('`')
        || cmd.contains('*')
        || cmd.contains('?')
        || cmd.contains('~')
        || cmd.contains('\n')
}

fn is_secret_key_name(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    let secret_markers = [
        "password",
        "passwd",
        "secret",
        "api_key",
        "apikey",
        "auth_token",
        "access_token",
        "bearer_token",
        "private_key",
        "client_secret",
        "db_pass",
        "token",
    ];
    // Exclude clearly non-secret metadata keys like `vault_password_file` or `ssh_private_key_file`.
    if lower.ends_with("_file") || lower.ends_with("_path") || lower.ends_with("_var") {
        return false;
    }
    secret_markers.iter().any(|m| lower.contains(m))
}

fn check_hardcoded_secrets_in_value(
    val: &YamlValue,
    task_name: Option<&str>,
    line_index: &RawLineIndex,
    findings: &mut Vec<LintFinding>,
) {
    match val {
        YamlValue::Mapping(map) => {
            for (k, v) in map {
                let Some(key_str) = k.as_str() else {
                    continue;
                };
                if is_secret_key_name(key_str) {
                    match v {
                        YamlValue::Tagged(tagged) if tagged.tag == "!vault" => {
                            // Properly encrypted with `!vault` — safe!
                        }
                        YamlValue::String(s) => {
                            let trimmed = s.trim();
                            let is_templated = trimmed.contains("{{") && trimmed.contains("}}");
                            let is_vault_header = trimmed.starts_with("$ANSIBLE_VAULT;");
                            let is_empty = trimmed.is_empty();
                            if !is_templated && !is_vault_header && !is_empty {
                                let line = line_index
                                    .key_lines
                                    .get(key_str)
                                    .and_then(|ls| ls.first().copied())
                                    .or_else(|| {
                                        task_name.and_then(|n| {
                                            line_index.task_name_lines.get(n).copied()
                                        })
                                    });
                                findings.push(LintFinding {
                                    rule: "hardcoded-secret".to_string(),
                                    severity: LintSeverity::Error,
                                    line,
                                    message: format!(
                                        "Possible hardcoded plaintext secret in key '{key_str}'"
                                    ),
                                    task: task_name.map(String::from),
                                    suggestion: Some(
                                        "Encrypt the secret with `!vault |` (`ansible-rs vault encrypt`) or reference a vaulted variable via `{{ ... }}`"
                                            .to_string(),
                                    ),
                                });
                            }
                        }
                        _ => {}
                    }
                } else {
                    check_hardcoded_secrets_in_value(v, task_name, line_index, findings);
                }
            }
        }
        YamlValue::Sequence(seq) => {
            for item in seq {
                check_hardcoded_secrets_in_value(item, task_name, line_index, findings);
            }
        }
        _ => {}
    }
}

fn yaml_map_get<'a>(map: &'a serde_yaml::Mapping, key: &str) -> Option<&'a YamlValue> {
    map.get(YamlValue::String(key.to_string()))
}

fn find_task_module(map: &serde_yaml::Mapping) -> Option<(String, &YamlValue)> {
    const TASK_KEYWORDS: &[&str] = &[
        "name",
        "when",
        "loop",
        "with_items",
        "with_list",
        "with_dict",
        "with_indexed_items",
        "with_together",
        "with_subelements",
        "with_fileglob",
        "with_sequence",
        "loop_control",
        "register",
        "notify",
        "listen",
        "tags",
        "vars",
        "ignore_errors",
        "changed_when",
        "failed_when",
        "check_mode",
        "diff",
        "become",
        "become_user",
        "become_method",
        "delegate_to",
        "delegate_facts",
        "run_once",
        "until",
        "retries",
        "delay",
        "no_log",
        "any_errors_fatal",
        "environment",
        "args",
        "block",
        "rescue",
        "always",
        "collections",
        "module_defaults",
        "throttle",
        "timeout",
    ];
    for (k, v) in map {
        if let Some(ks) = k.as_str() {
            if !TASK_KEYWORDS.contains(&ks) {
                return Some((ks.to_string(), v));
            }
        }
    }
    None
}
