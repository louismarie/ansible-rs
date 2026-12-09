use crate::error::AnsibleError;
use crate::playbook::parse_free_form_kv;
use crate::template::TemplateEngine;
use crate::value::{split_tokens, to_ansible_bool, value_to_string};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use similar::TextDiff;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;

/// Execution context passed to each module invocation.
pub struct ModuleContext<'a> {
    pub check_mode: bool,
    pub diff_mode: bool,
    pub allow_commands: bool,
    pub target_root: Option<&'a Path>,
    pub base_dir: Option<&'a Path>,
    pub inline_files: &'a BTreeMap<String, String>,
    pub template_engine: &'a TemplateEngine,
    pub host_vars: &'a BTreeMap<String, Value>,
}

/// Output returned by a single module execution.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ModuleOutput {
    pub changed: bool,
    pub failed: bool,
    pub skipped: bool,
    pub msg: Option<String>,
    pub diff: Option<String>,
    pub data: BTreeMap<String, Value>,
    pub facts: BTreeMap<String, Value>,
}

impl ModuleOutput {
    pub fn ok() -> Self {
        Self {
            changed: false,
            failed: false,
            skipped: false,
            msg: None,
            diff: None,
            data: BTreeMap::new(),
            facts: BTreeMap::new(),
        }
    }

    pub fn failed(msg: impl Into<String>) -> Self {
        Self {
            changed: false,
            failed: true,
            skipped: false,
            msg: Some(msg.into()),
            diff: None,
            data: BTreeMap::new(),
            facts: BTreeMap::new(),
        }
    }

    pub fn skipped(msg: impl Into<String>) -> Self {
        Self {
            changed: false,
            failed: false,
            skipped: true,
            msg: Some(msg.into()),
            diff: None,
            data: BTreeMap::new(),
            facts: BTreeMap::new(),
        }
    }

    /// Convert module output to a JSON object suitable for `register:` and `changed_when`/`failed_when`.
    pub fn to_registered_value(&self) -> Value {
        let mut map = Map::new();
        map.insert("changed".to_string(), Value::Bool(self.changed));
        map.insert("failed".to_string(), Value::Bool(self.failed));
        map.insert("skipped".to_string(), Value::Bool(self.skipped));
        if let Some(m) = &self.msg {
            map.insert("msg".to_string(), Value::String(m.clone()));
        }
        if let Some(d) = &self.diff {
            map.insert("diff".to_string(), Value::String(d.clone()));
        }
        for (k, v) in &self.data {
            map.insert(k.clone(), v.clone());
        }
        Value::Object(map)
    }
}

/// Execute a normalized Ansible module with rendered arguments.
pub fn execute_module(
    module: &str,
    raw_args: &Value,
    ctx: &ModuleContext<'_>,
) -> Result<ModuleOutput, AnsibleError> {
    match module {
        "file" => {
            let args = normalize_args_map(raw_args);
            mod_file(&args, ctx)
        }
        "copy" => {
            let args = normalize_args_map(raw_args);
            mod_copy(&args, ctx)
        }
        "template" => {
            let args = normalize_args_map(raw_args);
            mod_template(&args, ctx)
        }
        "lineinfile" => {
            let args = normalize_args_map(raw_args);
            mod_lineinfile(&args, ctx)
        }
        "stat" => {
            let args = normalize_args_map(raw_args);
            mod_stat(&args, ctx)
        }
        "debug" => {
            let args = normalize_args_map(raw_args);
            mod_debug(&args, ctx)
        }
        "set_fact" => {
            let args = normalize_args_map(raw_args);
            mod_set_fact(&args)
        }
        "assert" => {
            let args = normalize_args_map(raw_args);
            mod_assert(&args, ctx)
        }
        "command" => mod_command(raw_args, false, ctx),
        "shell" => mod_command(raw_args, true, ctx),
        other => Ok(ModuleOutput::failed(format!(
            "unsupported module '{other}'"
        ))),
    }
}

fn normalize_args_map(raw_args: &Value) -> Map<String, Value> {
    match raw_args {
        Value::Object(m) => m.clone(),
        Value::String(s) => parse_free_form_kv(s),
        _ => Map::new(),
    }
}

