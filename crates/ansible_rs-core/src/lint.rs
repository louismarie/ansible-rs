use crate::error::AnsibleError;
use crate::modules::sha256_hex;
use crate::playbook::normalize_module_name;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value as JsonValue};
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
    Note,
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
    #[serde(default)]
    pub note_count: usize,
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
        let note_count = findings
            .iter()
            .filter(|f| f.severity == LintSeverity::Note)
            .count();
        let passed = error_count == 0 && warning_count == 0;
        Self {
            file: file.into(),
            passed,
            error_count,
            warning_count,
            note_count,
            findings,
        }
    }

    /// Returns true iff there are zero errors, zero warnings, AND zero notes.
    pub fn passed_strict(&self) -> bool {
        self.error_count == 0 && self.warning_count == 0 && self.note_count == 0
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

        // Check play-level `ignore_errors: true`.
        if let Some(ie_val) = yaml_map_get(play_map, "ignore_errors") {
            if is_yaml_truthy_bool(ie_val) {
                let line = line_index
                    .key_lines
                    .get("ignore_errors")
                    .and_then(|ls| ls.first().copied());
                findings.push(LintFinding {
                    rule: "ignore-errors".to_string(),
                    severity: LintSeverity::Warning,
                    line,
                    message: format!(
                        "Play #{} sets `ignore_errors: true`, which silently swallows unexpected failures",
                        play_idx + 1
                    ),
                    task: None,
                    suggestion: Some(
                        "Use `failed_when:` or a `block`/`rescue` handler instead of `ignore_errors: true`"
                            .to_string(),
                    ),
                });
            }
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
        if let Some(ie_val) = yaml_map_get(map, "ignore_errors") {
            if is_yaml_truthy_bool(ie_val) {
                let line = task_line.or_else(|| {
                    line_index
                        .key_lines
                        .get("ignore_errors")
                        .and_then(|ls| ls.first().copied())
                });
                findings.push(LintFinding {
                    rule: "ignore-errors".to_string(),
                    severity: LintSeverity::Warning,
                    line,
                    message: "Block sets `ignore_errors: true`; prefer `rescue:` or explicit `failed_when:`".to_string(),
                    task: task_name.clone(),
                    suggestion: Some(
                        "Handle expected errors in a `rescue:` section instead of `ignore_errors: true`".to_string(),
                    ),
                });
            }
        }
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

    let module_raw_key = module_entry.as_ref().map(|(k, _)| k.as_str());
    let module_norm = module_entry
        .as_ref()
        .map(|(k, _)| normalize_module_name(k))
        .unwrap_or_default();

    let effective_task_line = task_line.or_else(|| {
        module_raw_key
            .and_then(|rk| line_index.key_lines.get(rk))
            .and_then(|ls| ls.first().copied())
    });

    // Unnamed task check (skip `meta` which is idiomatically unnamed).
    if task_name.is_none() && module_norm != "meta" {
        findings.push(LintFinding {
            rule: "unnamed-task".to_string(),
            severity: LintSeverity::Warning,
            line: effective_task_line,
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

    // Check risky `ignore_errors: true` without `failed_when:`.
    if let Some(ie_val) = yaml_map_get(map, "ignore_errors") {
        if is_yaml_truthy_bool(ie_val) && yaml_map_get(map, "failed_when").is_none() {
            let ie_line = line_index
                .key_lines
                .get("ignore_errors")
                .and_then(|ls| {
                    if let Some(tl) = effective_task_line {
                        ls.iter()
                            .copied()
                            .find(|&l| l >= tl)
                            .or_else(|| ls.first().copied())
                    } else {
                        ls.first().copied()
                    }
                })
                .or(effective_task_line);
            findings.push(LintFinding {
                rule: "ignore-errors".to_string(),
                severity: LintSeverity::Warning,
                line: ie_line,
                message: "Task uses risky `ignore_errors: true` without `failed_when:`".to_string(),
                task: task_name.clone(),
                suggestion: Some(
                    "Replace `ignore_errors: true` with explicit `failed_when:` or a `block`/`rescue` handler"
                        .to_string(),
                ),
            });
        }
    }

    // Check `vars:` on the task for hardcoded secrets.
    if let Some(vars_val) = yaml_map_get(map, "vars") {
        check_hardcoded_secrets_in_value(vars_val, task_name.as_deref(), line_index, findings);
    }

    // Module-specific rules.
    if let Some((_, mod_args)) = module_entry {
        // Hardcoded secrets inside module arguments (e.g., `set_fact`, `uri`, `copy`, etc.).
        check_hardcoded_secrets_in_value(mod_args, task_name.as_deref(), line_index, findings);

        // Missing or unpinned/overly-permissive file `mode` (`risky-file-permissions`).
        check_missing_file_mode(
            &module_norm,
            mod_args,
            task_name.as_deref(),
            effective_task_line,
            findings,
        );

        // `shell` vs `command` (`command-instead-of-shell`).
        if module_norm == "shell" {
            check_shell_vs_command(
                mod_args,
                task_name.as_deref(),
                effective_task_line,
                findings,
            );
        }

        // `shell`/`command` idempotency guard (`no-changed-when`).
        if matches!(module_norm.as_str(), "shell" | "command") {
            check_command_idempotency(
                &module_norm,
                map,
                mod_args,
                task_name.as_deref(),
                effective_task_line,
                findings,
            );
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

    match yaml_map_get(args_map, "mode") {
        None | Some(YamlValue::Null) => {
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
        Some(YamlValue::Number(n)) => {
            findings.push(LintFinding {
                rule: "risky-file-permissions".to_string(),
                severity: LintSeverity::Warning,
                line: task_line,
                message: format!(
                    "Module '{module_norm}' uses unquoted numeric `mode: {n}` (YAML parses unquoted numbers as decimal)"
                ),
                task: task_name.map(String::from),
                suggestion: Some(
                    "Quote octal file modes as strings (e.g. `mode: '0644'` or `mode: '0755'`)"
                        .to_string(),
                ),
            });
        }
        Some(YamlValue::String(s)) => {
            let trimmed = s.trim();
            let world_writable = matches!(trimmed, "0777" | "777" | "0666" | "666")
                || trimmed.contains("o+w")
                || trimmed.contains("a+w")
                || trimmed == "+w";
            if world_writable {
                findings.push(LintFinding {
                    rule: "risky-file-permissions".to_string(),
                    severity: LintSeverity::Warning,
                    line: task_line,
                    message: format!(
                        "Module '{module_norm}' uses overly permissive world-writable `mode: '{trimmed}'`"
                    ),
                    task: task_name.map(String::from),
                    suggestion: Some(
                        "Restrict file permissions to least privilege (e.g. `'0644'`, `'0640'`, or `'0600'`)"
                            .to_string(),
                    ),
                });
            }
        }
        _ => {}
    }
}

fn is_yaml_truthy_bool(val: &YamlValue) -> bool {
    match val {
        YamlValue::Bool(b) => *b,
        YamlValue::String(s) => matches!(
            s.trim().to_ascii_lowercase().as_str(),
            "true" | "yes" | "on" | "1"
        ),
        _ => false,
    }
}

fn check_command_idempotency(
    module_norm: &str,
    task_map: &serde_yaml::Mapping,
    mod_args: &YamlValue,
    task_name: Option<&str>,
    task_line: Option<usize>,
    findings: &mut Vec<LintFinding>,
) {
    if yaml_map_get(task_map, "changed_when").is_some() {
        return;
    }
    if let Some(YamlValue::Mapping(args_kw)) = yaml_map_get(task_map, "args") {
        if yaml_map_get(args_kw, "creates").is_some() || yaml_map_get(args_kw, "removes").is_some()
        {
            return;
        }
    }
    match mod_args {
        YamlValue::Mapping(m)
            if yaml_map_get(m, "creates").is_some() || yaml_map_get(m, "removes").is_some() =>
        {
            return;
        }
        YamlValue::String(s)
            if s.split_whitespace()
                .any(|tok| tok.starts_with("creates=") || tok.starts_with("removes=")) =>
        {
            return;
        }
        _ => {}
    }
    findings.push(LintFinding {
        rule: "no-changed-when".to_string(),
        severity: LintSeverity::Note,
        line: task_line,
        message: format!(
            "Module '{module_norm}' should specify `creates:`, `removes:`, or `changed_when:` for idempotency"
        ),
        task: task_name.map(String::from),
        suggestion: Some(
            "Add `creates: /path/to/marker`, `removes: ...`, or an explicit `changed_when:` condition"
                .to_string(),
        ),
    });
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
        "ssh_pass",
        "become_pass",
        "credential",
        "token",
    ];
    // Exclude clearly non-secret metadata keys like `vault_password_file` or `ssh_private_key_file`.
    if lower.ends_with("_file")
        || lower.ends_with("_path")
        || lower.ends_with("_var")
        || lower.ends_with("_env")
    {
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

// =========================================================================
// OASIS SARIF 2.1.0 Formatter (`ansible-rs lint --format sarif`)
// =========================================================================

struct SarifRuleMeta {
    id: &'static str,
    name: &'static str,
    default_level: &'static str,
    short_description: &'static str,
    full_description: &'static str,
    help: &'static str,
    tags: &'static [&'static str],
}

const SARIF_RULES: &[SarifRuleMeta] = &[
    SarifRuleMeta {
        id: "command-instead-of-shell",
        name: "CommandInsteadOfShell",
        default_level: "warning",
        short_description: "Use ansible.builtin.command instead of shell when no shell features are used",
        full_description: "Invoking the shell module without pipes, redirects, variables, or globs introduces unnecessary subshell and injection risk.",
        help: "Replace `shell` with `ansible.builtin.command` unless shell metacharacters are genuinely required.",
        tags: &["ansible", "security", "best-practice"],
    },
    SarifRuleMeta {
        id: "duplicate-key",
        name: "DuplicateYamlKey",
        default_level: "error",
        short_description: "Duplicate key detected in YAML mapping",
        full_description: "Duplicate keys in the same YAML mapping silently overwrite earlier values during parsing.",
        help: "Remove or rename the duplicate key so every mapping key is unique.",
        tags: &["ansible", "correctness", "yaml"],
    },
    SarifRuleMeta {
        id: "hardcoded-secret",
        name: "HardcodedSecret",
        default_level: "error",
        short_description: "Possible hardcoded plaintext credential or secret",
        full_description: "Credential-like variables and module arguments should be encrypted with Ansible Vault (`!vault`) or referenced via Jinja2 variables rather than stored in plaintext.",
        help: "Encrypt the value with `ansible-rs vault encrypt` (`!vault |`) or inject it via a vaulted variable `{{ ... }}`.",
        tags: &["ansible", "security", "secrets"],
    },
    SarifRuleMeta {
        id: "ignore-errors",
        name: "RiskyIgnoreErrors",
        default_level: "warning",
        short_description: "Risky ignore_errors: true hides unexpected task failures",
        full_description: "Using `ignore_errors: true` masks real infrastructure or syntax failures instead of handling expected failure conditions explicitly.",
        help: "Use explicit `failed_when:` criteria or a structured `block`/`rescue` handler.",
        tags: &["ansible", "reliability"],
    },
    SarifRuleMeta {
        id: "no-changed-when",
        name: "CommandMissingIdempotencyGuard",
        default_level: "note",
        short_description: "shell/command task missing creates, removes, or changed_when",
        full_description: "Commands without `creates`, `removes`, or `changed_when` always report changed=true on every playbook run, breaking idempotency.",
        help: "Specify `creates:`, `removes:`, or a `changed_when:` expression.",
        tags: &["ansible", "idempotency"],
    },
    SarifRuleMeta {
        id: "risky-file-permissions",
        name: "RiskyFilePermissions",
        default_level: "warning",
        short_description: "Missing, unquoted, or overly permissive file mode",
        full_description: "File-creating modules (`copy`, `template`, `file`, etc.) should specify an explicit quoted octal `mode` (e.g. `'0644'`) rather than relying on umask, unquoted decimal numbers, or world-writable permissions.",
        help: "Set an explicit least-privilege quoted octal mode such as `mode: '0644'` or `mode: '0600'`.",
        tags: &["ansible", "security", "permissions"],
    },
    SarifRuleMeta {
        id: "syntax-error",
        name: "PlaybookSyntaxError",
        default_level: "error",
        short_description: "Invalid YAML or Ansible playbook structure",
        full_description: "The file cannot be parsed as a valid YAML Ansible playbook.",
        help: "Fix the YAML syntax or top-level play structure before executing the playbook.",
        tags: &["ansible", "correctness", "syntax"],
    },
    SarifRuleMeta {
        id: "unnamed-task",
        name: "UnnamedTask",
        default_level: "warning",
        short_description: "Task is missing a descriptive name",
        full_description: "Every task should declare a human-readable `name:` so logs, diffs, and `--start-at-task` remain clear and actionable.",
        help: "Add a descriptive `name:` field to the task.",
        tags: &["ansible", "maintainability"],
    },
    SarifRuleMeta {
        id: "when-truthy",
        name: "TruthyWhenCondition",
        default_level: "warning",
        short_description: "Bare truthy boolean or redundant Jinja2 delimiters in when",
        full_description: "Using bare YAML booleans (`yes`/`no`/`true`/`false`) or `{{ ... }}` inside `when:` is deprecated or error-prone in Ansible.",
        help: "Write an explicit Jinja2 conditional without `{{ }}` delimiters.",
        tags: &["ansible", "maintainability"],
    },
];

/// Render a `LintReport` as a standards-compliant OASIS SARIF 2.1.0 JSON value.
pub fn render_lint_sarif(report: &LintReport) -> JsonValue {
    let mut rule_index_map: BTreeMap<&str, usize> = BTreeMap::new();
    let mut rules_json: Vec<JsonValue> = Vec::with_capacity(SARIF_RULES.len());

    for (idx, meta) in SARIF_RULES.iter().enumerate() {
        rule_index_map.insert(meta.id, idx);
        rules_json.push(json!({
            "id": meta.id,
            "name": meta.name,
            "shortDescription": { "text": meta.short_description },
            "fullDescription": { "text": meta.full_description },
            "help": { "text": meta.help },
            "defaultConfiguration": { "level": meta.default_level },
            "properties": { "tags": meta.tags }
        }));
    }

    let mut results_json: Vec<JsonValue> = Vec::with_capacity(report.findings.len());
    for finding in &report.findings {
        let level = match finding.severity {
            LintSeverity::Error => "error",
            LintSeverity::Warning => "warning",
            LintSeverity::Note => "note",
        };
        let rule_idx = rule_index_map
            .get(finding.rule.as_str())
            .copied()
            .unwrap_or(0);
        let start_line = finding.line.unwrap_or(1).max(1);

        let full_msg = match (&finding.task, &finding.suggestion) {
            (Some(t), Some(s)) => format!("{} (task: '{t}'; suggestion: {s})", finding.message),
            (Some(t), None) => format!("{} (task: '{t}')", finding.message),
            (None, Some(s)) => format!("{} (suggestion: {s})", finding.message),
            (None, None) => finding.message.clone(),
        };

        let fp_input = format!(
            "{}|{}|{}|{}",
            report.file, finding.rule, start_line, finding.message
        );
        let fp_hex = sha256_hex(fp_input.as_bytes());
        let fp_short = fp_hex.get(..32).unwrap_or(&fp_hex);

        results_json.push(json!({
            "ruleId": finding.rule,
            "ruleIndex": rule_idx,
            "level": level,
            "message": { "text": full_msg },
            "locations": [
                {
                    "physicalLocation": {
                        "artifactLocation": { "uri": report.file },
                        "region": { "startLine": start_line }
                    }
                }
            ],
            "partialFingerprints": {
                "primaryLocationLineHash": fp_short
            }
        }));
    }

    json!({
        "$schema": "https://json.schemastore.org/sarif-2.1.0.json",
        "version": "2.1.0",
        "runs": [
            {
                "tool": {
                    "driver": {
                        "name": "ansible-rs",
                        "version": env!("CARGO_PKG_VERSION"),
                        "informationUri": "https://github.com/louismarie/ansible-rs",
                        "rules": rules_json
                    }
                },
                "results": results_json
            }
        ]
    })
}

/// Render a `LintReport` as pretty-printed OASIS SARIF 2.1.0 JSON text.
pub fn render_lint_sarif_pretty(report: &LintReport) -> Result<String, AnsibleError> {
    let val = render_lint_sarif(report);
    serde_json::to_string_pretty(&val).map_err(AnsibleError::from)
}