/// Resolve a destination/target path. When `target_root` is set, maps all paths
/// deterministically inside the sandbox root and prevents `..` escapes.
pub fn resolve_target_path(
    raw_path: &str,
    target_root: Option<&Path>,
    base_dir: Option<&Path>,
) -> Result<PathBuf, AnsibleError> {
    let trimmed = raw_path.trim();
    if trimmed.is_empty() {
        return Err(AnsibleError::module("path", "path cannot be empty"));
    }

    let Some(root) = target_root else {
        let p = Path::new(trimmed);
        if p.is_absolute() {
            return Ok(p.to_path_buf());
        }
        return Ok(match base_dir {
            Some(base) => base.join(p),
            None => p.to_path_buf(),
        });
    };

    // Sandbox normalization: strip leading `/` and resolve `.` / `..` strictly within `root`.
    let rel_str = trimmed.trim_start_matches('/');
    let mut parts: Vec<String> = Vec::new();
    for comp in Path::new(rel_str).components() {
        match comp {
            Component::Normal(os) => {
                parts.push(os.to_string_lossy().into_owned());
            }
            Component::CurDir => {}
            Component::ParentDir => {
                if parts.pop().is_none() {
                    return Err(AnsibleError::module(
                        "sandbox",
                        format!("path '{raw_path}' attempts to escape sandbox root"),
                    ));
                }
            }
            Component::RootDir | Component::Prefix(_) => {}
        }
    }

    let mut out = root.to_path_buf();
    for p in parts {
        out.push(p);
    }
    Ok(out)
}

fn read_source_content(src: &str, ctx: &ModuleContext<'_>) -> Result<String, AnsibleError> {
    if let Some(inline) = ctx.inline_files.get(src) {
        return Ok(inline.clone());
    }
    let src_path = Path::new(src);
    let resolved = if src_path.is_absolute() {
        src_path.to_path_buf()
    } else if let Some(base) = ctx.base_dir {
        let direct = base.join(src_path);
        if direct.exists() {
            direct
        } else {
            let in_templates = base.join("templates").join(src_path);
            if in_templates.exists() {
                in_templates
            } else {
                let in_files = base.join("files").join(src_path);
                if in_files.exists() {
                    in_files
                } else {
                    direct
                }
            }
        }
    } else {
        src_path.to_path_buf()
    };

    fs::read_to_string(&resolved).map_err(|e| AnsibleError::io(resolved.display().to_string(), e))
}

fn parse_mode(val: &Value) -> Result<u32, AnsibleError> {
    match val {
        Value::String(s) => {
            let trimmed = s.trim();
            let stripped = trimmed
                .strip_prefix("0o")
                .or_else(|| trimmed.strip_prefix("0O"))
                .unwrap_or(trimmed);
            u32::from_str_radix(stripped, 8)
                .map_err(|e| AnsibleError::module("file", format!("invalid octal mode '{s}': {e}")))
        }
        Value::Number(n) => n
            .as_u64()
            .and_then(|u| u32::try_from(u).ok())
            .ok_or_else(|| AnsibleError::module("file", format!("invalid numeric mode '{n}'"))),
        other => Err(AnsibleError::module(
            "file",
            format!("invalid mode value '{other}'"),
        )),
    }
}

#[cfg(unix)]
fn current_mode(path: &Path) -> Result<u32, AnsibleError> {
    let meta =
        fs::symlink_metadata(path).map_err(|e| AnsibleError::io(path.display().to_string(), e))?;
    Ok(meta.permissions().mode() & 0o7777)
}

#[cfg(not(unix))]
fn current_mode(_path: &Path) -> Result<u32, AnsibleError> {
    Ok(0o644)
}

#[cfg(unix)]
fn apply_mode(path: &Path, desired: u32, check_mode: bool) -> Result<bool, AnsibleError> {
    let cur = current_mode(path)?;
    if cur == desired {
        return Ok(false);
    }
    if !check_mode {
        fs::set_permissions(path, fs::Permissions::from_mode(desired))
            .map_err(|e| AnsibleError::io(path.display().to_string(), e))?;
    }
    Ok(true)
}

#[cfg(not(unix))]
fn apply_mode(_path: &Path, _desired: u32, _check_mode: bool) -> Result<bool, AnsibleError> {
    Ok(false)
}

pub fn compute_unified_diff(
    before_label: &str,
    before: &str,
    after_label: &str,
    after: &str,
) -> String {
    TextDiff::from_lines(before, after)
        .unified_diff()
        .context_radius(3)
        .header(before_label, after_label)
        .to_string()
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(digest.len() * 2);
    for b in digest {
        hex.push_str(&format!("{b:02x}"));
    }
    hex
}

fn get_str_arg(args: &Map<String, Value>, keys: &[&str]) -> Option<String> {
    for k in keys {
        if let Some(v) = args.get(*k) {
            if !v.is_null() {
                return Some(value_to_string(v));
            }
        }
    }
    None
}

fn get_bool_arg(args: &Map<String, Value>, key: &str, default: bool) -> bool {
    args.get(key).map(to_ansible_bool).unwrap_or(default)
}

// ---------- Module: file ----------

fn mod_file(
    args: &Map<String, Value>,
    ctx: &ModuleContext<'_>,
) -> Result<ModuleOutput, AnsibleError> {
    let Some(raw_path) = get_str_arg(args, &["path", "dest", "name"]) else {
        return Ok(ModuleOutput::failed("file module requires 'path'"));
    };
    let state = get_str_arg(args, &["state"]).unwrap_or_else(|| "file".to_string());
    let desired_mode = match args.get("mode") {
        Some(v) if !v.is_null() => Some(parse_mode(v)?),
        _ => None,
    };
    let force = get_bool_arg(args, "force", false);

    let target = resolve_target_path(&raw_path, ctx.target_root, ctx.base_dir)?;
    let mut out = ModuleOutput::ok();
    out.data
        .insert("path".to_string(), Value::String(raw_path.clone()));
    out.data
        .insert("state".to_string(), Value::String(state.clone()));

    match state.as_str() {
        "directory" => {
            if target.is_dir() {
                if let Some(m) = desired_mode {
                    if apply_mode(&target, m, ctx.check_mode)? {
                        out.changed = true;
                    }
                }
            } else if target.exists() {
                return Ok(ModuleOutput::failed(format!(
                    "path '{raw_path}' exists and is not a directory"
                )));
            } else {
                out.changed = true;
                if !ctx.check_mode {
                    fs::create_dir_all(&target)
                        .map_err(|e| AnsibleError::io(target.display().to_string(), e))?;
                    if let Some(m) = desired_mode {
                        let _ = apply_mode(&target, m, false)?;
                    }
                }
            }
        }
        "file" => {
            if !target.exists() {
                return Ok(ModuleOutput::failed(format!(
                    "file '{raw_path}' is absent, cannot continue with state=file"
                )));
            }
            if let Some(m) = desired_mode {
                if apply_mode(&target, m, ctx.check_mode)? {
                    out.changed = true;
                }
            }
        }
        "touch" => {
            out.changed = true;
            if !ctx.check_mode {
                if let Some(parent) = target.parent() {
                    if !parent.exists() {
                        fs::create_dir_all(parent)
                            .map_err(|e| AnsibleError::io(parent.display().to_string(), e))?;
                    }
                }
                if !target.exists() {
                    fs::write(&target, b"")
                        .map_err(|e| AnsibleError::io(target.display().to_string(), e))?;
                } else {
                    // Update file by reopening in append mode (safe, preserves content).
                    let _ = fs::OpenOptions::new()
                        .append(true)
                        .open(&target)
                        .map_err(|e| AnsibleError::io(target.display().to_string(), e))?;
                }
                if let Some(m) = desired_mode {
                    let _ = apply_mode(&target, m, false)?;
                }
            }
        }
        "absent" => {
            if let Ok(meta) = fs::symlink_metadata(&target) {
                out.changed = true;
                if !ctx.check_mode {
                    if meta.file_type().is_dir() {
                        fs::remove_dir_all(&target)
                            .map_err(|e| AnsibleError::io(target.display().to_string(), e))?;
                    } else {
                        fs::remove_file(&target)
                            .map_err(|e| AnsibleError::io(target.display().to_string(), e))?;
                    }
                }
            }
        }
        "link" => {
            let Some(src) = get_str_arg(args, &["src"]) else {
                return Ok(ModuleOutput::failed(
                    "file module with state=link requires 'src'",
                ));
            };
            let desired_link = PathBuf::from(&src);
            match fs::symlink_metadata(&target) {
                Ok(meta) if meta.file_type().is_symlink() => {
                    let existing = fs::read_link(&target)
                        .map_err(|e| AnsibleError::io(target.display().to_string(), e))?;
                    if existing != desired_link {
                        out.changed = true;
                        if !ctx.check_mode {
                            fs::remove_file(&target)
                                .map_err(|e| AnsibleError::io(target.display().to_string(), e))?;
                            create_symlink(&desired_link, &target)?;
                        }
                    }
                }
                Ok(_) => {
                    if !force {
                        return Ok(ModuleOutput::failed(format!(
                            "refusing to replace existing non-symlink '{raw_path}' without force=true"
                        )));
                    }
                    out.changed = true;
                    if !ctx.check_mode {
                        fs::remove_file(&target)
                            .map_err(|e| AnsibleError::io(target.display().to_string(), e))?;
                        create_symlink(&desired_link, &target)?;
                    }
                }
                Err(_) => {
                    out.changed = true;
                    if !ctx.check_mode {
                        if let Some(parent) = target.parent() {
                            if !parent.exists() {
                                fs::create_dir_all(parent).map_err(|e| {
                                    AnsibleError::io(parent.display().to_string(), e)
                                })?;
                            }
                        }
                        create_symlink(&desired_link, &target)?;
                    }
                }
            }
        }
        other => {
            return Ok(ModuleOutput::failed(format!(
                "invalid state '{other}' for file module"
            )));
        }
    }

    Ok(out)
}

#[cfg(unix)]
fn create_symlink(src: &Path, dst: &Path) -> Result<(), AnsibleError> {
    std::os::unix::fs::symlink(src, dst).map_err(|e| AnsibleError::io(dst.display().to_string(), e))
}

#[cfg(not(unix))]
fn create_symlink(_src: &Path, dst: &Path) -> Result<(), AnsibleError> {
    Err(AnsibleError::module(
        "file",
        format!(
            "symlinks unsupported on this platform for '{}'",
            dst.display()
        ),
    ))
}

// ---------- Module: copy ----------

fn mod_copy(
    args: &Map<String, Value>,
    ctx: &ModuleContext<'_>,
) -> Result<ModuleOutput, AnsibleError> {
    let Some(raw_dest) = get_str_arg(args, &["dest"]) else {
        return Ok(ModuleOutput::failed("copy module requires 'dest'"));
    };
    let force = get_bool_arg(args, "force", true);
    let desired_mode = match args.get("mode") {
        Some(v) if !v.is_null() => Some(parse_mode(v)?),
        _ => None,
    };

    let content = if let Some(c) = args.get("content") {
        value_to_string(c)
    } else if let Some(src) = get_str_arg(args, &["src"]) {
        read_source_content(&src, ctx)?
    } else {
        return Ok(ModuleOutput::failed(
            "copy module requires either 'content' or 'src'",
        ));
    };

    write_content_idempotent(&raw_dest, &content, desired_mode, force, ctx)
}

// ---------- Module: template ----------

fn mod_template(
    args: &Map<String, Value>,
    ctx: &ModuleContext<'_>,
) -> Result<ModuleOutput, AnsibleError> {
    let Some(raw_dest) = get_str_arg(args, &["dest"]) else {
        return Ok(ModuleOutput::failed("template module requires 'dest'"));
    };
    let force = get_bool_arg(args, "force", true);
    let desired_mode = match args.get("mode") {
        Some(v) if !v.is_null() => Some(parse_mode(v)?),
        _ => None,
    };

    let template_src = if let Some(inline) = args.get("template_content") {
        value_to_string(inline)
    } else if let Some(src) = get_str_arg(args, &["src"]) {
        read_source_content(&src, ctx)?
    } else {
        return Ok(ModuleOutput::failed("template module requires 'src'"));
    };

    let rendered = ctx
        .template_engine
        .render_str(&template_src, ctx.host_vars)?;
    write_content_idempotent(&raw_dest, &rendered, desired_mode, force, ctx)
}

fn write_content_idempotent(
    raw_dest: &str,
    desired_content: &str,
    desired_mode: Option<u32>,
    force: bool,
    ctx: &ModuleContext<'_>,
) -> Result<ModuleOutput, AnsibleError> {
    let dest = resolve_target_path(raw_dest, ctx.target_root, ctx.base_dir)?;
    let mut out = ModuleOutput::ok();
    out.data
        .insert("dest".to_string(), Value::String(raw_dest.to_string()));
    out.data.insert(
        "checksum".to_string(),
        Value::String(sha256_hex(desired_content.as_bytes())),
    );

    let existing = if dest.exists() {
        Some(
            fs::read_to_string(&dest)
                .map_err(|e| AnsibleError::io(dest.display().to_string(), e))?,
        )
    } else {
        None
    };

    if existing.is_some() && !force {
        return Ok(out);
    }

    let content_differs = existing.as_deref() != Some(desired_content);
    if content_differs {
        out.changed = true;
        if ctx.diff_mode {
            let before = existing.as_deref().unwrap_or("");
            let before_lbl = format!("before: {raw_dest}");
            let after_lbl = format!("after: {raw_dest}");
            out.diff = Some(compute_unified_diff(
                &before_lbl,
                before,
                &after_lbl,
                desired_content,
            ));
        }
        if !ctx.check_mode {
            if let Some(parent) = dest.parent() {
                if !parent.exists() {
                    fs::create_dir_all(parent)
                        .map_err(|e| AnsibleError::io(parent.display().to_string(), e))?;
                }
            }
            fs::write(&dest, desired_content.as_bytes())
                .map_err(|e| AnsibleError::io(dest.display().to_string(), e))?;
        }
    }

    if let Some(mode) = desired_mode {
        if dest.exists() {
            if apply_mode(&dest, mode, ctx.check_mode)? {
                out.changed = true;
            }
        } else if !content_differs {
            out.changed = true;
        }
    }

    Ok(out)
}

// ---------- Module: lineinfile ----------

fn mod_lineinfile(
    args: &Map<String, Value>,
    ctx: &ModuleContext<'_>,
) -> Result<ModuleOutput, AnsibleError> {
    let Some(raw_path) = get_str_arg(args, &["path", "dest", "name"]) else {
        return Ok(ModuleOutput::failed("lineinfile module requires 'path'"));
    };
    let state = get_str_arg(args, &["state"]).unwrap_or_else(|| "present".to_string());
    let line = get_str_arg(args, &["line"]);
    let regexp_str = get_str_arg(args, &["regexp", "regex"]);
    let create = get_bool_arg(args, "create", false);
    let insertafter = get_str_arg(args, &["insertafter"]);
    let insertbefore = get_str_arg(args, &["insertbefore"]);
    let desired_mode = match args.get("mode") {
        Some(v) if !v.is_null() => Some(parse_mode(v)?),
        _ => None,
    };

    let compiled_re = match &regexp_str {
        Some(pat) => Some(Regex::new(pat)?),
        None => None,
    };

    let target = resolve_target_path(&raw_path, ctx.target_root, ctx.base_dir)?;
    let mut out = ModuleOutput::ok();
    out.data
        .insert("path".to_string(), Value::String(raw_path.clone()));

    let existed = target.exists();
    if !existed {
        if state == "absent" {
            out.msg = Some(format!("file '{raw_path}' does not exist"));
            return Ok(out);
        }
        if !create {
            return Ok(ModuleOutput::failed(format!(
                "Destination '{raw_path}' does not exist (set create: true to create it)"
            )));
        }
    }

    let before_text = if existed {
        fs::read_to_string(&target)
            .map_err(|e| AnsibleError::io(target.display().to_string(), e))?
    } else {
        String::new()
    };

    let mut lines: Vec<String> = if before_text.is_empty() {
        Vec::new()
    } else {
        before_text.lines().map(String::from).collect()
    };

    match state.as_str() {
        "present" => {
            let Some(desired_line) = line else {
                return Ok(ModuleOutput::failed(
                    "lineinfile with state=present requires 'line'",
                ));
            };

            if let Some(re) = &compiled_re {
                // Ansible replaces the LAST line matching `regexp`.
                if let Some(last_idx) = lines.iter().rposition(|l| re.is_match(l)) {
                    if lines.get(last_idx).map(String::as_str) != Some(desired_line.as_str()) {
                        if let Some(slot) = lines.get_mut(last_idx) {
                            *slot = desired_line;
                        }
                        out.changed = true;
                        out.msg = Some("line replaced".to_string());
                    }
                } else {
                    insert_line(
                        &mut lines,
                        desired_line,
                        insertafter.as_deref(),
                        insertbefore.as_deref(),
                    )?;
                    out.changed = true;
                    out.msg = Some("line added".to_string());
                }
            } else if !lines.iter().any(|l| l == &desired_line) {
                insert_line(
                    &mut lines,
                    desired_line,
                    insertafter.as_deref(),
                    insertbefore.as_deref(),
                )?;
                out.changed = true;
                out.msg = Some("line added".to_string());
            }
        }
        "absent" => {
            let orig_len = lines.len();
            if let Some(re) = &compiled_re {
                lines.retain(|l| !re.is_match(l));
            } else if let Some(target_line) = &line {
                lines.retain(|l| l != target_line);
            } else {
                return Ok(ModuleOutput::failed(
                    "lineinfile with state=absent requires 'regexp' or 'line'",
                ));
            }
            let removed = orig_len.saturating_sub(lines.len());
            if removed > 0 {
                out.changed = true;
                out.msg = Some(format!("{removed} line(s) removed"));
            }
        }
        other => {
            return Ok(ModuleOutput::failed(format!(
                "invalid state '{other}' for lineinfile"
            )));
        }
    }

    let after_text = if lines.is_empty() {
        String::new()
    } else {
        format!("{}\n", lines.join("\n"))
    };

    if out.changed || (!existed && create) {
        out.changed = true;
        if ctx.diff_mode {
            out.diff = Some(compute_unified_diff(
                &format!("before: {raw_path}"),
                &before_text,
                &format!("after: {raw_path}"),
                &after_text,
            ));
        }
        if !ctx.check_mode {
            if let Some(parent) = target.parent() {
                if !parent.exists() {
                    fs::create_dir_all(parent)
                        .map_err(|e| AnsibleError::io(parent.display().to_string(), e))?;
                }
            }
            fs::write(&target, after_text.as_bytes())
                .map_err(|e| AnsibleError::io(target.display().to_string(), e))?;
        }
    }

    if let Some(mode) = desired_mode {
        if target.exists() && apply_mode(&target, mode, ctx.check_mode)? {
            out.changed = true;
        }
    }

    Ok(out)
}

fn insert_line(
    lines: &mut Vec<String>,
    desired: String,
    insertafter: Option<&str>,
    insertbefore: Option<&str>,
) -> Result<(), AnsibleError> {
    if let Some(ib) = insertbefore {
        if ib.eq_ignore_ascii_case("BOF") {
            lines.insert(0, desired);
            return Ok(());
        }
        let re = Regex::new(ib)?;
        if let Some(pos) = lines.iter().rposition(|l| re.is_match(l)) {
            lines.insert(pos, desired);
            return Ok(());
        }
    }
    if let Some(ia) = insertafter {
        if !ia.eq_ignore_ascii_case("EOF") {
            let re = Regex::new(ia)?;
            if let Some(pos) = lines.iter().rposition(|l| re.is_match(l)) {
                lines.insert(pos + 1, desired);
                return Ok(());
            }
        }
    }
    lines.push(desired);
    Ok(())
}

// ---------- Module: stat ----------

fn mod_stat(
    args: &Map<String, Value>,
    ctx: &ModuleContext<'_>,
) -> Result<ModuleOutput, AnsibleError> {
    let Some(raw_path) = get_str_arg(args, &["path"]) else {
        return Ok(ModuleOutput::failed("stat module requires 'path'"));
    };
    let get_checksum = get_bool_arg(args, "get_checksum", true);
    let target = resolve_target_path(&raw_path, ctx.target_root, ctx.base_dir)?;

    let mut stat_obj = Map::new();
    match fs::symlink_metadata(&target) {
        Ok(meta) => {
            let ft = meta.file_type();
            stat_obj.insert("exists".to_string(), Value::Bool(true));
            stat_obj.insert("isdir".to_string(), Value::Bool(ft.is_dir()));
            stat_obj.insert("isreg".to_string(), Value::Bool(ft.is_file()));
            stat_obj.insert("islnk".to_string(), Value::Bool(ft.is_symlink()));
            stat_obj.insert("size".to_string(), Value::Number(meta.len().into()));
            #[cfg(unix)]
            {
                let mode_str = format!("{:04o}", meta.permissions().mode() & 0o7777);
                stat_obj.insert("mode".to_string(), Value::String(mode_str));
            }
            if ft.is_file() && get_checksum {
                if let Ok(bytes) = fs::read(&target) {
                    stat_obj.insert("checksum".to_string(), Value::String(sha256_hex(&bytes)));
                }
            }
        }
        Err(_) => {
            stat_obj.insert("exists".to_string(), Value::Bool(false));
            stat_obj.insert("isdir".to_string(), Value::Bool(false));
            stat_obj.insert("isreg".to_string(), Value::Bool(false));
            stat_obj.insert("islnk".to_string(), Value::Bool(false));
        }
    }

    let mut out = ModuleOutput::ok();
    out.data.insert("stat".to_string(), Value::Object(stat_obj));
    Ok(out)
}

// ---------- Module: debug ----------

fn mod_debug(
    args: &Map<String, Value>,
    ctx: &ModuleContext<'_>,
) -> Result<ModuleOutput, AnsibleError> {
    let mut out = ModuleOutput::ok();
    if let Some(msg_val) = args.get("msg") {
        let rendered = value_to_string(msg_val);
        out.msg = Some(rendered.clone());
        out.data.insert("msg".to_string(), msg_val.clone());
    } else if let Some(var_name) = get_str_arg(args, &["var"]) {
        let val = ctx
            .template_engine
            .eval_expr(&var_name, ctx.host_vars)
            .unwrap_or(Value::String("VARIABLE IS NOT DEFINED!".to_string()));
        out.msg = Some(value_to_string(&val));
        out.data.insert(var_name, val);
    } else {
        out.msg = Some("Hello world!".to_string());
    }
    Ok(out)
}

// ---------- Module: set_fact ----------

fn mod_set_fact(args: &Map<String, Value>) -> Result<ModuleOutput, AnsibleError> {
    let mut out = ModuleOutput::ok();
    let mut facts_obj = Map::new();
    for (k, v) in args {
        if k == "cacheable" {
            continue;
        }
        out.facts.insert(k.clone(), v.clone());
        facts_obj.insert(k.clone(), v.clone());
    }
    out.data
        .insert("ansible_facts".to_string(), Value::Object(facts_obj));
    Ok(out)
}

// ---------- Module: assert ----------

fn mod_assert(
    args: &Map<String, Value>,
    ctx: &ModuleContext<'_>,
) -> Result<ModuleOutput, AnsibleError> {
    let Some(that_val) = args.get("that") else {
        return Ok(ModuleOutput::failed("assert module requires 'that'"));
    };
    let conditions: Vec<Value> = match that_val {
        Value::Array(arr) => arr.clone(),
        single => vec![single.clone()],
    };
    let fail_msg =
        get_str_arg(args, &["fail_msg", "msg"]).unwrap_or_else(|| "Assertion failed".to_string());
    let success_msg =
        get_str_arg(args, &["success_msg"]).unwrap_or_else(|| "All assertions passed".to_string());

    for cond in &conditions {
        let passed = ctx
            .template_engine
            .eval_when(std::slice::from_ref(cond), ctx.host_vars)?;
        if !passed {
            let mut out = ModuleOutput::failed(fail_msg);
            out.data.insert(
                "assertion".to_string(),
                Value::String(value_to_string(cond)),
            );
            out.data
                .insert("evaluated_to".to_string(), Value::Bool(false));
            return Ok(out);
        }
    }

    let mut out = ModuleOutput::ok();
    out.msg = Some(success_msg);
    Ok(out)
}

// ---------- Module: command / shell ----------

fn mod_command(
    raw_args: &Value,
    use_shell: bool,
    ctx: &ModuleContext<'_>,
) -> Result<ModuleOutput, AnsibleError> {
    let (cmd_str, creates, removes, chdir) = match raw_args {
        Value::String(s) => (s.clone(), None, None, None),
        Value::Object(map) => {
            let cmd = get_str_arg(map, &["cmd", "_raw_params"]).unwrap_or_default();
            let creates = get_str_arg(map, &["creates"]);
            let removes = get_str_arg(map, &["removes"]);
            let chdir = get_str_arg(map, &["chdir"]);
            (cmd, creates, removes, chdir)
        }
        _ => (String::new(), None, None, None),
    };

    if cmd_str.trim().is_empty() {
        return Ok(ModuleOutput::failed(
            "command module requires a command string",
        ));
    }

    if let Some(c) = creates {
        let p = resolve_target_path(&c, ctx.target_root, ctx.base_dir)?;
        if p.exists() {
            let mut out = ModuleOutput::skipped(format!("skipped, since '{c}' exists"));
            out.data.insert("cmd".to_string(), Value::String(cmd_str));
            return Ok(out);
        }
    }

    if let Some(r) = removes {
        let p = resolve_target_path(&r, ctx.target_root, ctx.base_dir)?;
        if !p.exists() {
            let mut out = ModuleOutput::skipped(format!("skipped, since '{r}' does not exist"));
            out.data.insert("cmd".to_string(), Value::String(cmd_str));
            return Ok(out);
        }
    }

    if ctx.check_mode {
        let mut out = ModuleOutput::skipped("command skipped in check mode");
        out.data.insert("cmd".to_string(), Value::String(cmd_str));
        return Ok(out);
    }

    if !ctx.allow_commands {
        let mut out = ModuleOutput::skipped("command execution disabled in safe planner mode");
        out.data.insert("cmd".to_string(), Value::String(cmd_str));
        return Ok(out);
    }

    let mut command = if use_shell {
        let mut c = Command::new("sh");
        c.arg("-c").arg(&cmd_str);
        c
    } else {
        let parts = split_tokens(&cmd_str);
        let Some(prog) = parts.first() else {
            return Ok(ModuleOutput::failed("empty command"));
        };
        let mut c = Command::new(unquote_token(prog));
        for arg in parts.iter().skip(1) {
            c.arg(unquote_token(arg));
        }
        c
    };

    if let Some(dir) = chdir {
        let resolved_dir = resolve_target_path(&dir, ctx.target_root, ctx.base_dir)?;
        command.current_dir(resolved_dir);
    } else if let Some(root) = ctx.target_root {
        command.current_dir(root);
    }

    let output = command.output().map_err(|e| {
        AnsibleError::module("command", format!("failed to execute '{cmd_str}': {e}"))
    })?;

    let rc = output.status.code().unwrap_or(-1);
    let stdout_raw = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr_raw = String::from_utf8_lossy(&output.stderr).into_owned();
    let stdout = stdout_raw.trim_end_matches('\n').to_string();
    let stderr = stderr_raw.trim_end_matches('\n').to_string();
    let stdout_lines: Vec<Value> = stdout
        .lines()
        .map(|l| Value::String(l.to_string()))
        .collect();
    let stderr_lines: Vec<Value> = stderr
        .lines()
        .map(|l| Value::String(l.to_string()))
        .collect();

    let mut out = ModuleOutput::ok();
    out.changed = true;
    out.failed = rc != 0;
    if out.failed {
        out.msg = Some(format!("non-zero return code: {rc}"));
    }
    out.data.insert("cmd".to_string(), Value::String(cmd_str));
    out.data.insert("rc".to_string(), Value::Number(rc.into()));
    out.data.insert("stdout".to_string(), Value::String(stdout));
    out.data.insert("stderr".to_string(), Value::String(stderr));
    out.data
        .insert("stdout_lines".to_string(), Value::Array(stdout_lines));
    out.data
        .insert("stderr_lines".to_string(), Value::Array(stderr_lines));
    Ok(out)
}

fn unquote_token(tok: &str) -> String {
    if tok.len() >= 2
        && ((tok.starts_with('\'') && tok.ends_with('\''))
            || (tok.starts_with('"') && tok.ends_with('"')))
    {
        tok[1..tok.len() - 1].to_string()
    } else {
        tok.to_string()
    }
}
