use crate::error::AnsibleError;
use crate::facts;
use crate::playbook::parse_free_form_kv;
use crate::ssh::{shell_escape, RemoteDirEntry, Transport};
use crate::template::TemplateEngine;
use crate::value::{split_tokens, to_ansible_bool, value_to_string};
use crate::vault::{self, VaultKeyring};
use base64::engine::general_purpose::STANDARD as BASE64_STD;
use base64::Engine;
use bzip2_rs::DecoderReader as Bzip2Decoder;
use flate2::read::GzDecoder;
use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256, Sha384, Sha512};
use similar::TextDiff;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{BufReader, Cursor, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tar::Archive as TarArchive;
use zip::ZipArchive;

#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;

static TEMPFILE_COUNTER: AtomicU64 = AtomicU64::new(1);

/// Execution context passed to each module invocation.
pub struct ModuleContext<'a> {
    pub check_mode: bool,
    pub diff_mode: bool,
    pub allow_commands: bool,
    pub target_root: Option<&'a Path>,
    pub base_dir: Option<&'a Path>,
    pub roles_paths: &'a [PathBuf],
    pub role_name: Option<&'a str>,
    pub inventory_host: &'a str,
    pub use_become: bool,
    pub become_user: Option<&'a str>,
    pub transport: Option<&'a dyn Transport>,
    pub inline_files: &'a BTreeMap<String, String>,
    pub template_engine: &'a TemplateEngine,
    pub host_vars: &'a BTreeMap<String, Value>,
    pub vault_keyring: Option<&'a VaultKeyring>,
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
        "replace" => {
            let args = normalize_args_map(raw_args);
            mod_replace(&args, ctx)
        }
        "blockinfile" => {
            let args = normalize_args_map(raw_args);
            mod_blockinfile(&args, ctx)
        }
        "ini_file" => {
            let args = normalize_args_map(raw_args);
            mod_ini_file(&args, ctx)
        }
        "tempfile" => {
            let args = normalize_args_map(raw_args);
            mod_tempfile(&args, ctx)
        }
        "fail" => {
            let args = normalize_args_map(raw_args);
            mod_fail(&args)
        }
        "uri" => {
            let args = normalize_args_map(raw_args);
            mod_uri(&args, ctx)
        }
        "setup" | "gather_facts" => {
            let args = normalize_args_map(raw_args);
            mod_gather_facts(&args, ctx)
        }
        "ping" => {
            let args = normalize_args_map(raw_args);
            mod_ping(&args, ctx)
        }
        "raw" => mod_raw(raw_args, ctx),
        "patch" => {
            let args = normalize_args_map(raw_args);
            mod_patch(&args, ctx)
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
        "fetch" => {
            let args = normalize_args_map(raw_args);
            mod_fetch(&args, ctx)
        }
        "slurp" => {
            let args = normalize_args_map(raw_args);
            mod_slurp(&args, ctx)
        }
        "find" => {
            let args = normalize_args_map(raw_args);
            mod_find(&args, ctx)
        }
        "unarchive" => {
            let args = normalize_args_map(raw_args);
            mod_unarchive(&args, ctx)
        }
        "get_url" => {
            let args = normalize_args_map(raw_args);
            mod_get_url(&args, ctx)
        }
        "wait_for" => {
            let args = normalize_args_map(raw_args);
            mod_wait_for(&args, ctx)
        }
        "cron" => {
            let args = normalize_args_map(raw_args);
            mod_cron(&args, ctx)
        }
        "assemble" => {
            let args = normalize_args_map(raw_args);
            mod_assemble(&args, ctx)
        }
        "authorized_key" => {
            let args = normalize_args_map(raw_args);
            mod_authorized_key(&args, ctx)
        }
        "known_hosts" => {
            let args = normalize_args_map(raw_args);
            mod_known_hosts(&args, ctx)
        }
        "sysctl" => {
            let args = normalize_args_map(raw_args);
            mod_sysctl(&args, ctx)
        }
        "git" => {
            let args = normalize_args_map(raw_args);
            mod_git(&args, ctx)
        }
        "wait_for_connection" => {
            let args = normalize_args_map(raw_args);
            mod_wait_for_connection(&args, ctx)
        }
        "archive" => {
            let args = normalize_args_map(raw_args);
            mod_archive(&args, ctx)
        }
        "systemd_service" | "systemd" => {
            let args = normalize_args_map(raw_args);
            mod_systemd_service(&args, ctx)
        }
        "synchronize" => {
            let args = normalize_args_map(raw_args);
            mod_synchronize(&args, ctx)
        }
        "mount" => {
            let args = normalize_args_map(raw_args);
            mod_mount(&args, ctx)
        }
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

fn read_source_bytes(
    src: &str,
    subdir: &str,
    ctx: &ModuleContext<'_>,
) -> Result<Vec<u8>, AnsibleError> {
    // 1. Check role-scoped inline files first when executing inside a role.
    if let Some(role) = ctx.role_name {
        let role_inline = format!("roles/{role}/{subdir}/{src}");
        if let Some(inline) = ctx.inline_files.get(&role_inline) {
            return Ok(inline.as_bytes().to_vec());
        }
        let alt_subdir = if subdir == "templates" {
            "files"
        } else {
            "templates"
        };
        let role_alt = format!("roles/{role}/{alt_subdir}/{src}");
        if let Some(inline) = ctx.inline_files.get(&role_alt) {
            return Ok(inline.as_bytes().to_vec());
        }
    }

    // 2. Check playbook-level inline files.
    if let Some(inline) = ctx.inline_files.get(src) {
        return Ok(inline.as_bytes().to_vec());
    }
    let prefixed = format!("{subdir}/{src}");
    if let Some(inline) = ctx.inline_files.get(&prefixed) {
        return Ok(inline.as_bytes().to_vec());
    }

    // 3. Check filesystem paths (role search paths first, then base_dir).
    let src_path = Path::new(src);
    if src_path.is_absolute() {
        return fs::read(src_path).map_err(|e| AnsibleError::io(src_path.display().to_string(), e));
    }

    if let Some(role) = ctx.role_name {
        for rdir in ctx.roles_paths {
            let role_candidate = rdir.join(role).join(subdir).join(src_path);
            if role_candidate.exists() {
                return fs::read(&role_candidate)
                    .map_err(|e| AnsibleError::io(role_candidate.display().to_string(), e));
            }
            let role_direct = rdir.join(role).join(src_path);
            if role_direct.exists() {
                return fs::read(&role_direct)
                    .map_err(|e| AnsibleError::io(role_direct.display().to_string(), e));
            }
        }
    }

    if let Some(base) = ctx.base_dir {
        if let Some(role) = ctx.role_name {
            let role_candidate = base.join("roles").join(role).join(subdir).join(src_path);
            if role_candidate.exists() {
                return fs::read(&role_candidate)
                    .map_err(|e| AnsibleError::io(role_candidate.display().to_string(), e));
            }
            let role_direct = base.join("roles").join(role).join(src_path);
            if role_direct.exists() {
                return fs::read(&role_direct)
                    .map_err(|e| AnsibleError::io(role_direct.display().to_string(), e));
            }
        }
        let direct = base.join(src_path);
        if direct.exists() {
            return fs::read(&direct)
                .map_err(|e| AnsibleError::io(direct.display().to_string(), e));
        }
        let in_subdir = base.join(subdir).join(src_path);
        if in_subdir.exists() {
            return fs::read(&in_subdir)
                .map_err(|e| AnsibleError::io(in_subdir.display().to_string(), e));
        }
        let in_templates = base.join("templates").join(src_path);
        if in_templates.exists() {
            return fs::read(&in_templates)
                .map_err(|e| AnsibleError::io(in_templates.display().to_string(), e));
        }
        let in_files = base.join("files").join(src_path);
        if in_files.exists() {
            return fs::read(&in_files)
                .map_err(|e| AnsibleError::io(in_files.display().to_string(), e));
        }
        return fs::read(&direct).map_err(|e| AnsibleError::io(direct.display().to_string(), e));
    }

    fs::read(src_path).map_err(|e| AnsibleError::io(src_path.display().to_string(), e))
}

fn read_source_content(
    src: &str,
    subdir: &str,
    ctx: &ModuleContext<'_>,
) -> Result<String, AnsibleError> {
    let bytes = read_source_bytes(src, subdir, ctx)?;
    String::from_utf8(bytes).map_err(|e| {
        AnsibleError::module(
            "template",
            format!("source '{src}' is not valid UTF-8: {e}"),
        )
    })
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

// ---------- Shared local/remote target helpers ----------

fn read_target_bytes(
    raw_path: &str,
    ctx: &ModuleContext<'_>,
) -> Result<Option<Vec<u8>>, AnsibleError> {
    if let Some(transport) = ctx.transport {
        return transport.read_file(Path::new(raw_path), ctx.use_become, ctx.become_user);
    }
    let target = resolve_target_path(raw_path, ctx.target_root, ctx.base_dir)?;
    if !target.exists() {
        return Ok(None);
    }
    let bytes = fs::read(&target).map_err(|e| AnsibleError::io(target.display().to_string(), e))?;
    Ok(Some(bytes))
}

fn write_target_bytes(
    raw_path: &str,
    bytes: &[u8],
    desired_mode: Option<u32>,
    ctx: &ModuleContext<'_>,
) -> Result<(), AnsibleError> {
    if let Some(transport) = ctx.transport {
        return transport.write_file(
            Path::new(raw_path),
            bytes,
            desired_mode,
            ctx.use_become,
            ctx.become_user,
        );
    }
    let target = resolve_target_path(raw_path, ctx.target_root, ctx.base_dir)?;
    if let Some(parent) = target.parent() {
        if !parent.exists() {
            fs::create_dir_all(parent)
                .map_err(|e| AnsibleError::io(parent.display().to_string(), e))?;
        }
    }
    fs::write(&target, bytes).map_err(|e| AnsibleError::io(target.display().to_string(), e))?;
    if let Some(mode) = desired_mode {
        let _ = apply_mode(&target, mode, false)?;
    }
    Ok(())
}

fn ensure_target_mode(
    raw_path: &str,
    desired_mode: u32,
    ctx: &ModuleContext<'_>,
) -> Result<bool, AnsibleError> {
    let want_str = format!("{:04o}", desired_mode & 0o7777);
    if let Some(transport) = ctx.transport {
        let st =
            transport.stat_path(Path::new(raw_path), false, ctx.use_become, ctx.become_user)?;
        if !st.exists {
            return Ok(false);
        }
        if st.mode.as_deref() == Some(want_str.as_str()) {
            return Ok(false);
        }
        if !ctx.check_mode {
            transport.set_mode(
                Path::new(raw_path),
                desired_mode,
                ctx.use_become,
                ctx.become_user,
            )?;
        }
        return Ok(true);
    }
    let target = resolve_target_path(raw_path, ctx.target_root, ctx.base_dir)?;
    if target.exists() {
        apply_mode(&target, desired_mode, ctx.check_mode)
    } else {
        Ok(false)
    }
}

fn target_path_exists(raw_path: &str, ctx: &ModuleContext<'_>) -> Result<bool, AnsibleError> {
    if let Some(transport) = ctx.transport {
        return transport.path_exists(Path::new(raw_path), ctx.use_become, ctx.become_user);
    }
    let p = resolve_target_path(raw_path, ctx.target_root, ctx.base_dir)?;
    Ok(p.exists())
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
    let recurse = get_bool_arg(args, "recurse", false);

    let mut out = ModuleOutput::ok();
    out.data
        .insert("path".to_string(), Value::String(raw_path.clone()));
    out.data
        .insert("state".to_string(), Value::String(state.clone()));

    if let Some(transport) = ctx.transport {
        let remote_path = Path::new(&raw_path);
        let st = transport.stat_path(remote_path, false, ctx.use_become, ctx.become_user)?;
        match state.as_str() {
            "directory" => {
                if st.isdir {
                    if let Some(m) = desired_mode {
                        let want = format!("{:04o}", m & 0o7777);
                        if st.mode.as_deref() != Some(want.as_str()) {
                            out.changed = true;
                            if !ctx.check_mode {
                                transport.set_mode(
                                    remote_path,
                                    m,
                                    ctx.use_become,
                                    ctx.become_user,
                                )?;
                            }
                        }
                        if recurse {
                            let esc_p = shell_escape(&raw_path);
                            let check_cmd =
                                format!("find {esc_p} ! -type l ! -perm {want} -print | head -n 1");
                            let check_res = transport.exec_command(
                                &check_cmd,
                                None,
                                ctx.use_become,
                                ctx.become_user,
                            )?;
                            if !check_res.stdout.trim().is_empty() {
                                out.changed = true;
                                if !ctx.check_mode {
                                    let chmod_cmd = format!("chmod -R {want} -- {esc_p}");
                                    let ch = transport.exec_command(
                                        &chmod_cmd,
                                        None,
                                        ctx.use_become,
                                        ctx.become_user,
                                    )?;
                                    if ch.rc != 0 {
                                        return Ok(ModuleOutput::failed(format!(
                                            "recursive chmod failed on '{raw_path}': {}",
                                            ch.stderr.trim()
                                        )));
                                    }
                                }
                            }
                        }
                    }
                } else if st.exists {
                    return Ok(ModuleOutput::failed(format!(
                        "path '{raw_path}' exists and is not a directory"
                    )));
                } else {
                    out.changed = true;
                    if !ctx.check_mode {
                        transport.mkdir_all(
                            remote_path,
                            desired_mode,
                            ctx.use_become,
                            ctx.become_user,
                        )?;
                    }
                }
            }
            "file" => {
                if !st.exists {
                    return Ok(ModuleOutput::failed(format!(
                        "file '{raw_path}' is absent, cannot continue with state=file"
                    )));
                }
                if let Some(m) = desired_mode {
                    let want = format!("{:04o}", m & 0o7777);
                    if st.mode.as_deref() != Some(want.as_str()) {
                        out.changed = true;
                        if !ctx.check_mode {
                            transport.set_mode(remote_path, m, ctx.use_become, ctx.become_user)?;
                        }
                    }
                }
            }
            "touch" => {
                out.changed = true;
                if !ctx.check_mode {
                    transport.touch(remote_path, desired_mode, ctx.use_become, ctx.become_user)?;
                }
            }
            "absent" => {
                if st.exists {
                    out.changed = true;
                    if !ctx.check_mode {
                        transport.remove_path(remote_path, ctx.use_become, ctx.become_user)?;
                    }
                }
            }
            "link" => {
                let Some(src) = get_str_arg(args, &["src"]) else {
                    return Ok(ModuleOutput::failed(
                        "file module with state=link requires 'src'",
                    ));
                };
                if st.islnk {
                    if st.link_target.as_deref() != Some(src.as_str()) {
                        out.changed = true;
                        if !ctx.check_mode {
                            transport.symlink(
                                Path::new(&src),
                                remote_path,
                                ctx.use_become,
                                ctx.become_user,
                            )?;
                        }
                    }
                } else if st.exists {
                    if !force {
                        return Ok(ModuleOutput::failed(format!(
                            "refusing to replace existing non-symlink '{raw_path}' without force=true"
                        )));
                    }
                    out.changed = true;
                    if !ctx.check_mode {
                        transport.remove_path(remote_path, ctx.use_become, ctx.become_user)?;
                        transport.symlink(
                            Path::new(&src),
                            remote_path,
                            ctx.use_become,
                            ctx.become_user,
                        )?;
                    }
                } else {
                    out.changed = true;
                    if !ctx.check_mode {
                        transport.symlink(
                            Path::new(&src),
                            remote_path,
                            ctx.use_become,
                            ctx.become_user,
                        )?;
                    }
                }
            }
            "hard" => {
                let Some(src) = get_str_arg(args, &["src"]) else {
                    return Ok(ModuleOutput::failed(
                        "file module with state=hard requires 'src'",
                    ));
                };
                let src_st =
                    transport.stat_path(Path::new(&src), true, ctx.use_become, ctx.become_user)?;
                if !src_st.exists {
                    return Ok(ModuleOutput::failed(format!(
                        "src file '{src}' does not exist for state=hard"
                    )));
                }
                let esc_src = shell_escape(&src);
                let esc_dst = shell_escape(&raw_path);
                let same_inode = if st.exists {
                    let cmp = transport.exec_command(
                        &format!(
                            "test \"$(stat -c '%d:%i' -- {esc_src} 2>/dev/null)\" = \"$(stat -c '%d:%i' -- {esc_dst} 2>/dev/null)\""
                        ),
                        None,
                        ctx.use_become,
                        ctx.become_user,
                    )?;
                    cmp.rc == 0
                } else {
                    false
                };
                if !same_inode {
                    if st.exists && !force {
                        return Ok(ModuleOutput::failed(format!(
                            "refusing to overwrite existing '{raw_path}' with hardlink without force=true"
                        )));
                    }
                    out.changed = true;
                    if !ctx.check_mode {
                        let parent_cmd = remote_path
                            .parent()
                            .filter(|p| !p.as_os_str().is_empty())
                            .map(|p| {
                                format!(
                                    "mkdir -p -- {} && ",
                                    shell_escape(&p.display().to_string())
                                )
                            })
                            .unwrap_or_default();
                        let ln_flag = if force { "-f " } else { "" };
                        let res = transport.exec_command(
                            &format!("{parent_cmd}ln {ln_flag}-- {esc_src} {esc_dst}"),
                            None,
                            ctx.use_become,
                            ctx.become_user,
                        )?;
                        if res.rc != 0 {
                            return Ok(ModuleOutput::failed(format!(
                                "failed to create hardlink '{raw_path}' -> '{src}': {}",
                                res.stderr.trim()
                            )));
                        }
                    }
                }
                if let Some(m) = desired_mode {
                    if ensure_target_mode(&raw_path, m, ctx)? {
                        out.changed = true;
                    }
                }
            }
            other => {
                return Ok(ModuleOutput::failed(format!(
                    "invalid state '{other}' for file module"
                )));
            }
        }
        return Ok(out);
    }

    let target = resolve_target_path(&raw_path, ctx.target_root, ctx.base_dir)?;

    match state.as_str() {
        "directory" => {
            if target.is_dir() {
                if let Some(m) = desired_mode {
                    if apply_mode(&target, m, ctx.check_mode)? {
                        out.changed = true;
                    }
                    if recurse && apply_mode_recursive(&target, m, ctx.check_mode)? {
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
                    // Collect all ancestor directories that do not yet exist so `mode` is applied
                    // to every newly-created intermediate directory (matching upstream `ansible.builtin.file`).
                    let mut to_create = Vec::new();
                    let mut cur = target.as_path();
                    while !cur.exists() {
                        to_create.push(cur.to_path_buf());
                        match cur.parent() {
                            Some(p) if !p.as_os_str().is_empty() => cur = p,
                            _ => break,
                        }
                    }
                    fs::create_dir_all(&target)
                        .map_err(|e| AnsibleError::io(target.display().to_string(), e))?;
                    if let Some(m) = desired_mode {
                        for dir in to_create.into_iter().rev() {
                            let _ = apply_mode(&dir, m, false)?;
                        }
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
        "hard" => {
            let Some(src) = get_str_arg(args, &["src"]) else {
                return Ok(ModuleOutput::failed(
                    "file module with state=hard requires 'src'",
                ));
            };
            let src_resolved = resolve_target_path(&src, ctx.target_root, ctx.base_dir)?;
            let src_meta = match fs::metadata(&src_resolved) {
                Ok(m) => m,
                Err(_) => {
                    return Ok(ModuleOutput::failed(format!(
                        "src file '{src}' does not exist for state=hard"
                    )));
                }
            };
            let same_inode = match fs::symlink_metadata(&target) {
                Ok(dst_meta) => same_file_inode(&src_meta, &dst_meta),
                Err(_) => false,
            };
            if !same_inode {
                if fs::symlink_metadata(&target).is_ok() {
                    if !force {
                        return Ok(ModuleOutput::failed(format!(
                            "refusing to overwrite existing '{raw_path}' with hardlink without force=true"
                        )));
                    }
                    out.changed = true;
                    if !ctx.check_mode {
                        fs::remove_file(&target)
                            .map_err(|e| AnsibleError::io(target.display().to_string(), e))?;
                        fs::hard_link(&src_resolved, &target)
                            .map_err(|e| AnsibleError::io(target.display().to_string(), e))?;
                    }
                } else {
                    out.changed = true;
                    if !ctx.check_mode {
                        if let Some(parent) = target.parent() {
                            if !parent.exists() {
                                fs::create_dir_all(parent).map_err(|e| {
                                    AnsibleError::io(parent.display().to_string(), e)
                                })?;
                            }
                        }
                        fs::hard_link(&src_resolved, &target)
                            .map_err(|e| AnsibleError::io(target.display().to_string(), e))?;
                    }
                }
            }
            if let Some(m) = desired_mode {
                if target.exists() && apply_mode(&target, m, ctx.check_mode)? {
                    out.changed = true;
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
fn same_file_inode(a: &fs::Metadata, b: &fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    a.dev() == b.dev() && a.ino() == b.ino()
}

#[cfg(not(unix))]
fn same_file_inode(_a: &fs::Metadata, _b: &fs::Metadata) -> bool {
    false
}

fn apply_mode_recursive(dir: &Path, desired: u32, check_mode: bool) -> Result<bool, AnsibleError> {
    let mut changed = false;
    let entries = fs::read_dir(dir).map_err(|e| AnsibleError::io(dir.display().to_string(), e))?;
    let mut paths: Vec<PathBuf> = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|e| AnsibleError::io(dir.display().to_string(), e))?;
        paths.push(entry.path());
    }
    paths.sort();
    for p in paths {
        let meta =
            fs::symlink_metadata(&p).map_err(|e| AnsibleError::io(p.display().to_string(), e))?;
        if meta.file_type().is_symlink() {
            continue;
        }
        if apply_mode(&p, desired, check_mode)? {
            changed = true;
        }
        if meta.is_dir() && apply_mode_recursive(&p, desired, check_mode)? {
            changed = true;
        }
    }
    Ok(changed)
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
    let follow = get_bool_arg(args, "follow", false);
    let backup = get_bool_arg(args, "backup", false);
    let validate = get_str_arg(args, &["validate"]);
    let desired_mode = match args.get("mode") {
        Some(v) if !v.is_null() => Some(parse_mode(v)?),
        _ => None,
    };

    let bytes = if let Some(c) = args.get("content") {
        value_to_string(c).into_bytes()
    } else if let Some(src) = get_str_arg(args, &["src"]) {
        read_source_bytes(&src, "files", ctx)?
    } else {
        return Ok(ModuleOutput::failed(
            "copy module requires either 'content' or 'src'",
        ));
    };

    write_content_idempotent(
        &raw_dest,
        &bytes,
        desired_mode,
        force,
        follow,
        backup,
        validate.as_deref(),
        ctx,
    )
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
    let follow = get_bool_arg(args, "follow", false);
    let backup = get_bool_arg(args, "backup", false);
    let validate = get_str_arg(args, &["validate"]);
    let desired_mode = match args.get("mode") {
        Some(v) if !v.is_null() => Some(parse_mode(v)?),
        _ => None,
    };

    let template_src = if let Some(inline) = args.get("template_content") {
        value_to_string(inline)
    } else if let Some(src) = get_str_arg(args, &["src"]) {
        read_source_content(&src, "templates", ctx)?
    } else {
        return Ok(ModuleOutput::failed("template module requires 'src'"));
    };

    let rendered = ctx
        .template_engine
        .render_str(&template_src, ctx.host_vars)?;
    write_content_idempotent(
        &raw_dest,
        rendered.as_bytes(),
        desired_mode,
        force,
        follow,
        backup,
        validate.as_deref(),
        ctx,
    )
}

fn compute_optional_bytes_diff(raw_dest: &str, before: &[u8], after: &[u8]) -> Option<String> {
    match (std::str::from_utf8(before), std::str::from_utf8(after)) {
        (Ok(b_str), Ok(a_str)) => Some(compute_unified_diff(
            &format!("before: {raw_dest}"),
            b_str,
            &format!("after: {raw_dest}"),
            a_str,
        )),
        _ => Some(format!(
            "--- before: {raw_dest}\n+++ after: {raw_dest}\n@@ binary files differ ({} bytes -> {} bytes) @@\n",
            before.len(),
            after.len()
        )),
    }
}

/// Run an Ansible `validate:` command (e.g. `sh -n %s`) against candidate file bytes
/// BEFORE overwriting the target destination. Returns `Ok(None)` on pass, or `Ok(Some(failed_output))`
/// on validation failure.
fn run_validate_command(
    validate_cmd: &str,
    candidate_bytes: &[u8],
    checksum: &str,
    ctx: &ModuleContext<'_>,
) -> Result<Option<ModuleOutput>, AnsibleError> {
    if !validate_cmd.contains("%s") {
        return Ok(Some(ModuleOutput::failed(format!(
            "validate must contain %s: {validate_cmd}"
        ))));
    }

    if let Some(transport) = ctx.transport {
        let seq = TEMPFILE_COUNTER.fetch_add(1, Ordering::Relaxed);
        let remote_tmp = PathBuf::from(format!(
            "/tmp/ansible_rs_validate_{}_{seq}",
            std::process::id()
        ));
        transport.write_file(
            &remote_tmp,
            candidate_bytes,
            Some(0o600),
            ctx.use_become,
            ctx.become_user,
        )?;
        let escaped_tmp = shell_escape(&remote_tmp.display().to_string());
        let cmd = validate_cmd.replace("%s", &escaped_tmp);
        let res = transport.exec_command(&cmd, None, ctx.use_become, ctx.become_user);
        let _ = transport.remove_path(&remote_tmp, ctx.use_become, ctx.become_user);
        let res = res?;
        if res.rc != 0 {
            let mut failed = ModuleOutput::failed("failed to validate");
            failed
                .data
                .insert("checksum".to_string(), Value::String(checksum.to_string()));
            failed
                .data
                .insert("exit_status".to_string(), Value::Number(res.rc.into()));
            failed
                .data
                .insert("stdout".to_string(), Value::String(res.stdout.clone()));
            failed
                .data
                .insert("stderr".to_string(), Value::String(res.stderr.clone()));
            return Ok(Some(failed));
        }
        return Ok(None);
    }

    let stage = EphemeralDir::create("ansible-rs-validate")?;
    let candidate_path = stage.path.join("candidate");
    fs::write(&candidate_path, candidate_bytes)
        .map_err(|e| AnsibleError::io(candidate_path.display().to_string(), e))?;
    let escaped_tmp = shell_escape(&candidate_path.display().to_string());
    let cmd = validate_cmd.replace("%s", &escaped_tmp);
    let output = Command::new("sh")
        .arg("-c")
        .arg(&cmd)
        .output()
        .map_err(|e| AnsibleError::module("validate", format!("failed to run '{cmd}': {e}")))?;
    if !output.status.success() {
        let rc = output.status.code().unwrap_or(1);
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
        let mut failed = ModuleOutput::failed("failed to validate");
        failed
            .data
            .insert("checksum".to_string(), Value::String(checksum.to_string()));
        failed
            .data
            .insert("exit_status".to_string(), Value::Number(rc.into()));
        failed
            .data
            .insert("stdout".to_string(), Value::String(stdout));
        failed
            .data
            .insert("stderr".to_string(), Value::String(stderr));
        return Ok(Some(failed));
    }
    Ok(None)
}

#[allow(clippy::too_many_arguments)]
fn write_content_idempotent(
    raw_dest: &str,
    desired_bytes: &[u8],
    desired_mode: Option<u32>,
    force: bool,
    follow: bool,
    backup: bool,
    validate: Option<&str>,
    ctx: &ModuleContext<'_>,
) -> Result<ModuleOutput, AnsibleError> {
    let checksum = sha256_hex(desired_bytes);
    let mut out = ModuleOutput::ok();
    out.data
        .insert("dest".to_string(), Value::String(raw_dest.to_string()));
    out.data
        .insert("checksum".to_string(), Value::String(checksum.clone()));

    if let Some(vcmd) = validate {
        if !vcmd.contains("%s") {
            return Ok(ModuleOutput::failed(format!(
                "validate must contain %s: {vcmd}"
            )));
        }
    }

    // If an explicit remote transport (e.g. SSH / MockSSH) is attached, perform remote read/write.
    if let Some(transport) = ctx.transport {
        let remote_path = PathBuf::from(raw_dest);
        let st = transport.stat_path(&remote_path, false, ctx.use_become, ctx.become_user)?;
        let is_symlink = st.islnk;
        let effective_path = if is_symlink && follow {
            st.link_target
                .as_deref()
                .map(|t| {
                    let tp = Path::new(t);
                    if tp.is_absolute() {
                        tp.to_path_buf()
                    } else {
                        remote_path
                            .parent()
                            .map(|p| p.join(tp))
                            .unwrap_or_else(|| tp.to_path_buf())
                    }
                })
                .unwrap_or_else(|| remote_path.clone())
        } else {
            remote_path.clone()
        };
        let existing_bytes =
            transport.read_file(&effective_path, ctx.use_become, ctx.become_user)?;
        if (existing_bytes.is_some() || is_symlink) && !force {
            return Ok(out);
        }
        // When `follow == false` and dest is a symlink, replace the symlink with a regular file (matching Ansible).
        let replace_symlink = is_symlink && !follow;
        let content_differs = replace_symlink || existing_bytes.as_deref() != Some(desired_bytes);
        if content_differs {
            if !ctx.check_mode {
                if let Some(vcmd) = validate {
                    if let Some(failed) = run_validate_command(vcmd, desired_bytes, &checksum, ctx)?
                    {
                        return Ok(failed);
                    }
                }
                if backup {
                    if let Some(prev) = &existing_bytes {
                        let bak_path = format_backup_path(&effective_path.display().to_string());
                        transport.write_file(
                            Path::new(&bak_path),
                            prev,
                            None,
                            ctx.use_become,
                            ctx.become_user,
                        )?;
                        out.data
                            .insert("backup_file".to_string(), Value::String(bak_path));
                    }
                }
            }
            out.changed = true;
            if ctx.diff_mode {
                let before = existing_bytes.as_deref().unwrap_or(b"");
                out.diff = compute_optional_bytes_diff(raw_dest, before, desired_bytes);
            }
            if !ctx.check_mode {
                transport.write_file(
                    &effective_path,
                    desired_bytes,
                    desired_mode,
                    ctx.use_become,
                    ctx.become_user,
                )?;
            }
        } else if let Some(mode) = desired_mode {
            if ensure_target_mode(&effective_path.display().to_string(), mode, ctx)? {
                out.changed = true;
            }
        }
        return Ok(out);
    }

    let dest = resolve_target_path(raw_dest, ctx.target_root, ctx.base_dir)?;
    let lmeta = fs::symlink_metadata(&dest).ok();
    let is_symlink = lmeta.as_ref().is_some_and(|m| m.file_type().is_symlink());

    // Resolve write target: if `follow == true` and dest is a symlink, operate on the symlink's target
    // while keeping the symlink intact; if `follow == false`, unlink symlink and replace with a regular file.
    let write_target = if is_symlink && follow {
        match fs::read_link(&dest) {
            Ok(link_t) if link_t.is_absolute() => {
                if let Some(root) = ctx.target_root {
                    if link_t.starts_with(root) {
                        link_t
                    } else {
                        resolve_target_path(
                            &link_t.display().to_string(),
                            ctx.target_root,
                            ctx.base_dir,
                        )?
                    }
                } else {
                    link_t
                }
            }
            Ok(link_t) => {
                let joined = dest.parent().map(|p| p.join(&link_t)).unwrap_or(link_t);
                if let Some(root) = ctx.target_root {
                    if let Ok(rel) = joined.strip_prefix(root) {
                        resolve_target_path(
                            &rel.display().to_string(),
                            ctx.target_root,
                            ctx.base_dir,
                        )?
                    } else {
                        return Err(AnsibleError::module(
                            "sandbox",
                            format!("symlink target '{}' escapes sandbox root", joined.display()),
                        ));
                    }
                } else {
                    joined
                }
            }
            Err(_) => dest.clone(),
        }
    } else {
        dest.clone()
    };

    let existing_bytes = if write_target.exists() {
        Some(
            fs::read(&write_target)
                .map_err(|e| AnsibleError::io(write_target.display().to_string(), e))?,
        )
    } else {
        None
    };

    if (existing_bytes.is_some() || is_symlink) && !force {
        return Ok(out);
    }

    let replace_symlink = is_symlink && !follow;
    let content_differs = replace_symlink || existing_bytes.as_deref() != Some(desired_bytes);
    if content_differs {
        if !ctx.check_mode {
            if let Some(vcmd) = validate {
                if let Some(failed) = run_validate_command(vcmd, desired_bytes, &checksum, ctx)? {
                    return Ok(failed);
                }
            }
            if backup {
                if let Some(prev) = &existing_bytes {
                    let bak_raw = format_backup_path(raw_dest);
                    let bak_path = resolve_target_path(&bak_raw, ctx.target_root, ctx.base_dir)?;
                    fs::write(&bak_path, prev)
                        .map_err(|e| AnsibleError::io(bak_path.display().to_string(), e))?;
                    out.data
                        .insert("backup_file".to_string(), Value::String(bak_raw));
                }
            }
        }
        out.changed = true;
        if ctx.diff_mode {
            let before = existing_bytes.as_deref().unwrap_or(b"");
            out.diff = compute_optional_bytes_diff(raw_dest, before, desired_bytes);
        }
        if !ctx.check_mode {
            if replace_symlink {
                fs::remove_file(&dest)
                    .map_err(|e| AnsibleError::io(dest.display().to_string(), e))?;
            }
            if let Some(parent) = write_target.parent() {
                if !parent.exists() {
                    fs::create_dir_all(parent)
                        .map_err(|e| AnsibleError::io(parent.display().to_string(), e))?;
                }
            }
            fs::write(&write_target, desired_bytes)
                .map_err(|e| AnsibleError::io(write_target.display().to_string(), e))?;
        }
    }

    if let Some(mode) = desired_mode {
        if write_target.exists() && (!replace_symlink || !ctx.check_mode) {
            if apply_mode(&write_target, mode, ctx.check_mode)? {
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

    let mut out = ModuleOutput::ok();
    out.data
        .insert("path".to_string(), Value::String(raw_path.clone()));

    let existing_bytes = read_target_bytes(&raw_path, ctx)?;
    let existed = existing_bytes.is_some();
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

    let before_text = existing_bytes
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .unwrap_or_default();

    // Preserve exact line endings (matching upstream `lineinfile` `readlines()` semantics)
    // so an existing line at EOF without trailing `\n` gets normalized when matched, while
    // an earlier line already ending in `\n` does not trigger a spurious change.
    let mut lines: Vec<String> = split_lines_keepends(&before_text);

    match state.as_str() {
        "present" => {
            let Some(desired_line) = line else {
                return Ok(ModuleOutput::failed(
                    "lineinfile with state=present requires 'line'",
                ));
            };
            let desired_with_nl = format!("{desired_line}\n");

            if let Some(re) = &compiled_re {
                // Ansible replaces the LAST line matching `regexp`.
                if let Some(last_idx) = lines
                    .iter()
                    .rposition(|l| re.is_match(strip_line_ending(l)))
                {
                    if lines.get(last_idx).map(String::as_str) != Some(desired_with_nl.as_str()) {
                        if let Some(slot) = lines.get_mut(last_idx) {
                            *slot = desired_with_nl;
                        }
                        out.changed = true;
                        out.msg = Some("line replaced".to_string());
                    }
                } else {
                    insert_line_keepends(
                        &mut lines,
                        desired_with_nl,
                        insertafter.as_deref(),
                        insertbefore.as_deref(),
                    )?;
                    out.changed = true;
                    out.msg = Some("line added".to_string());
                }
            } else if let Some(exact_idx) = lines
                .iter()
                .rposition(|l| strip_line_ending(l) == desired_line.as_str())
            {
                if lines.get(exact_idx).map(String::as_str) != Some(desired_with_nl.as_str()) {
                    if let Some(slot) = lines.get_mut(exact_idx) {
                        *slot = desired_with_nl;
                    }
                    out.changed = true;
                    out.msg = Some("line replaced".to_string());
                }
            } else {
                insert_line_keepends(
                    &mut lines,
                    desired_with_nl,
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
                lines.retain(|l| !re.is_match(strip_line_ending(l)));
            } else if let Some(target_line) = &line {
                lines.retain(|l| strip_line_ending(l) != target_line.as_str());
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

    let after_text: String = lines.concat();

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
            write_target_bytes(&raw_path, after_text.as_bytes(), desired_mode, ctx)?;
        }
    } else if let Some(mode) = desired_mode {
        if ensure_target_mode(&raw_path, mode, ctx)? {
            out.changed = true;
        }
    }

    Ok(out)
}

fn split_lines_keepends(s: &str) -> Vec<String> {
    if s.is_empty() {
        return Vec::new();
    }
    s.split_inclusive('\n').map(String::from).collect()
}

fn strip_line_ending(line: &str) -> &str {
    line.trim_end_matches(['\r', '\n'])
}

fn insert_line_keepends(
    lines: &mut Vec<String>,
    desired_with_nl: String,
    insertafter: Option<&str>,
    insertbefore: Option<&str>,
) -> Result<(), AnsibleError> {
    if let Some(ib) = insertbefore {
        if ib.eq_ignore_ascii_case("BOF") {
            lines.insert(0, desired_with_nl);
            return Ok(());
        }
        let re = Regex::new(ib)?;
        if let Some(pos) = lines
            .iter()
            .rposition(|l| re.is_match(strip_line_ending(l)))
        {
            lines.insert(pos, desired_with_nl);
            return Ok(());
        }
    }
    if let Some(ia) = insertafter {
        if !ia.eq_ignore_ascii_case("EOF") {
            let re = Regex::new(ia)?;
            if let Some(pos) = lines
                .iter()
                .rposition(|l| re.is_match(strip_line_ending(l)))
            {
                if let Some(anchor) = lines.get_mut(pos) {
                    if !anchor.ends_with('\n') {
                        anchor.push('\n');
                    }
                }
                lines.insert(pos + 1, desired_with_nl);
                return Ok(());
            }
        }
    }
    if let Some(last) = lines.last_mut() {
        if !last.ends_with('\n') {
            last.push('\n');
        }
    }
    lines.push(desired_with_nl);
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

    if let Some(transport) = ctx.transport {
        let st = transport.stat_path(
            Path::new(&raw_path),
            get_checksum,
            ctx.use_become,
            ctx.become_user,
        )?;
        let mut stat_obj = Map::new();
        stat_obj.insert("exists".to_string(), Value::Bool(st.exists));
        stat_obj.insert("isdir".to_string(), Value::Bool(st.isdir));
        stat_obj.insert("isreg".to_string(), Value::Bool(st.isreg));
        stat_obj.insert("islnk".to_string(), Value::Bool(st.islnk));
        if st.exists {
            stat_obj.insert("size".to_string(), Value::Number(st.size.into()));
            if let Some(mode_str) = st.mode {
                stat_obj.insert("mode".to_string(), Value::String(mode_str));
            }
            if let Some(target) = st.link_target {
                stat_obj.insert("lnk_target".to_string(), Value::String(target));
            }
            if let Some(cs) = st.checksum {
                stat_obj.insert("checksum".to_string(), Value::String(cs));
            }
        }
        let mut out = ModuleOutput::ok();
        out.data.insert("stat".to_string(), Value::Object(stat_obj));
        return Ok(out);
    }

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
    let quiet = get_bool_arg(args, "quiet", false);

    for cond in &conditions {
        let passed = match ctx
            .template_engine
            .eval_when(std::slice::from_ref(cond), ctx.host_vars)
        {
            Ok(b) => b,
            Err(e) => {
                let mut out = ModuleOutput::failed(format!("{fail_msg}: {e}"));
                out.data.insert(
                    "assertion".to_string(),
                    Value::String(value_to_string(cond)),
                );
                out.data
                    .insert("evaluated_to".to_string(), Value::Bool(false));
                return Ok(out);
            }
        };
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
    if quiet {
        out.data
            .insert("msg".to_string(), Value::String(success_msg));
        out.data.insert("quiet".to_string(), Value::Bool(true));
    } else {
        out.msg = Some(success_msg);
        out.data
            .insert("evaluated_to".to_string(), Value::Bool(true));
    }
    Ok(out)
}

// ---------- Module: command / shell ----------

fn mod_command(
    raw_args: &Value,
    use_shell: bool,
    ctx: &ModuleContext<'_>,
) -> Result<ModuleOutput, AnsibleError> {
    let (cmd_str, argv_opt, creates, removes, chdir, executable) = match raw_args {
        Value::String(s) => (s.clone(), None, None, None, None, None),
        Value::Object(map) => {
            let cmd = get_str_arg(map, &["cmd", "_raw_params"]).unwrap_or_default();
            let argv_opt = map
                .get("argv")
                .and_then(|v| v.as_array())
                .map(|arr| arr.iter().map(value_to_string).collect::<Vec<String>>());
            let creates = get_str_arg(map, &["creates"]);
            let removes = get_str_arg(map, &["removes"]);
            let chdir = get_str_arg(map, &["chdir"]);
            let executable = get_str_arg(map, &["executable"]);
            (cmd, argv_opt, creates, removes, chdir, executable)
        }
        _ => (String::new(), None, None, None, None, None),
    };

    let display_cmd = if !cmd_str.trim().is_empty() {
        cmd_str.clone()
    } else if let Some(argv) = &argv_opt {
        argv.join(" ")
    } else {
        String::new()
    };

    if display_cmd.trim().is_empty() {
        return Ok(ModuleOutput::failed(
            "command module requires a command string",
        ));
    }

    if let Some(c) = creates {
        if target_path_exists(&c, ctx)? {
            let mut out = ModuleOutput::skipped(format!("skipped, since '{c}' exists"));
            out.data
                .insert("cmd".to_string(), Value::String(display_cmd));
            return Ok(out);
        }
    }

    if let Some(r) = removes {
        if !target_path_exists(&r, ctx)? {
            let mut out = ModuleOutput::skipped(format!("skipped, since '{r}' does not exist"));
            out.data
                .insert("cmd".to_string(), Value::String(display_cmd));
            return Ok(out);
        }
    }

    if ctx.check_mode {
        let mut out = ModuleOutput::skipped("command skipped in check mode");
        out.data
            .insert("cmd".to_string(), Value::String(display_cmd));
        return Ok(out);
    }

    if !ctx.allow_commands {
        let mut out = ModuleOutput::skipped("command execution disabled in safe planner mode");
        out.data
            .insert("cmd".to_string(), Value::String(display_cmd));
        return Ok(out);
    }

    let (rc, stdout_raw, stderr_raw) = if let Some(transport) = ctx.transport {
        let chdir_path = chdir.as_deref().map(Path::new);
        let res = if use_shell {
            let shell_cmd = match &executable {
                Some(exe) => format!("{} -c {}", shell_escape(exe), shell_escape(&cmd_str)),
                None => cmd_str.clone(),
            };
            transport.exec_command(&shell_cmd, chdir_path, ctx.use_become, ctx.become_user)?
        } else {
            let argv: Vec<String> = match &argv_opt {
                Some(v) => v.clone(),
                None => split_tokens(&cmd_str)
                    .into_iter()
                    .map(|t| unquote_token(&t))
                    .collect(),
            };
            if argv.is_empty() {
                return Ok(ModuleOutput::failed("empty command"));
            }
            transport.exec_argv(&argv, chdir_path, ctx.use_become, ctx.become_user)?
        };
        (res.rc, res.stdout, res.stderr)
    } else {
        let mut command = if ctx.use_become {
            let mut c = Command::new("sudo");
            c.arg("-n");
            if let Some(u) = ctx.become_user.filter(|s| !s.is_empty()) {
                c.arg("-u").arg(u);
            }
            c.arg("--");
            if use_shell {
                c.arg(executable.as_deref().unwrap_or("sh"))
                    .arg("-c")
                    .arg(&cmd_str);
            } else {
                let argv: Vec<String> = match &argv_opt {
                    Some(v) => v.clone(),
                    None => split_tokens(&cmd_str)
                        .into_iter()
                        .map(|t| unquote_token(&t))
                        .collect(),
                };
                let Some(prog) = argv.first() else {
                    return Ok(ModuleOutput::failed("empty command"));
                };
                c.arg(prog);
                for arg in argv.iter().skip(1) {
                    c.arg(arg);
                }
            }
            c
        } else if use_shell {
            let mut c = Command::new(executable.as_deref().unwrap_or("sh"));
            c.arg("-c").arg(&cmd_str);
            c
        } else {
            let argv: Vec<String> = match &argv_opt {
                Some(v) => v.clone(),
                None => split_tokens(&cmd_str)
                    .into_iter()
                    .map(|t| unquote_token(&t))
                    .collect(),
            };
            let Some(prog) = argv.first() else {
                return Ok(ModuleOutput::failed("empty command"));
            };
            let mut c = Command::new(prog);
            for arg in argv.iter().skip(1) {
                c.arg(arg);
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
            AnsibleError::module("command", format!("failed to execute '{display_cmd}': {e}"))
        })?;
        (
            output.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&output.stdout).into_owned(),
            String::from_utf8_lossy(&output.stderr).into_owned(),
        )
    };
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
    out.data
        .insert("cmd".to_string(), Value::String(display_cmd));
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

fn convert_py_backrefs(rep: &str) -> String {
    let mut out = String::with_capacity(rep.len());
    let chars: Vec<char> = rep.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let ch = chars.get(i).copied().unwrap_or_default();
        if ch == '$' {
            // `$` is literal in Python `re.sub`, whereas Rust `regex` treats `$` as capture prefix.
            out.push_str("$$");
            i += 1;
            continue;
        }
        if ch == '\\' {
            match chars.get(i + 1).copied() {
                Some('\\') => {
                    out.push('\\');
                    i += 2;
                }
                Some('n') => {
                    out.push('\n');
                    i += 2;
                }
                Some('t') => {
                    out.push('\t');
                    i += 2;
                }
                Some('r') => {
                    out.push('\r');
                    i += 2;
                }
                Some('g') if chars.get(i + 2).copied() == Some('<') => {
                    // Explicit positional or named backreference: `\g<1>`, `\g<name>`
                    let mut j = i + 3;
                    let mut group = String::new();
                    let mut closed = false;
                    while let Some(&gc) = chars.get(j) {
                        if gc == '>' {
                            closed = true;
                            j += 1;
                            break;
                        }
                        group.push(gc);
                        j += 1;
                    }
                    if closed && !group.is_empty() {
                        out.push_str("${");
                        out.push_str(&group);
                        out.push('}');
                        i = j;
                    } else {
                        out.push(ch);
                        i += 1;
                    }
                }
                Some(d) if d.is_ascii_digit() => {
                    let mut j = i + 1;
                    let mut digits = String::new();
                    // Python backreferences support 1..2 decimal digits (1..99).
                    while digits.len() < 2 {
                        if let Some(&dc) = chars.get(j) {
                            if dc.is_ascii_digit() {
                                digits.push(dc);
                                j += 1;
                                continue;
                            }
                        }
                        break;
                    }
                    out.push_str("${");
                    out.push_str(&digits);
                    out.push('}');
                    i = j;
                }
                _ => {
                    out.push(ch);
                    i += 1;
                }
            }
        } else {
            out.push(ch);
            i += 1;
        }
    }
    out
}

fn format_backup_path(raw_path: &str) -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let hh = rem / 3_600;
    let mm = (rem % 3_600) / 60;
    let ss = rem % 60;
    // Howard Hinnant civil-from-days (UTC)
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    let pid = std::process::id();
    format!("{raw_path}.{pid}.{year:04}-{m:02}-{d:02}@{hh:02}:{mm:02}:{ss:02}~")
}

// ---------- Module: replace ----------

fn mod_replace(
    args: &Map<String, Value>,
    ctx: &ModuleContext<'_>,
) -> Result<ModuleOutput, AnsibleError> {
    let Some(raw_path) = get_str_arg(args, &["path", "dest", "destfile", "name"]) else {
        return Ok(ModuleOutput::failed("replace module requires 'path'"));
    };
    let Some(pattern) = get_str_arg(args, &["regexp"]) else {
        return Ok(ModuleOutput::failed("replace module requires 'regexp'"));
    };
    let replacement = get_str_arg(args, &["replace"]).unwrap_or_default();
    let after_pat = get_str_arg(args, &["after"]).filter(|s| !s.is_empty());
    let before_pat = get_str_arg(args, &["before"]).filter(|s| !s.is_empty());
    let backup = get_bool_arg(args, "backup", false);
    let validate = get_str_arg(args, &["validate"]).filter(|s| !s.is_empty());
    let desired_mode = match args.get("mode") {
        Some(v) if !v.is_null() => Some(parse_mode(v)?),
        _ => None,
    };

    // Match upstream `replace.py`: reject directory targets explicitly.
    if let Some(transport) = ctx.transport {
        let st =
            transport.stat_path(Path::new(&raw_path), true, ctx.use_become, ctx.become_user)?;
        if st.exists && st.isdir {
            return Ok(ModuleOutput::failed(format!(
                "Path {raw_path} is a directory !"
            )));
        }
    } else {
        let target = resolve_target_path(&raw_path, ctx.target_root, ctx.base_dir)?;
        if target.is_dir() {
            return Ok(ModuleOutput::failed(format!(
                "Path {raw_path} is a directory !"
            )));
        }
    }

    let Some(existing_bytes) = read_target_bytes(&raw_path, ctx)? else {
        return Ok(ModuleOutput::failed(format!(
            "Path {raw_path} does not exist !"
        )));
    };
    let before_text = String::from_utf8_lossy(&existing_bytes).into_owned();

    let mut out = ModuleOutput::ok();
    out.data
        .insert("path".to_string(), Value::String(raw_path.clone()));

    // Exact upstream `after`/`before` DOTALL subsection matching (`replace.py`):
    // - both `after` and `before`: non-greedy `.*?`
    // - only `after`: greedy `.*` to EOF
    // - only `before`: greedy `.*` up to the LAST match of `before`
    let scope_pattern = match (&after_pat, &before_pat) {
        (Some(a), Some(b)) => Some(format!("{a}(?P<subsection>.*?){b}")),
        (Some(a), None) => Some(format!("{a}(?P<subsection>.*)")),
        (None, Some(b)) => Some(format!("(?P<subsection>.*){b}")),
        (None, None) => None,
    };

    let (section_start, section_end) = if let Some(ref pat) = scope_pattern {
        let section_re = RegexBuilder::new(pat).dot_matches_new_line(true).build()?;
        if let Some(caps) = section_re.captures(&before_text) {
            if let Some(sub) = caps.name("subsection") {
                (sub.start(), sub.end())
            } else {
                out.msg = Some(format!(
                    "Pattern for before/after params did not match the given file: {pat}"
                ));
                return Ok(out);
            }
        } else {
            out.msg = Some(format!(
                "Pattern for before/after params did not match the given file: {pat}"
            ));
            return Ok(out);
        }
    } else {
        (0, before_text.len())
    };

    let re = RegexBuilder::new(&pattern).multi_line(true).build()?;
    let rust_rep = convert_py_backrefs(&replacement);

    let prefix = before_text.get(..section_start).unwrap_or("");
    let middle = before_text.get(section_start..section_end).unwrap_or("");
    let suffix = before_text.get(section_end..).unwrap_or("");
    let replacement_count = re.find_iter(middle).count();
    let replaced_middle = re.replace_all(middle, rust_rep.as_str());
    let after_text = if replacement_count > 0 && replaced_middle.as_ref() != middle {
        format!("{prefix}{replaced_middle}{suffix}")
    } else {
        before_text.clone()
    };

    if after_text != before_text {
        out.changed = true;
        out.msg = Some(format!("{replacement_count} replacements made"));
        if ctx.diff_mode {
            out.diff = Some(compute_unified_diff(
                &format!("before: {raw_path}"),
                &before_text,
                &format!("after: {raw_path}"),
                &after_text,
            ));
        }
        if !ctx.check_mode {
            if let Some(ref vcmd) = validate {
                let checksum = sha256_hex(after_text.as_bytes());
                if let Some(failed) =
                    run_validate_command(vcmd, after_text.as_bytes(), &checksum, ctx)?
                {
                    return Ok(failed);
                }
            }
            if backup {
                let backup_path = format_backup_path(&raw_path);
                let existing_mode = if ctx.transport.is_none() {
                    resolve_target_path(&raw_path, ctx.target_root, ctx.base_dir)
                        .ok()
                        .and_then(|p| current_mode(&p).ok())
                } else {
                    None
                };
                write_target_bytes(&backup_path, &existing_bytes, existing_mode, ctx)?;
                out.data
                    .insert("backup_file".to_string(), Value::String(backup_path));
            }
            write_target_bytes(&raw_path, after_text.as_bytes(), desired_mode, ctx)?;
        }
    } else if let Some(mode) = desired_mode {
        if ensure_target_mode(&raw_path, mode, ctx)? {
            out.changed = true;
        }
    }

    Ok(out)
}

// ---------- Module: blockinfile ----------

fn mod_blockinfile(
    args: &Map<String, Value>,
    ctx: &ModuleContext<'_>,
) -> Result<ModuleOutput, AnsibleError> {
    let Some(raw_path) = get_str_arg(args, &["path", "dest", "name"]) else {
        return Ok(ModuleOutput::failed("blockinfile module requires 'path'"));
    };
    let state = get_str_arg(args, &["state"]).unwrap_or_else(|| "present".to_string());
    let block_text = get_str_arg(args, &["block", "content"]).unwrap_or_default();
    let marker = get_str_arg(args, &["marker"])
        .unwrap_or_else(|| "# {mark} ANSIBLE MANAGED BLOCK".to_string());
    let marker_begin = get_str_arg(args, &["marker_begin"]).unwrap_or_else(|| "BEGIN".to_string());
    let marker_end = get_str_arg(args, &["marker_end"]).unwrap_or_else(|| "END".to_string());
    let create = get_bool_arg(args, "create", false);
    let insertafter = get_str_arg(args, &["insertafter"]);
    let insertbefore = get_str_arg(args, &["insertbefore"]);
    let desired_mode = match args.get("mode") {
        Some(v) if !v.is_null() => Some(parse_mode(v)?),
        _ => None,
    };

    let begin_line = marker.replace("{mark}", &marker_begin);
    let end_line = marker.replace("{mark}", &marker_end);

    let mut out = ModuleOutput::ok();
    out.data
        .insert("path".to_string(), Value::String(raw_path.clone()));

    let existing_bytes = read_target_bytes(&raw_path, ctx)?;
    let existed = existing_bytes.is_some();
    if !existed {
        if state == "absent" {
            out.msg = Some(format!("File '{raw_path}' does not exist"));
            return Ok(out);
        }
        if !create {
            return Ok(ModuleOutput::failed(format!(
                "Path '{raw_path}' does not exist (set create: true to create it)"
            )));
        }
    }

    let before_text = existing_bytes
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .unwrap_or_default();

    let mut lines: Vec<String> = split_lines_keepends(&before_text);

    // Locate existing marker block (if any).
    let existing_begin = lines
        .iter()
        .position(|l| strip_line_ending(l) == begin_line.as_str());
    let existing_end = existing_begin.and_then(|b| {
        lines
            .get(b + 1..)
            .and_then(|rest| {
                rest.iter()
                    .position(|l| strip_line_ending(l) == end_line.as_str())
            })
            .map(|rel| b + 1 + rel)
    });

    let effective_absent = state == "absent" || block_text.is_empty();

    let desired_block_lines: Vec<String> = if effective_absent {
        Vec::new()
    } else {
        let mut blk = Vec::new();
        blk.push(format!("{begin_line}\n"));
        let trimmed_end = block_text.trim_end_matches('\n');
        for l in trimmed_end.split('\n') {
            blk.push(format!("{l}\n"));
        }
        blk.push(format!("{end_line}\n"));
        blk
    };

    match (existing_begin, existing_end) {
        (Some(b), Some(e)) => {
            lines.splice(b..=e, desired_block_lines);
        }
        _ => {
            if !effective_absent {
                let insert_pos =
                    find_block_insert_pos(&lines, insertafter.as_deref(), insertbefore.as_deref())?;
                if insert_pos > 0 {
                    if let Some(prev) = lines.get_mut(insert_pos - 1) {
                        if !prev.ends_with('\n') {
                            prev.push('\n');
                        }
                    }
                }
                lines.splice(insert_pos..insert_pos, desired_block_lines);
            }
        }
    }

    let after_text: String = lines.concat();

    if after_text != before_text || (!existed && create && !effective_absent) {
        out.changed = true;
        out.msg = Some(if effective_absent {
            "Block removed".to_string()
        } else {
            "Block inserted".to_string()
        });
        if ctx.diff_mode {
            out.diff = Some(compute_unified_diff(
                &format!("before: {raw_path}"),
                &before_text,
                &format!("after: {raw_path}"),
                &after_text,
            ));
        }
        if !ctx.check_mode {
            write_target_bytes(&raw_path, after_text.as_bytes(), desired_mode, ctx)?;
        }
    } else if let Some(mode) = desired_mode {
        if ensure_target_mode(&raw_path, mode, ctx)? {
            out.changed = true;
        }
    }

    Ok(out)
}

fn find_block_insert_pos(
    lines: &[String],
    insertafter: Option<&str>,
    insertbefore: Option<&str>,
) -> Result<usize, AnsibleError> {
    if let Some(ib) = insertbefore {
        if ib.eq_ignore_ascii_case("BOF") {
            return Ok(0);
        }
        let re = Regex::new(ib)?;
        if let Some(pos) = lines
            .iter()
            .rposition(|l| re.is_match(strip_line_ending(l)))
        {
            return Ok(pos);
        }
    }
    if let Some(ia) = insertafter {
        if !ia.eq_ignore_ascii_case("EOF") {
            let re = Regex::new(ia)?;
            if let Some(pos) = lines
                .iter()
                .rposition(|l| re.is_match(strip_line_ending(l)))
            {
                return Ok(pos + 1);
            }
        }
    }
    Ok(lines.len())
}

// ---------- Module: ini_file ----------

#[derive(Debug, Clone)]
struct IniOptionMatch {
    comment: String,
    sep: String,
    value: String,
}

#[derive(Debug, Clone)]
struct IniSectionCondition {
    option: String,
    values: Vec<String>,
}

fn ini_match_opt(
    option: &str,
    line: &str,
    modify_inactive: bool,
) -> Result<Option<IniOptionMatch>, AnsibleError> {
    let stripped = strip_line_ending(line);
    let esc = regex::escape(option);
    let pat = if modify_inactive {
        format!(
            r"^(?: |\t)*(?P<comment>[#;]?)(?: |\t)*{esc}(?: |\t)*(?P<sep>=|$)(?: |\t)*(?P<value>.*)$"
        )
    } else {
        format!(r"^(?: |\t)*(?P<comment>){esc}(?: |\t)*(?P<sep>=|$)(?: |\t)*(?P<value>.*)$")
    };
    let re = Regex::new(&pat)?;
    Ok(re.captures(stripped).map(|caps| IniOptionMatch {
        comment: caps
            .name("comment")
            .map(|m| m.as_str().to_string())
            .unwrap_or_default(),
        sep: caps
            .name("sep")
            .map(|m| m.as_str().to_string())
            .unwrap_or_default(),
        value: caps
            .name("value")
            .map(|m| m.as_str().to_string())
            .unwrap_or_default(),
    }))
}

fn ini_check_section_has_values(
    conditions: &[IniSectionCondition],
    section_lines: &[String],
) -> Result<bool, AnsibleError> {
    for cond in conditions {
        let mut matched = false;
        for line in section_lines {
            if let Some(m) = ini_match_opt(&cond.option, line, true)? {
                if cond.values.is_empty() || cond.values.iter().any(|v| v == &m.value) {
                    matched = true;
                    break;
                }
            }
        }
        if !matched {
            return Ok(false);
        }
    }
    Ok(true)
}

#[allow(clippy::too_many_arguments)]
fn ini_update_section_line(
    option: &str,
    changed: bool,
    section_lines: &mut [String],
    index: usize,
    changed_lines: &mut [bool],
    ignore_spaces: bool,
    newline: String,
    mut msg: String,
) -> Result<(bool, String), AnsibleError> {
    let current = section_lines.get(index).map(String::as_str).unwrap_or("");
    let mut option_changed: Option<bool> = None;
    if ignore_spaces {
        if let Some(old_m) = ini_match_opt(option, current, true)? {
            if old_m.comment.is_empty() {
                if let Some(new_m) = ini_match_opt(option, &newline, true)? {
                    option_changed = Some(old_m.value != new_m.value);
                }
            }
        }
    }
    let is_changed = option_changed.unwrap_or_else(|| current != newline.as_str());
    if is_changed {
        if let Some(slot) = section_lines.get_mut(index) {
            *slot = newline;
        }
        msg = "option changed".to_string();
    }
    if let Some(flag) = changed_lines.get_mut(index) {
        *flag = true;
    }
    Ok((changed || is_changed, msg))
}

fn parse_ini_section_has_values(
    args: &Map<String, Value>,
) -> Result<Option<Vec<IniSectionCondition>>, AnsibleError> {
    let Some(raw) = args.get("section_has_values").filter(|v| !v.is_null()) else {
        return Ok(None);
    };
    let Value::Array(arr) = raw else {
        return Err(AnsibleError::module(
            "ini_file",
            "'section_has_values' must be a list of mappings",
        ));
    };
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let Value::Object(map) = item else {
            return Err(AnsibleError::module(
                "ini_file",
                "each entry in 'section_has_values' must be a mapping",
            ));
        };
        let Some(opt) = map
            .get("option")
            .filter(|v| !v.is_null())
            .map(value_to_string)
            .filter(|s| !s.is_empty())
        else {
            return Err(AnsibleError::module(
                "ini_file",
                "'section_has_values' entry missing required 'option'",
            ));
        };
        let has_val = map.get("value").is_some_and(|v| !v.is_null());
        let has_vals = map.get("values").is_some_and(|v| !v.is_null());
        if has_val && has_vals {
            return Err(AnsibleError::module(
                "ini_file",
                "'section_has_values' entry cannot set both 'value' and 'values'",
            ));
        }
        let mut vals = Vec::new();
        if let Some(v) = map.get("value").filter(|v| !v.is_null()) {
            vals.push(value_to_string(v));
        } else if let Some(Value::Array(list)) = map.get("values") {
            for elem in list {
                if !elem.is_null() {
                    vals.push(value_to_string(elem));
                }
            }
        }
        out.push(IniSectionCondition {
            option: opt,
            values: vals,
        });
    }
    Ok(Some(out))
}

fn mod_ini_file(
    args: &Map<String, Value>,
    ctx: &ModuleContext<'_>,
) -> Result<ModuleOutput, AnsibleError> {
    let Some(raw_path) = get_str_arg(args, &["path", "dest"]) else {
        return Ok(ModuleOutput::failed("ini_file module requires 'path'"));
    };
    let raw_section = args
        .get("section")
        .filter(|v| !v.is_null())
        .map(value_to_string)
        .filter(|s| !s.is_empty());
    let option = args
        .get("option")
        .filter(|v| !v.is_null())
        .map(value_to_string)
        .filter(|s| !s.is_empty());

    let has_value = args.get("value").is_some_and(|v| !v.is_null());
    let has_values = args.get("values").is_some_and(|v| !v.is_null());
    if has_value && has_values {
        return Ok(ModuleOutput::failed(
            "parameters are mutually exclusive: value|values".to_string(),
        ));
    }

    let mut raw_values: Vec<String> = Vec::new();
    if let Some(v) = args.get("value").filter(|v| !v.is_null()) {
        raw_values.push(value_to_string(v));
    } else if let Some(val_entry) = args.get("values").filter(|v| !v.is_null()) {
        match val_entry {
            Value::Array(arr) => {
                for elem in arr {
                    if !elem.is_null() {
                        raw_values.push(value_to_string(elem));
                    }
                }
            }
            other => raw_values.push(value_to_string(other)),
        }
    }

    // Deduplicate values preserving order (matching upstream `community.general.ini_file`).
    let mut values: Vec<String> = Vec::new();
    for v in raw_values {
        if !values.contains(&v) {
            values.push(v);
        }
    }
    let no_value_requested = values.is_empty();

    let state = get_str_arg(args, &["state"]).unwrap_or_else(|| "present".to_string());
    if state != "present" && state != "absent" {
        return Ok(ModuleOutput::failed(format!(
            "invalid state '{state}' for ini_file"
        )));
    }
    let exclusive = get_bool_arg(args, "exclusive", true);
    let create = get_bool_arg(args, "create", true);
    let no_extra_spaces = get_bool_arg(args, "no_extra_spaces", false);
    let ignore_spaces = get_bool_arg(args, "ignore_spaces", false);
    let allow_no_value = get_bool_arg(args, "allow_no_value", false);
    let modify_inactive_option = get_bool_arg(args, "modify_inactive_option", true);
    let follow = get_bool_arg(args, "follow", false);
    let backup = get_bool_arg(args, "backup", false);
    let section_has_values = parse_ini_section_has_values(args)?;
    let desired_mode = match args.get("mode") {
        Some(v) if !v.is_null() => Some(parse_mode(v)?),
        _ => None,
    };

    if state == "present" && !allow_no_value && no_value_requested {
        return Ok(ModuleOutput::failed(
            "Parameter 'value(s)' must be defined if state=present and allow_no_value=False."
                .to_string(),
        ));
    }

    let mut out = ModuleOutput::ok();
    out.data
        .insert("path".to_string(), Value::String(raw_path.clone()));

    // Resolve target path considering `follow` for symlinks (local & SSH).
    let effective_write_path = if follow {
        if let Some(transport) = ctx.transport {
            let st = transport.stat_path(
                Path::new(&raw_path),
                false,
                ctx.use_become,
                ctx.become_user,
            )?;
            if st.islnk {
                let res = transport.exec_argv(
                    &["readlink".to_string(), "-f".to_string(), raw_path.clone()],
                    None,
                    ctx.use_become,
                    ctx.become_user,
                )?;
                let resolved = res.stdout.trim();
                if res.rc == 0 && !resolved.is_empty() {
                    resolved.to_string()
                } else {
                    raw_path.clone()
                }
            } else {
                raw_path.clone()
            }
        } else {
            raw_path.clone()
        }
    } else {
        raw_path.clone()
    };
    let existing_bytes = read_target_bytes(&effective_write_path, ctx)?;
    let existed = existing_bytes.is_some();
    if !existed && !create {
        return Ok(ModuleOutput::failed(format!(
            "Destination {raw_path} does not exist!"
        )));
    }

    let before_text = existing_bytes
        .as_ref()
        .map(|b| {
            let s = String::from_utf8_lossy(b);
            s.strip_prefix('\u{feff}').unwrap_or(&s).to_string()
        })
        .unwrap_or_default();

    let mut ini_lines: Vec<String> = if before_text.is_empty() {
        Vec::new()
    } else {
        split_lines_keepends(&before_text)
    };

    let mut changed = false;
    if ini_lines.is_empty() {
        ini_lines.push("\n".to_string());
    }
    if let Some(last) = ini_lines.last_mut() {
        if last.is_empty() || !last.ends_with('\n') {
            last.push('\n');
            changed = true;
        }
    }

    // Match upstream `community.general.ini_file` sentinel technique for sectionless options.
    const FAKE_SECTION_NAME: &str = "ad01e11446efb704fcdbdb21f2c43757423d91c5";
    ini_lines.insert(0, format!("[{FAKE_SECTION_NAME}]"));
    ini_lines.push("[".to_string());

    let effective_section = raw_section
        .as_deref()
        .unwrap_or(FAKE_SECTION_NAME)
        .to_string();

    let mut within_section = false;
    let mut section_start: usize = 0;
    let mut section_end: usize = 0;
    let mut msg = "OK".to_string();
    let sep = if no_extra_spaces { "=" } else { " = " };
    let mut option_no_value_present = false;

    let non_blank_non_comment_re = Regex::new(r"^[ \t]*([#;].*)?$")?;
    let sec_pat = format!(r"^\[\s*{}\s*]", regex::escape(effective_section.trim()));
    let section_re = Regex::new(&sec_pat)?;

    for (index, line) in ini_lines.iter().enumerate() {
        if within_section && line.starts_with('[') {
            let slice = ini_lines.get(section_start..index).unwrap_or(&[]);
            let conds_ok = match &section_has_values {
                Some(conds) => ini_check_section_has_values(conds, slice)?,
                None => true,
            };
            if conds_ok {
                section_end = index;
                break;
            } else {
                within_section = false;
                section_start = 0;
                section_end = 0;
            }
        }
        if section_re.is_match(strip_line_ending(line)) {
            within_section = true;
            section_start = index;
        }
    }

    let before_lines: Vec<String> = ini_lines.get(0..section_start).unwrap_or(&[]).to_vec();
    let mut section_lines: Vec<String> = ini_lines
        .get(section_start..section_end)
        .unwrap_or(&[])
        .to_vec();
    let after_lines: Vec<String> = ini_lines.get(section_end..).unwrap_or(&[]).to_vec();
    let mut changed_lines: Vec<bool> = vec![false; section_lines.len()];

    if state == "present" {
        if let Some(ref opt) = option {
            // Pass 1: update existing lines whose value already matches one of `values` (or no-value).
            for index in 0..section_lines.len() {
                let line = section_lines.get(index).cloned().unwrap_or_default();
                if let Some(m) = ini_match_opt(opt, &line, modify_inactive_option)? {
                    if !values.is_empty() && values.iter().any(|v| v == &m.value) {
                        let matched_val = m.value.clone();
                        let newline = if matched_val.is_empty() && allow_no_value {
                            option_no_value_present = true;
                            format!("{opt}\n")
                        } else {
                            format!("{opt}{sep}{matched_val}\n")
                        };
                        let (ch, nm) = ini_update_section_line(
                            opt,
                            changed,
                            &mut section_lines,
                            index,
                            &mut changed_lines,
                            ignore_spaces,
                            newline,
                            msg,
                        )?;
                        changed = ch;
                        msg = nm;
                        if let Some(pos) = values.iter().position(|v| v == &matched_val) {
                            values.remove(pos);
                        }
                    } else if no_value_requested && allow_no_value {
                        let newline = format!("{opt}\n");
                        let (ch, nm) = ini_update_section_line(
                            opt,
                            changed,
                            &mut section_lines,
                            index,
                            &mut changed_lines,
                            ignore_spaces,
                            newline,
                            msg,
                        )?;
                        changed = ch;
                        msg = nm;
                        option_no_value_present = true;
                        break;
                    }
                }
            }

            // Pass 2 & 3: if exclusive, replace remaining matching option lines and delete duplicates.
            if exclusive && (!allow_no_value || !no_value_requested) {
                if !values.is_empty() {
                    for index in 0..section_lines.len() {
                        if changed_lines.get(index).copied().unwrap_or(false) {
                            continue;
                        }
                        let line = section_lines.get(index).cloned().unwrap_or_default();
                        if let Some(m) = ini_match_opt(opt, &line, modify_inactive_option)? {
                            if !(!m.comment.is_empty() && m.sep.is_empty()) {
                                let next_val = values.remove(0);
                                let newline = format!("{opt}{sep}{next_val}\n");
                                let (ch, nm) = ini_update_section_line(
                                    opt,
                                    changed,
                                    &mut section_lines,
                                    index,
                                    &mut changed_lines,
                                    ignore_spaces,
                                    newline,
                                    msg,
                                )?;
                                changed = ch;
                                msg = nm;
                                if values.is_empty() {
                                    break;
                                }
                            }
                        }
                    }
                }
                // Remove extra duplicate occurrences backwards (skipping section header at index 0).
                for index in (1..section_lines.len()).rev() {
                    if changed_lines.get(index).copied().unwrap_or(false) {
                        continue;
                    }
                    let line = section_lines.get(index).cloned().unwrap_or_default();
                    if let Some(m) = ini_match_opt(opt, &line, modify_inactive_option)? {
                        if !(!m.comment.is_empty() && m.sep.is_empty()) {
                            section_lines.remove(index);
                            changed_lines.remove(index);
                            changed = true;
                            msg = "option changed".to_string();
                        }
                    }
                }
            }

            // Pass 4: insert remaining missing option line(s) right after last non-blank/non-comment line.
            for index in (1..=section_lines.len()).rev() {
                let prev = section_lines
                    .get(index - 1)
                    .map(|l| strip_line_ending(l))
                    .unwrap_or("");
                if !non_blank_non_comment_re.is_match(prev) {
                    if !values.is_empty() {
                        for elem in values.iter().rev() {
                            section_lines.insert(index, format!("{opt}{sep}{elem}\n"));
                            msg = "option added".to_string();
                            changed = true;
                        }
                    } else if no_value_requested && allow_no_value && !option_no_value_present {
                        section_lines.insert(index, format!("{opt}\n"));
                        msg = "option added".to_string();
                        changed = true;
                    }
                    break;
                }
            }
        }
    } else {
        // state == "absent"
        if let Some(ref opt) = option {
            if exclusive {
                let mut new_section_lines = Vec::with_capacity(section_lines.len());
                let mut removed_any = false;
                for line in &section_lines {
                    if ini_match_opt(opt, line, false)?.is_some() {
                        removed_any = true;
                    } else {
                        new_section_lines.push(line.clone());
                    }
                }
                if removed_any {
                    section_lines = new_section_lines;
                    changed = true;
                    msg = "option changed".to_string();
                }
            } else if !values.is_empty() {
                let mut new_section_lines = Vec::with_capacity(section_lines.len());
                let mut removed_any = false;
                for line in &section_lines {
                    let should_del = match ini_match_opt(opt, line, false)? {
                        Some(m) => values.iter().any(|v| v == &m.value),
                        None => false,
                    };
                    if should_del {
                        removed_any = true;
                    } else {
                        new_section_lines.push(line.clone());
                    }
                }
                if removed_any {
                    section_lines = new_section_lines;
                    changed = true;
                    msg = "option changed".to_string();
                }
            }
        } else if !section_lines.is_empty() {
            section_lines.clear();
            msg = "section removed".to_string();
            changed = true;
        }
    }

    // Reassemble `ini_lines` and strip fake top/bottom sentinels.
    let mut assembled =
        Vec::with_capacity(before_lines.len() + section_lines.len() + after_lines.len());
    assembled.extend(before_lines);
    assembled.extend(section_lines);
    assembled.extend(after_lines);
    if !assembled.is_empty() {
        assembled.remove(0);
    }
    if !assembled.is_empty() {
        assembled.pop();
    }

    if !within_section && state == "present" {
        assembled.push(format!("[{effective_section}]\n"));
        msg = "section and option added".to_string();
        if let Some(ref conds) = section_has_values {
            for cond in conds {
                if option.as_deref() != Some(cond.option.as_str()) {
                    if !cond.values.is_empty() {
                        for v in &cond.values {
                            assembled.push(format!("{}{sep}{v}\n", cond.option));
                        }
                    } else if allow_no_value {
                        assembled.push(format!("{}\n", cond.option));
                    }
                } else if !exclusive {
                    for v in &cond.values {
                        if !values.contains(v) {
                            values.push(v.clone());
                        }
                    }
                }
            }
        }
        if let Some(ref opt) = option {
            if !values.is_empty() {
                for v in &values {
                    assembled.push(format!("{opt}{sep}{v}\n"));
                }
            } else if allow_no_value {
                assembled.push(format!("{opt}\n"));
            } else {
                msg = "only section added".to_string();
            }
        } else {
            msg = "only section added".to_string();
        }
        changed = true;
    }

    let after_text = assembled.concat();
    out.msg = Some(msg);

    if changed {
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
            if backup && existed {
                let backup_path = format_backup_path(&effective_write_path);
                let existing_mode = if ctx.transport.is_none() {
                    resolve_target_path(&effective_write_path, ctx.target_root, ctx.base_dir)
                        .ok()
                        .and_then(|p| current_mode(&p).ok())
                } else {
                    None
                };
                write_target_bytes(&backup_path, before_text.as_bytes(), existing_mode, ctx)?;
                out.data
                    .insert("backup_file".to_string(), Value::String(backup_path));
            }
            if !follow && ctx.transport.is_none() {
                let target =
                    resolve_target_path(&effective_write_path, ctx.target_root, ctx.base_dir)?;
                if fs::symlink_metadata(&target).is_ok_and(|m| m.file_type().is_symlink()) {
                    fs::remove_file(&target)
                        .map_err(|e| AnsibleError::io(target.display().to_string(), e))?;
                }
            }
            write_target_bytes(
                &effective_write_path,
                after_text.as_bytes(),
                desired_mode,
                ctx,
            )?;
        }
    } else if let Some(mode) = desired_mode {
        if ensure_target_mode(&effective_write_path, mode, ctx)? {
            out.changed = true;
        }
    }

    Ok(out)
}

// ---------- Module: tempfile ----------

fn mod_tempfile(
    args: &Map<String, Value>,
    ctx: &ModuleContext<'_>,
) -> Result<ModuleOutput, AnsibleError> {
    let state = get_str_arg(args, &["state"]).unwrap_or_else(|| "file".to_string());
    if state != "file" && state != "directory" {
        return Ok(ModuleOutput::failed(format!(
            "invalid state '{state}' for tempfile (expected 'file' or 'directory')"
        )));
    }
    let prefix = get_str_arg(args, &["prefix"]).unwrap_or_else(|| "ansible.".to_string());
    let suffix = get_str_arg(args, &["suffix"]).unwrap_or_default();
    let base_dir_arg = get_str_arg(args, &["path"]);

    let seq = TEMPFILE_COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    let name = format!("{prefix}{seq:04x}{nanos:06x}{suffix}");

    if let Some(transport) = ctx.transport {
        let remote_parent = base_dir_arg
            .as_deref()
            .unwrap_or("/tmp")
            .trim_end_matches('/');
        let remote_parent_clean = if remote_parent.is_empty() {
            "/"
        } else {
            remote_parent
        };
        let reported_path = if remote_parent_clean == "/" {
            format!("/{name}")
        } else {
            format!("{remote_parent_clean}/{name}")
        };

        let mut out = ModuleOutput::ok();
        out.changed = true;
        out.data
            .insert("path".to_string(), Value::String(reported_path.clone()));
        out.data
            .insert("state".to_string(), Value::String(state.clone()));

        if !ctx.check_mode {
            let parent_path = Path::new(remote_parent_clean);
            let target_path = Path::new(&reported_path);
            match state.as_str() {
                "file" => {
                    transport.mkdir_all(parent_path, None, ctx.use_become, ctx.become_user)?;
                    transport.write_file(
                        target_path,
                        b"",
                        Some(0o600),
                        ctx.use_become,
                        ctx.become_user,
                    )?;
                }
                "directory" => {
                    transport.mkdir_all(
                        target_path,
                        Some(0o700),
                        ctx.use_become,
                        ctx.become_user,
                    )?;
                }
                _ => {}
            }
        }
        return Ok(out);
    }

    let parent_dir = match &base_dir_arg {
        Some(p) => resolve_target_path(p, ctx.target_root, ctx.base_dir)?,
        None => match ctx.target_root {
            Some(root) => root.join("tmp"),
            None => std::env::temp_dir(),
        },
    };

    let created_path = parent_dir.join(&name);

    // Compute the reported path (relative to target_root if sandboxed, matching Ansible target paths).
    let reported_path = match (&base_dir_arg, ctx.target_root) {
        (Some(p), Some(_)) => {
            let trimmed = p.trim_end_matches('/');
            format!("{trimmed}/{name}")
        }
        (None, Some(_)) => format!("/tmp/{name}"),
        _ => created_path.display().to_string(),
    };

    let mut out = ModuleOutput::ok();
    out.changed = true;
    out.data
        .insert("path".to_string(), Value::String(reported_path));
    out.data
        .insert("state".to_string(), Value::String(state.clone()));

    if !ctx.check_mode {
        if !parent_dir.exists() {
            fs::create_dir_all(&parent_dir)
                .map_err(|e| AnsibleError::io(parent_dir.display().to_string(), e))?;
        }
        match state.as_str() {
            "file" => {
                fs::write(&created_path, b"")
                    .map_err(|e| AnsibleError::io(created_path.display().to_string(), e))?;
                let _ = apply_mode(&created_path, 0o600, false);
            }
            "directory" => {
                fs::create_dir_all(&created_path)
                    .map_err(|e| AnsibleError::io(created_path.display().to_string(), e))?;
                let _ = apply_mode(&created_path, 0o700, false);
            }
            _ => {}
        }
    }

    Ok(out)
}

// ---------- Module: fail ----------

fn mod_fail(args: &Map<String, Value>) -> Result<ModuleOutput, AnsibleError> {
    let msg =
        get_str_arg(args, &["msg"]).unwrap_or_else(|| "Failed as requested from task".to_string());
    Ok(ModuleOutput::failed(msg))
}

// ---------- Module: setup / gather_facts ----------

fn mod_gather_facts(
    args: &Map<String, Value>,
    ctx: &ModuleContext<'_>,
) -> Result<ModuleOutput, AnsibleError> {
    let fact_path_arg = get_str_arg(args, &["fact_path"]);
    let filter_patterns: Vec<String> = match args.get("filter") {
        Some(Value::String(s)) if !s.trim().is_empty() => vec![s.trim().to_string()],
        Some(Value::Array(arr)) => arr
            .iter()
            .filter_map(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect(),
        _ => Vec::new(),
    };

    let gathered_raw = if let Some(transport) = ctx.transport {
        facts::gather_remote_facts(
            transport,
            ctx.inventory_host,
            fact_path_arg.as_deref(),
            ctx.use_become,
            ctx.become_user,
        )?
    } else {
        let resolved_fp = match &fact_path_arg {
            Some(fp) => resolve_target_path(fp, ctx.target_root, ctx.base_dir)?,
            None => match ctx.target_root {
                Some(root) => root.join(facts::DEFAULT_FACT_PATH.trim_start_matches('/')),
                None => PathBuf::from(facts::DEFAULT_FACT_PATH),
            },
        };
        facts::gather_local_facts_with_options(
            ctx.inventory_host,
            Some(&resolved_fp),
            ctx.allow_commands,
        )
    };

    let gathered = facts::filter_facts(gathered_raw, &filter_patterns);

    let mut out = ModuleOutput::ok();
    let mut nested = Map::new();
    let mut returned_facts = Map::new();
    for (k, v) in gathered {
        let top_key = if k.starts_with("ansible_") {
            k.clone()
        } else {
            format!("ansible_{k}")
        };
        out.facts.insert(top_key.clone(), v.clone());
        returned_facts.insert(top_key, v.clone());
        nested.insert(k, v);
    }
    out.facts
        .insert("ansible_facts".to_string(), Value::Object(nested));
    out.data
        .insert("ansible_facts".to_string(), Value::Object(returned_facts));
    Ok(out)
}

// ---------- Module: uri (pure Rust HTTP/1.1 client) ----------

fn mod_uri(
    args: &Map<String, Value>,
    ctx: &ModuleContext<'_>,
) -> Result<ModuleOutput, AnsibleError> {
    let Some(url) = get_str_arg(args, &["url"]) else {
        return Ok(ModuleOutput::failed("uri module requires 'url'"));
    };
    let method = get_str_arg(args, &["method"])
        .unwrap_or_else(|| "GET".to_string())
        .to_ascii_uppercase();
    let return_content = get_bool_arg(args, "return_content", false);
    let body_format = get_str_arg(args, &["body_format"]).unwrap_or_else(|| "raw".to_string());
    let dest_arg = get_str_arg(args, &["dest"]);
    let creates = get_str_arg(args, &["creates"]);
    let removes = get_str_arg(args, &["removes"]);
    let timeout_secs = args.get("timeout").and_then(|v| v.as_u64()).unwrap_or(30);

    if let Some(c) = creates {
        let p = resolve_target_path(&c, ctx.target_root, ctx.base_dir)?;
        if p.exists() {
            return Ok(ModuleOutput::skipped(format!(
                "skipped, since '{c}' exists"
            )));
        }
    }
    if let Some(r) = removes {
        let p = resolve_target_path(&r, ctx.target_root, ctx.base_dir)?;
        if !p.exists() {
            return Ok(ModuleOutput::skipped(format!(
                "skipped, since '{r}' does not exist"
            )));
        }
    }

    let allowed_codes = parse_status_codes(args.get("status_code"));

    let mut headers: BTreeMap<String, String> = BTreeMap::new();
    if let Some(Value::Object(hmap)) = args.get("headers") {
        for (k, v) in hmap {
            headers.insert(k.clone(), value_to_string(v));
        }
    }

    let body_bytes: Vec<u8> = match args.get("body") {
        Some(v) if !v.is_null() => {
            if body_format.eq_ignore_ascii_case("json") {
                if !headers
                    .keys()
                    .any(|k| k.eq_ignore_ascii_case("content-type"))
                {
                    headers.insert("Content-Type".to_string(), "application/json".to_string());
                }
                match v {
                    Value::String(s) => s.as_bytes().to_vec(),
                    other => serde_json::to_vec(other)?,
                }
            } else {
                value_to_string(v).into_bytes()
            }
        }
        _ => Vec::new(),
    };

    let (host, port, path_and_query) = match validate_http_target("uri", &url, &headers) {
        Ok(parts) => parts,
        Err(msg) => return Ok(ModuleOutput::failed(msg)),
    };

    if ctx.check_mode && dest_arg.is_some() {
        let mut out = ModuleOutput::ok();
        out.changed = true;
        out.data.insert("url".to_string(), Value::String(url));
        return Ok(out);
    }

    let resp = match send_http_request(
        &host,
        port,
        &method,
        &path_and_query,
        &headers,
        &body_bytes,
        Duration::from_secs(timeout_secs),
    ) {
        Ok(r) => r,
        Err(e) => return Ok(ModuleOutput::failed(e.to_string())),
    };

    let status_ok = allowed_codes.contains(&resp.status);
    let mut out = ModuleOutput::ok();
    out.failed = !status_ok;
    out.msg = Some(format!("OK ({} bytes)", resp.body.len()));
    if !status_ok {
        out.msg = Some(format!(
            "Status code was {} and not {:?}: HTTP {}",
            resp.status, allowed_codes, resp.status_text
        ));
    }

    out.data
        .insert("status".to_string(), Value::Number(resp.status.into()));
    out.data.insert("url".to_string(), Value::String(url));
    for (hk, hv) in &resp.headers {
        out.data.insert(
            hk.to_ascii_lowercase().replace('-', "_"),
            Value::String(hv.clone()),
        );
    }

    let body_str = String::from_utf8_lossy(&resp.body).into_owned();
    if return_content {
        out.data
            .insert("content".to_string(), Value::String(body_str.clone()));
    }
    let is_json_ct = resp.headers.iter().any(|(k, v)| {
        k.eq_ignore_ascii_case("content-type") && v.to_ascii_lowercase().contains("json")
    });
    if is_json_ct
        || body_str.trim_start().starts_with('{')
        || body_str.trim_start().starts_with('[')
    {
        if let Ok(parsed_json) = serde_json::from_str::<Value>(&body_str) {
            out.data.insert("json".to_string(), parsed_json);
        }
    }

    if let Some(raw_dest) = dest_arg {
        let dest_path = resolve_target_path(&raw_dest, ctx.target_root, ctx.base_dir)?;
        let existing = fs::read(&dest_path).ok();
        if existing.as_deref() != Some(resp.body.as_slice()) {
            out.changed = true;
            if !ctx.check_mode {
                if let Some(parent) = dest_path.parent() {
                    if !parent.exists() {
                        fs::create_dir_all(parent)
                            .map_err(|e| AnsibleError::io(parent.display().to_string(), e))?;
                    }
                }
                fs::write(&dest_path, &resp.body)
                    .map_err(|e| AnsibleError::io(dest_path.display().to_string(), e))?;
            }
        }
        out.data.insert("path".to_string(), Value::String(raw_dest));
    }

    Ok(out)
}

fn parse_status_codes(val: Option<&Value>) -> Vec<u16> {
    match val {
        None | Some(Value::Null) => vec![200],
        Some(Value::Number(n)) => n
            .as_u64()
            .and_then(|u| u16::try_from(u).ok())
            .map(|c| vec![c])
            .unwrap_or_else(|| vec![200]),
        Some(Value::String(s)) => s
            .parse::<u16>()
            .map(|c| vec![c])
            .unwrap_or_else(|_| vec![200]),
        Some(Value::Array(arr)) => {
            let codes: Vec<u16> = arr
                .iter()
                .filter_map(|v| {
                    v.as_u64()
                        .and_then(|u| u16::try_from(u).ok())
                        .or_else(|| v.as_str().and_then(|s| s.parse::<u16>().ok()))
                })
                .collect();
            if codes.is_empty() {
                vec![200]
            } else {
                codes
            }
        }
        _ => vec![200],
    }
}

fn is_blocked_ssrf_host(host: &str) -> bool {
    let lower = host
        .trim_matches(|c| c == '[' || c == ']')
        .to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "169.254.169.254"
            | "169.254.170.2"
            | "metadata.google.internal"
            | "metadata.goog"
            | "100.100.100.200"
            | "fd00:ec2::254"
            | "0.0.0.0"
            | "::"
    ) || lower.starts_with("169.254.")
}

fn validate_http_target(
    module: &str,
    url: &str,
    headers: &BTreeMap<String, String>,
) -> Result<(String, u16, String), String> {
    if url.contains('\r') || url.contains('\n') || url.contains('\0') {
        return Err(format!(
            "{module}: URL contains forbidden control characters (CRLF/NUL)"
        ));
    }
    for (k, v) in headers {
        if k.contains('\r')
            || k.contains('\n')
            || k.contains('\0')
            || v.contains('\r')
            || v.contains('\n')
            || v.contains('\0')
        {
            return Err(format!(
                "{module}: HTTP header '{k}' contains forbidden control characters"
            ));
        }
    }
    let (host, port, path) = parse_http_url(url).map_err(|e| e.to_string())?;
    if is_blocked_ssrf_host(&host) {
        return Err(format!(
            "{module}: blocked SSRF target host '{host}' (cloud metadata / unspecified address)"
        ));
    }
    Ok((host, port, path))
}

fn parse_http_url(url: &str) -> Result<(String, u16, String), AnsibleError> {
    let Some(rest) = url.strip_prefix("http://") else {
        return Err(AnsibleError::module(
            "uri",
            format!("unsupported URL scheme in '{url}' (expected http://)"),
        ));
    };
    let (authority, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    if authority.contains('@') {
        return Err(AnsibleError::module(
            "uri",
            format!("embedded credentials/authority '@' not allowed in URL '{url}'"),
        ));
    }
    let (host, port) = if authority.starts_with('[') {
        // Bracketed IPv6 literal, e.g. [::1]:8080 or [::1]
        let Some(end_bracket) = authority.find(']') else {
            return Err(AnsibleError::module(
                "uri",
                format!("unclosed IPv6 bracket in URL '{url}'"),
            ));
        };
        let ipv6_host = &authority[..=end_bracket];
        let after = &authority[end_bracket + 1..];
        let port = if let Some(p_str) = after.strip_prefix(':') {
            p_str.parse::<u16>().map_err(|e| {
                AnsibleError::module("uri", format!("invalid port '{p_str}' in URL '{url}': {e}"))
            })?
        } else if after.is_empty() {
            80
        } else {
            return Err(AnsibleError::module(
                "uri",
                format!("malformed IPv6 authority in URL '{url}'"),
            ));
        };
        (ipv6_host.to_string(), port)
    } else if let Some((h, p_str)) = authority.rsplit_once(':') {
        let port = p_str.parse::<u16>().map_err(|e| {
            AnsibleError::module("uri", format!("invalid port '{p_str}' in URL '{url}': {e}"))
        })?;
        (h.to_string(), port)
    } else {
        (authority.to_string(), 80)
    };
    if host.is_empty() {
        return Err(AnsibleError::module(
            "uri",
            format!("missing host in URL '{url}'"),
        ));
    }
    Ok((host, port, path.to_string()))
}

struct HttpResponse {
    status: u16,
    status_text: String,
    headers: BTreeMap<String, String>,
    body: Vec<u8>,
}

fn send_http_request(
    host: &str,
    port: u16,
    method: &str,
    path: &str,
    headers: &BTreeMap<String, String>,
    body: &[u8],
    timeout: Duration,
) -> Result<HttpResponse, AnsibleError> {
    if method.is_empty() || !method.bytes().all(|b| b.is_ascii_uppercase()) {
        return Err(AnsibleError::module(
            "uri",
            format!("invalid HTTP method '{method}'"),
        ));
    }
    let addr = format!("{host}:{port}");
    let sock_addr = addr
        .to_socket_addrs()
        .map_err(|e| AnsibleError::module("uri", format!("failed to resolve '{addr}': {e}")))?
        .next()
        .ok_or_else(|| AnsibleError::module("uri", format!("no address resolved for '{addr}'")))?;
    let mut stream = TcpStream::connect_timeout(&sock_addr, timeout)
        .map_err(|e| AnsibleError::module("uri", format!("failed to connect to '{addr}': {e}")))?;
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));

    let mut req = format!(
        "{method} {path} HTTP/1.1\r\nHost: {host}:{port}\r\nUser-Agent: ansible-rs\r\nConnection: close\r\n"
    );
    if !body.is_empty() {
        req.push_str(&format!("Content-Length: {}\r\n", body.len()));
    }
    for (k, v) in headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    req.push_str("\r\n");

    stream
        .write_all(req.as_bytes())
        .map_err(|e| AnsibleError::module("uri", format!("HTTP write failed: {e}")))?;
    if !body.is_empty() {
        stream
            .write_all(body)
            .map_err(|e| AnsibleError::module("uri", format!("HTTP body write failed: {e}")))?;
    }
    let _ = stream.flush();

    let mut raw = Vec::new();
    stream
        .read_to_end(&mut raw)
        .map_err(|e| AnsibleError::module("uri", format!("HTTP read failed: {e}")))?;

    let split_pos = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or_else(|| {
            AnsibleError::module("uri", "malformed HTTP response: missing header terminator")
        })?;
    let header_bytes = raw.get(..split_pos).unwrap_or(&[]);
    let body_raw = raw.get(split_pos + 4..).unwrap_or(&[]);

    let header_str = String::from_utf8_lossy(header_bytes);
    let mut hlines = header_str.lines();
    let status_line = hlines.next().unwrap_or("");
    let mut sp = status_line.splitn(3, ' ');
    let _http_ver = sp.next();
    let status: u16 = sp
        .next()
        .and_then(|s| s.parse::<u16>().ok())
        .ok_or_else(|| {
            AnsibleError::module("uri", format!("invalid HTTP status line '{status_line}'"))
        })?;
    let status_text = sp.next().unwrap_or("").trim().to_string();

    let mut resp_headers = BTreeMap::new();
    let mut is_chunked = false;
    for line in hlines {
        if let Some((k, v)) = line.split_once(':') {
            let key = k.trim().to_string();
            let val = v.trim().to_string();
            if key.eq_ignore_ascii_case("transfer-encoding")
                && val.to_ascii_lowercase().contains("chunked")
            {
                is_chunked = true;
            }
            resp_headers.insert(key, val);
        }
    }

    let decoded_body = if is_chunked {
        decode_chunked(body_raw)
    } else {
        body_raw.to_vec()
    };

    Ok(HttpResponse {
        status,
        status_text,
        headers: resp_headers,
        body: decoded_body,
    })
}

fn decode_chunked(mut data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    while let Some(crlf) = data.windows(2).position(|w| w == b"\r\n") {
        let size_line = String::from_utf8_lossy(data.get(..crlf).unwrap_or(&[]));
        let size_hex = size_line.split(';').next().unwrap_or("").trim();
        let Ok(chunk_size) = usize::from_str_radix(size_hex, 16) else {
            break;
        };
        data = data.get(crlf + 2..).unwrap_or(&[]);
        if chunk_size == 0 {
            break;
        }
        let take = chunk_size.min(data.len());
        out.extend_from_slice(data.get(..take).unwrap_or(&[]));
        data = data.get(take..).unwrap_or(&[]);
        if data.starts_with(b"\r\n") {
            data = data.get(2..).unwrap_or(&[]);
        }
    }
    out
}

// ---------- Module: fetch ----------

fn mod_fetch(
    args: &Map<String, Value>,
    ctx: &ModuleContext<'_>,
) -> Result<ModuleOutput, AnsibleError> {
    let Some(raw_src) = get_str_arg(args, &["src"]) else {
        return Ok(ModuleOutput::failed("fetch module requires 'src'"));
    };
    let Some(raw_dest) = get_str_arg(args, &["dest"]) else {
        return Ok(ModuleOutput::failed("fetch module requires 'dest'"));
    };
    let flat = get_bool_arg(args, "flat", false);
    let fail_on_missing = get_bool_arg(args, "fail_on_missing", true);

    let src_is_dir = if let Some(transport) = ctx.transport {
        transport
            .stat_path(Path::new(&raw_src), false, ctx.use_become, ctx.become_user)?
            .isdir
    } else {
        resolve_target_path(&raw_src, ctx.target_root, ctx.base_dir)?.is_dir()
    };
    if src_is_dir {
        if fail_on_missing {
            return Ok(ModuleOutput::failed(format!(
                "remote file '{raw_src}' is a directory, fetch cannot work on directories"
            )));
        }
        let mut out = ModuleOutput::ok();
        out.msg = Some(format!(
            "remote file '{raw_src}' is a directory, fetch cannot work on directories"
        ));
        out.data.insert("file".to_string(), Value::String(raw_src));
        return Ok(out);
    }

    let src_bytes_opt = read_target_bytes(&raw_src, ctx)?;
    let Some(src_bytes) = src_bytes_opt else {
        if fail_on_missing {
            return Ok(ModuleOutput::failed(format!(
                "file not found, use fail_on_missing=false to ignore: '{raw_src}'"
            )));
        }
        let mut out = ModuleOutput::ok();
        out.msg = Some(format!(
            "the remote file '{raw_src}' does not exist, not transferring"
        ));
        out.data.insert("file".to_string(), Value::String(raw_src));
        return Ok(out);
    };

    let dest_rel = if flat {
        if raw_dest.ends_with('/') {
            let base_name = Path::new(&raw_src)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("fetched");
            format!("{raw_dest}{base_name}")
        } else {
            raw_dest.clone()
        }
    } else {
        let stripped_src = raw_src.trim_start_matches('/');
        format!(
            "{}/{}/{}",
            raw_dest.trim_end_matches('/'),
            ctx.inventory_host,
            stripped_src
        )
    };

    let local_dest = resolve_target_path(&dest_rel, ctx.target_root, ctx.base_dir)?;
    let checksum = sha256_hex(&src_bytes);
    let existing = fs::read(&local_dest).ok();

    let mut out = ModuleOutput::ok();
    out.data.insert("file".to_string(), Value::String(raw_src));
    out.data.insert("dest".to_string(), Value::String(dest_rel));
    out.data
        .insert("checksum".to_string(), Value::String(checksum.clone()));
    out.data
        .insert("remote_checksum".to_string(), Value::String(checksum));

    if existing.as_deref() != Some(src_bytes.as_slice()) {
        out.changed = true;
        if !ctx.check_mode {
            if let Some(parent) = local_dest.parent() {
                if !parent.exists() {
                    fs::create_dir_all(parent)
                        .map_err(|e| AnsibleError::io(parent.display().to_string(), e))?;
                }
            }
            fs::write(&local_dest, &src_bytes)
                .map_err(|e| AnsibleError::io(local_dest.display().to_string(), e))?;
        }
    }

    Ok(out)
}

// ---------- Module: slurp ----------

fn mod_slurp(
    args: &Map<String, Value>,
    ctx: &ModuleContext<'_>,
) -> Result<ModuleOutput, AnsibleError> {
    let Some(raw_src) = get_str_arg(args, &["src", "path"]) else {
        return Ok(ModuleOutput::failed("slurp module requires 'src'"));
    };

    let bytes_opt = if let Some(transport) = ctx.transport {
        let st =
            transport.stat_path(Path::new(&raw_src), false, ctx.use_become, ctx.become_user)?;
        if !st.exists {
            None
        } else if st.isdir {
            return Ok(ModuleOutput::failed(format!(
                "source '{raw_src}' is a directory, cannot slurp"
            )));
        } else {
            transport.read_file(Path::new(&raw_src), ctx.use_become, ctx.become_user)?
        }
    } else {
        let target = resolve_target_path(&raw_src, ctx.target_root, ctx.base_dir)?;
        if !target.exists() {
            None
        } else if target.is_dir() {
            return Ok(ModuleOutput::failed(format!(
                "source '{raw_src}' is a directory, cannot slurp"
            )));
        } else {
            Some(fs::read(&target).map_err(|e| AnsibleError::io(target.display().to_string(), e))?)
        }
    };

    let Some(bytes) = bytes_opt else {
        return Ok(ModuleOutput::failed(format!("file not found: '{raw_src}'")));
    };

    let encoded = BASE64_STD.encode(&bytes);
    let mut out = ModuleOutput::ok();
    out.data
        .insert("content".to_string(), Value::String(encoded));
    out.data
        .insert("encoding".to_string(), Value::String("base64".to_string()));
    out.data
        .insert("source".to_string(), Value::String(raw_src));
    Ok(out)
}

// ---------- Module: find ----------

fn mod_find(
    args: &Map<String, Value>,
    ctx: &ModuleContext<'_>,
) -> Result<ModuleOutput, AnsibleError> {
    let paths = extract_find_str_list(args.get("paths").or_else(|| args.get("path")), false);
    if paths.is_empty() {
        return Ok(ModuleOutput::failed("find module requires 'paths'"));
    }

    let patterns = extract_find_str_list(args.get("patterns"), true);
    let excludes = extract_find_str_list(args.get("excludes"), true);
    let use_regex = get_bool_arg(args, "use_regex", false);
    let file_type = get_str_arg(args, &["file_type"]).unwrap_or_else(|| "file".to_string());
    let recurse = get_bool_arg(args, "recurse", false);
    let hidden = get_bool_arg(args, "hidden", false);
    let max_depth = args
        .get("depth")
        .and_then(|v| v.as_u64().and_then(|n| usize::try_from(n).ok()));
    let size_filter = match get_str_arg(args, &["size"]) {
        Some(s) => Some(parse_find_size(&s)?),
        None => None,
    };
    let age_filter = match get_str_arg(args, &["age"]) {
        Some(s) => Some(parse_find_age(&s)?),
        None => None,
    };
    let contains_re = match get_str_arg(args, &["contains"]) {
        Some(pat) => Some(Regex::new(&pat)?),
        None => None,
    };

    let pattern_res: Vec<Regex> = if patterns.is_empty() {
        Vec::new()
    } else {
        let mut compiled = Vec::with_capacity(patterns.len());
        for p in &patterns {
            compiled.push(compile_find_pattern(p, use_regex)?);
        }
        compiled
    };
    let exclude_res: Vec<Regex> = {
        let mut compiled = Vec::with_capacity(excludes.len());
        for p in &excludes {
            compiled.push(compile_find_pattern(p, use_regex)?);
        }
        compiled
    };

    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0);

    let cfg = FindWalkConfig {
        pattern_res: &pattern_res,
        exclude_res: &exclude_res,
        file_type: &file_type,
        recurse,
        hidden,
        max_depth,
        size_filter,
        age_filter,
        contains_re: contains_re.as_ref(),
        now_secs,
        target_root: ctx.target_root,
    };

    let mut matched_entries: Vec<(String, Value)> = Vec::new();
    let mut examined: usize = 0;

    if let Some(transport) = ctx.transport {
        for raw_p in &paths {
            let remote_dir = Path::new(raw_p);
            let st = transport.stat_path(remote_dir, false, ctx.use_become, ctx.become_user)?;
            if !st.exists || !st.isdir {
                continue;
            }
            walk_find_remote_dir(
                transport,
                remote_dir,
                1,
                &cfg,
                ctx.use_become,
                ctx.become_user,
                &mut examined,
                &mut matched_entries,
            )?;
        }
    } else {
        for raw_p in &paths {
            let dir = resolve_target_path(raw_p, ctx.target_root, ctx.base_dir)?;
            if !dir.is_dir() {
                continue;
            }
            walk_find_dir(&dir, 1, &cfg, &mut examined, &mut matched_entries)?;
        }
    }

    matched_entries.sort_by(|a, b| a.0.cmp(&b.0));
    let files: Vec<Value> = matched_entries.into_iter().map(|(_, v)| v).collect();
    let matched_count = files.len();

    let mut out = ModuleOutput::ok();
    out.data.insert("files".to_string(), Value::Array(files));
    out.data
        .insert("matched".to_string(), Value::Number(matched_count.into()));
    out.data
        .insert("examined".to_string(), Value::Number(examined.into()));
    out.msg = Some(format!(
        "All paths examined ({examined} examined, {matched_count} matched)"
    ));
    Ok(out)
}

struct FindWalkConfig<'a> {
    pattern_res: &'a [Regex],
    exclude_res: &'a [Regex],
    file_type: &'a str,
    recurse: bool,
    hidden: bool,
    max_depth: Option<usize>,
    size_filter: Option<(bool, u64)>, // (is_max/negative, bytes)
    age_filter: Option<(bool, f64)>,  // (is_max/negative, seconds)
    contains_re: Option<&'a Regex>,
    now_secs: f64,
    target_root: Option<&'a Path>,
}

fn walk_find_dir(
    dir: &Path,
    depth: usize,
    cfg: &FindWalkConfig<'_>,
    examined: &mut usize,
    matched: &mut Vec<(String, Value)>,
) -> Result<(), AnsibleError> {
    let entries = fs::read_dir(dir).map_err(|e| AnsibleError::io(dir.display().to_string(), e))?;
    let mut children: Vec<PathBuf> = Vec::new();
    for entry in entries {
        let Ok(e) = entry else {
            continue;
        };
        children.push(e.path());
    }
    children.sort();

    for path in children {
        let Some(fname) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if !cfg.hidden && fname.starts_with('.') {
            continue;
        }
        *examined += 1;

        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        let ft = meta.file_type();
        let is_dir = ft.is_dir();
        let is_reg = ft.is_file();
        let is_lnk = ft.is_symlink();

        let type_matches = match cfg.file_type {
            "file" => is_reg,
            "directory" => is_dir,
            "link" => is_lnk,
            "any" => true,
            _ => is_reg,
        };

        let name_included =
            cfg.pattern_res.is_empty() || cfg.pattern_res.iter().any(|r| r.is_match(fname));
        let name_excluded = cfg.exclude_res.iter().any(|r| r.is_match(fname));

        if type_matches && name_included && !name_excluded {
            let size_ok = match cfg.size_filter {
                Some((is_max, limit)) => {
                    if !is_reg {
                        false
                    } else if is_max {
                        meta.len() <= limit
                    } else {
                        meta.len() >= limit
                    }
                }
                None => true,
            };

            let mtime_secs = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs_f64())
                .unwrap_or(0.0);

            let age_ok = match cfg.age_filter {
                Some((is_max, secs)) => {
                    let file_age = (cfg.now_secs - mtime_secs).max(0.0);
                    if is_max {
                        file_age <= secs
                    } else {
                        file_age >= secs
                    }
                }
                None => true,
            };

            let contains_ok = match cfg.contains_re {
                Some(re) if is_reg => fs::read_to_string(&path)
                    .map(|txt| re.is_match(&txt))
                    .unwrap_or(false),
                Some(_) => false,
                None => true,
            };

            if size_ok && age_ok && contains_ok {
                let reported_path = match cfg.target_root {
                    Some(root) => match path.strip_prefix(root) {
                        Ok(rel) => format!("/{}", rel.display()),
                        Err(_) => path.display().to_string(),
                    },
                    None => path.display().to_string(),
                };
                let mut obj = Map::new();
                obj.insert("path".to_string(), Value::String(reported_path.clone()));
                obj.insert("isdir".to_string(), Value::Bool(is_dir));
                obj.insert("isreg".to_string(), Value::Bool(is_reg));
                obj.insert("islnk".to_string(), Value::Bool(is_lnk));
                obj.insert("size".to_string(), Value::Number(meta.len().into()));
                if let Some(num) = serde_json::Number::from_f64(mtime_secs) {
                    obj.insert("mtime".to_string(), Value::Number(num));
                }
                #[cfg(unix)]
                {
                    let mode_str = format!("{:04o}", meta.permissions().mode() & 0o7777);
                    obj.insert("mode".to_string(), Value::String(mode_str));
                }
                matched.push((reported_path, Value::Object(obj)));
            }
        }

        if is_dir && cfg.recurse && cfg.max_depth.is_none_or(|md| depth < md) {
            walk_find_dir(&path, depth + 1, cfg, examined, matched)?;
        }
    }

    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn walk_find_remote_dir(
    transport: &dyn Transport,
    dir: &Path,
    depth: usize,
    cfg: &FindWalkConfig<'_>,
    use_become: bool,
    become_user: Option<&str>,
    examined: &mut usize,
    matched: &mut Vec<(String, Value)>,
) -> Result<(), AnsibleError> {
    let entries: Vec<RemoteDirEntry> = transport.list_dir(dir, use_become, become_user)?;
    for entry in entries {
        if !cfg.hidden && entry.name.starts_with('.') {
            continue;
        }
        *examined += 1;

        let type_matches = match cfg.file_type {
            "file" => entry.isreg,
            "directory" => entry.isdir,
            "link" => entry.islnk,
            "any" => true,
            _ => entry.isreg,
        };

        let name_included =
            cfg.pattern_res.is_empty() || cfg.pattern_res.iter().any(|r| r.is_match(&entry.name));
        let name_excluded = cfg.exclude_res.iter().any(|r| r.is_match(&entry.name));

        if type_matches && name_included && !name_excluded {
            let size_ok = match cfg.size_filter {
                Some((is_max, limit)) => {
                    if !entry.isreg {
                        false
                    } else if is_max {
                        entry.size <= limit
                    } else {
                        entry.size >= limit
                    }
                }
                None => true,
            };

            let age_ok = match cfg.age_filter {
                Some((is_max, secs)) => {
                    let file_age = (cfg.now_secs - entry.mtime).max(0.0);
                    if is_max {
                        file_age <= secs
                    } else {
                        file_age >= secs
                    }
                }
                None => true,
            };

            let contains_ok = match cfg.contains_re {
                Some(re) if entry.isreg => transport
                    .read_file(Path::new(&entry.path), use_become, become_user)?
                    .and_then(|bytes| String::from_utf8(bytes).ok())
                    .map(|txt| re.is_match(&txt))
                    .unwrap_or(false),
                Some(_) => false,
                None => true,
            };

            if size_ok && age_ok && contains_ok {
                let mut obj = Map::new();
                obj.insert("path".to_string(), Value::String(entry.path.clone()));
                obj.insert("isdir".to_string(), Value::Bool(entry.isdir));
                obj.insert("isreg".to_string(), Value::Bool(entry.isreg));
                obj.insert("islnk".to_string(), Value::Bool(entry.islnk));
                obj.insert("size".to_string(), Value::Number(entry.size.into()));
                if let Some(num) = serde_json::Number::from_f64(entry.mtime) {
                    obj.insert("mtime".to_string(), Value::Number(num));
                }
                obj.insert("mode".to_string(), Value::String(entry.mode.clone()));
                matched.push((entry.path.clone(), Value::Object(obj)));
            }
        }

        if entry.isdir && cfg.recurse && cfg.max_depth.is_none_or(|md| depth < md) {
            walk_find_remote_dir(
                transport,
                Path::new(&entry.path),
                depth + 1,
                cfg,
                use_become,
                become_user,
                examined,
                matched,
            )?;
        }
    }
    Ok(())
}

fn extract_find_str_list(val: Option<&Value>, split_commas: bool) -> Vec<String> {
    match val {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::String(s)) => {
            if split_commas {
                s.split(',')
                    .map(|p| p.trim().to_string())
                    .filter(|p| !p.is_empty())
                    .collect()
            } else if s.trim().is_empty() {
                Vec::new()
            } else {
                vec![s.clone()]
            }
        }
        Some(Value::Array(arr)) => arr
            .iter()
            .map(value_to_string)
            .filter(|s| !s.is_empty())
            .collect(),
        Some(other) => vec![value_to_string(other)],
    }
}

fn compile_find_pattern(pattern: &str, use_regex: bool) -> Result<Regex, AnsibleError> {
    if use_regex {
        return Ok(Regex::new(pattern)?);
    }
    let mut re_str = String::with_capacity(pattern.len() * 2 + 2);
    re_str.push('^');
    let chars: Vec<char> = pattern.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let ch = chars.get(i).copied().unwrap_or_default();
        match ch {
            '*' => re_str.push_str(".*"),
            '?' => re_str.push('.'),
            '[' => {
                re_str.push('[');
                i += 1;
                if chars.get(i).copied() == Some('!') {
                    re_str.push('^');
                    i += 1;
                }
                while let Some(&c) = chars.get(i) {
                    re_str.push(c);
                    i += 1;
                    if c == ']' {
                        break;
                    }
                }
                continue;
            }
            '.' | '+' | '(' | ')' | '|' | '^' | '$' | '{' | '}' | '\\' => {
                re_str.push('\\');
                re_str.push(ch);
            }
            other => re_str.push(other),
        }
        i += 1;
    }
    re_str.push('$');
    Ok(Regex::new(&re_str)?)
}

fn parse_find_size(spec: &str) -> Result<(bool, u64), AnsibleError> {
    let s = spec.trim();
    let (is_max, rest) = if let Some(r) = s.strip_prefix('-') {
        (true, r)
    } else if let Some(r) = s.strip_prefix('+') {
        (false, r)
    } else {
        (false, s)
    };
    let lower = rest.to_ascii_lowercase();
    let (num_str, mult): (&str, u64) = if let Some(n) = lower.strip_suffix('b') {
        (n, 1)
    } else if let Some(n) = lower.strip_suffix('k') {
        (n, 1024)
    } else if let Some(n) = lower.strip_suffix('m') {
        (n, 1024 * 1024)
    } else if let Some(n) = lower.strip_suffix('g') {
        (n, 1024 * 1024 * 1024)
    } else if let Some(n) = lower.strip_suffix('t') {
        (n, 1024u64 * 1024 * 1024 * 1024)
    } else {
        (lower.as_str(), 1)
    };
    let val = num_str.trim().parse::<u64>().map_err(|e| {
        AnsibleError::module("find", format!("invalid size specification '{spec}': {e}"))
    })?;
    Ok((is_max, val.saturating_mul(mult)))
}

fn parse_find_age(spec: &str) -> Result<(bool, f64), AnsibleError> {
    let s = spec.trim();
    let (is_max, rest) = if let Some(r) = s.strip_prefix('-') {
        (true, r)
    } else if let Some(r) = s.strip_prefix('+') {
        (false, r)
    } else {
        (false, s)
    };
    let lower = rest.to_ascii_lowercase();
    let (num_str, mult): (&str, f64) = if let Some(n) = lower.strip_suffix('s') {
        (n, 1.0)
    } else if let Some(n) = lower.strip_suffix('m') {
        (n, 60.0)
    } else if let Some(n) = lower.strip_suffix('h') {
        (n, 3600.0)
    } else if let Some(n) = lower.strip_suffix('d') {
        (n, 86400.0)
    } else if let Some(n) = lower.strip_suffix('w') {
        (n, 604800.0)
    } else {
        (lower.as_str(), 1.0)
    };
    let val = num_str.trim().parse::<f64>().map_err(|e| {
        AnsibleError::module("find", format!("invalid age specification '{spec}': {e}"))
    })?;
    Ok((is_max, val * mult))
}

// ---------- Module: unarchive ----------

struct EphemeralDir {
    path: PathBuf,
}

impl EphemeralDir {
    fn create(prefix: &str) -> Result<Self, AnsibleError> {
        let seq = TEMPFILE_COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("{prefix}-{}-{seq}", std::process::id()));
        fs::create_dir_all(&path).map_err(|e| AnsibleError::io(path.display().to_string(), e))?;
        Ok(Self { path })
    }
}

impl Drop for EphemeralDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

/// Strict zip-slip / path-traversal guard for archive member names.
/// Rejects absolute paths, Windows drive prefixes, NUL bytes, backslashes, and `..` parent traversal.
pub fn validate_archive_entry_path(raw_entry: &str) -> Result<(), String> {
    if raw_entry.contains('\0') {
        return Err(format!(
            "archive entry '{raw_entry}' contains forbidden NUL byte"
        ));
    }
    if raw_entry.starts_with('/') || raw_entry.starts_with('\\') {
        return Err(format!(
            "archive entry '{raw_entry}' uses an absolute path (path traversal rejected)"
        ));
    }
    if raw_entry.len() >= 2
        && raw_entry
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphabetic)
        && raw_entry.as_bytes().get(1) == Some(&b':')
    {
        return Err(format!(
            "archive entry '{raw_entry}' uses a drive-prefixed path (path traversal rejected)"
        ));
    }
    for segment in raw_entry.split(['/', '\\']) {
        if segment == ".." {
            return Err(format!(
                "archive entry '{raw_entry}' contains '..' parent traversal (zip-slip rejected)"
            ));
        }
    }
    Ok(())
}

/// Validate that a symlink at `entry_path` (relative to dest root) pointing to `target`
/// does not escape the destination root directory.
fn validate_archive_symlink_target(entry_path: &str, target: &str) -> Result<(), String> {
    if target.contains('\0') {
        return Err(format!(
            "archive symlink '{entry_path}' -> '{target}' contains forbidden NUL byte"
        ));
    }
    if target.starts_with('/') || target.starts_with('\\') {
        return Err(format!(
            "archive symlink '{entry_path}' -> '{target}' points to absolute path outside dest"
        ));
    }
    let mut depth: isize = 0;
    if let Some(parent) = Path::new(entry_path).parent() {
        for comp in parent.components() {
            if matches!(comp, Component::Normal(_)) {
                depth += 1;
            }
        }
    }
    for seg in target.split(['/', '\\']) {
        match seg {
            "" | "." => {}
            ".." => {
                depth -= 1;
                if depth < 0 {
                    return Err(format!(
                        "archive symlink '{entry_path}' -> '{target}' escapes destination root"
                    ));
                }
            }
            _ => depth += 1,
        }
    }
    Ok(())
}

fn read_u16_le(bytes: &[u8], offset: usize) -> Option<u16> {
    let slice = bytes.get(offset..offset.checked_add(2)?)?;
    Some(u16::from_le_bytes([*slice.first()?, *slice.get(1)?]))
}

fn read_u32_le(bytes: &[u8], offset: usize) -> Option<u32> {
    let slice = bytes.get(offset..offset.checked_add(4)?)?;
    Some(u32::from_le_bytes([
        *slice.first()?,
        *slice.get(1)?,
        *slice.get(2)?,
        *slice.get(3)?,
    ]))
}

/// Pure-Rust ZIP Central Directory + Local File Header inspector to block zip-slip before extraction.
fn inspect_zip_bytes_safe(data: &[u8], label: &str) -> Result<(), String> {
    if data.len() < 22 {
        return Err(format!(
            "archive '{label}' is too small to be a valid zip archive"
        ));
    }

    // Locate End of Central Directory record (PK\x05\x06) scanning backwards from EOF.
    let min_pos = data.len().saturating_sub(65_557);
    let mut eocd_pos: Option<usize> = None;
    let mut pos = data.len().saturating_sub(22);
    loop {
        if data.get(pos..pos + 4) == Some(b"PK\x05\x06") {
            eocd_pos = Some(pos);
            break;
        }
        if pos == min_pos {
            break;
        }
        pos -= 1;
    }

    let Some(eocd) = eocd_pos else {
        return Err(format!(
            "archive '{label}' is missing ZIP End of Central Directory header"
        ));
    };

    let entry_count = read_u16_le(data, eocd + 10).unwrap_or(0) as usize;
    let cd_size = read_u32_le(data, eocd + 12).unwrap_or(0) as usize;
    let cd_offset = read_u32_le(data, eocd + 16).unwrap_or(0) as usize;
    let cd_end = cd_offset
        .checked_add(cd_size)
        .filter(|&end| end <= data.len())
        .ok_or_else(|| "corrupt ZIP central directory bounds".to_string())?;

    let mut cursor = cd_offset;
    for _ in 0..entry_count {
        if cursor + 46 > cd_end || data.get(cursor..cursor + 4) != Some(b"PK\x01\x02") {
            return Err("corrupt ZIP central directory file header".to_string());
        }
        let name_len = read_u16_le(data, cursor + 28).unwrap_or(0) as usize;
        let extra_len = read_u16_le(data, cursor + 30).unwrap_or(0) as usize;
        let comment_len = read_u16_le(data, cursor + 32).unwrap_or(0) as usize;
        let ext_attrs = read_u32_le(data, cursor + 38).unwrap_or(0);
        let local_offset = read_u32_le(data, cursor + 42).unwrap_or(0) as usize;

        let name_end = cursor + 46 + name_len;
        let Some(name_bytes) = data.get(cursor + 46..name_end) else {
            return Err("truncated ZIP central directory filename".to_string());
        };
        let cd_name = String::from_utf8_lossy(name_bytes);
        validate_archive_entry_path(&cd_name)?;

        // Also validate matching local file header filename to prevent CD/LFH spoofing.
        if data.get(local_offset..local_offset + 4) == Some(b"PK\x03\x04") {
            let lh_name_len = read_u16_le(data, local_offset + 26).unwrap_or(0) as usize;
            let lh_extra_len = read_u16_le(data, local_offset + 28).unwrap_or(0) as usize;
            let lh_method = read_u16_le(data, local_offset + 8).unwrap_or(0);
            let lh_comp_size = read_u32_le(data, local_offset + 18).unwrap_or(0) as usize;
            if let Some(lh_name_bytes) =
                data.get(local_offset + 30..local_offset + 30 + lh_name_len)
            {
                let lh_name = String::from_utf8_lossy(lh_name_bytes);
                validate_archive_entry_path(&lh_name)?;
            }
            // Reject Unix symlinks inside ZIP archives whose target escapes dest.
            let unix_mode = (ext_attrs >> 16) & 0o170000;
            if unix_mode == 0o120000 {
                if lh_method == 0 {
                    let payload_start = local_offset + 30 + lh_name_len + lh_extra_len;
                    if let Some(target_bytes) =
                        data.get(payload_start..payload_start.saturating_add(lh_comp_size))
                    {
                        let target = String::from_utf8_lossy(target_bytes);
                        validate_archive_symlink_target(&cd_name, &target)?;
                    } else {
                        return Err(format!(
                            "zip archive symlink entry '{cd_name}' has unreadable target"
                        ));
                    }
                } else {
                    return Err(format!(
                        "zip archive entry '{cd_name}' is a compressed symlink (rejected for safety)"
                    ));
                }
            }
        }

        cursor = name_end + extra_len + comment_len;
    }
    Ok(())
}

#[derive(Debug, Clone)]
enum DecodedEntryKind {
    Dir,
    File(Vec<u8>),
    Symlink(String),
}

#[derive(Debug, Clone)]
struct DecodedArchiveEntry {
    rel_path: String,
    kind: DecodedEntryKind,
    unix_mode: Option<u32>,
    is_zip: bool,
}

fn normalize_archive_rel_path(raw: &str) -> String {
    let mut s = raw.trim();
    while let Some(stripped) = s.strip_prefix("./") {
        s = stripped;
    }
    s = s.trim_end_matches('/');
    s.to_string()
}

fn decode_tar_bytes(tar_bytes: &[u8], label: &str) -> Result<Vec<DecodedArchiveEntry>, String> {
    let mut archive = TarArchive::new(Cursor::new(tar_bytes));
    let entries = archive
        .entries()
        .map_err(|e| format!("failed to read tar entries from '{label}': {e}"))?;
    let mut out = Vec::new();
    for entry_res in entries {
        let mut entry = entry_res.map_err(|e| format!("corrupt tar entry in '{label}': {e}"))?;
        let raw_path = entry
            .path()
            .map_err(|e| format!("invalid tar entry path in '{label}': {e}"))?
            .to_string_lossy()
            .into_owned();
        if raw_path.is_empty() || raw_path == "." || raw_path == "./" {
            continue;
        }
        validate_archive_entry_path(&raw_path)?;
        let rel_path = normalize_archive_rel_path(&raw_path);
        if rel_path.is_empty() || rel_path == "." {
            continue;
        }
        let header_mode = entry.header().mode().ok().map(|m| m & 0o7777);
        let etype = entry.header().entry_type();
        if etype.is_dir() {
            out.push(DecodedArchiveEntry {
                rel_path,
                kind: DecodedEntryKind::Dir,
                unix_mode: header_mode,
                is_zip: false,
            });
        } else if etype.is_symlink() || etype.is_hard_link() {
            let link_name = entry
                .link_name()
                .map_err(|e| format!("invalid tar link target in '{label}': {e}"))?
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default();
            validate_archive_symlink_target(&raw_path, &link_name)?;
            out.push(DecodedArchiveEntry {
                rel_path,
                kind: DecodedEntryKind::Symlink(link_name),
                unix_mode: header_mode,
                is_zip: false,
            });
        } else if etype.is_file() {
            let mut buf = Vec::new();
            entry
                .read_to_end(&mut buf)
                .map_err(|e| format!("failed to read tar entry '{rel_path}': {e}"))?;
            out.push(DecodedArchiveEntry {
                rel_path,
                kind: DecodedEntryKind::File(buf),
                unix_mode: header_mode,
                is_zip: false,
            });
        }
    }
    Ok(out)
}

fn decode_zip_bytes(data: &[u8], label: &str) -> Result<Vec<DecodedArchiveEntry>, String> {
    inspect_zip_bytes_safe(data, label)?;
    let mut zf = ZipArchive::new(Cursor::new(data))
        .map_err(|e| format!("failed to open zip archive '{label}': {e}"))?;
    let mut out = Vec::new();
    for i in 0..zf.len() {
        let mut entry = zf
            .by_index(i)
            .map_err(|e| format!("corrupt zip entry #{i} in '{label}': {e}"))?;
        let raw_name = entry.name().to_string();
        if raw_name.is_empty() || raw_name == "." || raw_name == "./" {
            continue;
        }
        validate_archive_entry_path(&raw_name)?;
        let rel_path = normalize_archive_rel_path(&raw_name);
        if rel_path.is_empty() || rel_path == "." {
            continue;
        }
        let raw_unix_mode = entry.unix_mode();
        let file_type_bits = raw_unix_mode.map(|m| m & 0o170000).unwrap_or(0);
        let perm_bits = raw_unix_mode.map(|m| m & 0o7777).filter(|&m| m != 0);
        if entry.is_dir() || raw_name.ends_with('/') {
            out.push(DecodedArchiveEntry {
                rel_path,
                kind: DecodedEntryKind::Dir,
                unix_mode: perm_bits,
                is_zip: true,
            });
        } else if file_type_bits == 0o120000 {
            let mut target_bytes = Vec::new();
            entry
                .read_to_end(&mut target_bytes)
                .map_err(|e| format!("failed to read zip symlink '{rel_path}': {e}"))?;
            let target = String::from_utf8_lossy(&target_bytes).into_owned();
            validate_archive_symlink_target(&raw_name, &target)?;
            out.push(DecodedArchiveEntry {
                rel_path,
                kind: DecodedEntryKind::Symlink(target),
                unix_mode: perm_bits,
                is_zip: true,
            });
        } else {
            let mut buf = Vec::new();
            entry
                .read_to_end(&mut buf)
                .map_err(|e| format!("failed to read zip entry '{rel_path}': {e}"))?;
            out.push(DecodedArchiveEntry {
                rel_path,
                kind: DecodedEntryKind::File(buf),
                unix_mode: perm_bits,
                is_zip: true,
            });
        }
    }
    Ok(out)
}

fn is_zip_archive(data: &[u8], label: &str) -> bool {
    let lower = label.to_ascii_lowercase();
    data.starts_with(b"PK\x03\x04")
        || data.starts_with(b"PK\x05\x06")
        || data.starts_with(b"PK\x07\x08")
        || lower.ends_with(".zip")
}

/// Pure-Rust decoder supporting `.zip`, `.tar.gz`/`.tgz`, `.tar.bz2`/`.tbz2`, `.tar.xz`/`.txz`, and `.tar`.
fn decode_archive_entries(data: &[u8], label: &str) -> Result<Vec<DecodedArchiveEntry>, String> {
    let lower = label.to_ascii_lowercase();
    if is_zip_archive(data, label) {
        return decode_zip_bytes(data, label);
    }

    let is_gzip =
        data.starts_with(&[0x1f, 0x8b]) || lower.ends_with(".tar.gz") || lower.ends_with(".tgz");
    if is_gzip {
        let mut decoder = GzDecoder::new(Cursor::new(data));
        let mut tar_bytes = Vec::new();
        decoder
            .read_to_end(&mut tar_bytes)
            .map_err(|e| format!("failed to decompress gzip archive '{label}': {e}"))?;
        return decode_tar_bytes(&tar_bytes, label);
    }

    let is_bzip2 = data.starts_with(b"BZh")
        || lower.ends_with(".tar.bz2")
        || lower.ends_with(".tbz2")
        || lower.ends_with(".tbz");
    if is_bzip2 {
        let mut decoder = Bzip2Decoder::new(Cursor::new(data));
        let mut tar_bytes = Vec::new();
        decoder
            .read_to_end(&mut tar_bytes)
            .map_err(|e| format!("failed to decompress bzip2 archive '{label}': {e}"))?;
        return decode_tar_bytes(&tar_bytes, label);
    }

    let is_xz = data.starts_with(&[0xfd, 0x37, 0x7a, 0x58, 0x5a, 0x00])
        || lower.ends_with(".tar.xz")
        || lower.ends_with(".txz");
    if is_xz {
        let mut reader = BufReader::new(Cursor::new(data));
        let mut tar_bytes = Vec::new();
        lzma_rs::xz_decompress(&mut reader, &mut tar_bytes)
            .map_err(|e| format!("failed to decompress xz archive '{label}': {e}"))?;
        return decode_tar_bytes(&tar_bytes, label);
    }

    decode_tar_bytes(data, label)
}

fn archive_entry_matches_patterns(rel_path: &str, patterns: &[String]) -> bool {
    for raw_pat in patterns {
        let pat = normalize_archive_rel_path(raw_pat);
        if pat.is_empty() {
            continue;
        }
        if rel_path == pat || rel_path.starts_with(&format!("{pat}/")) {
            return true;
        }
        if let Ok(re) = compile_find_pattern(&pat, false) {
            if re.is_match(rel_path) {
                return true;
            }
            if !pat.contains('/') && rel_path.split('/').any(|seg| re.is_match(seg)) {
                return true;
            }
        }
    }
    false
}

fn mod_unarchive(
    args: &Map<String, Value>,
    ctx: &ModuleContext<'_>,
) -> Result<ModuleOutput, AnsibleError> {
    let Some(raw_src) = get_str_arg(args, &["src"]) else {
        return Ok(ModuleOutput::failed("unarchive module requires 'src'"));
    };
    let Some(raw_dest) = get_str_arg(args, &["dest"]) else {
        return Ok(ModuleOutput::failed("unarchive module requires 'dest'"));
    };
    let remote_src = get_bool_arg(args, "remote_src", false);
    let list_files = get_bool_arg(args, "list_files", false);
    let creates = get_str_arg(args, &["creates"]);
    let excludes = extract_find_str_list(args.get("exclude"), false);
    let includes = extract_find_str_list(args.get("include"), false);
    let explicit_mode = match args.get("mode") {
        Some(v) if !v.is_null() => Some(parse_mode(v)?),
        _ => None,
    };

    if let Some(c) = creates {
        if target_path_exists(&c, ctx)? {
            return Ok(ModuleOutput::skipped(format!(
                "skipped, since '{c}' exists"
            )));
        }
    }

    // Load archive bytes (pure Rust supports .tar, .tar.gz, .tar.bz2, .tar.xz, .zip for both local & SSH).
    let archive_bytes: Vec<u8> = if let Some(transport) = ctx.transport {
        let dest_st =
            transport.stat_path(Path::new(&raw_dest), false, ctx.use_become, ctx.become_user)?;
        if !dest_st.isdir {
            return Ok(ModuleOutput::failed(format!(
                "dest '{raw_dest}' does not exist or is not a directory"
            )));
        }
        if remote_src {
            match transport.read_file(Path::new(&raw_src), ctx.use_become, ctx.become_user)? {
                Some(b) => b,
                None => {
                    return Ok(ModuleOutput::failed(format!(
                        "archive '{raw_src}' not found"
                    )));
                }
            }
        } else {
            let local_src = resolve_controller_archive(&raw_src, ctx)?;
            if !local_src.is_file() {
                return Ok(ModuleOutput::failed(format!(
                    "archive '{raw_src}' not found"
                )));
            }
            fs::read(&local_src)
                .map_err(|e| AnsibleError::io(local_src.display().to_string(), e))?
        }
    } else {
        let dest_dir = resolve_target_path(&raw_dest, ctx.target_root, ctx.base_dir)?;
        if !dest_dir.is_dir() {
            return Ok(ModuleOutput::failed(format!(
                "dest '{raw_dest}' does not exist or is not a directory"
            )));
        }
        let archive_path = if remote_src {
            resolve_target_path(&raw_src, ctx.target_root, ctx.base_dir)?
        } else {
            resolve_controller_archive(&raw_src, ctx)?
        };
        if !archive_path.is_file() {
            return Ok(ModuleOutput::failed(format!(
                "archive '{raw_src}' not found"
            )));
        }
        fs::read(&archive_path)
            .map_err(|e| AnsibleError::io(archive_path.display().to_string(), e))?
    };

    // Upstream `ansible.builtin.unarchive` only supports check_mode for `.zip` archives;
    // tar-based archives skip in check_mode with the gtar message.
    if ctx.check_mode && !is_zip_archive(&archive_bytes, &raw_src) {
        return Ok(ModuleOutput::skipped(
            "remote module (ansible.builtin.unarchive) does not support check mode when using gtar",
        ));
    }

    let mut entries = match decode_archive_entries(&archive_bytes, &raw_src) {
        Ok(e) => e,
        Err(reason) => return Ok(ModuleOutput::failed(reason)),
    };

    // Apply `exclude` / `include` filters deterministically.
    entries.retain(|e| {
        if !excludes.is_empty() && archive_entry_matches_patterns(&e.rel_path, &excludes) {
            return false;
        }
        if !includes.is_empty() && !archive_entry_matches_patterns(&e.rel_path, &includes) {
            return false;
        }
        true
    });
    entries.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));

    let mut listed: Vec<String> = Vec::new();
    let mut changed = false;

    if let Some(transport) = ctx.transport {
        let dest_base = PathBuf::from(&raw_dest);
        for entry in &entries {
            let target = dest_base.join(&entry.rel_path);
            match &entry.kind {
                DecodedEntryKind::Dir => {
                    listed.push(format!("{}/", entry.rel_path));
                    let desired_dir_mode = explicit_mode.or_else(|| {
                        if entry.is_zip {
                            entry.unix_mode
                        } else {
                            entry
                                .unix_mode
                                .filter(|&m| m != 0)
                                .map(|m| (m & 0o7777) & !0o022)
                        }
                    });
                    let st =
                        transport.stat_path(&target, false, ctx.use_become, ctx.become_user)?;
                    if !st.isdir {
                        changed = true;
                        if !ctx.check_mode {
                            transport.mkdir_all(
                                &target,
                                desired_dir_mode,
                                ctx.use_become,
                                ctx.become_user,
                            )?;
                        }
                    } else if let Some(m) = explicit_mode {
                        let desired_oct = format!("{:04o}", m & 0o7777);
                        if st.mode.as_deref() != Some(desired_oct.as_str()) {
                            changed = true;
                            if !ctx.check_mode {
                                transport.set_mode(&target, m, ctx.use_become, ctx.become_user)?;
                            }
                        }
                    }
                }
                DecodedEntryKind::Symlink(link_target) => {
                    listed.push(entry.rel_path.clone());
                    let st =
                        transport.stat_path(&target, false, ctx.use_become, ctx.become_user)?;
                    if !st.islnk || st.link_target.as_deref() != Some(link_target.as_str()) {
                        changed = true;
                        if !ctx.check_mode {
                            transport.symlink(
                                Path::new(link_target),
                                &target,
                                ctx.use_become,
                                ctx.become_user,
                            )?;
                        }
                    }
                }
                DecodedEntryKind::File(bytes) => {
                    listed.push(entry.rel_path.clone());
                    let want_sum = sha256_hex(bytes);
                    let st = transport.stat_path(&target, true, ctx.use_become, ctx.become_user)?;
                    let desired_file_mode = if let Some(m) = explicit_mode {
                        Some(m & 0o7777)
                    } else if entry.is_zip {
                        entry.unix_mode
                    } else {
                        entry
                            .unix_mode
                            .filter(|&m| m != 0)
                            .map(|m| (m & 0o7777) & !0o022)
                    };
                    if let Some(parent) = target.parent() {
                        if parent != dest_base.as_path() && parent.starts_with(&dest_base) {
                            if let Some(m) = explicit_mode {
                                let pst = transport.stat_path(
                                    parent,
                                    false,
                                    ctx.use_become,
                                    ctx.become_user,
                                )?;
                                if !pst.isdir {
                                    changed = true;
                                    if !ctx.check_mode {
                                        transport.mkdir_all(
                                            parent,
                                            Some(m),
                                            ctx.use_become,
                                            ctx.become_user,
                                        )?;
                                    }
                                }
                            }
                        }
                    }
                    let content_differs =
                        !st.isreg || st.checksum.as_deref() != Some(want_sum.as_str());
                    let mode_differs = desired_file_mode.is_some_and(|m| {
                        let oct = format!("{:04o}", m & 0o7777);
                        st.mode.as_deref() != Some(oct.as_str())
                    });
                    if content_differs || mode_differs {
                        changed = true;
                        if !ctx.check_mode {
                            if content_differs {
                                transport.write_file(
                                    &target,
                                    bytes,
                                    desired_file_mode,
                                    ctx.use_become,
                                    ctx.become_user,
                                )?;
                            } else if let Some(m) = desired_file_mode {
                                transport.set_mode(&target, m, ctx.use_become, ctx.become_user)?;
                            }
                        }
                    }
                }
            }
        }
    } else {
        let dest_dir = resolve_target_path(&raw_dest, ctx.target_root, ctx.base_dir)?;
        for entry in &entries {
            let target = dest_dir.join(&entry.rel_path);
            match &entry.kind {
                DecodedEntryKind::Dir => {
                    listed.push(format!("{}/", entry.rel_path));
                    let desired_dir_mode = explicit_mode.or_else(|| {
                        if entry.is_zip {
                            entry.unix_mode
                        } else {
                            entry.unix_mode.filter(|&m| m != 0).map(|m| m & 0o7777)
                        }
                    });
                    if !target.is_dir() {
                        changed = true;
                        if !ctx.check_mode {
                            fs::create_dir_all(&target)
                                .map_err(|e| AnsibleError::io(target.display().to_string(), e))?;
                            if let Some(m) = desired_dir_mode {
                                #[cfg(unix)]
                                {
                                    fs::set_permissions(&target, fs::Permissions::from_mode(m))
                                        .map_err(|e| {
                                            AnsibleError::io(target.display().to_string(), e)
                                        })?;
                                }
                            }
                        }
                    } else if let Some(m) = explicit_mode {
                        #[cfg(unix)]
                        {
                            let cur_mode = fs::metadata(&target)
                                .map(|md| md.permissions().mode() & 0o7777)
                                .unwrap_or(0);
                            if cur_mode != (m & 0o7777) {
                                changed = true;
                                if !ctx.check_mode {
                                    fs::set_permissions(&target, fs::Permissions::from_mode(m))
                                        .map_err(|e| {
                                            AnsibleError::io(target.display().to_string(), e)
                                        })?;
                                }
                            }
                        }
                    }
                }
                DecodedEntryKind::Symlink(link_target) => {
                    listed.push(entry.rel_path.clone());
                    let existing_target = fs::read_link(&target).ok();
                    let want_path = PathBuf::from(link_target);
                    if existing_target.as_ref() != Some(&want_path) {
                        changed = true;
                        if !ctx.check_mode {
                            if target.exists() || fs::symlink_metadata(&target).is_ok() {
                                let _ = fs::remove_file(&target);
                            }
                            if let Some(parent) = target.parent() {
                                if !parent.exists() {
                                    fs::create_dir_all(parent).map_err(|e| {
                                        AnsibleError::io(parent.display().to_string(), e)
                                    })?;
                                }
                            }
                            create_symlink(&want_path, &target)?;
                        }
                    }
                }
                DecodedEntryKind::File(bytes) => {
                    listed.push(entry.rel_path.clone());
                    let existing_bytes = fs::read(&target).ok();
                    let desired_file_mode = if let Some(m) = explicit_mode {
                        Some(m & 0o7777)
                    } else if entry.is_zip {
                        entry.unix_mode
                    } else {
                        entry.unix_mode.filter(|&m| m != 0).map(|m| m & 0o7777)
                    };
                    let content_differs = existing_bytes.as_deref() != Some(bytes.as_slice());
                    #[cfg(unix)]
                    let mode_differs = if !content_differs {
                        desired_file_mode.is_some_and(|m| {
                            let cur = fs::metadata(&target)
                                .map(|md| md.permissions().mode() & 0o7777)
                                .unwrap_or(0);
                            cur != (m & 0o7777)
                        })
                    } else {
                        false
                    };
                    #[cfg(not(unix))]
                    let mode_differs = false;

                    if content_differs || mode_differs {
                        changed = true;
                        if !ctx.check_mode {
                            if content_differs {
                                if let Some(parent) = target.parent() {
                                    if !parent.exists() {
                                        fs::create_dir_all(parent).map_err(|e| {
                                            AnsibleError::io(parent.display().to_string(), e)
                                        })?;
                                    }
                                    #[cfg(unix)]
                                    if let Some(m) = explicit_mode {
                                        let mut cur = parent;
                                        while cur != dest_dir.as_path()
                                            && cur.starts_with(&dest_dir)
                                        {
                                            fs::set_permissions(cur, fs::Permissions::from_mode(m))
                                                .map_err(|e| {
                                                    AnsibleError::io(cur.display().to_string(), e)
                                                })?;
                                            let Some(next) = cur.parent() else {
                                                break;
                                            };
                                            cur = next;
                                        }
                                    }
                                }
                                fs::write(&target, bytes).map_err(|e| {
                                    AnsibleError::io(target.display().to_string(), e)
                                })?;
                            }
                            #[cfg(unix)]
                            if let Some(m) = desired_file_mode {
                                fs::set_permissions(&target, fs::Permissions::from_mode(m))
                                    .map_err(|e| {
                                        AnsibleError::io(target.display().to_string(), e)
                                    })?;
                            }
                        }
                    }
                }
            }
        }
    }

    listed.sort();

    let mut out = ModuleOutput::ok();
    out.changed = changed;
    out.data.insert("dest".to_string(), Value::String(raw_dest));
    out.data.insert("src".to_string(), Value::String(raw_src));
    if list_files {
        out.data.insert(
            "files".to_string(),
            Value::Array(listed.into_iter().map(Value::String).collect()),
        );
    }
    Ok(out)
}

fn resolve_controller_archive(src: &str, ctx: &ModuleContext<'_>) -> Result<PathBuf, AnsibleError> {
    let p = Path::new(src);
    if p.is_absolute() {
        return Ok(p.to_path_buf());
    }
    if let Some(role) = ctx.role_name {
        for rdir in ctx.roles_paths {
            let rp = rdir.join(role).join("files").join(p);
            if rp.is_file() {
                return Ok(rp);
            }
        }
    }
    if let Some(base) = ctx.base_dir {
        if let Some(role) = ctx.role_name {
            let rp = base.join("roles").join(role).join("files").join(p);
            if rp.is_file() {
                return Ok(rp);
            }
        }
        let direct = base.join(p);
        if direct.is_file() {
            return Ok(direct);
        }
        let in_files = base.join("files").join(p);
        if in_files.is_file() {
            return Ok(in_files);
        }
    }
    Ok(p.to_path_buf())
}

// ---------- Module: get_url ----------

fn compute_digest_hex(algo: &str, bytes: &[u8]) -> Option<String> {
    match algo.to_ascii_lowercase().as_str() {
        "sha256" => Some(sha256_hex(bytes)),
        "sha384" => Some(hex::encode(Sha384::digest(bytes))),
        "sha512" => Some(hex::encode(Sha512::digest(bytes))),
        _ => None,
    }
}

fn mod_get_url(
    args: &Map<String, Value>,
    ctx: &ModuleContext<'_>,
) -> Result<ModuleOutput, AnsibleError> {
    let Some(url) = get_str_arg(args, &["url"]) else {
        return Ok(ModuleOutput::failed("get_url module requires 'url'"));
    };
    let Some(raw_dest_arg) = get_str_arg(args, &["dest"]) else {
        return Ok(ModuleOutput::failed("get_url module requires 'dest'"));
    };
    let force = get_bool_arg(args, "force", false);
    let timeout_secs = args.get("timeout").and_then(|v| v.as_u64()).unwrap_or(30);
    let desired_mode = match args.get("mode") {
        Some(v) if !v.is_null() => Some(parse_mode(v)?),
        _ => None,
    };
    let checksum_spec = get_str_arg(args, &["checksum"]);
    let expected_checksum: Option<(String, String)> = match &checksum_spec {
        Some(spec) if !spec.trim().is_empty() => {
            let trimmed = spec.trim();
            let Some((algo, digest)) = trimmed.split_once(':') else {
                return Ok(ModuleOutput::failed(format!(
                    "invalid checksum format '{trimmed}' (expected 'sha256:<hex>')"
                )));
            };
            let algo_lower = algo.trim().to_ascii_lowercase();
            if !matches!(algo_lower.as_str(), "sha256" | "sha384" | "sha512") {
                return Ok(ModuleOutput::failed(format!(
                    "unsupported checksum algorithm '{algo}' (supported: sha256, sha384, sha512)"
                )));
            }
            Some((algo_lower, digest.trim().to_ascii_lowercase()))
        }
        _ => None,
    };

    let mut headers: BTreeMap<String, String> = BTreeMap::new();
    if let Some(Value::Object(hmap)) = args.get("headers") {
        for (k, v) in hmap {
            headers.insert(k.clone(), value_to_string(v));
        }
    }

    let (host, port, path_and_query) = match validate_http_target("get_url", &url, &headers) {
        Ok(parts) => parts,
        Err(msg) => return Ok(ModuleOutput::failed(msg)),
    };

    // If dest is an existing directory or ends with `/`, append sanitized URL filename.
    let dest_is_dir = if raw_dest_arg.ends_with('/') {
        true
    } else if let Some(transport) = ctx.transport {
        transport
            .stat_path(
                Path::new(&raw_dest_arg),
                false,
                ctx.use_become,
                ctx.become_user,
            )?
            .isdir
    } else {
        resolve_target_path(&raw_dest_arg, ctx.target_root, ctx.base_dir)?.is_dir()
    };

    let raw_dest = if dest_is_dir {
        let path_only = path_and_query.split('?').next().unwrap_or("/");
        // Reject explicit traversal patterns in URL path when deriving destination filename.
        if path_only.split('/').any(|seg| seg == "..") {
            return Ok(ModuleOutput::failed(format!(
                "get_url: refusing URL path traversal in '{url}'"
            )));
        }
        let fname = Path::new(path_only)
            .file_name()
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty() && *s != "." && *s != ".." && !s.contains('\\'))
            .unwrap_or("index.html");
        format!("{}/{fname}", raw_dest_arg.trim_end_matches('/'))
    } else {
        raw_dest_arg
    };

    let existing_bytes = read_target_bytes(&raw_dest, ctx)?;
    if let Some(existing) = &existing_bytes {
        if !force {
            let existing_sha256 = sha256_hex(existing);
            let skip_download = match &expected_checksum {
                Some((algo, want)) => compute_digest_hex(algo, existing).as_deref() == Some(want),
                None => true,
            };
            if skip_download {
                let mut out = ModuleOutput::ok();
                if let Some(m) = desired_mode {
                    if ensure_target_mode(&raw_dest, m, ctx)? {
                        out.changed = true;
                    }
                }
                out.msg = Some("file already exists".to_string());
                out.data.insert("dest".to_string(), Value::String(raw_dest));
                out.data.insert("url".to_string(), Value::String(url));
                out.data
                    .insert("status_code".to_string(), Value::Number(200.into()));
                out.data
                    .insert("checksum_dest".to_string(), Value::String(existing_sha256));
                out.data
                    .insert("size".to_string(), Value::Number(existing.len().into()));
                return Ok(out);
            }
        }
    }

    let resp = match send_http_request(
        &host,
        port,
        "GET",
        &path_and_query,
        &headers,
        &[],
        Duration::from_secs(timeout_secs),
    ) {
        Ok(r) => r,
        Err(e) => return Ok(ModuleOutput::failed(e.to_string())),
    };

    if resp.status != 200 {
        return Ok(ModuleOutput::failed(format!(
            "Request failed: HTTP {} {}",
            resp.status, resp.status_text
        )));
    }

    let downloaded_sha256 = sha256_hex(&resp.body);
    if let Some((algo, want)) = &expected_checksum {
        let actual = compute_digest_hex(algo, &resp.body).unwrap_or_default();
        if actual != *want {
            return Ok(ModuleOutput::failed(format!(
                "The checksum for {raw_dest} did not match {want}; it was {actual}"
            )));
        }
    }

    let mut out = ModuleOutput::ok();
    out.data
        .insert("dest".to_string(), Value::String(raw_dest.clone()));
    out.data.insert("url".to_string(), Value::String(url));
    out.data
        .insert("status_code".to_string(), Value::Number(resp.status.into()));
    out.data.insert(
        "checksum_dest".to_string(),
        Value::String(downloaded_sha256.clone()),
    );
    out.data
        .insert("checksum_src".to_string(), Value::String(downloaded_sha256));
    out.data
        .insert("size".to_string(), Value::Number(resp.body.len().into()));

    let differs = existing_bytes.as_deref() != Some(resp.body.as_slice());
    if differs {
        out.changed = true;
        out.msg = Some(format!("OK ({} bytes)", resp.body.len()));
        if ctx.diff_mode {
            let before = existing_bytes
                .as_deref()
                .map(|b| String::from_utf8_lossy(b).into_owned())
                .unwrap_or_default();
            let after = String::from_utf8_lossy(&resp.body).into_owned();
            out.diff = Some(compute_unified_diff(
                &format!("before: {raw_dest}"),
                &before,
                &format!("after: {raw_dest}"),
                &after,
            ));
        }
        if !ctx.check_mode {
            write_target_bytes(&raw_dest, &resp.body, desired_mode, ctx)?;
        }
    } else if let Some(m) = desired_mode {
        if ensure_target_mode(&raw_dest, m, ctx)? {
            out.changed = true;
        }
    }

    Ok(out)
}

// ---------- Module: wait_for ----------

fn get_f64_arg(args: &Map<String, Value>, key: &str, default: f64) -> f64 {
    match args.get(key) {
        Some(Value::Number(n)) => n.as_f64().unwrap_or(default),
        Some(Value::String(s)) => s.trim().parse::<f64>().unwrap_or(default),
        _ => default,
    }
}

fn mod_wait_for(
    args: &Map<String, Value>,
    ctx: &ModuleContext<'_>,
) -> Result<ModuleOutput, AnsibleError> {
    let host = get_str_arg(args, &["host"]).unwrap_or_else(|| "127.0.0.1".to_string());
    let port: Option<u16> = match args.get("port") {
        Some(Value::Number(n)) => n.as_u64().and_then(|u| u16::try_from(u).ok()),
        Some(Value::String(s)) => s.trim().parse::<u16>().ok(),
        _ => None,
    };
    let raw_path = get_str_arg(args, &["path"]);
    let search_regex_str = get_str_arg(args, &["search_regex"]);
    let state = get_str_arg(args, &["state"]).unwrap_or_else(|| "started".to_string());
    let delay = get_f64_arg(args, "delay", 0.0).max(0.0);
    let sleep_secs = get_f64_arg(args, "sleep", 1.0).clamp(0.01, 60.0);
    let timeout_secs = get_f64_arg(args, "timeout", 300.0).max(0.0);
    let connect_timeout_secs = get_f64_arg(args, "connect_timeout", 5.0).clamp(0.05, 60.0);
    let custom_msg = get_str_arg(args, &["msg"]);

    if !matches!(
        state.as_str(),
        "started" | "present" | "stopped" | "absent" | "drained"
    ) {
        return Ok(ModuleOutput::failed(format!(
            "wait_for: invalid state '{state}'"
        )));
    }

    let compiled_re = match &search_regex_str {
        Some(pat) => Some(
            RegexBuilder::new(pat)
                .multi_line(true)
                .build()
                .map_err(|e| AnsibleError::module("wait_for", format!("invalid regex: {e}")))?,
        ),
        None => None,
    };

    let start = Instant::now();
    if delay > 0.0 {
        std::thread::sleep(Duration::from_secs_f64(delay));
    }
    let deadline = start + Duration::from_secs_f64(delay + timeout_secs);

    // Neither path nor port specified -> pure delay wait (matches Ansible).
    if raw_path.is_none() && port.is_none() {
        let mut out = ModuleOutput::ok();
        out.data.insert(
            "elapsed".to_string(),
            Value::Number((start.elapsed().as_secs()).into()),
        );
        out.data.insert("path".to_string(), Value::Null);
        out.data.insert("port".to_string(), Value::Null);
        out.data.insert("state".to_string(), Value::String(state));
        return Ok(out);
    }

    let sleep_dur = Duration::from_secs_f64(sleep_secs);
    let connect_dur = Duration::from_secs_f64(connect_timeout_secs);

    loop {
        let mut matched_groups: Option<Vec<Value>> = None;
        let mut matched_groupdict: Option<Map<String, Value>> = None;

        let satisfied = if let Some(path_str) = &raw_path {
            let exists = target_path_exists(path_str, ctx)?;
            if state == "absent" {
                !exists
            } else if !exists {
                false
            } else if let Some(re) = &compiled_re {
                match read_target_bytes(path_str, ctx)? {
                    Some(bytes) => {
                        let text = String::from_utf8_lossy(&bytes);
                        if let Some(caps) = re.captures(&text) {
                            let mut groups = Vec::new();
                            for idx in 1..caps.len() {
                                match caps.get(idx) {
                                    Some(m) => groups.push(Value::String(m.as_str().to_string())),
                                    None => groups.push(Value::Null),
                                }
                            }
                            let mut gdict = Map::new();
                            for name in re.capture_names().flatten() {
                                if let Some(m) = caps.name(name) {
                                    gdict.insert(
                                        name.to_string(),
                                        Value::String(m.as_str().to_string()),
                                    );
                                }
                            }
                            matched_groups = Some(groups);
                            matched_groupdict = Some(gdict);
                            true
                        } else {
                            false
                        }
                    }
                    None => false,
                }
            } else {
                true
            }
        } else if let Some(p) = port {
            let want_closed = matches!(state.as_str(), "stopped" | "absent" | "drained");
            if let Some(transport) = ctx.transport {
                let py_probe = format!(
                    "python3 -c 'import socket,sys; s=socket.create_connection((sys.argv[1], int(sys.argv[2])), timeout=float(sys.argv[3])); s.close()' {} {} {}",
                    shell_escape(&host),
                    p,
                    connect_timeout_secs
                );
                let res =
                    transport.exec_command(&py_probe, None, ctx.use_become, ctx.become_user)?;
                let is_open = res.rc == 0;
                if want_closed {
                    !is_open
                } else {
                    is_open
                }
            } else {
                let addr_str = format!("{host}:{p}");
                let conn_result = addr_str
                    .to_socket_addrs()
                    .ok()
                    .and_then(|mut it| it.next())
                    .and_then(|sa| TcpStream::connect_timeout(&sa, connect_dur).ok());
                match conn_result {
                    Some(mut stream) => {
                        if want_closed {
                            false
                        } else if let Some(re) = &compiled_re {
                            let _ = stream.set_read_timeout(Some(
                                connect_dur.min(Duration::from_millis(500)),
                            ));
                            let mut buf = [0u8; 4096];
                            let n = stream.read(&mut buf).unwrap_or(0);
                            let banner = String::from_utf8_lossy(buf.get(..n).unwrap_or(&[]));
                            if let Some(caps) = re.captures(&banner) {
                                let mut groups = Vec::new();
                                for idx in 1..caps.len() {
                                    match caps.get(idx) {
                                        Some(m) => {
                                            groups.push(Value::String(m.as_str().to_string()))
                                        }
                                        None => groups.push(Value::Null),
                                    }
                                }
                                let mut gdict = Map::new();
                                for name in re.capture_names().flatten() {
                                    if let Some(m) = caps.name(name) {
                                        gdict.insert(
                                            name.to_string(),
                                            Value::String(m.as_str().to_string()),
                                        );
                                    }
                                }
                                matched_groups = Some(groups);
                                matched_groupdict = Some(gdict);
                                true
                            } else {
                                false
                            }
                        } else {
                            true
                        }
                    }
                    None => want_closed,
                }
            }
        } else {
            true
        };

        if satisfied {
            let mut out = ModuleOutput::ok();
            out.data.insert(
                "elapsed".to_string(),
                Value::Number(start.elapsed().as_secs().into()),
            );
            out.data.insert(
                "path".to_string(),
                raw_path.map(Value::String).unwrap_or(Value::Null),
            );
            out.data.insert(
                "port".to_string(),
                port.map(|p| Value::Number(p.into())).unwrap_or(Value::Null),
            );
            out.data.insert("state".to_string(), Value::String(state));
            if let Some(pat) = search_regex_str {
                out.data
                    .insert("search_regex".to_string(), Value::String(pat));
            }
            if let Some(groups) = matched_groups {
                out.data
                    .insert("match_groups".to_string(), Value::Array(groups));
            }
            if let Some(gdict) = matched_groupdict {
                out.data
                    .insert("match_groupdict".to_string(), Value::Object(gdict));
            }
            return Ok(out);
        }

        let now = Instant::now();
        if now >= deadline {
            let elapsed = start.elapsed().as_secs();
            let default_msg = if let Some(path_str) = &raw_path {
                if let Some(pat) = &search_regex_str {
                    format!("Timeout when waiting for search string {pat} in {path_str}")
                } else {
                    format!("Timeout when waiting for file {path_str} to be {state}")
                }
            } else if let Some(p) = port {
                format!("Timeout when waiting for {host}:{p} to be {state}")
            } else {
                "Timeout reached in wait_for".to_string()
            };
            let mut out = ModuleOutput::failed(custom_msg.unwrap_or(default_msg));
            out.data
                .insert("elapsed".to_string(), Value::Number(elapsed.into()));
            return Ok(out);
        }

        let remaining = deadline.saturating_duration_since(now);
        std::thread::sleep(sleep_dur.min(remaining));
    }
}

// ---------- Module: cron ----------

fn remove_target_file(raw_path: &str, ctx: &ModuleContext<'_>) -> Result<(), AnsibleError> {
    if let Some(transport) = ctx.transport {
        transport.remove_path(Path::new(raw_path), ctx.use_become, ctx.become_user)?;
        return Ok(());
    }
    let p = resolve_target_path(raw_path, ctx.target_root, ctx.base_dir)?;
    if p.exists() {
        fs::remove_file(&p).map_err(|e| AnsibleError::io(p.display().to_string(), e))?;
    }
    Ok(())
}

fn current_local_username() -> Option<String> {
    if let Ok(out) = Command::new("id").arg("-un").output() {
        if out.status.success() {
            let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !s.is_empty() {
                return Some(s);
            }
        }
    }
    std::env::var("USER").ok().filter(|s| !s.is_empty())
}

fn read_user_crontab(user: Option<&str>, ctx: &ModuleContext<'_>) -> Result<String, AnsibleError> {
    if let Some(transport) = ctx.transport {
        let cmd = match user.filter(|u| !u.is_empty()) {
            Some(u) => {
                let esc = shell_escape(u);
                format!(
                    "if [ \"$(id -un 2>/dev/null)\" = {esc} ]; then crontab -l; else crontab -u {esc} -l; fi"
                )
            }
            None => "crontab -l".to_string(),
        };
        let res = transport.exec_command(&cmd, None, ctx.use_become, ctx.become_user)?;
        if res.rc == 0 {
            Ok(res.stdout)
        } else {
            Ok(String::new())
        }
    } else {
        let cur_user = current_local_username();
        let mut c = if ctx.use_become {
            let mut cmd = Command::new("sudo");
            cmd.arg("-n");
            if let Some(bu) = ctx.become_user.filter(|s| !s.is_empty()) {
                cmd.arg("-u").arg(bu);
            }
            cmd.arg("--").arg("crontab");
            cmd
        } else {
            Command::new("crontab")
        };
        if let Some(u) = user.filter(|u| !u.is_empty()) {
            if ctx.use_become || cur_user.as_deref() != Some(u) {
                c.arg("-u").arg(u);
            }
        }
        c.arg("-l");
        let out = c
            .output()
            .map_err(|e| AnsibleError::module("cron", format!("failed to run crontab -l: {e}")))?;
        if out.status.success() {
            Ok(String::from_utf8_lossy(&out.stdout).into_owned())
        } else {
            Ok(String::new())
        }
    }
}

fn write_user_crontab(
    user: Option<&str>,
    content: &str,
    ctx: &ModuleContext<'_>,
) -> Result<(), AnsibleError> {
    if let Some(transport) = ctx.transport {
        let b64 = BASE64_STD.encode(content.as_bytes());
        let target_cmd = match user.filter(|u| !u.is_empty()) {
            Some(u) => {
                let esc = shell_escape(u);
                format!(
                    "if [ \"$(id -un 2>/dev/null)\" = {esc} ]; then crontab -; else crontab -u {esc} -; fi"
                )
            }
            None => "crontab -".to_string(),
        };
        let cmd = format!("printf '%s' '{}' | base64 -d | ({target_cmd})", b64);
        let res = transport.exec_command(&cmd, None, ctx.use_become, ctx.become_user)?;
        if res.rc != 0 {
            return Err(AnsibleError::module(
                "cron",
                format!(
                    "crontab write failed (rc={}): {}",
                    res.rc,
                    res.stderr.trim()
                ),
            ));
        }
        Ok(())
    } else {
        let cur_user = current_local_username();
        let mut c = if ctx.use_become {
            let mut cmd = Command::new("sudo");
            cmd.arg("-n");
            if let Some(bu) = ctx.become_user.filter(|s| !s.is_empty()) {
                cmd.arg("-u").arg(bu);
            }
            cmd.arg("--").arg("crontab");
            cmd
        } else {
            Command::new("crontab")
        };
        if let Some(u) = user.filter(|u| !u.is_empty()) {
            if ctx.use_become || cur_user.as_deref() != Some(u) {
                c.arg("-u").arg(u);
            }
        }
        c.arg("-")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = c
            .spawn()
            .map_err(|e| AnsibleError::module("cron", format!("failed to spawn crontab: {e}")))?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin.write_all(content.as_bytes()).map_err(|e| {
                AnsibleError::module("cron", format!("failed to pipe crontab: {e}"))
            })?;
        }
        let out = child.wait_with_output().map_err(|e| {
            AnsibleError::module("cron", format!("failed waiting for crontab: {e}"))
        })?;
        if !out.status.success() {
            return Err(AnsibleError::module(
                "cron",
                format!(
                    "crontab write failed: {}",
                    String::from_utf8_lossy(&out.stderr).trim()
                ),
            ));
        }
        Ok(())
    }
}

fn cron_collect_jobnames(lines: &[String]) -> Vec<Value> {
    lines
        .iter()
        .filter_map(|l| l.strip_prefix("#Ansible: "))
        .map(|n| Value::String(n.to_string()))
        .collect()
}

fn cron_collect_envnames(lines: &[String]) -> Vec<Value> {
    lines
        .iter()
        .filter_map(|l| {
            let (k, _) = l.split_once('=')?;
            if !k.is_empty() && !k.starts_with('#') && !k.chars().any(char::is_whitespace) {
                Some(Value::String(k.to_string()))
            } else {
                None
            }
        })
        .collect()
}

fn mod_cron(
    args: &Map<String, Value>,
    ctx: &ModuleContext<'_>,
) -> Result<ModuleOutput, AnsibleError> {
    let state = get_str_arg(args, &["state"]).unwrap_or_else(|| "present".to_string());
    if state != "present" && state != "absent" {
        return Ok(ModuleOutput::failed(format!(
            "cron: invalid state '{state}' (expected 'present' or 'absent')"
        )));
    }
    let name = get_str_arg(args, &["name"]);
    let job = get_str_arg(args, &["job", "value"]);
    let env_mode = get_bool_arg(args, "env", false);
    let disabled = get_bool_arg(args, "disabled", false);
    let backup = get_bool_arg(args, "backup", false);
    let cron_file_arg = get_str_arg(args, &["cron_file"]);
    let user_arg = get_str_arg(args, &["user"]);
    let insertafter = get_str_arg(args, &["insertafter"]);
    let insertbefore = get_str_arg(args, &["insertbefore"]);

    if insertafter.is_some() && insertbefore.is_some() {
        return Ok(ModuleOutput::failed(
            "cron: parameters are mutually exclusive: insertafter|insertbefore",
        ));
    }

    let minute = get_str_arg(args, &["minute"]).unwrap_or_else(|| "*".to_string());
    let hour = get_str_arg(args, &["hour"]).unwrap_or_else(|| "*".to_string());
    let day = get_str_arg(args, &["day", "dom"]).unwrap_or_else(|| "*".to_string());
    let month = get_str_arg(args, &["month"]).unwrap_or_else(|| "*".to_string());
    let weekday = get_str_arg(args, &["weekday", "dow"]).unwrap_or_else(|| "*".to_string());
    let special_time = get_str_arg(args, &["special_time"]);

    if let Some(st) = &special_time {
        if !matches!(
            st.as_str(),
            "reboot" | "yearly" | "annually" | "monthly" | "weekly" | "daily" | "hourly"
        ) {
            return Ok(ModuleOutput::failed(format!(
                "cron: invalid special_time '{st}'"
            )));
        }
        if minute != "*" || hour != "*" || day != "*" || month != "*" || weekday != "*" {
            return Ok(ModuleOutput::failed(
                "You cannot combine special_time with any of the time or day/date parameters.",
            ));
        }
    }

    if cron_file_arg.as_deref() == Some("/etc/crontab") {
        return Ok(ModuleOutput::failed(
            "Will not manage /etc/crontab via cron_file, see documentation.",
        ));
    }

    let cron_file_path: Option<String> = cron_file_arg.as_ref().map(|cf| {
        if cf.starts_with('/') {
            cf.clone()
        } else {
            format!("/etc/cron.d/{cf}")
        }
    });

    // Removing an entire cron_file when `name` is omitted and `state: absent`.
    if state == "absent" && name.is_none() {
        if let Some(cf_path) = &cron_file_path {
            let exists = target_path_exists(cf_path, ctx)?;
            let mut out = ModuleOutput::ok();
            out.data
                .insert("cron_file".to_string(), Value::String(cf_path.clone()));
            if exists {
                out.changed = true;
                if !ctx.check_mode {
                    remove_target_file(cf_path, ctx)?;
                }
            }
            return Ok(out);
        }
        return Ok(ModuleOutput::failed(
            "cron: 'name' is required unless removing an entire 'cron_file'",
        ));
    }

    let Some(entry_name) = name else {
        return Ok(ModuleOutput::failed("cron: 'name' is required"));
    };

    if state == "present" {
        if cron_file_path.is_some() && user_arg.as_deref().is_none_or(str::is_empty) {
            return Ok(ModuleOutput::failed(
                "To use cron_file=... parameter you must specify user=... as well",
            ));
        }
        if job.is_none() {
            return Ok(ModuleOutput::failed(
                "You must specify 'job' to install a new cron job or variable",
            ));
        }
        if (insertafter.is_some() || insertbefore.is_some()) && !env_mode {
            return Ok(ModuleOutput::failed(
                "Insertafter and insertbefore parameters are valid only with env=yes",
            ));
        }
    }

    // Read existing crontab / cron_file text.
    let before_text = if let Some(cf_path) = &cron_file_path {
        match read_target_bytes(cf_path, ctx)? {
            Some(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
            None => String::new(),
        }
    } else {
        read_user_crontab(user_arg.as_deref(), ctx)?
    };

    let mut lines: Vec<String> = before_text.lines().map(String::from).collect();
    let mut removed_empty_cron_file = false;

    if env_mode {
        if entry_name.contains(' ') {
            return Ok(ModuleOutput::failed(
                "Invalid name for environment variable",
            ));
        }
        // Manage environment variable assignment `NAME="VALUE"` (matching upstream ansible.builtin.cron).
        let prefix = format!("{entry_name}=");
        let existing_idx = lines.iter().position(|l| l.starts_with(&prefix));
        if state == "present" {
            let val = job.unwrap_or_default();
            let desired_line = format!("{entry_name}=\"{val}\"");
            match existing_idx {
                Some(idx) => {
                    if let Some(slot) = lines.get_mut(idx) {
                        *slot = desired_line;
                    }
                }
                None => {
                    if let Some(ref after_name) = insertafter {
                        let target_prefix = format!("{after_name}=");
                        if let Some(pos) = lines.iter().position(|l| l.starts_with(&target_prefix))
                        {
                            lines.insert(pos + 1, desired_line);
                        } else {
                            return Ok(ModuleOutput::failed(format!(
                                "Variable named '{after_name}' not found."
                            )));
                        }
                    } else if let Some(ref before_name) = insertbefore {
                        let target_prefix = format!("{before_name}=");
                        if let Some(pos) = lines.iter().position(|l| l.starts_with(&target_prefix))
                        {
                            lines.insert(pos, desired_line);
                        } else {
                            return Ok(ModuleOutput::failed(format!(
                                "Variable named '{before_name}' not found."
                            )));
                        }
                    } else {
                        lines.insert(0, desired_line);
                    }
                }
            }
        } else if existing_idx.is_some() {
            lines.retain(|l| !l.starts_with(&prefix));
        }
    } else {
        // Manage `#Ansible: <name>` block + job line.
        let marker = format!("#Ansible: {entry_name}");
        let existing_idx = lines.iter().position(|l| l.trim_end() == marker);

        if state == "present" {
            let job_cmd = job.unwrap_or_default();
            let job_clean = job_cmd.trim_matches(|c| c == '\r' || c == '\n');
            let schedule = match &special_time {
                Some(st) => format!("@{st}"),
                None => format!("{minute} {hour} {day} {month} {weekday}"),
            };
            let user_part = if cron_file_path.is_some() {
                let effective_user = user_arg.as_deref().unwrap_or("root");
                format!(" {effective_user}")
            } else {
                String::new()
            };
            let prefix = if disabled { "#" } else { "" };
            let desired_job_line = format!("{prefix}{schedule}{user_part} {job_clean}");

            match existing_idx {
                Some(idx) => {
                    let next_idx = idx + 1;
                    if let Some(next_line) = lines.get_mut(next_idx) {
                        if next_line.starts_with("#Ansible:") {
                            lines.insert(next_idx, desired_job_line);
                        } else {
                            *next_line = desired_job_line;
                        }
                    } else {
                        lines.push(desired_job_line);
                    }
                }
                None => {
                    // Upstream adoption: if an identical unmanaged job line exists, insert `#Ansible: <name>` above it.
                    if let Some(raw_idx) = lines.iter().position(|l| l == &desired_job_line) {
                        let has_prev_ansible = raw_idx > 0
                            && lines
                                .get(raw_idx - 1)
                                .is_some_and(|prev| prev.starts_with("#Ansible:"));
                        if !has_prev_ansible {
                            lines.insert(raw_idx, marker);
                        } else {
                            lines.push(marker);
                            lines.push(desired_job_line);
                        }
                    } else {
                        lines.push(marker);
                        lines.push(desired_job_line);
                    }
                }
            }
        } else if let Some(idx) = existing_idx {
            lines.remove(idx);
            if idx < lines.len()
                && lines
                    .get(idx)
                    .is_some_and(|l| !l.trim_start().starts_with("#Ansible:"))
            {
                lines.remove(idx);
            }
            if cron_file_path.is_some() && lines.iter().all(|l| l.trim().is_empty()) {
                removed_empty_cron_file = true;
            }
        }
    }

    let after_text = if lines.is_empty() {
        String::new()
    } else {
        let mut s = lines.join("\n");
        s.push('\n');
        s
    };

    let mut out = ModuleOutput::ok();
    out.data
        .insert("name".to_string(), Value::String(entry_name));
    out.data.insert(
        "jobs".to_string(),
        Value::Array(cron_collect_jobnames(&lines)),
    );
    out.data.insert(
        "envs".to_string(),
        Value::Array(cron_collect_envnames(&lines)),
    );
    if let Some(cf_arg) = &cron_file_arg {
        out.data
            .insert("cron_file".to_string(), Value::String(cf_arg.clone()));
    }

    if after_text != before_text {
        out.changed = true;
        if ctx.diff_mode {
            let label = cron_file_path.as_deref().unwrap_or("crontab");
            out.diff = Some(compute_unified_diff(
                &format!("before: {label}"),
                &before_text,
                &format!("after: {label}"),
                &after_text,
            ));
        }
        if !ctx.check_mode {
            if let Some(cf_path) = &cron_file_path {
                if backup && !before_text.is_empty() {
                    let backup_path = format_backup_path(cf_path);
                    write_target_bytes(&backup_path, before_text.as_bytes(), Some(0o644), ctx)?;
                    out.data
                        .insert("backup_file".to_string(), Value::String(backup_path));
                }
                if removed_empty_cron_file {
                    remove_target_file(cf_path, ctx)?;
                } else {
                    let file_existed = target_path_exists(cf_path, ctx)?;
                    let write_mode = if file_existed { None } else { Some(0o644) };
                    write_target_bytes(cf_path, after_text.as_bytes(), write_mode, ctx)?;
                }
            } else {
                write_user_crontab(user_arg.as_deref(), &after_text, ctx)?;
            }
        }
    }

    Ok(out)
}

// ---------- Module: assemble ----------

fn unescape_assemble_delimiter(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('t') => out.push('\t'),
                Some('\\') => out.push('\\'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(ch);
        }
    }
    out
}

fn collect_controller_assemble_fragments(
    raw_src: &str,
    ctx: &ModuleContext<'_>,
) -> Result<Vec<(String, Vec<u8>)>, AnsibleError> {
    // 1. Check inline_files first (supports unit tests and embedded fixture files).
    let trimmed = raw_src.trim_end_matches('/');
    let mut prefixes: Vec<String> = Vec::new();
    if let Some(role) = ctx.role_name {
        let rel = trimmed.trim_start_matches('/');
        prefixes.push(format!("roles/{role}/files/{rel}/"));
    }
    prefixes.push(format!("files/{}/", trimmed.trim_start_matches('/')));
    prefixes.push(format!("{trimmed}/"));
    prefixes.push(format!("{}/", trimmed.trim_start_matches('/')));

    let mut inline_found: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    for pref in &prefixes {
        for (k, v) in ctx.inline_files {
            if let Some(rest) = k.strip_prefix(pref.as_str()) {
                if !rest.is_empty() && !rest.contains('/') {
                    inline_found.insert(rest.to_string(), v.as_bytes().to_vec());
                }
            }
        }
        if !inline_found.is_empty() {
            return Ok(inline_found.into_iter().collect());
        }
    }

    // 2. Resolve controller directory on disk.
    let mut candidates: Vec<PathBuf> = Vec::new();
    let src_path = Path::new(raw_src);
    if src_path.is_absolute() {
        candidates.push(src_path.to_path_buf());
    }
    if let Some(role) = ctx.role_name {
        for rdir in ctx.roles_paths {
            candidates.push(rdir.join(role).join("files").join(raw_src));
        }
    }
    if let Some(base) = ctx.base_dir {
        if let Some(role) = ctx.role_name {
            candidates.push(base.join("roles").join(role).join("files").join(raw_src));
        }
        candidates.push(base.join("files").join(raw_src));
        candidates.push(base.join(raw_src));
    }
    if let Ok(sandboxed) = resolve_target_path(raw_src, ctx.target_root, ctx.base_dir) {
        candidates.push(sandboxed);
    }

    let Some(dir) = candidates.into_iter().find(|p| p.is_dir()) else {
        return Err(AnsibleError::module(
            "assemble",
            format!("source directory '{raw_src}' does not exist or is not a directory"),
        ));
    };

    read_local_assemble_fragments(&dir)
}

fn read_local_assemble_fragments(dir: &Path) -> Result<Vec<(String, Vec<u8>)>, AnsibleError> {
    let entries = fs::read_dir(dir).map_err(|e| AnsibleError::io(dir.display().to_string(), e))?;
    let mut files: Vec<(String, PathBuf)> = Vec::new();
    for entry in entries {
        let ent = entry.map_err(|e| AnsibleError::io(dir.display().to_string(), e))?;
        let p = ent.path();
        let Ok(meta) = fs::metadata(&p) else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let Some(fname) = p.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        files.push((fname.to_string(), p));
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));

    let mut out = Vec::with_capacity(files.len());
    for (name, path) in files {
        let bytes = fs::read(&path).map_err(|e| AnsibleError::io(path.display().to_string(), e))?;
        out.push((name, bytes));
    }
    Ok(out)
}

fn mod_assemble(
    args: &Map<String, Value>,
    ctx: &ModuleContext<'_>,
) -> Result<ModuleOutput, AnsibleError> {
    let Some(raw_src) = get_str_arg(args, &["src"]) else {
        return Ok(ModuleOutput::failed("assemble module requires 'src'"));
    };
    let Some(raw_dest) = get_str_arg(args, &["dest"]) else {
        return Ok(ModuleOutput::failed("assemble module requires 'dest'"));
    };

    // Upstream `ansible.builtin.assemble` defaults: remote_src=true, ignore_hidden=false, decrypt=true.
    let remote_src = get_bool_arg(args, "remote_src", true);
    let ignore_hidden = get_bool_arg(args, "ignore_hidden", false);
    let decrypt = get_bool_arg(args, "decrypt", true);
    let backup = get_bool_arg(args, "backup", false);
    let delimiter = get_str_arg(args, &["delimiter"]).map(|d| unescape_assemble_delimiter(&d));
    let regexp = match get_str_arg(args, &["regexp"]) {
        Some(pat) => Some(Regex::new(&pat)?),
        None => None,
    };
    let desired_mode = match args.get("mode") {
        Some(v) if !v.is_null() => Some(parse_mode(v)?),
        _ => None,
    };

    // Collect candidate (filename, raw_bytes) fragments from remote or controller.
    let raw_fragments: Vec<(String, Vec<u8>)> = if !remote_src {
        match collect_controller_assemble_fragments(&raw_src, ctx) {
            Ok(v) => v,
            Err(AnsibleError::Module { message, .. }) => return Ok(ModuleOutput::failed(message)),
            Err(e) => return Err(e),
        }
    } else if let Some(transport) = ctx.transport {
        let src_path = Path::new(&raw_src);
        let st = transport.stat_path(src_path, false, ctx.use_become, ctx.become_user)?;
        if !st.exists || !st.isdir {
            return Ok(ModuleOutput::failed(format!(
                "source directory '{raw_src}' does not exist or is not a directory"
            )));
        }
        let dir_entries = transport.list_dir(src_path, ctx.use_become, ctx.become_user)?;
        let mut collected = Vec::new();
        for ent in dir_entries {
            if !ent.isreg {
                continue;
            }
            if ignore_hidden && ent.name.starts_with('.') {
                continue;
            }
            if let Some(re) = &regexp {
                if !re.is_match(&ent.name) {
                    continue;
                }
            }
            let bytes = transport
                .read_file(Path::new(&ent.path), ctx.use_become, ctx.become_user)?
                .unwrap_or_default();
            collected.push((ent.name, bytes));
        }
        collected
    } else {
        let dir = resolve_target_path(&raw_src, ctx.target_root, ctx.base_dir)?;
        if !dir.is_dir() {
            return Ok(ModuleOutput::failed(format!(
                "source directory '{raw_src}' does not exist or is not a directory"
            )));
        }
        read_local_assemble_fragments(&dir)?
    };

    // Filter and sort deterministically by filename.
    let mut filtered: Vec<(String, Vec<u8>)> = raw_fragments
        .into_iter()
        .filter(|(name, _)| {
            if ignore_hidden && name.starts_with('.') {
                return false;
            }
            if let Some(re) = &regexp {
                if !re.is_match(name) {
                    return false;
                }
            }
            true
        })
        .collect();
    filtered.sort_by(|a, b| a.0.cmp(&b.0));

    // Assemble bytes matching upstream `ansible.builtin.assemble` newline & delimiter rules.
    let mut assembled: Vec<u8> = Vec::new();
    let mut prev_ended_with_nl = true;
    let mut first = true;
    for (_name, mut frag) in filtered {
        if decrypt {
            if let Ok(text) = std::str::from_utf8(&frag) {
                if vault::is_vault_encrypted(text) {
                    if let Some(kr) = ctx.vault_keyring.filter(|k| !k.is_empty()) {
                        frag = kr.decrypt_bytes(text)?;
                    } else {
                        return Ok(ModuleOutput::failed(
                            "assemble encountered a vault-encrypted fragment but no vault secret was provided",
                        ));
                    }
                }
            }
        }
        if !first {
            if !prev_ended_with_nl {
                assembled.push(b'\n');
            }
            if let Some(ref delim) = delimiter {
                assembled.extend_from_slice(delim.as_bytes());
                if !delim.ends_with('\n') {
                    assembled.push(b'\n');
                }
            }
        }
        assembled.extend_from_slice(&frag);
        prev_ended_with_nl = frag.ends_with(b"\n");
        first = false;
    }

    let existing = read_target_bytes(&raw_dest, ctx)?;
    let content_changed = existing.as_deref() != Some(assembled.as_slice());

    let mut out = ModuleOutput::ok();
    out.data
        .insert("src".to_string(), Value::String(raw_src.clone()));
    out.data
        .insert("dest".to_string(), Value::String(raw_dest.clone()));
    out.data.insert(
        "checksum".to_string(),
        Value::String(sha256_hex(&assembled)),
    );
    out.data
        .insert("state".to_string(), Value::String("file".to_string()));

    if content_changed {
        out.changed = true;
        if ctx.diff_mode {
            let before = existing.as_deref().unwrap_or(&[]);
            out.diff = compute_optional_bytes_diff(&raw_dest, before, &assembled);
        }
        if !ctx.check_mode {
            if backup {
                if let Some(prev_bytes) = &existing {
                    let backup_path = format_backup_path(&raw_dest);
                    write_target_bytes(&backup_path, prev_bytes, None, ctx)?;
                    out.data
                        .insert("backup_file".to_string(), Value::String(backup_path));
                }
            }
            write_target_bytes(&raw_dest, &assembled, desired_mode, ctx)?;
        }
    }

    if let Some(m) = desired_mode {
        if !content_changed {
            let mode_changed = ensure_target_mode(&raw_dest, m, ctx)?;
            if mode_changed {
                out.changed = true;
            }
        }
        out.data
            .insert("mode".to_string(), Value::String(format!("{m:04o}")));
    }

    Ok(out)
}

// ---------- Module: ping ----------

fn mod_ping(
    args: &Map<String, Value>,
    ctx: &ModuleContext<'_>,
) -> Result<ModuleOutput, AnsibleError> {
    let data = get_str_arg(args, &["data"]).unwrap_or_else(|| "pong".to_string());
    if data == "crash" {
        return Ok(ModuleOutput::failed("boom"));
    }
    if let Some(transport) = ctx.transport {
        let res = transport.exec_command("true", None, ctx.use_become, ctx.become_user)?;
        if res.rc != 0 {
            return Ok(ModuleOutput::failed(format!(
                "ping transport check failed (rc={}): {}",
                res.rc,
                res.stderr.trim()
            )));
        }
    }
    let mut out = ModuleOutput::ok();
    out.data.insert("ping".to_string(), Value::String(data));
    Ok(out)
}

// ---------- Module: raw ----------

fn mod_raw(raw_args: &Value, ctx: &ModuleContext<'_>) -> Result<ModuleOutput, AnsibleError> {
    let (cmd_str, executable) = match raw_args {
        Value::String(s) => (s.clone(), None),
        Value::Object(map) => {
            let cmd = get_str_arg(map, &["cmd", "_raw_params", "free_form"]).unwrap_or_default();
            let exe = get_str_arg(map, &["executable"]);
            (cmd, exe)
        }
        _ => (String::new(), None),
    };

    if cmd_str.trim().is_empty() {
        return Ok(ModuleOutput::failed("raw module requires a command string"));
    }

    if ctx.check_mode {
        let mut out = ModuleOutput::skipped("raw skipped in check mode");
        out.data.insert("cmd".to_string(), Value::String(cmd_str));
        return Ok(out);
    }

    if !ctx.allow_commands {
        let mut out = ModuleOutput::skipped("command execution disabled in safe planner mode");
        out.data.insert("cmd".to_string(), Value::String(cmd_str));
        return Ok(out);
    }

    let (rc, stdout_raw, stderr_raw) = if let Some(transport) = ctx.transport {
        let remote_cmd = match &executable {
            Some(exe) if !exe.is_empty() => {
                format!("{} -c {}", shell_escape(exe), shell_escape(&cmd_str))
            }
            _ => cmd_str.clone(),
        };
        let res = transport.exec_command(&remote_cmd, None, ctx.use_become, ctx.become_user)?;
        (res.rc, res.stdout, res.stderr)
    } else {
        let mut command = if ctx.use_become {
            let mut c = Command::new("sudo");
            c.arg("-n");
            if let Some(u) = ctx.become_user.filter(|s| !s.is_empty()) {
                c.arg("-u").arg(u);
            }
            c.arg("--")
                .arg(executable.as_deref().unwrap_or("sh"))
                .arg("-c")
                .arg(&cmd_str);
            c
        } else {
            let mut c = Command::new(executable.as_deref().unwrap_or("sh"));
            c.arg("-c").arg(&cmd_str);
            c
        };
        if let Some(root) = ctx.target_root {
            command.current_dir(root);
        }
        let output = command.output().map_err(|e| {
            AnsibleError::module("raw", format!("failed to execute '{cmd_str}': {e}"))
        })?;
        (
            output.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&output.stdout).into_owned(),
            String::from_utf8_lossy(&output.stderr).into_owned(),
        )
    };

    let stdout_lines: Vec<Value> = stdout_raw
        .trim_end_matches('\n')
        .lines()
        .map(|l| Value::String(l.to_string()))
        .collect();
    let stderr_lines: Vec<Value> = stderr_raw
        .trim_end_matches('\n')
        .lines()
        .map(|l| Value::String(l.to_string()))
        .collect();

    let mut out = ModuleOutput::ok();
    out.changed = true;
    out.failed = rc != 0;
    if out.failed {
        out.msg = Some(format!("non-zero return code: {rc}"));
    }
    out.data.insert("rc".to_string(), Value::Number(rc.into()));
    out.data
        .insert("stdout".to_string(), Value::String(stdout_raw));
    out.data
        .insert("stderr".to_string(), Value::String(stderr_raw));
    out.data
        .insert("stdout_lines".to_string(), Value::Array(stdout_lines));
    out.data
        .insert("stderr_lines".to_string(), Value::Array(stderr_lines));
    Ok(out)
}

// ---------- Module: patch (pure Rust unified diff applier with idempotent dry-run) ----------

#[derive(Debug, Clone)]
struct PatchHunk {
    old_start: usize,
    old_count: usize,
    new_start: usize,
    new_count: usize,
    lines: Vec<PatchLine>,
}

#[derive(Debug, Clone)]
enum PatchLine {
    Context(String),
    Remove(String),
    Add(String),
    NoNewlineAfterPrev,
}

#[derive(Debug, Clone)]
struct FilePatch {
    old_path: String,
    new_path: String,
    hunks: Vec<PatchHunk>,
}

fn mod_patch(
    args: &Map<String, Value>,
    ctx: &ModuleContext<'_>,
) -> Result<ModuleOutput, AnsibleError> {
    let Some(raw_src) = get_str_arg(args, &["src"]) else {
        return Ok(ModuleOutput::failed("patch module requires 'src'"));
    };
    let dest_opt = get_str_arg(args, &["dest"]);
    let basedir_opt = get_str_arg(args, &["basedir"]);
    if dest_opt.is_none() && basedir_opt.is_none() {
        return Ok(ModuleOutput::failed(
            "patch module requires either 'dest' or 'basedir'",
        ));
    }
    let strip = args
        .get("strip")
        .and_then(|v| {
            v.as_u64()
                .or_else(|| v.as_str().and_then(|s| s.trim().parse::<u64>().ok()))
        })
        .unwrap_or(0) as usize;
    let remote_src = get_bool_arg(args, "remote_src", false);
    let backup = get_bool_arg(args, "backup", false);
    let ignore_whitespace = get_bool_arg(args, "ignore_whitespace", false);
    let state = get_str_arg(args, &["state"]).unwrap_or_else(|| "present".to_string());
    if state != "present" && state != "absent" {
        return Ok(ModuleOutput::failed(format!(
            "invalid state '{state}' for patch (expected 'present' or 'absent')"
        )));
    }
    let reverse = state == "absent";

    let patch_bytes = if remote_src {
        match read_target_bytes(&raw_src, ctx)? {
            Some(b) => b,
            None => {
                return Ok(ModuleOutput::failed(format!(
                    "remote patch file '{raw_src}' not found"
                )));
            }
        }
    } else {
        read_source_bytes(&raw_src, "files", ctx)?
    };
    let patch_text = String::from_utf8_lossy(&patch_bytes);
    let file_patches = match parse_unified_diff(&patch_text) {
        Ok(fps) if !fps.is_empty() => fps,
        Ok(_) => {
            return Ok(ModuleOutput::failed(format!(
                "patch file '{raw_src}' contains no unified diff hunks"
            )));
        }
        Err(msg) => return Ok(ModuleOutput::failed(msg)),
    };

    if dest_opt.is_some() && file_patches.len() > 1 {
        return Ok(ModuleOutput::failed(
            "patch with multiple files requires 'basedir' instead of single 'dest'",
        ));
    }

    // Phase 1: Pure in-memory dry-run across ALL target files before mutating anything.
    struct PlannedWrite {
        target_path: String,
        before: String,
        after: String,
        existed: bool,
    }

    let mut planned: Vec<PlannedWrite> = Vec::new();
    let mut diffs: Vec<String> = Vec::new();

    for fp in &file_patches {
        let target_path = if let Some(ref d) = dest_opt {
            d.clone()
        } else if let Some(ref bd) = basedir_opt {
            let header_path = if fp.new_path != "/dev/null" && !fp.new_path.is_empty() {
                &fp.new_path
            } else {
                &fp.old_path
            };
            let stripped = match strip_path_components(header_path, strip) {
                Ok(p) => p,
                Err(msg) => return Ok(ModuleOutput::failed(msg)),
            };
            let base_clean = bd.trim_end_matches('/');
            if base_clean.is_empty() {
                format!("/{stripped}")
            } else {
                format!("{base_clean}/{stripped}")
            }
        } else {
            return Ok(ModuleOutput::failed("missing dest/basedir"));
        };

        let existing_bytes = read_target_bytes(&target_path, ctx)?;
        let existed = existing_bytes.is_some();
        let before_text = existing_bytes
            .map(|b| String::from_utf8_lossy(&b).into_owned())
            .unwrap_or_default();

        match apply_file_patch(&before_text, fp, reverse, ignore_whitespace) {
            Ok(after_text) => {
                if after_text != before_text {
                    if ctx.diff_mode {
                        diffs.push(compute_unified_diff(
                            &format!("before: {target_path}"),
                            &before_text,
                            &format!("after: {target_path}"),
                            &after_text,
                        ));
                    }
                    planned.push(PlannedWrite {
                        target_path,
                        before: before_text,
                        after: after_text,
                        existed,
                    });
                }
            }
            Err(apply_err) => {
                // Idempotency check: if the opposite direction applies cleanly, the desired state is already present!
                if apply_file_patch(&before_text, fp, !reverse, ignore_whitespace).is_ok() {
                    continue;
                }
                return Ok(ModuleOutput::failed(format!(
                    "failed to apply patch '{raw_src}' to '{target_path}': {apply_err}"
                )));
            }
        }
    }

    let mut out = ModuleOutput::ok();
    if let Some(ref d) = dest_opt {
        out.data
            .insert("dest".to_string(), Value::String(d.clone()));
    }
    if let Some(ref bd) = basedir_opt {
        out.data
            .insert("basedir".to_string(), Value::String(bd.clone()));
    }
    out.data
        .insert("src".to_string(), Value::String(raw_src.clone()));

    if planned.is_empty() {
        out.changed = false;
        out.msg = Some("patch already applied (no changes)".to_string());
        return Ok(out);
    }

    out.changed = true;
    out.msg = Some(if reverse {
        "patch reversed".to_string()
    } else {
        "patch applied".to_string()
    });
    if !diffs.is_empty() {
        out.diff = Some(diffs.join(""));
    }

    // Phase 2: Commit validated changes atomically (unless --check).
    if !ctx.check_mode {
        for pw in &planned {
            if backup && pw.existed {
                let backup_path = format_backup_path(&pw.target_path);
                write_target_bytes(&backup_path, pw.before.as_bytes(), None, ctx)?;
                out.data
                    .insert("backup_file".to_string(), Value::String(backup_path));
            }
            write_target_bytes(&pw.target_path, pw.after.as_bytes(), None, ctx)?;
        }
    }

    Ok(out)
}

fn strip_path_components(raw: &str, strip: usize) -> Result<String, String> {
    let cleaned = raw.split('\t').next().unwrap_or(raw).trim();
    let trimmed = cleaned.trim_start_matches('/');
    let parts: Vec<&str> = trimmed.split('/').filter(|s| !s.is_empty()).collect();
    if strip >= parts.len() {
        return Err(format!(
            "cannot strip {strip} components from patch path '{cleaned}'"
        ));
    }
    let remaining = &parts[strip..];
    for seg in remaining {
        if *seg == ".." {
            return Err(format!(
                "refusing path traversal '..' in patch path '{cleaned}'"
            ));
        }
    }
    Ok(remaining.join("/"))
}

fn parse_unified_diff(text: &str) -> Result<Vec<FilePatch>, String> {
    let lines: Vec<&str> = text.lines().collect();
    let mut files: Vec<FilePatch> = Vec::new();
    let mut i = 0usize;

    while i < lines.len() {
        let line = lines.get(i).copied().unwrap_or_default();
        if let Some(old_raw) = line.strip_prefix("--- ") {
            let next_line = lines.get(i + 1).copied().unwrap_or_default();
            if let Some(new_raw) = next_line.strip_prefix("+++ ") {
                let old_path = old_raw
                    .split('\t')
                    .next()
                    .unwrap_or(old_raw)
                    .trim()
                    .to_string();
                let new_path = new_raw
                    .split('\t')
                    .next()
                    .unwrap_or(new_raw)
                    .trim()
                    .to_string();
                i += 2;
                let mut hunks = Vec::new();
                while i < lines.len() {
                    let cur = lines.get(i).copied().unwrap_or_default();
                    if cur.starts_with("--- ") || cur.starts_with("diff ") {
                        break;
                    }
                    if cur.starts_with("@@ ") {
                        let (old_start, old_count, new_start, new_count) = parse_hunk_header(cur)?;
                        i += 1;
                        let mut hlines = Vec::new();
                        let mut seen_old = 0usize;
                        let mut seen_new = 0usize;
                        while i < lines.len() {
                            let hl = lines.get(i).copied().unwrap_or_default();
                            if hl.starts_with("@@ ")
                                || hl.starts_with("diff ")
                                || (hl.starts_with("--- ")
                                    && seen_old >= old_count
                                    && seen_new >= new_count)
                            {
                                break;
                            }
                            if hl.starts_with('\\') {
                                hlines.push(PatchLine::NoNewlineAfterPrev);
                                i += 1;
                                continue;
                            }
                            if seen_old >= old_count && seen_new >= new_count {
                                break;
                            }
                            if let Some(rest) = hl.strip_prefix(' ') {
                                hlines.push(PatchLine::Context(rest.to_string()));
                                seen_old += 1;
                                seen_new += 1;
                                i += 1;
                            } else if let Some(rest) = hl.strip_prefix('-') {
                                hlines.push(PatchLine::Remove(rest.to_string()));
                                seen_old += 1;
                                i += 1;
                            } else if let Some(rest) = hl.strip_prefix('+') {
                                hlines.push(PatchLine::Add(rest.to_string()));
                                seen_new += 1;
                                i += 1;
                            } else if hl.is_empty() && seen_old < old_count && seen_new < new_count
                            {
                                // Some editors strip trailing space on empty context lines.
                                hlines.push(PatchLine::Context(String::new()));
                                seen_old += 1;
                                seen_new += 1;
                                i += 1;
                            } else {
                                break;
                            }
                        }
                        hunks.push(PatchHunk {
                            old_start,
                            old_count,
                            new_start,
                            new_count,
                            lines: hlines,
                        });
                    } else {
                        i += 1;
                    }
                }
                if !hunks.is_empty() {
                    files.push(FilePatch {
                        old_path,
                        new_path,
                        hunks,
                    });
                }
                continue;
            }
        }
        // Headerless hunk-only patch (valid when single `dest:` is explicitly given)
        if line.starts_with("@@ ") {
            let mut hunks = Vec::new();
            while i < lines.len() {
                let cur = lines.get(i).copied().unwrap_or_default();
                if !cur.starts_with("@@ ") {
                    break;
                }
                let (old_start, old_count, new_start, new_count) = parse_hunk_header(cur)?;
                i += 1;
                let mut hlines = Vec::new();
                let mut seen_old = 0usize;
                let mut seen_new = 0usize;
                while i < lines.len() {
                    let hl = lines.get(i).copied().unwrap_or_default();
                    if hl.starts_with("@@ ") || hl.starts_with("diff ") {
                        break;
                    }
                    if hl.starts_with('\\') {
                        hlines.push(PatchLine::NoNewlineAfterPrev);
                        i += 1;
                        continue;
                    }
                    if seen_old >= old_count && seen_new >= new_count {
                        break;
                    }
                    if let Some(rest) = hl.strip_prefix(' ') {
                        hlines.push(PatchLine::Context(rest.to_string()));
                        seen_old += 1;
                        seen_new += 1;
                        i += 1;
                    } else if let Some(rest) = hl.strip_prefix('-') {
                        hlines.push(PatchLine::Remove(rest.to_string()));
                        seen_old += 1;
                        i += 1;
                    } else if let Some(rest) = hl.strip_prefix('+') {
                        hlines.push(PatchLine::Add(rest.to_string()));
                        seen_new += 1;
                        i += 1;
                    } else {
                        break;
                    }
                }
                hunks.push(PatchHunk {
                    old_start,
                    old_count,
                    new_start,
                    new_count,
                    lines: hlines,
                });
            }
            if !hunks.is_empty() {
                files.push(FilePatch {
                    old_path: String::new(),
                    new_path: String::new(),
                    hunks,
                });
            }
            continue;
        }
        i += 1;
    }

    Ok(files)
}

fn parse_hunk_header(line: &str) -> Result<(usize, usize, usize, usize), String> {
    let rest = line
        .strip_prefix("@@ ")
        .ok_or_else(|| format!("malformed hunk header: {line}"))?;
    let header_body = rest
        .split(" @@")
        .next()
        .ok_or_else(|| format!("malformed hunk header (missing closing @@): {line}"))?;
    let mut parts = header_body.split_whitespace();
    let old_spec = parts
        .next()
        .and_then(|s| s.strip_prefix('-'))
        .ok_or_else(|| format!("malformed old range in hunk header: {line}"))?;
    let new_spec = parts
        .next()
        .and_then(|s| s.strip_prefix('+'))
        .ok_or_else(|| format!("malformed new range in hunk header: {line}"))?;
    let (os, oc) = parse_range(old_spec)?;
    let (ns, nc) = parse_range(new_spec)?;
    Ok((os, oc, ns, nc))
}

fn parse_range(spec: &str) -> Result<(usize, usize), String> {
    if let Some((start_s, count_s)) = spec.split_once(',') {
        let start = start_s
            .parse::<usize>()
            .map_err(|e| format!("invalid hunk start '{start_s}': {e}"))?;
        let count = count_s
            .parse::<usize>()
            .map_err(|e| format!("invalid hunk count '{count_s}': {e}"))?;
        Ok((start, count))
    } else {
        let start = spec
            .parse::<usize>()
            .map_err(|e| format!("invalid hunk start '{spec}': {e}"))?;
        Ok((start, 1))
    }
}

fn lines_equal(a: &str, b: &str, ignore_whitespace: bool) -> bool {
    if !ignore_whitespace {
        return a == b;
    }
    let norm = |s: &str| -> String { s.split_whitespace().collect::<Vec<_>>().join(" ") };
    norm(a) == norm(b)
}

fn apply_file_patch(
    input: &str,
    fp: &FilePatch,
    reverse: bool,
    ignore_whitespace: bool,
) -> Result<String, String> {
    let mut trailing_nl = input.ends_with('\n');
    let mut doc_lines: Vec<String> = if input.is_empty() {
        Vec::new()
    } else {
        input.lines().map(String::from).collect()
    };

    let mut line_offset: isize = 0;

    for (hunk_idx, hunk) in fp.hunks.iter().enumerate() {
        let (expected_start, expected_old, replacement, new_has_no_nl) =
            build_hunk_vectors(hunk, reverse);

        let preferred_idx: usize = if expected_start == 0 {
            0
        } else {
            let shifted = (expected_start as isize - 1) + line_offset;
            if shifted < 0 {
                0
            } else {
                (shifted as usize).min(doc_lines.len())
            }
        };

        let matched_idx =
            find_hunk_position(&doc_lines, &expected_old, preferred_idx, ignore_whitespace)
                .ok_or_else(|| {
                    format!(
                        "hunk #{} failed at line {} (expected {} line(s))",
                        hunk_idx + 1,
                        expected_start,
                        expected_old.len()
                    )
                })?;

        let end_idx = matched_idx + expected_old.len();
        let touches_eof = end_idx == doc_lines.len();
        doc_lines.splice(matched_idx..end_idx, replacement.clone());
        line_offset += (replacement.len() as isize) - (expected_old.len() as isize);

        if touches_eof {
            if new_has_no_nl {
                trailing_nl = false;
            } else if !doc_lines.is_empty() {
                trailing_nl = true;
            }
        }
    }

    if doc_lines.is_empty() {
        Ok(String::new())
    } else if trailing_nl {
        Ok(format!("{}\n", doc_lines.join("\n")))
    } else {
        Ok(doc_lines.join("\n"))
    }
}

fn build_hunk_vectors(hunk: &PatchHunk, reverse: bool) -> (usize, Vec<String>, Vec<String>, bool) {
    let start = if reverse {
        hunk.new_start
    } else {
        hunk.old_start
    };
    let mut expected = Vec::new();
    let mut replacement = Vec::new();
    let mut last_was_new = false;
    let mut new_no_nl = false;

    for hl in &hunk.lines {
        match hl {
            PatchLine::Context(s) => {
                expected.push(s.clone());
                replacement.push(s.clone());
                last_was_new = true;
            }
            PatchLine::Remove(s) => {
                if reverse {
                    replacement.push(s.clone());
                    last_was_new = true;
                } else {
                    expected.push(s.clone());
                    last_was_new = false;
                }
            }
            PatchLine::Add(s) => {
                if reverse {
                    expected.push(s.clone());
                    last_was_new = false;
                } else {
                    replacement.push(s.clone());
                    last_was_new = true;
                }
            }
            PatchLine::NoNewlineAfterPrev => {
                if last_was_new {
                    new_no_nl = true;
                }
            }
        }
    }
    let _ = (hunk.old_count, hunk.new_count);
    (start, expected, replacement, new_no_nl)
}

fn find_hunk_position(
    doc: &[String],
    expected: &[String],
    preferred: usize,
    ignore_whitespace: bool,
) -> Option<usize> {
    if expected.is_empty() {
        return Some(preferred.min(doc.len()));
    }
    if expected.len() > doc.len() {
        return None;
    }
    let max_start = doc.len() - expected.len();
    let matches_at = |idx: usize| -> bool {
        expected.iter().enumerate().all(|(k, exp)| {
            doc.get(idx + k)
                .is_some_and(|got| lines_equal(got, exp, ignore_whitespace))
        })
    };

    let start_clamped = preferred.min(max_start);
    if matches_at(start_clamped) {
        return Some(start_clamped);
    }
    // Search outward from preferred line offset (matching GNU patch offset search).
    let max_delta = max_start.max(start_clamped);
    for delta in 1..=max_delta {
        if start_clamped + delta <= max_start && matches_at(start_clamped + delta) {
            return Some(start_clamped + delta);
        }
        if delta <= start_clamped && matches_at(start_clamped - delta) {
            return Some(start_clamped - delta);
        }
    }
    None
}

// =========================================================================
// System Modules: authorized_key, known_hosts, sysctl
// =========================================================================

const VALID_SSH2_KEY_TYPES: &[&str] = &[
    "sk-ecdsa-sha2-nistp256@openssh.com",
    "sk-ecdsa-sha2-nistp256-cert-v01@openssh.com",
    "webauthn-sk-ecdsa-sha2-nistp256@openssh.com",
    "ecdsa-sha2-nistp256",
    "ecdsa-sha2-nistp256-cert-v01@openssh.com",
    "ecdsa-sha2-nistp384",
    "ecdsa-sha2-nistp384-cert-v01@openssh.com",
    "ecdsa-sha2-nistp521",
    "ecdsa-sha2-nistp521-cert-v01@openssh.com",
    "sk-ssh-ed25519@openssh.com",
    "sk-ssh-ed25519-cert-v01@openssh.com",
    "ssh-ed25519",
    "ssh-ed25519-cert-v01@openssh.com",
    "ssh-dss",
    "ssh-rsa",
    "ssh-xmss@openssh.com",
    "ssh-xmss-cert-v01@openssh.com",
    "rsa-sha2-256",
    "rsa-sha2-512",
    "ssh-rsa-cert-v01@openssh.com",
    "rsa-sha2-256-cert-v01@openssh.com",
    "rsa-sha2-512-cert-v01@openssh.com",
    "ssh-dss-cert-v01@openssh.com",
];

#[derive(Debug, Clone, PartialEq, Eq)]
enum AuthKeyEntry {
    Skipped {
        raw: String,
        rank: usize,
    },
    Key {
        key_blob: String,
        key_type: String,
        options: Vec<(String, Option<String>)>,
        comment: String,
        rank: usize,
    },
}

impl AuthKeyEntry {
    fn rank(&self) -> usize {
        match self {
            Self::Skipped { rank, .. } => *rank,
            Self::Key { rank, .. } => *rank,
        }
    }

    fn key_id(&self) -> &str {
        match self {
            Self::Skipped { raw, .. } => raw.as_str(),
            Self::Key { key_blob, .. } => key_blob.as_str(),
        }
    }
}

fn parse_key_options_str(options: &str) -> Vec<(String, Option<String>)> {
    let mut out = Vec::new();
    let trimmed = options.trim();
    if trimmed.is_empty() {
        return out;
    }
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for ch in trimmed.chars() {
        if escaped {
            cur.push(ch);
            escaped = false;
            continue;
        }
        if ch == '\\' && quote == Some('"') {
            cur.push(ch);
            escaped = true;
            continue;
        }
        if let Some(q) = quote {
            cur.push(ch);
            if ch == q {
                quote = None;
            }
        } else if ch == '"' || ch == '\'' {
            cur.push(ch);
            quote = Some(ch);
        } else if ch == ',' {
            let part = cur.trim();
            if !part.is_empty() {
                if let Some((k, v)) = part.split_once('=') {
                    out.push((k.to_string(), Some(v.to_string())));
                } else {
                    out.push((part.to_string(), None));
                }
            }
            cur.clear();
        } else {
            cur.push(ch);
        }
    }
    let part = cur.trim();
    if !part.is_empty() {
        if let Some((k, v)) = part.split_once('=') {
            out.push((k.to_string(), Some(v.to_string())));
        } else {
            out.push((part.to_string(), None));
        }
    }
    out
}

fn format_key_options(options: &[(String, Option<String>)]) -> String {
    if options.is_empty() {
        return String::new();
    }
    let parts: Vec<String> = options
        .iter()
        .map(|(k, v)| match v {
            Some(val) => format!("{k}={val}"),
            None => k.clone(),
        })
        .collect();
    format!("{} ", parts.join(","))
}

/// Split an authorized_keys line on whitespace while respecting double-quoted SSH option values.
fn split_ssh_key_parts(line: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    let mut escaped = false;
    for ch in line.chars() {
        if escaped {
            cur.push(ch);
            escaped = false;
            continue;
        }
        if ch == '\\' && in_quotes {
            cur.push(ch);
            escaped = true;
            continue;
        }
        if ch == '"' {
            in_quotes = !in_quotes;
            cur.push(ch);
            continue;
        }
        if ch.is_whitespace() && !in_quotes {
            if !cur.is_empty() {
                parts.push(std::mem::take(&mut cur));
            }
        } else {
            cur.push(ch);
        }
    }
    if !cur.is_empty() {
        parts.push(cur);
    }
    parts
}

fn parse_authorized_key_line(raw_line: &str, rank: usize) -> Option<AuthKeyEntry> {
    let unescaped = raw_line.replace("\\#", "#");
    let parts = split_ssh_key_parts(&unescaped);
    if parts.is_empty() {
        return None;
    }
    if parts.first().is_some_and(|p| p.starts_with('#')) {
        return Some(AuthKeyEntry::Skipped {
            raw: raw_line.to_string(),
            rank,
        });
    }
    let type_idx = parts
        .iter()
        .position(|p| VALID_SSH2_KEY_TYPES.contains(&p.as_str()))?;
    let key_type = parts.get(type_idx)?.clone();
    let key_blob = parts.get(type_idx + 1)?.clone();
    let options = if type_idx > 0 {
        let opt_str = parts.get(..type_idx).unwrap_or(&[]).join(" ");
        parse_key_options_str(&opt_str)
    } else {
        Vec::new()
    };
    let comment = if parts.len() > type_idx + 2 {
        parts.get(type_idx + 2..).unwrap_or(&[]).join(" ")
    } else {
        String::new()
    };
    Some(AuthKeyEntry::Key {
        key_blob,
        key_type,
        options,
        comment,
        rank,
    })
}

fn serialize_authorized_keys(entries: &BTreeMap<String, AuthKeyEntry>) -> String {
    let mut ordered: Vec<&AuthKeyEntry> = entries.values().collect();
    ordered.sort_by_key(|e| e.rank());
    let mut out = String::new();
    for entry in ordered {
        match entry {
            AuthKeyEntry::Skipped { raw, .. } => {
                out.push_str(raw);
                if !raw.ends_with('\n') {
                    out.push('\n');
                }
            }
            AuthKeyEntry::Key {
                key_blob,
                key_type,
                options,
                comment,
                ..
            } => {
                let opt_str = format_key_options(options);
                // Matches upstream `ansible.posix.authorized_key` serialize(): "%s%s %s %s\n"
                out.push_str(&format!("{opt_str}{key_type} {key_blob} {comment}\n"));
            }
        }
    }
    out
}

fn lookup_local_user_home(user: &str) -> Option<String> {
    if let Ok(passwd) = fs::read_to_string("/etc/passwd") {
        for line in passwd.lines() {
            let mut fields = line.split(':');
            if fields.next() == Some(user) {
                if let Some(home) = fields.nth(4) {
                    if !home.is_empty() {
                        return Some(home.to_string());
                    }
                }
            }
        }
    }
    None
}

fn resolve_authorized_keys_path(
    user: &str,
    explicit_path: Option<&str>,
    ctx: &ModuleContext<'_>,
) -> Result<(String, PathBuf), AnsibleError> {
    if let Some(raw_p) = explicit_path.filter(|s| !s.trim().is_empty()) {
        let expanded = expand_tilde_path(raw_p, ctx);
        if ctx.transport.is_some() {
            return Ok((expanded.clone(), PathBuf::from(&expanded)));
        }
        let resolved = resolve_target_path(&expanded, ctx.target_root, ctx.base_dir)?;
        return Ok((expanded, resolved));
    }

    if let Some(transport) = ctx.transport {
        let cmd = format!(
            "getent passwd {} 2>/dev/null | cut -d: -f6",
            shell_escape(user)
        );
        let default_home = if user == "root" {
            "/root".to_string()
        } else {
            format!("/home/{user}")
        };
        let home = match transport.exec_command(&cmd, None, ctx.use_become, ctx.become_user) {
            Ok(res) if res.rc == 0 => {
                let trimmed = res.stdout.trim();
                if trimmed.starts_with('/') {
                    trimmed.to_string()
                } else {
                    default_home
                }
            }
            _ => default_home,
        };
        let full = format!("{}/.ssh/authorized_keys", home.trim_end_matches('/'));
        return Ok((full.clone(), PathBuf::from(&full)));
    }

    let home = if ctx.target_root.is_some() {
        if user == "root" {
            "/root".to_string()
        } else {
            format!("/home/{user}")
        }
    } else {
        lookup_local_user_home(user).ok_or_else(|| {
            AnsibleError::module("authorized_key", format!("Failed to lookup user {user}"))
        })?
    };
    let raw = format!("{}/.ssh/authorized_keys", home.trim_end_matches('/'));
    let resolved = resolve_target_path(&raw, ctx.target_root, ctx.base_dir)?;
    Ok((raw, resolved))
}

fn expand_tilde_path(raw: &str, ctx: &ModuleContext<'_>) -> String {
    if let Some(rest) = raw.strip_prefix("~/") {
        if ctx.target_root.is_some() {
            return format!("/root/{rest}");
        }
        if let Ok(home) = std::env::var("HOME") {
            return format!("{}/{rest}", home.trim_end_matches('/'));
        }
    }
    raw.to_string()
}

/// `ansible.posix.authorized_key`: idempotently manage SSH authorized keys for a user
/// (`state: present|absent`, `key_options`, `exclusive`, `comment`, `manage_dir`, `--check`, `--diff`).
fn mod_authorized_key(
    args: &Map<String, Value>,
    ctx: &ModuleContext<'_>,
) -> Result<ModuleOutput, AnsibleError> {
    let user = args
        .get("user")
        .map(value_to_string)
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| AnsibleError::module("authorized_key", "missing required 'user'"))?;
    let mut key_raw = args
        .get("key")
        .map(value_to_string)
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| AnsibleError::module("authorized_key", "missing required 'key'"))?;
    let state = args
        .get("state")
        .and_then(|v| v.as_str())
        .unwrap_or("present");
    if state != "present" && state != "absent" {
        return Ok(ModuleOutput::failed(format!(
            "authorized_key: invalid state '{state}' (expected 'present' or 'absent')"
        )));
    }
    let explicit_path = args.get("path").and_then(|v| v.as_str());
    let manage_dir = args.get("manage_dir").map(to_ansible_bool).unwrap_or(true);
    let key_options = args.get("key_options").and_then(|v| v.as_str());
    let exclusive = args.get("exclusive").map(to_ansible_bool).unwrap_or(false);
    let comment_override = args.get("comment").and_then(|v| v.as_str());

    // Support `file:///path/to/key.pub` source matching upstream.
    if let Some(file_path) = key_raw.strip_prefix("file://") {
        let content = fs::read_to_string(file_path).map_err(|e| {
            AnsibleError::module(
                "authorized_key",
                format!("Failed to read key file {file_path}: {e}"),
            )
        })?;
        key_raw = content;
    }

    let (raw_keyfile, resolved_keyfile) = resolve_authorized_keys_path(&user, explicit_path, ctx)?;

    let existing_content = if let Some(transport) = ctx.transport {
        match transport.read_file(&resolved_keyfile, ctx.use_become, ctx.become_user)? {
            Some(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
            None => String::new(),
        }
    } else if resolved_keyfile.exists() {
        fs::read_to_string(&resolved_keyfile)
            .map_err(|e| AnsibleError::io(resolved_keyfile.display().to_string(), e))?
    } else {
        String::new()
    };

    // Parse existing authorized_keys lines preserving original line ordering via `rank`.
    let mut existing_keys: BTreeMap<String, AuthKeyEntry> = BTreeMap::new();
    for (rank_idx, line) in existing_content.split_inclusive('\n').enumerate() {
        let entry = match parse_authorized_key_line(line, rank_idx) {
            Some(e) => e,
            None => AuthKeyEntry::Skipped {
                raw: line.to_string(),
                rank: rank_idx,
            },
        };
        existing_keys.insert(entry.key_id().to_string(), entry);
    }

    let new_key_lines: Vec<&str> = key_raw
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .collect();

    let max_rank = existing_keys.len();
    let mut keys_to_exist: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    let mut do_write = false;

    for (idx, raw_line) in new_key_lines.iter().enumerate() {
        let Some(AuthKeyEntry::Key {
            key_blob,
            key_type,
            mut options,
            mut comment,
            ..
        }) = parse_authorized_key_line(raw_line, idx)
        else {
            return Ok(ModuleOutput::failed(format!(
                "invalid key specified: {raw_line}"
            )));
        };

        if let Some(ko) = key_options {
            options = parse_key_options_str(ko);
        }
        if let Some(cm) = comment_override {
            comment = cm.to_string();
        }

        let exact_match = match existing_keys.get(&key_blob) {
            Some(AuthKeyEntry::Key {
                key_type: et,
                options: eo,
                comment: ec,
                ..
            }) => {
                if state == "present" {
                    et == &key_type && eo == &options && ec == &comment
                } else {
                    true
                }
            }
            _ => false,
        };

        if state == "present" {
            keys_to_exist.insert(key_blob.clone());
            if !exact_match {
                let total_rank = max_rank + idx;
                existing_keys.insert(
                    key_blob.clone(),
                    AuthKeyEntry::Key {
                        key_blob,
                        key_type,
                        options,
                        comment,
                        rank: total_rank,
                    },
                );
                do_write = true;
            }
        } else if exact_match {
            existing_keys.remove(&key_blob);
            do_write = true;
        }
    }

    if state == "present" && exclusive {
        let to_remove: Vec<String> = existing_keys
            .keys()
            .filter(|k| !keys_to_exist.contains(*k))
            .cloned()
            .collect();
        for k in to_remove {
            existing_keys.remove(&k);
            do_write = true;
        }
    }

    let mut out = ModuleOutput::ok();
    out.data
        .insert("user".to_string(), Value::String(user.clone()));
    out.data
        .insert("key".to_string(), Value::String(key_raw.clone()));
    out.data
        .insert("keyfile".to_string(), Value::String(raw_keyfile.clone()));
    out.data
        .insert("state".to_string(), Value::String(state.to_string()));
    out.data
        .insert("exclusive".to_string(), Value::Bool(exclusive));
    out.data
        .insert("manage_dir".to_string(), Value::Bool(manage_dir));
    if let Some(ko) = key_options {
        out.data
            .insert("key_options".to_string(), Value::String(ko.to_string()));
    }

    if do_write {
        let new_content = serialize_authorized_keys(&existing_keys);
        out.changed = true;
        if ctx.diff_mode {
            out.diff = Some(compute_unified_diff(
                &format!("before: {raw_keyfile}"),
                &existing_content,
                &format!("after: {raw_keyfile}"),
                &new_content,
            ));
        }
        if !ctx.check_mode {
            if let Some(transport) = ctx.transport {
                if manage_dir {
                    if let Some(parent) = resolved_keyfile.parent() {
                        if !parent.as_os_str().is_empty() {
                            transport.mkdir_all(
                                parent,
                                Some(0o700),
                                ctx.use_become,
                                ctx.become_user,
                            )?;
                            transport.set_mode(parent, 0o700, ctx.use_become, ctx.become_user)?;
                        }
                    }
                }
                transport.write_file(
                    &resolved_keyfile,
                    new_content.as_bytes(),
                    Some(0o600),
                    ctx.use_become,
                    ctx.become_user,
                )?;
            } else {
                if manage_dir {
                    if let Some(parent) = resolved_keyfile.parent() {
                        if !parent.exists() {
                            fs::create_dir_all(parent)
                                .map_err(|e| AnsibleError::io(parent.display().to_string(), e))?;
                        }
                        #[cfg(unix)]
                        {
                            let _ = fs::set_permissions(parent, fs::Permissions::from_mode(0o700));
                        }
                    }
                }
                fs::write(&resolved_keyfile, new_content.as_bytes())
                    .map_err(|e| AnsibleError::io(resolved_keyfile.display().to_string(), e))?;
                #[cfg(unix)]
                {
                    let _ =
                        fs::set_permissions(&resolved_keyfile, fs::Permissions::from_mode(0o600));
                }
            }
        }
    }

    Ok(out)
}

// =========================================================================
// Pure-Rust RFC 3174 SHA-1 + HMAC-SHA1 for OpenSSH known_hosts host hashing
// =========================================================================

fn sha1_digest(data: &[u8]) -> [u8; 20] {
    let mut h0: u32 = 0x6745_2301;
    let mut h1: u32 = 0xEFCD_AB89;
    let mut h2: u32 = 0x98BA_DCFE;
    let mut h3: u32 = 0x1032_5476;
    let mut h4: u32 = 0xC3D2_E1F0;

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = Vec::with_capacity(data.len() + 72);
    msg.extend_from_slice(data);
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    let (chunks, _) = msg.as_chunks::<64>();
    for chunk in chunks {
        let mut w = [0u32; 80];
        let (words, _) = chunk.as_chunks::<4>();
        for (i, word_bytes) in words.iter().enumerate() {
            if let Some(slot) = w.get_mut(i) {
                *slot = u32::from_be_bytes(*word_bytes);
            }
        }
        for i in 16..80 {
            let v = w.get(i - 3).copied().unwrap_or(0)
                ^ w.get(i - 8).copied().unwrap_or(0)
                ^ w.get(i - 14).copied().unwrap_or(0)
                ^ w.get(i - 16).copied().unwrap_or(0);
            if let Some(slot) = w.get_mut(i) {
                *slot = v.rotate_left(1);
            }
        }
        let (mut a, mut b, mut c, mut d, mut e) = (h0, h1, h2, h3, h4);
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A82_7999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9_EBA1u32),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1B_BCDC),
                _ => (b ^ c ^ d, 0xCA62_C1D6),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h0 = h0.wrapping_add(a);
        h1 = h1.wrapping_add(b);
        h2 = h2.wrapping_add(c);
        h3 = h3.wrapping_add(d);
        h4 = h4.wrapping_add(e);
    }

    let mut out = [0u8; 20];
    for (idx, word) in [h0, h1, h2, h3, h4].iter().enumerate() {
        let bytes = word.to_be_bytes();
        if let Some(slice) = out.get_mut(idx * 4..idx * 4 + 4) {
            slice.copy_from_slice(&bytes);
        }
    }
    out
}

fn hmac_sha1(key: &[u8], msg: &[u8]) -> [u8; 20] {
    let mut block = [0u8; 64];
    if key.len() > 64 {
        let hashed = sha1_digest(key);
        if let Some(dst) = block.get_mut(..20) {
            dst.copy_from_slice(&hashed);
        }
    } else if let Some(dst) = block.get_mut(..key.len()) {
        dst.copy_from_slice(key);
    }
    let mut ipad = [0x36u8; 64];
    let mut opad = [0x5Cu8; 64];
    for i in 0..64 {
        if let (Some(ip), Some(op), Some(&kb)) = (ipad.get_mut(i), opad.get_mut(i), block.get(i)) {
            *ip ^= kb;
            *op ^= kb;
        }
    }
    let mut inner = Vec::with_capacity(64 + msg.len());
    inner.extend_from_slice(&ipad);
    inner.extend_from_slice(msg);
    let inner_hash = sha1_digest(&inner);

    let mut outer = Vec::with_capacity(64 + 20);
    outer.extend_from_slice(&opad);
    outer.extend_from_slice(&inner_hash);
    sha1_digest(&outer)
}

fn hash_openssh_host(host: &str) -> Result<String, AnsibleError> {
    let mut salt = [0u8; 20];
    getrandom::getrandom(&mut salt)
        .map_err(|e| AnsibleError::module("known_hosts", format!("getrandom failed: {e}")))?;
    let digest = hmac_sha1(&salt, host.as_bytes());
    Ok(format!(
        "|1|{}|{}",
        BASE64_STD.encode(salt),
        BASE64_STD.encode(digest)
    ))
}

fn known_host_field_matches(host_field: &str, target_host_lower: &str) -> bool {
    if let Some(rest) = host_field.strip_prefix("|1|") {
        let Some((salt_b64, hash_b64)) = rest.split_once('|') else {
            return false;
        };
        let Ok(salt) = BASE64_STD.decode(salt_b64.as_bytes()) else {
            return false;
        };
        let Ok(expected_hash) = BASE64_STD.decode(hash_b64.as_bytes()) else {
            return false;
        };
        let actual = hmac_sha1(&salt, target_host_lower.as_bytes());
        return actual.as_slice() == expected_hash.as_slice();
    }
    host_field
        .split(',')
        .any(|h| h.trim().eq_ignore_ascii_case(target_host_lower))
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ParsedKnownHostKey {
    marker: Option<String>,
    host_field: String,
    key_type: String,
    pubkey: String,
}

fn parse_known_hosts_line(line: &str) -> Option<ParsedKnownHostKey> {
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.starts_with('#') {
        return None;
    }
    let parts: Vec<&str> = trimmed.split_whitespace().collect();
    if parts.first().is_some_and(|p| p.starts_with('@')) {
        if parts.len() < 4 {
            return None;
        }
        Some(ParsedKnownHostKey {
            marker: Some((*parts.first()?).to_string()),
            host_field: (*parts.get(1)?).to_string(),
            key_type: (*parts.get(2)?).to_string(),
            pubkey: (*parts.get(3)?).to_string(),
        })
    } else {
        if parts.len() < 3 {
            return None;
        }
        Some(ParsedKnownHostKey {
            marker: None,
            host_field: (*parts.first()?).to_string(),
            key_type: (*parts.get(1)?).to_string(),
            pubkey: (*parts.get(2)?).to_string(),
        })
    }
}

fn apply_hash_host_to_key(host: &str, key_line: &str) -> Result<String, AnsibleError> {
    let mut parts: Vec<String> = key_line.split_whitespace().map(String::from).collect();
    let idx = if parts.first().is_some_and(|p| p.starts_with('@')) {
        1
    } else {
        0
    };
    let hashed = hash_openssh_host(host)?;
    if let Some(slot) = parts.get_mut(idx) {
        *slot = hashed;
    }
    Ok(parts.join(" "))
}

/// `ansible.builtin.known_hosts`: idempotently add or remove SSH host keys with optional
/// OpenSSH HMAC-SHA1 hostname hashing (`hash_host`), `--check`, and `--diff`.
fn mod_known_hosts(
    args: &Map<String, Value>,
    ctx: &ModuleContext<'_>,
) -> Result<ModuleOutput, AnsibleError> {
    let raw_name = args
        .get("name")
        .or_else(|| args.get("host"))
        .map(value_to_string)
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| AnsibleError::module("known_hosts", "missing required 'name'"))?;
    let host = raw_name.trim().to_ascii_lowercase();
    let state = args
        .get("state")
        .and_then(|v| v.as_str())
        .unwrap_or("present");
    if state != "present" && state != "absent" {
        return Ok(ModuleOutput::failed(format!(
            "known_hosts: invalid state '{state}' (expected 'present' or 'absent')"
        )));
    }
    let hash_host = args.get("hash_host").map(to_ansible_bool).unwrap_or(false);
    let raw_path = args
        .get("path")
        .and_then(|v| v.as_str())
        .unwrap_or("~/.ssh/known_hosts");
    let expanded_path = expand_tilde_path(raw_path, ctx);
    let resolved_path = if ctx.transport.is_some() {
        PathBuf::from(&expanded_path)
    } else {
        resolve_target_path(&expanded_path, ctx.target_root, ctx.base_dir)?
    };

    let mut key_opt = args
        .get("key")
        .filter(|v| !v.is_null())
        .map(value_to_string)
        .filter(|s| !s.trim().is_empty());

    if key_opt.is_none() && state != "absent" {
        return Ok(ModuleOutput::failed(
            "No key specified when adding a host".to_string(),
        ));
    }

    if host.contains(',') {
        return Ok(ModuleOutput::failed(
            "Comma separated list of names is not supported. Please pass a single name to lookup in the known_hosts file.".to_string(),
        ));
    }

    // Validate supplied key matches `name` BEFORE hashing (or via existing hash).
    if let Some(ref raw_key) = key_opt {
        let Some(parsed) = parse_known_hosts_line(raw_key) else {
            return Ok(ModuleOutput::failed(format!(
                "Invalid known_hosts key format: '{raw_key}'"
            )));
        };
        if !known_host_field_matches(&parsed.host_field, &host) {
            return Ok(ModuleOutput::failed(
                "Host parameter does not match hashed host field in supplied key".to_string(),
            ));
        }
    }

    if hash_host {
        if let Some(ref k) = key_opt {
            // Only hash if not already hashed.
            let already_hashed =
                parse_known_hosts_line(k).is_some_and(|p| p.host_field.starts_with("|1|"));
            if !already_hashed {
                key_opt = Some(apply_hash_host_to_key(&host, k)?);
            }
        }
    }

    let key_with_nl = key_opt.map(|mut k| {
        if !k.ends_with('\n') {
            k.push('\n');
        }
        k
    });

    let existing_content = if let Some(transport) = ctx.transport {
        match transport.read_file(&resolved_path, ctx.use_become, ctx.become_user)? {
            Some(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
            None => String::new(),
        }
    } else if resolved_path.exists() {
        fs::read_to_string(&resolved_path)
            .map_err(|e| AnsibleError::io(resolved_path.display().to_string(), e))?
    } else {
        String::new()
    };

    let existing_lines: Vec<String> = existing_content
        .split_inclusive('\n')
        .map(String::from)
        .collect();

    let mut out = ModuleOutput::ok();
    out.data.insert("name".to_string(), Value::String(raw_name));
    out.data
        .insert("path".to_string(), Value::String(expanded_path.clone()));
    out.data
        .insert("state".to_string(), Value::String(state.to_string()));
    out.data
        .insert("hash_host".to_string(), Value::Bool(hash_host));
    if let Some(ref k) = key_with_nl {
        out.data.insert("key".to_string(), Value::String(k.clone()));
    }

    let mut new_lines = existing_lines.clone();
    let mut changed = false;

    if state == "present" {
        let Some(ref new_key_line) = key_with_nl else {
            return Ok(ModuleOutput::failed(
                "No key specified when adding a host".to_string(),
            ));
        };
        let Some(new_parsed) = parse_known_hosts_line(new_key_line) else {
            return Ok(ModuleOutput::failed(format!(
                "Invalid known_hosts key format: '{new_key_line}'"
            )));
        };

        let mut exact_found = false;
        let mut replace_idx: Option<usize> = None;

        for (idx, line) in existing_lines.iter().enumerate() {
            let Some(found) = parse_known_hosts_line(line) else {
                continue;
            };
            if !known_host_field_matches(&found.host_field, &host) {
                continue;
            }
            let same_host_style = if new_parsed.host_field.starts_with("|1|")
                && found.host_field.starts_with("|1|")
            {
                true
            } else {
                new_parsed
                    .host_field
                    .eq_ignore_ascii_case(&found.host_field)
            };
            if found.marker == new_parsed.marker
                && same_host_style
                && found.key_type == new_parsed.key_type
                && found.pubkey == new_parsed.pubkey
            {
                exact_found = true;
                break;
            }
            if found.marker.is_none()
                && new_parsed.marker.is_none()
                && found.key_type == new_parsed.key_type
            {
                replace_idx = Some(idx);
                break;
            }
        }

        if !exact_found {
            if let Some(ridx) = replace_idx {
                new_lines.remove(ridx);
            }
            if let Some(last) = new_lines.last_mut() {
                if !last.ends_with('\n') {
                    last.push('\n');
                }
            }
            new_lines.push(new_key_line.clone());
            changed = true;
        }
    } else {
        // state == "absent"
        if let Some(ref target_key_line) = key_with_nl {
            let Some(target_parsed) = parse_known_hosts_line(target_key_line) else {
                return Ok(ModuleOutput::failed(format!(
                    "Invalid known_hosts key format: '{target_key_line}'"
                )));
            };
            let mut idx_to_remove: Option<usize> = None;
            for (idx, line) in existing_lines.iter().enumerate() {
                let Some(found) = parse_known_hosts_line(line) else {
                    continue;
                };
                if !known_host_field_matches(&found.host_field, &host) {
                    continue;
                }
                // Match upstream `known_hosts.py::search_for_host_key`:
                // - `@cert-authority` / `@revoked` entries require exact (marker, key_type, pubkey).
                // - Unmarked entries match exact key OR same key_type for the host.
                if found.marker.is_some() || target_parsed.marker.is_some() {
                    if found.marker == target_parsed.marker
                        && found.key_type == target_parsed.key_type
                        && found.pubkey == target_parsed.pubkey
                    {
                        idx_to_remove = Some(idx);
                        break;
                    }
                } else if found.key_type == target_parsed.key_type {
                    idx_to_remove = Some(idx);
                    break;
                }
            }
            if let Some(ridx) = idx_to_remove {
                new_lines.remove(ridx);
                changed = true;
            }
        } else {
            // Remove all keys for `host`.
            let before_len = new_lines.len();
            new_lines.retain(|line| {
                let Some(found) = parse_known_hosts_line(line) else {
                    return true;
                };
                !known_host_field_matches(&found.host_field, &host)
            });
            if new_lines.len() != before_len {
                changed = true;
            }
        }
    }

    if changed {
        let new_content = new_lines.concat();
        out.changed = true;
        if ctx.diff_mode {
            out.diff = Some(compute_unified_diff(
                &format!("before: {expanded_path}"),
                &existing_content,
                &format!("after: {expanded_path}"),
                &new_content,
            ));
        }
        if !ctx.check_mode {
            // When removing all keys for a host without specifying `key`, upstream invokes
            // `ssh-keygen -R <host> -f <path>`, which preserves the prior file at `<path>.old`.
            let write_old_backup = state == "absent" && key_with_nl.is_none();
            let old_path = PathBuf::from(format!("{}.old", resolved_path.display()));
            if let Some(transport) = ctx.transport {
                if write_old_backup {
                    transport.write_file(
                        &old_path,
                        existing_content.as_bytes(),
                        Some(0o644),
                        ctx.use_become,
                        ctx.become_user,
                    )?;
                }
                transport.write_file(
                    &resolved_path,
                    new_content.as_bytes(),
                    Some(0o644),
                    ctx.use_become,
                    ctx.become_user,
                )?;
            } else {
                if let Some(parent) = resolved_path.parent() {
                    if !parent.as_os_str().is_empty() && !parent.exists() {
                        fs::create_dir_all(parent)
                            .map_err(|e| AnsibleError::io(parent.display().to_string(), e))?;
                    }
                }
                if write_old_backup {
                    fs::write(&old_path, existing_content.as_bytes())
                        .map_err(|e| AnsibleError::io(old_path.display().to_string(), e))?;
                }
                fs::write(&resolved_path, new_content.as_bytes())
                    .map_err(|e| AnsibleError::io(resolved_path.display().to_string(), e))?;
                #[cfg(unix)]
                if write_old_backup {
                    let _ = fs::set_permissions(&resolved_path, fs::Permissions::from_mode(0o644));
                }
            }
        }
    }

    Ok(out)
}

fn normalize_sysctl_value(val: &Value) -> String {
    match val {
        Value::Bool(true) => "1".to_string(),
        Value::Bool(false) => "0".to_string(),
        Value::String(s) => {
            let lower = s.trim().to_ascii_lowercase();
            match lower.as_str() {
                "yes" | "on" | "true" => "1".to_string(),
                "no" | "off" | "false" => "0".to_string(),
                _ => s.trim().to_string(),
            }
        }
        other => value_to_string(other).trim().to_string(),
    }
}

/// `ansible.posix.sysctl` / `ansible.builtin.sysctl`: idempotent `key=value` persistence
/// in `sysctl_file` with optional kernel reload (`reload`, `sysctl_set`), `--check`, and `--diff`.
fn mod_sysctl(
    args: &Map<String, Value>,
    ctx: &ModuleContext<'_>,
) -> Result<ModuleOutput, AnsibleError> {
    let name = args
        .get("name")
        .or_else(|| args.get("key"))
        .map(value_to_string)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| AnsibleError::module("sysctl", "name cannot be blank"))?;
    let state = args
        .get("state")
        .and_then(|v| v.as_str())
        .unwrap_or("present");
    if state != "present" && state != "absent" {
        return Ok(ModuleOutput::failed(format!(
            "sysctl: invalid state '{state}' (expected 'present' or 'absent')"
        )));
    }
    let value_opt = args
        .get("value")
        .or_else(|| args.get("val"))
        .filter(|v| !v.is_null())
        .map(normalize_sysctl_value)
        .filter(|s| !s.is_empty());

    if state == "present" && value_opt.is_none() {
        return Ok(ModuleOutput::failed(
            "value cannot be blank when state=present".to_string(),
        ));
    }

    let raw_sysctl_file = args
        .get("sysctl_file")
        .and_then(|v| v.as_str())
        .unwrap_or("/etc/sysctl.conf");
    let reload = args.get("reload").map(to_ansible_bool).unwrap_or(true);
    let sysctl_set = args.get("sysctl_set").map(to_ansible_bool).unwrap_or(false);
    let ignoreerrors = args
        .get("ignoreerrors")
        .map(to_ansible_bool)
        .unwrap_or(false);

    let resolved_path = if ctx.transport.is_some() {
        PathBuf::from(raw_sysctl_file)
    } else {
        resolve_target_path(raw_sysctl_file, ctx.target_root, ctx.base_dir)?
    };

    let existing_content = if let Some(transport) = ctx.transport {
        match transport.read_file(&resolved_path, ctx.use_become, ctx.become_user)? {
            Some(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
            None => String::new(),
        }
    } else if resolved_path.exists() {
        fs::read_to_string(&resolved_path)
            .map_err(|e| AnsibleError::io(resolved_path.display().to_string(), e))?
    } else {
        String::new()
    };

    // Parse existing sysctl file matching upstream `read_sysctl_file()`.
    let mut file_values: BTreeMap<String, String> = BTreeMap::new();
    let file_lines: Vec<String> = existing_content
        .lines()
        .map(|l| l.trim().to_string())
        .collect();
    for line in &file_lines {
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            file_values.insert(k.trim().to_string(), v.trim().to_string());
        }
    }

    let write_file = if state == "absent" {
        file_values.contains_key(&name)
    } else {
        let desired = value_opt.as_deref().unwrap_or("");
        file_values.get(&name).map(String::as_str) != Some(desired)
    };

    // Rebuild sysctl file matching upstream `fix_lines()` (dedup keys, canonical `key=value\n`).
    let new_content = if write_file {
        let mut checked: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        let mut fixed_lines: Vec<String> = Vec::new();
        for line in &file_lines {
            if line.is_empty()
                || line.starts_with('#')
                || line.starts_with(';')
                || !line.contains('=')
            {
                fixed_lines.push(format!("{line}\n"));
                continue;
            }
            if let Some((rk, rv)) = line.split_once('=') {
                let k = rk.trim();
                let v = rv.trim();
                if checked.insert(k.to_string()) {
                    if k == name {
                        if state == "present" {
                            let desired = value_opt.as_deref().unwrap_or("");
                            fixed_lines.push(format!("{k}={desired}\n"));
                        }
                    } else {
                        fixed_lines.push(format!("{k}={v}\n"));
                    }
                }
            }
        }
        if !checked.contains(&name) && state == "present" {
            let desired = value_opt.as_deref().unwrap_or("");
            fixed_lines.push(format!("{name}={desired}\n"));
        }
        fixed_lines.concat()
    } else {
        existing_content.clone()
    };

    let mut out = ModuleOutput::ok();
    out.data
        .insert("name".to_string(), Value::String(name.clone()));
    if let Some(ref v) = value_opt {
        out.data
            .insert("value".to_string(), Value::String(v.clone()));
    }
    out.data
        .insert("state".to_string(), Value::String(state.to_string()));
    out.data.insert(
        "sysctl_file".to_string(),
        Value::String(raw_sysctl_file.to_string()),
    );
    out.data.insert("reload".to_string(), Value::Bool(reload));
    out.data
        .insert("sysctl_set".to_string(), Value::Bool(sysctl_set));

    if write_file {
        out.changed = true;
        if ctx.diff_mode {
            out.diff = Some(compute_unified_diff(
                &format!("before: {raw_sysctl_file}"),
                &existing_content,
                &format!("after: {raw_sysctl_file}"),
                &new_content,
            ));
        }
        if !ctx.check_mode {
            if let Some(transport) = ctx.transport {
                transport.write_file(
                    &resolved_path,
                    new_content.as_bytes(),
                    None,
                    ctx.use_become,
                    ctx.become_user,
                )?;
            } else {
                if let Some(parent) = resolved_path.parent() {
                    if !parent.as_os_str().is_empty() && !parent.exists() {
                        fs::create_dir_all(parent)
                            .map_err(|e| AnsibleError::io(parent.display().to_string(), e))?;
                    }
                }
                fs::write(&resolved_path, new_content.as_bytes())
                    .map_err(|e| AnsibleError::io(resolved_path.display().to_string(), e))?;
            }
        }
    }

    // Live kernel sysctl application / reload ONLY when running against a real host (not sandboxed)
    // and not in check_mode.
    if ctx.target_root.is_none() && !ctx.check_mode {
        if sysctl_set && state == "present" {
            if let Some(ref desired) = value_opt {
                let mut cmd_parts = vec!["sysctl".to_string()];
                if ignoreerrors {
                    cmd_parts.push("-e".to_string());
                }
                cmd_parts.push("-w".to_string());
                cmd_parts.push(format!("{name}={desired}"));
                let res = if let Some(transport) = ctx.transport {
                    transport.exec_argv(&cmd_parts, None, ctx.use_become, ctx.become_user)?
                } else {
                    let o = Command::new("sysctl")
                        .args(cmd_parts.get(1..).unwrap_or(&[]))
                        .output()
                        .map_err(|e| {
                            AnsibleError::module("sysctl", format!("sysctl -w failed: {e}"))
                        })?;
                    crate::ssh::CommandResult {
                        rc: o.status.code().unwrap_or(-1),
                        stdout: String::from_utf8_lossy(&o.stdout).into_owned(),
                        stderr: String::from_utf8_lossy(&o.stderr).into_owned(),
                    }
                };
                if res.rc != 0 {
                    return Ok(ModuleOutput::failed(format!(
                        "setting {name} failed: {}{}",
                        res.stdout, res.stderr
                    )));
                }
                out.changed = true;
            }
        }
        if out.changed && reload {
            let mut cmd_parts = vec!["sysctl".to_string()];
            if ignoreerrors {
                cmd_parts.push("-e".to_string());
            }
            cmd_parts.push("-p".to_string());
            cmd_parts.push(resolved_path.display().to_string());
            let res = if let Some(transport) = ctx.transport {
                transport.exec_argv(&cmd_parts, None, ctx.use_become, ctx.become_user)?
            } else {
                let o = Command::new("sysctl")
                    .args(cmd_parts.get(1..).unwrap_or(&[]))
                    .output()
                    .map_err(|e| {
                        AnsibleError::module("sysctl", format!("sysctl -p failed: {e}"))
                    })?;
                crate::ssh::CommandResult {
                    rc: o.status.code().unwrap_or(-1),
                    stdout: String::from_utf8_lossy(&o.stdout).into_owned(),
                    stderr: String::from_utf8_lossy(&o.stderr).into_owned(),
                }
            };
            if res.rc != 0 {
                return Ok(ModuleOutput::failed(format!(
                    "Failed to reload sysctl: {}{}",
                    res.stdout, res.stderr
                )));
            }
        }
    }

    Ok(out)
}

// ---------- Module: git ----------

fn run_git_command(
    args: &[String],
    cwd: Option<&Path>,
    ctx: &ModuleContext<'_>,
) -> Result<crate::ssh::CommandResult, AnsibleError> {
    if let Some(transport) = ctx.transport {
        let mut argv = Vec::with_capacity(args.len() + 1);
        argv.push("git".to_string());
        argv.extend(args.iter().cloned());
        return transport.exec_argv(&argv, cwd, ctx.use_become, ctx.become_user);
    }
    let mut cmd = Command::new("git");
    cmd.args(args);
    if let Some(dir) = cwd {
        cmd.current_dir(dir);
    }
    // Never hang waiting for interactive credentials in offline/automated runs.
    cmd.env("GIT_TERMINAL_PROMPT", "0");
    let out = cmd
        .output()
        .map_err(|e| AnsibleError::module("git", format!("failed to spawn git: {e}")))?;
    Ok(crate::ssh::CommandResult {
        rc: out.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
    })
}

fn is_hex_sha(s: &str) -> bool {
    (7..=40).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn git_ls_remote_resolve(
    repo: &str,
    version: &str,
    ctx: &ModuleContext<'_>,
) -> Result<Option<String>, AnsibleError> {
    if version.len() == 40 && is_hex_sha(version) {
        return Ok(Some(version.to_ascii_lowercase()));
    }
    let res = run_git_command(
        &["ls-remote".to_string(), "--".to_string(), repo.to_string()],
        None,
        ctx,
    )?;
    if res.rc != 0 {
        return Err(AnsibleError::module(
            "git",
            format!("git ls-remote failed for '{repo}': {}", res.stderr.trim()),
        ));
    }
    let mut refs: BTreeMap<String, String> = BTreeMap::new();
    for line in res.stdout.lines() {
        let mut parts = line.split_whitespace();
        if let (Some(sha), Some(rname)) = (parts.next(), parts.next()) {
            refs.insert(rname.to_string(), sha.to_string());
        }
    }
    if version == "HEAD" {
        if let Some(sha) = refs.get("HEAD") {
            return Ok(Some(sha.clone()));
        }
    }
    let candidates = [
        format!("refs/tags/{version}^{{}}"),
        format!("refs/tags/{version}"),
        format!("refs/heads/{version}"),
        version.to_string(),
    ];
    for cand in &candidates {
        if let Some(sha) = refs.get(cand) {
            return Ok(Some(sha.clone()));
        }
    }
    // If version is a short SHA against a local repository path, resolve via rev-parse directly.
    if is_hex_sha(version) && !repo.contains("://") && !repo.contains('@') {
        let rp = run_git_command(
            &[
                "-C".to_string(),
                repo.to_string(),
                "rev-parse".to_string(),
                "--verify".to_string(),
                format!("{version}^{{commit}}"),
            ],
            None,
            ctx,
        )?;
        if rp.rc == 0 {
            let sha = rp.stdout.trim();
            if !sha.is_empty() {
                return Ok(Some(sha.to_string()));
            }
        }
    }
    Ok(None)
}

fn resolve_git_repo_spec(raw_repo: &str, ctx: &ModuleContext<'_>) -> Result<String, AnsibleError> {
    if ctx.transport.is_some() {
        return Ok(raw_repo.to_string());
    }
    if let Some(file_part) = raw_repo.strip_prefix("file://") {
        let direct = Path::new(file_part);
        if direct.exists() {
            return Ok(raw_repo.to_string());
        }
        if ctx.target_root.is_some() {
            let resolved = resolve_target_path(file_part, ctx.target_root, ctx.base_dir)?;
            if resolved.exists() {
                return Ok(format!("file://{}", resolved.display()));
            }
        }
        return Ok(raw_repo.to_string());
    }
    if raw_repo.contains("://") || raw_repo.contains('@') {
        return Ok(raw_repo.to_string());
    }
    let direct = Path::new(raw_repo);
    if direct.exists() {
        return Ok(raw_repo.to_string());
    }
    if ctx.target_root.is_some() {
        let resolved = resolve_target_path(raw_repo, ctx.target_root, ctx.base_dir)?;
        if resolved.exists() {
            return Ok(resolved.display().to_string());
        }
    }
    Ok(raw_repo.to_string())
}

fn git_rev_parse_head(
    dest_str: &str,
    ctx: &ModuleContext<'_>,
) -> Result<Option<String>, AnsibleError> {
    let res = run_git_command(
        &[
            "-C".to_string(),
            dest_str.to_string(),
            "rev-parse".to_string(),
            "HEAD".to_string(),
        ],
        None,
        ctx,
    )?;
    if res.rc == 0 {
        let sha = res.stdout.trim();
        if !sha.is_empty() {
            return Ok(Some(sha.to_string()));
        }
    }
    Ok(None)
}

fn git_is_repo(dest_str: &str, bare: bool, ctx: &ModuleContext<'_>) -> Result<bool, AnsibleError> {
    if ctx.transport.is_none() && !Path::new(dest_str).exists() {
        return Ok(false);
    }
    let flag = if bare {
        "--is-bare-repository"
    } else {
        "--is-inside-work-tree"
    };
    let res = run_git_command(
        &[
            "-C".to_string(),
            dest_str.to_string(),
            "rev-parse".to_string(),
            flag.to_string(),
        ],
        None,
        ctx,
    )?;
    Ok(res.rc == 0 && res.stdout.trim() == "true")
}

fn mod_git(
    args: &Map<String, Value>,
    ctx: &ModuleContext<'_>,
) -> Result<ModuleOutput, AnsibleError> {
    let Some(raw_repo) = get_str_arg(args, &["repo", "name"]) else {
        return Ok(ModuleOutput::failed("git module requires 'repo'"));
    };
    let Some(raw_dest) = get_str_arg(args, &["dest"]) else {
        return Ok(ModuleOutput::failed("git module requires 'dest'"));
    };
    let version = get_str_arg(args, &["version"]).unwrap_or_else(|| "HEAD".to_string());
    let force = get_bool_arg(args, "force", false);
    let update = get_bool_arg(args, "update", true);
    let clone = get_bool_arg(args, "clone", true);
    let bare = get_bool_arg(args, "bare", false);
    let single_branch = get_bool_arg(args, "single_branch", false);
    let remote = get_str_arg(args, &["remote"]).unwrap_or_else(|| "origin".to_string());
    let depth: Option<u64> = match args.get("depth") {
        Some(Value::Number(n)) => n.as_u64(),
        Some(Value::String(s)) => s.trim().parse::<u64>().ok(),
        _ => None,
    };

    let repo_str = resolve_git_repo_spec(&raw_repo, ctx)?;
    let dest_path = if ctx.transport.is_some() {
        PathBuf::from(&raw_dest)
    } else {
        resolve_target_path(&raw_dest, ctx.target_root, ctx.base_dir)?
    };
    let dest_str = dest_path.display().to_string();

    let already_repo = git_is_repo(&dest_str, bare, ctx)?;

    if !already_repo {
        if !clone {
            let target_sha = match git_ls_remote_resolve(&repo_str, &version, ctx) {
                Ok(s) => s,
                Err(e) => return Ok(ModuleOutput::failed(e.to_string())),
            };
            let mut out = ModuleOutput::ok();
            out.changed = true;
            out.data.insert("before".to_string(), Value::Null);
            out.data.insert(
                "after".to_string(),
                target_sha.clone().map(Value::String).unwrap_or(Value::Null),
            );
            if ctx.diff_mode {
                let sha_disp = target_sha.as_deref().unwrap_or(&version);
                out.diff = Some(format!(">> Newly checked out {sha_disp}\n"));
            }
            return Ok(out);
        }

        // Check if dest exists and is non-empty without being a git repo
        let dest_non_empty = if let Some(transport) = ctx.transport {
            let st = transport.stat_path(&dest_path, false, ctx.use_become, ctx.become_user)?;
            if st.isdir {
                let ls = transport.exec_command(
                    &format!("ls -A -- {}", shell_escape(&dest_str)),
                    None,
                    ctx.use_become,
                    ctx.become_user,
                )?;
                !ls.stdout.trim().is_empty()
            } else {
                st.exists
            }
        } else if dest_path.is_dir() {
            fs::read_dir(&dest_path)
                .map(|mut it| it.next().is_some())
                .unwrap_or(false)
        } else {
            dest_path.exists()
        };
        if dest_non_empty {
            return Ok(ModuleOutput::failed(format!(
                "Destination directory {raw_dest} already exists and is not an empty directory or git repository"
            )));
        }

        let target_sha = match git_ls_remote_resolve(&repo_str, &version, ctx) {
            Ok(s) => s,
            Err(e) => return Ok(ModuleOutput::failed(e.to_string())),
        };

        if ctx.check_mode {
            let mut out = ModuleOutput::ok();
            out.changed = true;
            out.data.insert("before".to_string(), Value::Null);
            out.data.insert(
                "after".to_string(),
                target_sha.clone().map(Value::String).unwrap_or(Value::Null),
            );
            if ctx.diff_mode {
                let sha_disp = target_sha.as_deref().unwrap_or(&version);
                out.diff = Some(format!(">> Newly checked out {sha_disp}\n"));
            }
            return Ok(out);
        }

        // Ensure parent directory exists
        if let Some(parent) = dest_path.parent() {
            if !parent.as_os_str().is_empty() {
                if let Some(transport) = ctx.transport {
                    transport.mkdir_all(parent, None, ctx.use_become, ctx.become_user)?;
                } else if !parent.exists() {
                    fs::create_dir_all(parent)
                        .map_err(|e| AnsibleError::io(parent.display().to_string(), e))?;
                }
            }
        }

        let mut clone_args = vec!["clone".to_string()];
        if bare {
            clone_args.push("--bare".to_string());
        } else {
            clone_args.push("--origin".to_string());
            clone_args.push(remote.clone());
        }
        if let Some(d) = depth {
            clone_args.push("--depth".to_string());
            clone_args.push(d.to_string());
        }
        if single_branch {
            clone_args.push("--single-branch".to_string());
        }
        clone_args.push("--".to_string());
        clone_args.push(repo_str.clone());
        clone_args.push(dest_str.clone());

        let clone_res = run_git_command(&clone_args, None, ctx)?;
        if clone_res.rc != 0 {
            return Ok(ModuleOutput::failed(format!(
                "git clone failed (rc={}): {}",
                clone_res.rc,
                clone_res.stderr.trim()
            )));
        }

        if !bare && version != "HEAD" {
            if let Err(msg) = git_checkout_version(&dest_str, &remote, &version, force, ctx)? {
                return Ok(ModuleOutput::failed(msg));
            }
        }

        let after_sha = git_rev_parse_head(&dest_str, ctx)?;
        let mut out = ModuleOutput::ok();
        out.changed = true;
        out.data.insert("before".to_string(), Value::Null);
        out.data.insert(
            "after".to_string(),
            after_sha.clone().map(Value::String).unwrap_or(Value::Null),
        );
        if ctx.diff_mode {
            let sha_disp = after_sha.as_deref().unwrap_or(&version);
            out.diff = Some(format!(">> Newly checked out {sha_disp}\n"));
        }
        return Ok(out);
    }

    // Existing git repository at `dest`.
    let before_sha = git_rev_parse_head(&dest_str, ctx)?;

    if !update {
        let mut out = ModuleOutput::ok();
        out.changed = false;
        out.data.insert(
            "before".to_string(),
            before_sha.clone().map(Value::String).unwrap_or(Value::Null),
        );
        out.data.insert(
            "after".to_string(),
            before_sha.map(Value::String).unwrap_or(Value::Null),
        );
        return Ok(out);
    }

    let cur_url_res = run_git_command(
        &[
            "-C".to_string(),
            dest_str.clone(),
            "remote".to_string(),
            "get-url".to_string(),
            remote.clone(),
        ],
        None,
        ctx,
    )?;
    let remote_url_changed = cur_url_res.rc == 0 && cur_url_res.stdout.trim() != repo_str.trim();

    let has_local_mods = if bare {
        false
    } else {
        let st_res = run_git_command(
            &[
                "-C".to_string(),
                dest_str.clone(),
                "status".to_string(),
                "--porcelain".to_string(),
                "--untracked-files=no".to_string(),
            ],
            None,
            ctx,
        )?;
        st_res.rc == 0 && !st_res.stdout.trim().is_empty()
    };

    if has_local_mods && !force {
        return Ok(ModuleOutput::failed(format!(
            "Local modifications exist in the destination: {raw_dest} (force=no)."
        )));
    }

    if ctx.check_mode {
        let mut target_sha = match git_ls_remote_resolve(&repo_str, &version, ctx) {
            Ok(s) => s,
            Err(e) => return Ok(ModuleOutput::failed(e.to_string())),
        };
        if target_sha.is_none() {
            let rp = run_git_command(
                &[
                    "-C".to_string(),
                    dest_str.clone(),
                    "rev-parse".to_string(),
                    "--verify".to_string(),
                    format!("{version}^{{commit}}"),
                ],
                None,
                ctx,
            )?;
            if rp.rc == 0 && !rp.stdout.trim().is_empty() {
                target_sha = Some(rp.stdout.trim().to_string());
            }
        }
        let after_sha = target_sha.or_else(|| before_sha.clone());
        let sha_changed = before_sha != after_sha;
        let changed = sha_changed || (has_local_mods && force) || remote_url_changed;

        let mut out = ModuleOutput::ok();
        out.changed = changed;
        out.data.insert(
            "before".to_string(),
            before_sha.clone().map(Value::String).unwrap_or(Value::Null),
        );
        out.data.insert(
            "after".to_string(),
            after_sha.clone().map(Value::String).unwrap_or(Value::Null),
        );
        out.data.insert(
            "remote_url_changed".to_string(),
            Value::Bool(remote_url_changed),
        );
        if changed && ctx.diff_mode {
            if let (Some(b), Some(a)) = (&before_sha, &after_sha) {
                if b != a {
                    let gd = run_git_command(
                        &[
                            "-C".to_string(),
                            dest_str.clone(),
                            "diff".to_string(),
                            b.clone(),
                            a.clone(),
                        ],
                        None,
                        ctx,
                    )?;
                    if gd.rc == 0 && !gd.stdout.is_empty() {
                        out.diff = Some(gd.stdout);
                    } else {
                        out.diff = Some(compute_unified_diff(
                            &format!("before: {raw_dest}"),
                            &format!("{b}\n"),
                            &format!("after: {raw_dest}"),
                            &format!("{a}\n"),
                        ));
                    }
                } else if has_local_mods {
                    let gd = run_git_command(
                        &["-C".to_string(), dest_str.clone(), "diff".to_string()],
                        None,
                        ctx,
                    )?;
                    if gd.rc == 0 && !gd.stdout.is_empty() {
                        out.diff = Some(gd.stdout);
                    }
                }
            }
        }
        return Ok(out);
    }

    if remote_url_changed {
        let set_url = run_git_command(
            &[
                "-C".to_string(),
                dest_str.clone(),
                "remote".to_string(),
                "set-url".to_string(),
                remote.clone(),
                repo_str.clone(),
            ],
            None,
            ctx,
        )?;
        if set_url.rc != 0 {
            return Ok(ModuleOutput::failed(format!(
                "git remote set-url failed: {}",
                set_url.stderr.trim()
            )));
        }
    }

    let local_mod_diff = if has_local_mods && force && ctx.diff_mode {
        let gd = run_git_command(
            &[
                "-C".to_string(),
                dest_str.clone(),
                "diff".to_string(),
                "-R".to_string(),
            ],
            None,
            ctx,
        )?;
        if gd.rc == 0 && !gd.stdout.is_empty() {
            Some(gd.stdout)
        } else {
            None
        }
    } else {
        None
    };

    if has_local_mods && force {
        let rst = run_git_command(
            &[
                "-C".to_string(),
                dest_str.clone(),
                "reset".to_string(),
                "--hard".to_string(),
                "HEAD".to_string(),
            ],
            None,
            ctx,
        )?;
        if rst.rc != 0 {
            return Ok(ModuleOutput::failed(format!(
                "git reset --hard failed: {}",
                rst.stderr.trim()
            )));
        }
    }

    let mut fetch_args = vec![
        "-C".to_string(),
        dest_str.clone(),
        "fetch".to_string(),
        "--tags".to_string(),
        "--prune".to_string(),
    ];
    if force {
        fetch_args.push("--force".to_string());
    }
    fetch_args.push(remote.clone());
    let fetch_res = run_git_command(&fetch_args, None, ctx)?;
    if fetch_res.rc != 0 {
        return Ok(ModuleOutput::failed(format!(
            "git fetch failed (rc={}): {}",
            fetch_res.rc,
            fetch_res.stderr.trim()
        )));
    }

    if !bare {
        let eff_version = if version == "HEAD" {
            // Resolve remote HEAD symbolic ref or commit SHA
            let sym = run_git_command(
                &[
                    "-C".to_string(),
                    dest_str.clone(),
                    "symbolic-ref".to_string(),
                    "--short".to_string(),
                    format!("refs/remotes/{remote}/HEAD"),
                ],
                None,
                ctx,
            )?;
            if sym.rc == 0 {
                let s = sym.stdout.trim();
                s.strip_prefix(&format!("{remote}/"))
                    .unwrap_or(s)
                    .to_string()
            } else {
                git_ls_remote_resolve(&repo_str, "HEAD", ctx)?.unwrap_or_else(|| "HEAD".to_string())
            }
        } else {
            version.clone()
        };
        if let Err(msg) = git_checkout_version(&dest_str, &remote, &eff_version, force, ctx)? {
            return Ok(ModuleOutput::failed(msg));
        }
    }

    let after_sha = git_rev_parse_head(&dest_str, ctx)?;
    let sha_changed = before_sha != after_sha;
    let changed = sha_changed || (has_local_mods && force) || remote_url_changed;

    let mut out = ModuleOutput::ok();
    out.changed = changed;
    out.data.insert(
        "before".to_string(),
        before_sha.clone().map(Value::String).unwrap_or(Value::Null),
    );
    out.data.insert(
        "after".to_string(),
        after_sha.clone().map(Value::String).unwrap_or(Value::Null),
    );
    out.data.insert(
        "remote_url_changed".to_string(),
        Value::Bool(remote_url_changed),
    );
    if changed && ctx.diff_mode && !bare {
        if let (Some(b), Some(a)) = (&before_sha, &after_sha) {
            if b != a {
                let gd = run_git_command(
                    &[
                        "-C".to_string(),
                        dest_str.clone(),
                        "diff".to_string(),
                        b.clone(),
                        a.clone(),
                    ],
                    None,
                    ctx,
                )?;
                if gd.rc == 0 && !gd.stdout.is_empty() {
                    out.diff = Some(gd.stdout);
                }
            } else if local_mod_diff.is_some() {
                out.diff = local_mod_diff;
            }
        }
    }
    Ok(out)
}

fn git_checkout_version(
    dest_str: &str,
    remote: &str,
    version: &str,
    force: bool,
    ctx: &ModuleContext<'_>,
) -> Result<Result<(), String>, AnsibleError> {
    // Prefer tracking remote branch if `refs/remotes/<remote>/<version>` exists.
    let remote_branch_ref = format!("refs/remotes/{remote}/{version}");
    let has_remote_branch = run_git_command(
        &[
            "-C".to_string(),
            dest_str.to_string(),
            "show-ref".to_string(),
            "--verify".to_string(),
            "--quiet".to_string(),
            remote_branch_ref.clone(),
        ],
        None,
        ctx,
    )?
    .rc == 0;

    let mut args = vec![
        "-C".to_string(),
        dest_str.to_string(),
        "checkout".to_string(),
    ];
    if force {
        args.push("--force".to_string());
    }
    if has_remote_branch {
        args.push("-B".to_string());
        args.push(version.to_string());
        args.push(remote_branch_ref);
    } else {
        args.push("--detach".to_string());
        args.push(version.to_string());
    }

    let co = run_git_command(&args, None, ctx)?;
    if co.rc != 0 {
        return Ok(Err(format!(
            "Failed to checkout '{version}' in '{dest_str}': {}",
            co.stderr.trim()
        )));
    }
    Ok(Ok(()))
}

// ---------- Module: wait_for_connection ----------

fn mod_wait_for_connection(
    args: &Map<String, Value>,
    ctx: &ModuleContext<'_>,
) -> Result<ModuleOutput, AnsibleError> {
    let delay = get_f64_arg(args, "delay", 0.0).max(0.0);
    let sleep_secs = get_f64_arg(args, "sleep", 1.0).clamp(0.01, 60.0);
    let timeout_secs = get_f64_arg(args, "timeout", 600.0).max(0.0);
    let _connect_timeout = get_f64_arg(args, "connect_timeout", 5.0).clamp(0.05, 60.0);

    let start = Instant::now();
    if delay > 0.0 {
        std::thread::sleep(Duration::from_secs_f64(delay));
    }
    let deadline = start + Duration::from_secs_f64(delay + timeout_secs);
    let sleep_dur = Duration::from_secs_f64(sleep_secs);

    let mut last_err = String::new();
    loop {
        let ok = if let Some(transport) = ctx.transport {
            match transport.exec_command("echo ansible_rs_conn_ok", None, false, None) {
                Ok(res) if res.rc == 0 && res.stdout.contains("ansible_rs_conn_ok") => true,
                Ok(res) => {
                    last_err = format!("rc={} stderr={}", res.rc, res.stderr.trim());
                    false
                }
                Err(e) => {
                    last_err = e.to_string();
                    false
                }
            }
        } else {
            true
        };

        if ok {
            let mut out = ModuleOutput::ok();
            out.data.insert(
                "elapsed".to_string(),
                Value::Number(start.elapsed().as_secs().into()),
            );
            return Ok(out);
        }

        let now = Instant::now();
        if now >= deadline {
            let mut out = ModuleOutput::failed(format!(
                "timed out waiting for connection test after {}s: {last_err}",
                start.elapsed().as_secs()
            ));
            out.data.insert(
                "elapsed".to_string(),
                Value::Number(start.elapsed().as_secs().into()),
            );
            return Ok(out);
        }
        let remaining = deadline.saturating_duration_since(now);
        std::thread::sleep(sleep_dur.min(remaining));
    }
}

// ---------- Module: archive ----------

fn crc32_ieee(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

/// Deterministic, zero-dependency, safe-Rust stored ZIP archive writer (compatible with `unzip` & Python `zipfile`).
fn write_stored_zip_archive(
    dest: &Path,
    entries: &[(String, Vec<u8>, u32)],
) -> Result<(), AnsibleError> {
    let mut buf: Vec<u8> = Vec::new();
    let mut central_dir: Vec<u8> = Vec::new();

    for (name, data, mode) in entries {
        let name_bytes = name.as_bytes();
        let crc = crc32_ieee(data);
        let size = u32::try_from(data.len()).map_err(|_| {
            AnsibleError::module("archive", format!("zip entry '{name}' exceeds 4 GiB"))
        })?;
        let name_len = u16::try_from(name_bytes.len()).map_err(|_| {
            AnsibleError::module("archive", format!("zip entry name '{name}' too long"))
        })?;
        let local_offset = u32::try_from(buf.len()).map_err(|_| {
            AnsibleError::module("archive", "zip archive offset exceeds 4 GiB".to_string())
        })?;

        // Local file header
        buf.extend_from_slice(&0x0403_4B50u32.to_le_bytes());
        buf.extend_from_slice(&20u16.to_le_bytes()); // version needed
        buf.extend_from_slice(&0u16.to_le_bytes()); // flags
        buf.extend_from_slice(&0u16.to_le_bytes()); // method = store (0)
        buf.extend_from_slice(&0u16.to_le_bytes()); // mod time
        buf.extend_from_slice(&0x5421u16.to_le_bytes()); // mod date (deterministic)
        buf.extend_from_slice(&crc.to_le_bytes());
        buf.extend_from_slice(&size.to_le_bytes());
        buf.extend_from_slice(&size.to_le_bytes());
        buf.extend_from_slice(&name_len.to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes()); // extra len
        buf.extend_from_slice(name_bytes);
        buf.extend_from_slice(data);

        // Central directory header
        let ext_attr: u32 = ((0o100_000 | (mode & 0o7777)) << 16) | 0x20;
        central_dir.extend_from_slice(&0x0201_4B50u32.to_le_bytes());
        central_dir.extend_from_slice(&0x031Eu16.to_le_bytes()); // version made by (Unix)
        central_dir.extend_from_slice(&20u16.to_le_bytes()); // version needed
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // flags
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // method = store
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // mod time
        central_dir.extend_from_slice(&0x5421u16.to_le_bytes()); // mod date
        central_dir.extend_from_slice(&crc.to_le_bytes());
        central_dir.extend_from_slice(&size.to_le_bytes());
        central_dir.extend_from_slice(&size.to_le_bytes());
        central_dir.extend_from_slice(&name_len.to_le_bytes());
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // extra len
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // comment len
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // disk start
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // internal attr
        central_dir.extend_from_slice(&ext_attr.to_le_bytes());
        central_dir.extend_from_slice(&local_offset.to_le_bytes());
        central_dir.extend_from_slice(name_bytes);
    }

    let cd_offset = u32::try_from(buf.len()).map_err(|_| {
        AnsibleError::module("archive", "zip central directory exceeds 4 GiB".to_string())
    })?;
    let cd_size = u32::try_from(central_dir.len()).map_err(|_| {
        AnsibleError::module("archive", "zip central directory size overflow".to_string())
    })?;
    let count = u16::try_from(entries.len()).map_err(|_| {
        AnsibleError::module("archive", "zip entry count exceeds 65535".to_string())
    })?;

    buf.extend_from_slice(&central_dir);
    // End of central directory record
    buf.extend_from_slice(&0x0605_4B50u32.to_le_bytes());
    buf.extend_from_slice(&0u16.to_le_bytes());
    buf.extend_from_slice(&0u16.to_le_bytes());
    buf.extend_from_slice(&count.to_le_bytes());
    buf.extend_from_slice(&count.to_le_bytes());
    buf.extend_from_slice(&cd_size.to_le_bytes());
    buf.extend_from_slice(&cd_offset.to_le_bytes());
    buf.extend_from_slice(&0u16.to_le_bytes());

    if let Some(parent) = dest.parent() {
        if !parent.exists() {
            fs::create_dir_all(parent)
                .map_err(|e| AnsibleError::io(parent.display().to_string(), e))?;
        }
    }
    fs::write(dest, &buf).map_err(|e| AnsibleError::io(dest.display().to_string(), e))?;
    Ok(())
}

fn read_zip_entry_names(archive_path: &Path) -> Option<Vec<String>> {
    let bytes = fs::read(archive_path).ok()?;
    let mut eocd_pos: Option<usize> = None;
    if bytes.len() < 22 {
        return None;
    }
    let min_pos = bytes.len().saturating_sub(65_557);
    let mut pos = bytes.len() - 22;
    loop {
        if read_u32_le(&bytes, pos) == Some(0x0605_4B50) {
            eocd_pos = Some(pos);
            break;
        }
        if pos <= min_pos {
            break;
        }
        pos -= 1;
    }
    let eocd = eocd_pos?;
    let total_entries = usize::from(read_u16_le(&bytes, eocd + 10)?);
    let cd_offset = usize::try_from(read_u32_le(&bytes, eocd + 16)?).ok()?;
    let mut cursor = cd_offset;
    let mut names = Vec::with_capacity(total_entries);
    for _ in 0..total_entries {
        if read_u32_le(&bytes, cursor) != Some(0x0201_4B50) {
            return None;
        }
        let name_len = usize::from(read_u16_le(&bytes, cursor + 28)?);
        let extra_len = usize::from(read_u16_le(&bytes, cursor + 30)?);
        let comment_len = usize::from(read_u16_le(&bytes, cursor + 32)?);
        let name_start = cursor + 46;
        let name_end = name_start.checked_add(name_len)?;
        let raw_name = bytes.get(name_start..name_end)?;
        let name = String::from_utf8_lossy(raw_name)
            .trim_start_matches("./")
            .trim_end_matches('/')
            .to_string();
        if !name.is_empty() {
            names.push(name);
        }
        cursor = name_end.checked_add(extra_len)?.checked_add(comment_len)?;
    }
    names.sort();
    Some(names)
}

fn read_tar_entry_names(archive_path: &Path) -> Option<Vec<String>> {
    let out = Command::new("tar")
        .arg("-tf")
        .arg(archive_path)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let mut names: Vec<String> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter(|l| !l.ends_with('/'))
        .map(|l| l.trim_start_matches("./").to_string())
        .filter(|l| !l.is_empty())
        .collect();
    names.sort();
    Some(names)
}

fn expand_local_archive_glob(
    raw_spec: &str,
    ctx: &ModuleContext<'_>,
) -> Result<Vec<PathBuf>, AnsibleError> {
    if !raw_spec.contains('*') && !raw_spec.contains('?') && !raw_spec.contains('[') {
        let p = resolve_target_path(raw_spec, ctx.target_root, ctx.base_dir)?;
        if p.exists() {
            return Ok(vec![p]);
        }
        return Ok(Vec::new());
    }
    let p_raw = Path::new(raw_spec);
    let parent_str = p_raw.parent().and_then(|p| p.to_str()).unwrap_or(".");
    let file_pat = p_raw.file_name().and_then(|n| n.to_str()).unwrap_or("*");
    let parent_dir = resolve_target_path(parent_str, ctx.target_root, ctx.base_dir)?;
    if !parent_dir.is_dir() {
        return Ok(Vec::new());
    }
    let re = compile_find_pattern(file_pat, false)?;
    let mut matched = Vec::new();
    for entry in fs::read_dir(&parent_dir)
        .map_err(|e| AnsibleError::io(parent_dir.display().to_string(), e))?
    {
        let entry = entry.map_err(|e| AnsibleError::io(parent_dir.display().to_string(), e))?;
        let fname = entry.file_name().to_string_lossy().into_owned();
        if re.is_match(&fname) {
            matched.push(entry.path());
        }
    }
    matched.sort();
    Ok(matched)
}

fn collect_archive_files_recursive(
    root_path: &Path,
    arc_root: &Path,
    excludes: &[PathBuf],
    exclude_res: &[Regex],
    out: &mut Vec<(String, PathBuf)>,
) -> Result<(), AnsibleError> {
    if excludes
        .iter()
        .any(|ex| root_path == ex || root_path.starts_with(ex))
    {
        return Ok(());
    }
    let rel = root_path
        .strip_prefix(arc_root)
        .unwrap_or(root_path)
        .to_string_lossy()
        .replace('\\', "/");
    if exclude_res.iter().any(|re| re.is_match(&rel)) {
        return Ok(());
    }
    let meta = fs::symlink_metadata(root_path)
        .map_err(|e| AnsibleError::io(root_path.display().to_string(), e))?;
    if meta.is_dir() {
        let mut children: Vec<PathBuf> = fs::read_dir(root_path)
            .map_err(|e| AnsibleError::io(root_path.display().to_string(), e))?
            .filter_map(|e| e.ok().map(|x| x.path()))
            .collect();
        children.sort();
        for ch in children {
            collect_archive_files_recursive(&ch, arc_root, excludes, exclude_res, out)?;
        }
    } else if meta.is_file() {
        out.push((rel, root_path.to_path_buf()));
    }
    Ok(())
}

fn common_parent_dir(paths: &[PathBuf]) -> PathBuf {
    let mut parents: Vec<Vec<std::ffi::OsString>> = paths
        .iter()
        .map(|p| {
            p.parent()
                .unwrap_or_else(|| Path::new("/"))
                .components()
                .map(|c| c.as_os_str().to_os_string())
                .collect()
        })
        .collect();
    let Some(first) = parents.first().cloned() else {
        return PathBuf::from("/");
    };
    let mut common_len = first.len();
    for p in parents.drain(1..) {
        let mut i = 0;
        while i < common_len && i < p.len() && first.get(i) == p.get(i) {
            i += 1;
        }
        common_len = i;
    }
    let mut out = PathBuf::new();
    for comp in first.into_iter().take(common_len) {
        out.push(comp);
    }
    if out.as_os_str().is_empty() {
        PathBuf::from("/")
    } else {
        out
    }
}

fn mod_archive(
    args: &Map<String, Value>,
    ctx: &ModuleContext<'_>,
) -> Result<ModuleOutput, AnsibleError> {
    let raw_paths = extract_find_str_list(args.get("path"), false);
    if raw_paths.is_empty() {
        return Ok(ModuleOutput::failed("archive module requires 'path'"));
    }
    let format = get_str_arg(args, &["format"])
        .unwrap_or_else(|| "gz".to_string())
        .to_ascii_lowercase();
    if !matches!(format.as_str(), "gz" | "tgz" | "tar" | "bz2" | "xz" | "zip") {
        return Ok(ModuleOutput::failed(format!(
            "archive: unsupported format '{format}' (supported: gz, tgz, tar, bz2, xz, zip)"
        )));
    }
    let remove = get_bool_arg(args, "remove", false);
    let desired_mode = match args.get("mode") {
        Some(v) if !v.is_null() => Some(parse_mode(v)?),
        _ => None,
    };
    let raw_excludes = extract_find_str_list(args.get("exclude_path"), false);
    let raw_excl_pats = extract_find_str_list(args.get("exclusion_patterns"), false);

    let ext = match format.as_str() {
        "gz" | "tgz" => "tar.gz",
        "bz2" => "tar.bz2",
        "xz" => "tar.xz",
        "tar" => "tar",
        "zip" => "zip",
        _ => "tar.gz",
    };
    let raw_dest = get_str_arg(args, &["dest"]).unwrap_or_else(|| {
        let first = raw_paths.first().map(String::as_str).unwrap_or("archive");
        format!("{}.{ext}", first.trim_end_matches('/'))
    });

    // Remote SSH archive execution via python3/tar
    if let Some(transport) = ctx.transport {
        let paths_json = serde_json::to_string(&raw_paths)?;
        let excl_json = serde_json::to_string(&raw_excludes)?;
        let excl_pat_json = serde_json::to_string(&raw_excl_pats)?;
        let py = "\
import os, sys, glob, json, tarfile, zipfile, fnmatch
paths = json.loads(sys.argv[1])
dest = sys.argv[2]
fmt = sys.argv[3]
remove = sys.argv[4] == '1'
check_mode = sys.argv[5] == '1'
excl = set(json.loads(sys.argv[6]))
excl_pats = json.loads(sys.argv[7])
expanded = []
missing = []
for p in paths:
    matches = sorted(glob.glob(p))
    if matches:
        expanded.extend(matches)
    else:
        missing.append(p)
if not expanded:
    print(json.dumps({'changed': False, 'archived': [], 'missing': missing, 'dest': dest, 'dest_state': 'absent'}))
    sys.exit(0)
arcroot = os.path.commonpath([os.path.dirname(p.rstrip('/')) or '/' for p in expanded])
files = []
for ep in expanded:
    if ep in excl:
        continue
    if os.path.isdir(ep):
        for dp, dns, fns in os.walk(ep):
            dns.sort(); fns.sort()
            for fn in fns:
                fp = os.path.join(dp, fn)
                rel = os.path.relpath(fp, arcroot)
                if fp in excl or any(fnmatch.fnmatch(rel, pat) for pat in excl_pats):
                    continue
                files.append((rel, fp))
    elif os.path.isfile(ep):
        rel = os.path.relpath(ep, arcroot)
        if not any(fnmatch.fnmatch(rel, pat) for pat in excl_pats):
            files.append((rel, ep))
files.sort()
desired_rels = [r for r, _ in files]
need_create = True
if os.path.isfile(dest):
    existing = None
    try:
        if fmt == 'zip':
            with zipfile.ZipFile(dest, 'r') as zf:
                existing = sorted(n.rstrip('/') for n in zf.namelist() if not n.endswith('/'))
        else:
            with tarfile.open(dest, 'r:*') as tf:
                existing = sorted(m.name.lstrip('./') for m in tf.getmembers() if m.isfile())
    except Exception:
        existing = None
    dest_mt = os.path.getmtime(dest)
    src_mt = max((os.path.getmtime(fp) for _, fp in files), default=0.0)
    if existing == desired_rels and dest_mt >= src_mt:
        need_create = False
if need_create and not check_mode:
    parent = os.path.dirname(dest)
    if parent:
        os.makedirs(parent, exist_ok=True)
    if fmt == 'zip':
        with zipfile.ZipFile(dest, 'w', zipfile.ZIP_DEFLATED) as zf:
            for rel, fp in files:
                zf.write(fp, rel)
    else:
        mode_map = {'gz': 'w:gz', 'tgz': 'w:gz', 'tar': 'w', 'bz2': 'w:bz2', 'xz': 'w:xz'}
        with tarfile.open(dest, mode_map[fmt]) as tf:
            for rel, fp in files:
                tf.add(fp, arcname=rel)
    if remove:
        for _, fp in files:
            try: os.remove(fp)
            except OSError: pass
print(json.dumps({
    'changed': need_create,
    'archived': [fp for _, fp in files],
    'missing': missing,
    'dest': dest,
    'arcroot': arcroot + ('/' if not arcroot.endswith('/') else ''),
    'dest_state': 'archive' if not missing else 'incomplete',
    'expanded_paths': expanded,
    'expanded_exclude_paths': sorted(excl),
    'state': 'file' if (os.path.isfile(dest) or not check_mode) else 'absent'
}))
";
        let argv = vec![
            "python3".to_string(),
            "-c".to_string(),
            py.to_string(),
            paths_json,
            raw_dest.clone(),
            format.clone(),
            if remove { "1" } else { "0" }.to_string(),
            if ctx.check_mode { "1" } else { "0" }.to_string(),
            excl_json,
            excl_pat_json,
        ];
        let res = transport.exec_argv(&argv, None, ctx.use_become, ctx.become_user)?;
        if res.rc != 0 {
            return Ok(ModuleOutput::failed(format!(
                "remote archive failed (rc={}): {}",
                res.rc,
                res.stderr.trim()
            )));
        }
        let parsed: Value = serde_json::from_str(res.stdout.trim()).map_err(|e| {
            AnsibleError::module(
                "archive",
                format!("failed to parse remote archive JSON: {e}"),
            )
        })?;
        let mut out = ModuleOutput::ok();
        if let Value::Object(map) = parsed {
            out.changed = map
                .get("changed")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            for (k, v) in map {
                if k != "changed" {
                    out.data.insert(k, v);
                }
            }
        }
        if let Some(m) = desired_mode {
            if ensure_target_mode(&raw_dest, m, ctx)? {
                out.changed = true;
            }
        }
        return Ok(out);
    }

    // Local archive creation (with full sandbox support)
    let dest_path = resolve_target_path(&raw_dest, ctx.target_root, ctx.base_dir)?;
    let mut expanded_paths: Vec<PathBuf> = Vec::new();
    let mut missing: Vec<String> = Vec::new();
    for spec in &raw_paths {
        let matches = expand_local_archive_glob(spec, ctx)?;
        if matches.is_empty() {
            missing.push(spec.clone());
        } else {
            expanded_paths.extend(matches);
        }
    }
    let mut excluded_paths: Vec<PathBuf> = Vec::new();
    for ex in &raw_excludes {
        excluded_paths.extend(expand_local_archive_glob(ex, ctx)?);
    }
    let mut exclude_res: Vec<Regex> = Vec::new();
    for pat in &raw_excl_pats {
        exclude_res.push(compile_find_pattern(pat, false)?);
    }

    if expanded_paths.is_empty() {
        let mut out = ModuleOutput::ok();
        out.data.insert("dest".to_string(), Value::String(raw_dest));
        out.data
            .insert("archived".to_string(), Value::Array(Vec::new()));
        out.data.insert(
            "missing".to_string(),
            Value::Array(missing.into_iter().map(Value::String).collect()),
        );
        out.data.insert(
            "dest_state".to_string(),
            Value::String("absent".to_string()),
        );
        return Ok(out);
    }

    let arc_root = common_parent_dir(&expanded_paths);
    let mut collected: Vec<(String, PathBuf)> = Vec::new();
    for ep in &expanded_paths {
        collect_archive_files_recursive(
            ep,
            &arc_root,
            &excluded_paths,
            &exclude_res,
            &mut collected,
        )?;
    }
    collected.sort_by(|a, b| a.0.cmp(&b.0));
    collected.dedup_by(|a, b| a.0 == b.0);

    let desired_rels: Vec<String> = collected.iter().map(|(r, _)| r.clone()).collect();

    // Idempotency check: if dest exists, entry names match, and dest mtime >= all source mtimes
    let mut need_create = true;
    if dest_path.is_file() {
        let existing_names = if format == "zip" {
            read_zip_entry_names(&dest_path)
        } else {
            read_tar_entry_names(&dest_path)
        };
        if existing_names.as_deref() == Some(desired_rels.as_slice()) {
            let dest_mtime = fs::metadata(&dest_path).and_then(|m| m.modified()).ok();
            let all_older_or_eq = match dest_mtime {
                Some(dm) => collected.iter().all(|(_, p)| {
                    fs::metadata(p)
                        .and_then(|m| m.modified())
                        .map(|sm| dm >= sm)
                        .unwrap_or(false)
                }),
                None => false,
            };
            if all_older_or_eq {
                need_create = false;
            }
        }
    }

    let mut out = ModuleOutput::ok();
    out.changed = need_create;
    if need_create && !ctx.check_mode {
        if let Some(parent) = dest_path.parent() {
            if !parent.exists() {
                fs::create_dir_all(parent)
                    .map_err(|e| AnsibleError::io(parent.display().to_string(), e))?;
            }
        }
        if format == "zip" {
            let mut zip_entries: Vec<(String, Vec<u8>, u32)> = Vec::with_capacity(collected.len());
            for (rel, fp) in &collected {
                let data =
                    fs::read(fp).map_err(|e| AnsibleError::io(fp.display().to_string(), e))?;
                let mode = current_mode(fp).unwrap_or(0o644);
                zip_entries.push((rel.clone(), data, mode));
            }
            write_stored_zip_archive(&dest_path, &zip_entries)?;
        } else {
            let tar_flag = match format.as_str() {
                "gz" | "tgz" => "-czf",
                "bz2" => "-cjf",
                "xz" => "-cJf",
                "tar" => "-cf",
                _ => "-czf",
            };
            let mut cmd = Command::new("tar");
            cmd.arg(tar_flag).arg(&dest_path).arg("-C").arg(&arc_root);
            for (rel, _) in &collected {
                cmd.arg(rel);
            }
            let tar_out = cmd
                .output()
                .map_err(|e| AnsibleError::module("archive", format!("failed to run tar: {e}")))?;
            if !tar_out.status.success() {
                return Ok(ModuleOutput::failed(format!(
                    "tar archive creation failed: {}",
                    String::from_utf8_lossy(&tar_out.stderr).trim()
                )));
            }
        }
        if remove {
            for (_, fp) in &collected {
                let _ = fs::remove_file(fp);
            }
        }
    }

    if let Some(m) = desired_mode {
        if dest_path.exists() && apply_mode(&dest_path, m, ctx.check_mode)? {
            out.changed = true;
        }
    }

    let archived_display: Vec<Value> = collected
        .iter()
        .map(|(_, fp)| {
            let display = match ctx.target_root {
                Some(root) => fp
                    .strip_prefix(root)
                    .map(|r| format!("/{}", r.display()))
                    .unwrap_or_else(|_| fp.display().to_string()),
                None => fp.display().to_string(),
            };
            Value::String(display)
        })
        .collect();
    let arcroot_str = match ctx.target_root {
        Some(root) => arc_root
            .strip_prefix(root)
            .map(|r| format!("/{}/", r.display().to_string().trim_matches('/')))
            .unwrap_or_else(|_| format!("{}/", arc_root.display())),
        None => format!("{}/", arc_root.display().to_string().trim_end_matches('/')),
    };

    out.data.insert("dest".to_string(), Value::String(raw_dest));
    out.data
        .insert("archived".to_string(), Value::Array(archived_display));
    out.data.insert(
        "missing".to_string(),
        Value::Array(missing.iter().cloned().map(Value::String).collect()),
    );
    out.data
        .insert("arcroot".to_string(), Value::String(arcroot_str));
    out.data.insert(
        "dest_state".to_string(),
        Value::String(if missing.is_empty() {
            "archive".to_string()
        } else {
            "incomplete".to_string()
        }),
    );
    out.data.insert(
        "state".to_string(),
        Value::String(if dest_path.exists() || !ctx.check_mode {
            "file".to_string()
        } else {
            "absent".to_string()
        }),
    );
    Ok(out)
}

// ---------- Module: systemd_service / systemd ----------

fn normalize_systemd_unit_name(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.contains('.') {
        trimmed.to_string()
    } else {
        format!("{trimmed}.service")
    }
}

fn parse_wanted_by_targets(unit_content: &str) -> Vec<String> {
    let mut in_install = false;
    let mut targets = Vec::new();
    for line in unit_content.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') || t.starts_with(';') {
            continue;
        }
        if t.starts_with('[') && t.ends_with(']') {
            in_install = t.eq_ignore_ascii_case("[Install]");
            continue;
        }
        if in_install {
            if let Some((k, v)) = t.split_once('=') {
                if k.trim().eq_ignore_ascii_case("WantedBy") {
                    for tok in v.split_whitespace() {
                        if !tok.is_empty() {
                            targets.push(tok.to_string());
                        }
                    }
                }
            }
        }
    }
    if targets.is_empty() {
        targets.push("multi-user.target".to_string());
    }
    targets
}

fn mod_systemd_service(
    args: &Map<String, Value>,
    ctx: &ModuleContext<'_>,
) -> Result<ModuleOutput, AnsibleError> {
    let raw_name = get_str_arg(args, &["name", "unit", "service"]);
    let state = get_str_arg(args, &["state"]);
    let enabled = args.get("enabled").map(to_ansible_bool);
    let masked = args.get("masked").map(to_ansible_bool);
    let daemon_reload =
        get_bool_arg(args, "daemon_reload", false) || get_bool_arg(args, "daemon-reload", false);
    let daemon_reexec =
        get_bool_arg(args, "daemon_reexec", false) || get_bool_arg(args, "daemon-reexec", false);
    let scope = get_str_arg(args, &["scope"]).unwrap_or_else(|| "system".to_string());
    let unit_content = get_str_arg(args, &["unit_content", "content"]);
    let dropin_name = get_str_arg(args, &["dropin_name"]);
    let dropin_content = get_str_arg(args, &["dropin_content"]);

    if let Some(ref st) = state {
        if !matches!(
            st.as_str(),
            "started" | "stopped" | "restarted" | "reloaded"
        ) {
            return Ok(ModuleOutput::failed(format!(
                "systemd_service: invalid state '{st}' (expected started, stopped, restarted, or reloaded)"
            )));
        }
    }
    if !matches!(scope.as_str(), "system" | "user" | "global") {
        return Ok(ModuleOutput::failed(format!(
            "systemd_service: invalid scope '{scope}' (expected system, user, or global)"
        )));
    }
    if raw_name.is_none() && !daemon_reload && !daemon_reexec {
        return Ok(ModuleOutput::failed(
            "systemd_service requires 'name' (or daemon_reload/daemon_reexec: true)",
        ));
    }

    let unit_name = raw_name.as_deref().map(normalize_systemd_unit_name);
    let base_unit_dir = get_str_arg(args, &["unit_dir"]).unwrap_or_else(|| {
        if scope == "user" {
            "/etc/systemd/user".to_string()
        } else {
            "/etc/systemd/system".to_string()
        }
    });

    let mut out = ModuleOutput::ok();
    if let Some(ref u) = unit_name {
        out.data
            .insert("name".to_string(), Value::String(u.clone()));
    }
    if daemon_reload {
        out.data
            .insert("daemon_reload".to_string(), Value::Bool(true));
    }

    // Optional declarative unit file & drop-in management (works identically locally & over SSH).
    if let Some(ref u) = unit_name {
        let unit_file_raw = format!("{}/{u}", base_unit_dir.trim_end_matches('/'));
        if let Some(ref ucontent) = unit_content {
            let res = write_content_idempotent(
                &unit_file_raw,
                ucontent.as_bytes(),
                Some(0o644),
                true,
                false,
                false,
                None,
                ctx,
            )?;
            if res.failed {
                return Ok(res);
            }
            if res.changed {
                out.changed = true;
                if out.diff.is_none() {
                    out.diff = res.diff;
                }
            }
            out.data.insert(
                "unit_path".to_string(),
                Value::String(unit_file_raw.clone()),
            );
        }

        if let (Some(ref dname), Some(ref dcontent)) = (&dropin_name, &dropin_content) {
            let clean_dname = if dname.ends_with(".conf") {
                dname.clone()
            } else {
                format!("{dname}.conf")
            };
            let dropin_raw = format!(
                "{}/{u}.d/{clean_dname}",
                base_unit_dir.trim_end_matches('/')
            );
            let res = write_content_idempotent(
                &dropin_raw,
                dcontent.as_bytes(),
                Some(0o644),
                true,
                false,
                false,
                None,
                ctx,
            )?;
            if res.failed {
                return Ok(res);
            }
            if res.changed {
                out.changed = true;
                if let Some(d) = res.diff {
                    match &mut out.diff {
                        Some(existing) => existing.push_str(&d),
                        None => out.diff = Some(d),
                    }
                }
            }
            out.data
                .insert("dropin_path".to_string(), Value::String(dropin_raw));
        }
    }

    // Offline / sandboxed systemd unit/symlink management (when target_root is set OR when
    // running without live systemd PID 1 while only managing unit/drop-in/enabled/masked/daemon_reload).
    let live_systemd_available = ctx.target_root.is_none()
        && if let Some(transport) = ctx.transport {
            transport
                .exec_command(
                    "test -d /run/systemd/system && command -v systemctl >/dev/null",
                    None,
                    false,
                    None,
                )
                .map(|r| r.rc == 0)
                .unwrap_or(false)
        } else {
            Path::new("/run/systemd/system").is_dir()
                && Command::new("systemctl")
                    .arg("--version")
                    .output()
                    .map(|o| o.status.success())
                    .unwrap_or(false)
        };

    if !live_systemd_available {
        if let Some(ref u) = unit_name {
            let unit_raw = format!("{}/{u}", base_unit_dir.trim_end_matches('/'));
            // Handle masked: true/false via `/dev/null` symlink
            if let Some(want_masked) = masked {
                if let Some(transport) = ctx.transport {
                    let st = transport.stat_path(
                        Path::new(&unit_raw),
                        false,
                        ctx.use_become,
                        ctx.become_user,
                    )?;
                    let is_masked = st.islnk && st.link_target.as_deref() == Some("/dev/null");
                    if want_masked && !is_masked {
                        out.changed = true;
                        if !ctx.check_mode {
                            if st.exists {
                                transport.remove_path(
                                    Path::new(&unit_raw),
                                    ctx.use_become,
                                    ctx.become_user,
                                )?;
                            }
                            transport.symlink(
                                Path::new("/dev/null"),
                                Path::new(&unit_raw),
                                ctx.use_become,
                                ctx.become_user,
                            )?;
                        }
                    } else if !want_masked && is_masked {
                        out.changed = true;
                        if !ctx.check_mode {
                            transport.remove_path(
                                Path::new(&unit_raw),
                                ctx.use_become,
                                ctx.become_user,
                            )?;
                        }
                    }
                } else {
                    let unit_path = resolve_target_path(&unit_raw, ctx.target_root, ctx.base_dir)?;
                    let is_masked = fs::read_link(&unit_path)
                        .map(|t| t == Path::new("/dev/null"))
                        .unwrap_or(false);
                    if want_masked && !is_masked {
                        out.changed = true;
                        if !ctx.check_mode {
                            if let Some(parent) = unit_path.parent() {
                                fs::create_dir_all(parent).map_err(|e| {
                                    AnsibleError::io(parent.display().to_string(), e)
                                })?;
                            }
                            if fs::symlink_metadata(&unit_path).is_ok() {
                                fs::remove_file(&unit_path).map_err(|e| {
                                    AnsibleError::io(unit_path.display().to_string(), e)
                                })?;
                            }
                            create_symlink(Path::new("/dev/null"), &unit_path)?;
                        }
                    } else if !want_masked && is_masked {
                        out.changed = true;
                        if !ctx.check_mode {
                            fs::remove_file(&unit_path).map_err(|e| {
                                AnsibleError::io(unit_path.display().to_string(), e)
                            })?;
                        }
                    }
                }
                out.data
                    .insert("masked".to_string(), Value::Bool(want_masked));
            }

            // Handle enabled: true/false via `<target>.wants/<unit>` symlinks
            if let Some(want_enabled) = enabled {
                let unit_text = read_target_bytes(&unit_raw, ctx)?
                    .map(|b| String::from_utf8_lossy(&b).into_owned())
                    .unwrap_or_default();
                let targets = parse_wanted_by_targets(&unit_text);
                for tgt in &targets {
                    let link_raw =
                        format!("{}/{tgt}.wants/{u}", base_unit_dir.trim_end_matches('/'));
                    if let Some(transport) = ctx.transport {
                        let st = transport.stat_path(
                            Path::new(&link_raw),
                            false,
                            ctx.use_become,
                            ctx.become_user,
                        )?;
                        let is_linked =
                            st.islnk && st.link_target.as_deref() == Some(unit_raw.as_str());
                        if want_enabled && !is_linked {
                            out.changed = true;
                            if !ctx.check_mode {
                                transport.symlink(
                                    Path::new(&unit_raw),
                                    Path::new(&link_raw),
                                    ctx.use_become,
                                    ctx.become_user,
                                )?;
                            }
                        } else if !want_enabled && st.exists {
                            out.changed = true;
                            if !ctx.check_mode {
                                transport.remove_path(
                                    Path::new(&link_raw),
                                    ctx.use_become,
                                    ctx.become_user,
                                )?;
                            }
                        }
                    } else {
                        let link_path =
                            resolve_target_path(&link_raw, ctx.target_root, ctx.base_dir)?;
                        let existing_link = fs::read_link(&link_path).ok();
                        let is_linked = existing_link.as_deref() == Some(Path::new(&unit_raw));
                        if want_enabled && !is_linked {
                            out.changed = true;
                            if !ctx.check_mode {
                                if let Some(parent) = link_path.parent() {
                                    fs::create_dir_all(parent).map_err(|e| {
                                        AnsibleError::io(parent.display().to_string(), e)
                                    })?;
                                }
                                if fs::symlink_metadata(&link_path).is_ok() {
                                    fs::remove_file(&link_path).map_err(|e| {
                                        AnsibleError::io(link_path.display().to_string(), e)
                                    })?;
                                }
                                create_symlink(Path::new(&unit_raw), &link_path)?;
                            }
                        } else if !want_enabled && fs::symlink_metadata(&link_path).is_ok() {
                            out.changed = true;
                            if !ctx.check_mode {
                                fs::remove_file(&link_path).map_err(|e| {
                                    AnsibleError::io(link_path.display().to_string(), e)
                                })?;
                            }
                        }
                    }
                }
                out.data
                    .insert("enabled".to_string(), Value::Bool(want_enabled));
            }

            if let Some(ref st) = state {
                if ctx.target_root.is_none() {
                    return Ok(ModuleOutput::failed(format!(
                        "Service is in unknown state (systemd PID 1 is not running for unit '{u}', requested state='{st}')"
                    )));
                }
                // In sandboxed mode, record deterministic unit runtime state marker cleanly.
                let state_file_raw =
                    format!("{}/.state/{u}.state", base_unit_dir.trim_end_matches('/'));
                let prev = read_target_bytes(&state_file_raw, ctx)?
                    .map(|b| String::from_utf8_lossy(&b).trim().to_string())
                    .unwrap_or_else(|| "stopped".to_string());
                let (next_state, state_changed) = match st.as_str() {
                    "started" => ("started", prev != "started"),
                    "stopped" => ("stopped", prev != "stopped"),
                    "restarted" => ("started", true),
                    "reloaded" => (
                        if prev == "started" {
                            "started"
                        } else {
                            "stopped"
                        },
                        true,
                    ),
                    _ => (prev.as_str(), false),
                };
                if state_changed {
                    out.changed = true;
                    if !ctx.check_mode {
                        let _ = write_content_idempotent(
                            &state_file_raw,
                            format!("{next_state}\n").as_bytes(),
                            Some(0o644),
                            true,
                            false,
                            false,
                            None,
                            ctx,
                        )?;
                    }
                }
                out.data
                    .insert("state".to_string(), Value::String(next_state.to_string()));
            }
        }
        return Ok(out);
    }

    // Live systemd host execution via `systemctl`
    let run_systemctl = |sub_args: &[&str]| -> Result<crate::ssh::CommandResult, AnsibleError> {
        let mut argv = vec!["systemctl".to_string()];
        if scope == "user" {
            argv.push("--user".to_string());
        } else if scope == "global" {
            argv.push("--global".to_string());
        }
        for a in sub_args {
            argv.push((*a).to_string());
        }
        if let Some(transport) = ctx.transport {
            transport.exec_argv(&argv, None, ctx.use_become, ctx.become_user)
        } else {
            let o = Command::new("systemctl")
                .args(argv.get(1..).unwrap_or(&[]))
                .output()
                .map_err(|e| {
                    AnsibleError::module("systemd_service", format!("systemctl failed: {e}"))
                })?;
            Ok(crate::ssh::CommandResult {
                rc: o.status.code().unwrap_or(-1),
                stdout: String::from_utf8_lossy(&o.stdout).into_owned(),
                stderr: String::from_utf8_lossy(&o.stderr).into_owned(),
            })
        }
    };

    if daemon_reload && !ctx.check_mode {
        let r = run_systemctl(&["daemon-reload"])?;
        if r.rc != 0 {
            return Ok(ModuleOutput::failed(format!(
                "systemctl daemon-reload failed: {}",
                r.stderr.trim()
            )));
        }
    }
    if daemon_reexec && !ctx.check_mode {
        let r = run_systemctl(&["daemon-reexec"])?;
        if r.rc != 0 {
            return Ok(ModuleOutput::failed(format!(
                "systemctl daemon-reexec failed: {}",
                r.stderr.trim()
            )));
        }
    }

    if let Some(ref u) = unit_name {
        if let Some(want_masked) = masked {
            let cur = run_systemctl(&["is-enabled", u])?;
            let is_masked = cur.stdout.trim() == "masked";
            if want_masked != is_masked {
                out.changed = true;
                if !ctx.check_mode {
                    let action = if want_masked { "mask" } else { "unmask" };
                    let r = run_systemctl(&[action, u])?;
                    if r.rc != 0 {
                        return Ok(ModuleOutput::failed(format!(
                            "systemctl {action} {u} failed: {}",
                            r.stderr.trim()
                        )));
                    }
                }
            }
            out.data
                .insert("masked".to_string(), Value::Bool(want_masked));
        }

        if let Some(want_enabled) = enabled {
            let cur = run_systemctl(&["is-enabled", u])?;
            let is_enabled = cur.rc == 0 && cur.stdout.trim() == "enabled";
            if want_enabled != is_enabled {
                out.changed = true;
                if !ctx.check_mode {
                    let action = if want_enabled { "enable" } else { "disable" };
                    let r = run_systemctl(&[action, u])?;
                    if r.rc != 0 {
                        return Ok(ModuleOutput::failed(format!(
                            "systemctl {action} {u} failed: {}",
                            r.stderr.trim()
                        )));
                    }
                }
            }
            out.data
                .insert("enabled".to_string(), Value::Bool(want_enabled));
        }

        if let Some(ref st) = state {
            let active_res = run_systemctl(&["is-active", u])?;
            let is_active = active_res.rc == 0 && active_res.stdout.trim() == "active";
            let action_opt = match st.as_str() {
                "started" if !is_active => Some("start"),
                "stopped" if is_active => Some("stop"),
                "restarted" => Some("restart"),
                "reloaded" => Some("reload"),
                _ => None,
            };
            if let Some(act) = action_opt {
                out.changed = true;
                if !ctx.check_mode {
                    let r = run_systemctl(&[act, u])?;
                    if r.rc != 0 {
                        return Ok(ModuleOutput::failed(format!(
                            "systemctl {act} {u} failed: {}",
                            r.stderr.trim()
                        )));
                    }
                }
            }
            out.data
                .insert("state".to_string(), Value::String(st.clone()));
        }
    }

    Ok(out)
}

// ---------- Module: ansible.posix.synchronize (Pure-Rust Directory Mirror) ----------

#[derive(Debug, Clone, PartialEq, Eq)]
enum SyncEntryKind {
    Dir,
    File { sha256: String },
    Symlink { target: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct SyncTreeEntry {
    kind: SyncEntryKind,
    mode: u32,
}

#[derive(Debug, Clone)]
struct SyncTreeSnapshot {
    exists: bool,
    isdir: bool,
    isreg: bool,
    islnk: bool,
    mode: u32,
    sha256: Option<String>,
    link_target: Option<String>,
    entries: BTreeMap<String, SyncTreeEntry>,
}

fn extract_sync_excludes(args: &Map<String, Value>) -> Vec<String> {
    let mut excludes = Vec::new();
    let opts = extract_find_str_list(args.get("rsync_opts"), false);
    let mut i = 0;
    while i < opts.len() {
        let Some(opt) = opts.get(i) else {
            break;
        };
        if let Some(pat) = opt.strip_prefix("--exclude=") {
            let clean = pat.trim_matches('\'').trim_matches('"');
            if !clean.is_empty() {
                excludes.push(clean.to_string());
            }
        } else if opt == "--exclude" {
            if let Some(next) = opts.get(i + 1) {
                let clean = next.trim_matches('\'').trim_matches('"');
                if !clean.is_empty() {
                    excludes.push(clean.to_string());
                }
                i += 1;
            }
        }
        i += 1;
    }
    excludes
}

fn resolve_sync_controller_path(raw: &str, ctx: &ModuleContext<'_>) -> PathBuf {
    let p = Path::new(raw);
    if p.is_absolute() {
        return p.to_path_buf();
    }
    if let Some(role) = ctx.role_name {
        for rdir in ctx.roles_paths {
            let rp = rdir.join(role).join("files").join(p);
            if rp.exists() {
                return rp;
            }
        }
    }
    if let Some(base) = ctx.base_dir {
        if let Some(role) = ctx.role_name {
            let rp = base.join("roles").join(role).join("files").join(p);
            if rp.exists() {
                return rp;
            }
        }
        let direct = base.join(p);
        if direct.exists() {
            return direct;
        }
        let in_files = base.join("files").join(p);
        if in_files.exists() {
            return in_files;
        }
        return direct;
    }
    p.to_path_buf()
}

fn collect_local_sync_tree(
    root: &Path,
    recursive: bool,
    links: bool,
    copy_links: bool,
    excludes: &[String],
) -> Result<SyncTreeSnapshot, AnsibleError> {
    let meta = if copy_links {
        fs::metadata(root).ok()
    } else {
        fs::symlink_metadata(root).ok()
    };
    let Some(root_meta) = meta else {
        return Ok(SyncTreeSnapshot {
            exists: false,
            isdir: false,
            isreg: false,
            islnk: false,
            mode: 0o755,
            sha256: None,
            link_target: None,
            entries: BTreeMap::new(),
        });
    };
    #[cfg(unix)]
    let root_mode = root_meta.permissions().mode() & 0o7777;
    #[cfg(not(unix))]
    let root_mode = if root_meta.is_dir() { 0o755 } else { 0o644 };

    if root_meta.file_type().is_symlink() {
        let target = fs::read_link(root)
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        return Ok(SyncTreeSnapshot {
            exists: true,
            isdir: false,
            isreg: false,
            islnk: true,
            mode: root_mode,
            sha256: None,
            link_target: Some(target),
            entries: BTreeMap::new(),
        });
    }
    if root_meta.is_file() {
        let bytes = fs::read(root).map_err(|e| AnsibleError::io(root.display().to_string(), e))?;
        return Ok(SyncTreeSnapshot {
            exists: true,
            isdir: false,
            isreg: true,
            islnk: false,
            mode: root_mode,
            sha256: Some(sha256_hex(&bytes)),
            link_target: None,
            entries: BTreeMap::new(),
        });
    }

    let mut entries = BTreeMap::new();
    if root_meta.is_dir() && recursive {
        let mut stack = vec![root.to_path_buf()];
        while let Some(dir) = stack.pop() {
            let rd =
                fs::read_dir(&dir).map_err(|e| AnsibleError::io(dir.display().to_string(), e))?;
            let mut children: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
            children.sort();
            for child in children {
                let Ok(rel_path) = child.strip_prefix(root) else {
                    continue;
                };
                let rel = rel_path
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .join("/");
                if rel.is_empty() {
                    continue;
                }
                if !excludes.is_empty() && archive_entry_matches_patterns(&rel, excludes) {
                    continue;
                }
                let md = if copy_links {
                    fs::metadata(&child)
                } else {
                    fs::symlink_metadata(&child)
                }
                .map_err(|e| AnsibleError::io(child.display().to_string(), e))?;
                #[cfg(unix)]
                let m = md.permissions().mode() & 0o7777;
                #[cfg(not(unix))]
                let m = if md.is_dir() { 0o755 } else { 0o644 };

                if md.file_type().is_symlink() {
                    if links {
                        let target = fs::read_link(&child)
                            .map_err(|e| AnsibleError::io(child.display().to_string(), e))?
                            .display()
                            .to_string();
                        entries.insert(
                            rel,
                            SyncTreeEntry {
                                kind: SyncEntryKind::Symlink { target },
                                mode: m,
                            },
                        );
                    }
                } else if md.is_dir() {
                    entries.insert(
                        rel,
                        SyncTreeEntry {
                            kind: SyncEntryKind::Dir,
                            mode: m,
                        },
                    );
                    stack.push(child);
                } else if md.is_file() {
                    let bytes = fs::read(&child)
                        .map_err(|e| AnsibleError::io(child.display().to_string(), e))?;
                    entries.insert(
                        rel,
                        SyncTreeEntry {
                            kind: SyncEntryKind::File {
                                sha256: sha256_hex(&bytes),
                            },
                            mode: m,
                        },
                    );
                }
            }
        }
    }

    Ok(SyncTreeSnapshot {
        exists: true,
        isdir: root_meta.is_dir(),
        isreg: false,
        islnk: false,
        mode: root_mode,
        sha256: None,
        link_target: None,
        entries,
    })
}

fn collect_remote_sync_tree(
    transport: &dyn Transport,
    root: &Path,
    recursive: bool,
    links: bool,
    copy_links: bool,
    excludes: &[String],
    ctx: &ModuleContext<'_>,
) -> Result<SyncTreeSnapshot, AnsibleError> {
    let py_code = "\
import os, sys, stat, json, hashlib
root = sys.argv[1]
recursive = sys.argv[2] == '1'
links = sys.argv[3] == '1'
copy_links = sys.argv[4] == '1'
def stat_fn(p):
    return os.stat(p) if copy_links else os.lstat(p)
try:
    st = stat_fn(root)
except OSError:
    print(json.dumps({'exists': False}))
    sys.exit(0)
res = {
    'exists': True,
    'isdir': stat.S_ISDIR(st.st_mode),
    'isreg': stat.S_ISREG(st.st_mode),
    'islnk': stat.S_ISLNK(st.st_mode),
    'mode': stat.S_IMODE(st.st_mode),
    'entries': {}
}
if res['islnk']:
    res['link_target'] = os.readlink(root)
elif res['isreg']:
    h = hashlib.sha256()
    with open(root, 'rb') as f:
        for b in iter(lambda: f.read(65536), b''):
            h.update(b)
    res['sha256'] = h.hexdigest()
elif res['isdir'] and recursive:
    for dp, dns, fns in os.walk(root, followlinks=copy_links):
        dns.sort()
        fns.sort()
        for d in list(dns):
            fp = os.path.join(dp, d)
            rel = os.path.relpath(fp, root).replace(os.sep, '/')
            mst = stat_fn(fp)
            if stat.S_ISLNK(mst.st_mode):
                if links:
                    res['entries'][rel] = {'kind': 'symlink', 'target': os.readlink(fp), 'mode': stat.S_IMODE(mst.st_mode)}
                dns.remove(d)
            else:
                res['entries'][rel] = {'kind': 'dir', 'mode': stat.S_IMODE(mst.st_mode)}
        for fn in fns:
            fp = os.path.join(dp, fn)
            rel = os.path.relpath(fp, root).replace(os.sep, '/')
            mst = stat_fn(fp)
            if stat.S_ISLNK(mst.st_mode):
                if links:
                    res['entries'][rel] = {'kind': 'symlink', 'target': os.readlink(fp), 'mode': stat.S_IMODE(mst.st_mode)}
            elif stat.S_ISREG(mst.st_mode):
                h = hashlib.sha256()
                with open(fp, 'rb') as f:
                    for b in iter(lambda: f.read(65536), b''):
                        h.update(b)
                res['entries'][rel] = {'kind': 'file', 'sha256': h.hexdigest(), 'mode': stat.S_IMODE(mst.st_mode)}
print(json.dumps(res, sort_keys=True))
";
    let argv = vec![
        "python3".to_string(),
        "-c".to_string(),
        py_code.to_string(),
        root.display().to_string(),
        if recursive { "1" } else { "0" }.to_string(),
        if links { "1" } else { "0" }.to_string(),
        if copy_links { "1" } else { "0" }.to_string(),
    ];
    if let Ok(cmd_res) = transport.exec_argv(&argv, None, ctx.use_become, ctx.become_user) {
        if cmd_res.rc == 0 {
            if let Ok(Value::Object(map)) = serde_json::from_str::<Value>(cmd_res.stdout.trim()) {
                let exists = map.get("exists").and_then(Value::as_bool).unwrap_or(false);
                if !exists {
                    return Ok(SyncTreeSnapshot {
                        exists: false,
                        isdir: false,
                        isreg: false,
                        islnk: false,
                        mode: 0o755,
                        sha256: None,
                        link_target: None,
                        entries: BTreeMap::new(),
                    });
                }
                let isdir = map.get("isdir").and_then(Value::as_bool).unwrap_or(false);
                let isreg = map.get("isreg").and_then(Value::as_bool).unwrap_or(false);
                let islnk = map.get("islnk").and_then(Value::as_bool).unwrap_or(false);
                let mode = map
                    .get("mode")
                    .and_then(Value::as_u64)
                    .map(|m| (m as u32) & 0o7777)
                    .unwrap_or(if isdir { 0o755 } else { 0o644 });
                let sha256 = map.get("sha256").and_then(Value::as_str).map(String::from);
                let link_target = map
                    .get("link_target")
                    .and_then(Value::as_str)
                    .map(String::from);
                let mut entries = BTreeMap::new();
                if let Some(Value::Object(em)) = map.get("entries") {
                    for (rel, ev) in em {
                        if !excludes.is_empty() && archive_entry_matches_patterns(rel, excludes) {
                            continue;
                        }
                        let Some(obj) = ev.as_object() else {
                            continue;
                        };
                        let k = obj.get("kind").and_then(Value::as_str).unwrap_or("");
                        let emode = obj
                            .get("mode")
                            .and_then(Value::as_u64)
                            .map(|m| (m as u32) & 0o7777)
                            .unwrap_or(0o644);
                        match k {
                            "dir" => {
                                entries.insert(
                                    rel.clone(),
                                    SyncTreeEntry {
                                        kind: SyncEntryKind::Dir,
                                        mode: emode,
                                    },
                                );
                            }
                            "symlink" => {
                                let tgt = obj
                                    .get("target")
                                    .and_then(Value::as_str)
                                    .unwrap_or("")
                                    .to_string();
                                entries.insert(
                                    rel.clone(),
                                    SyncTreeEntry {
                                        kind: SyncEntryKind::Symlink { target: tgt },
                                        mode: emode,
                                    },
                                );
                            }
                            "file" => {
                                let sum = obj
                                    .get("sha256")
                                    .and_then(Value::as_str)
                                    .unwrap_or("")
                                    .to_string();
                                entries.insert(
                                    rel.clone(),
                                    SyncTreeEntry {
                                        kind: SyncEntryKind::File { sha256: sum },
                                        mode: emode,
                                    },
                                );
                            }
                            _ => {}
                        }
                    }
                }
                return Ok(SyncTreeSnapshot {
                    exists: true,
                    isdir,
                    isreg,
                    islnk,
                    mode,
                    sha256,
                    link_target,
                    entries,
                });
            }
        }
    }

    // Fallback using structured `Transport` methods (works with MockSshTransport and python-less targets).
    let st = transport.stat_path(root, true, ctx.use_become, ctx.become_user)?;
    let root_mode = st
        .mode
        .as_deref()
        .and_then(|m| u32::from_str_radix(m.trim(), 8).ok())
        .unwrap_or(if st.isdir { 0o755 } else { 0o644 });
    if !st.exists {
        return Ok(SyncTreeSnapshot {
            exists: false,
            isdir: false,
            isreg: false,
            islnk: false,
            mode: root_mode,
            sha256: None,
            link_target: None,
            entries: BTreeMap::new(),
        });
    }
    let mut entries = BTreeMap::new();
    if st.isdir && recursive {
        let root_str = root.display().to_string();
        let root_trim = root_str.trim_end_matches('/');
        let mut dir_stack = vec![root.to_path_buf()];
        while let Some(cur_dir) = dir_stack.pop() {
            let listed = transport.list_dir(&cur_dir, ctx.use_become, ctx.become_user)?;
            for item in listed {
                let rel = item
                    .path
                    .strip_prefix(root_trim)
                    .unwrap_or(&item.path)
                    .trim_start_matches('/')
                    .to_string();
                if rel.is_empty() {
                    continue;
                }
                if !excludes.is_empty() && archive_entry_matches_patterns(&rel, excludes) {
                    continue;
                }
                let emode = u32::from_str_radix(item.mode.trim(), 8).unwrap_or(0o644);
                if item.islnk {
                    if links {
                        let lst = transport.stat_path(
                            Path::new(&item.path),
                            false,
                            ctx.use_become,
                            ctx.become_user,
                        )?;
                        entries.insert(
                            rel,
                            SyncTreeEntry {
                                kind: SyncEntryKind::Symlink {
                                    target: lst.link_target.unwrap_or_default(),
                                },
                                mode: emode,
                            },
                        );
                    }
                } else if item.isdir {
                    entries.insert(
                        rel,
                        SyncTreeEntry {
                            kind: SyncEntryKind::Dir,
                            mode: emode,
                        },
                    );
                    dir_stack.push(PathBuf::from(&item.path));
                } else if item.isreg {
                    let fst = transport.stat_path(
                        Path::new(&item.path),
                        true,
                        ctx.use_become,
                        ctx.become_user,
                    )?;
                    entries.insert(
                        rel,
                        SyncTreeEntry {
                            kind: SyncEntryKind::File {
                                sha256: fst.checksum.unwrap_or_default(),
                            },
                            mode: emode,
                        },
                    );
                }
            }
        }
    }
    Ok(SyncTreeSnapshot {
        exists: true,
        isdir: st.isdir,
        isreg: st.isreg,
        islnk: st.islnk,
        mode: root_mode,
        sha256: st.checksum,
        link_target: st.link_target,
        entries,
    })
}

fn mod_synchronize(
    args: &Map<String, Value>,
    ctx: &ModuleContext<'_>,
) -> Result<ModuleOutput, AnsibleError> {
    let Some(raw_src) = get_str_arg(args, &["src"]) else {
        return Ok(ModuleOutput::failed("synchronize module requires 'src'"));
    };
    let Some(raw_dest) = get_str_arg(args, &["dest"]) else {
        return Ok(ModuleOutput::failed("synchronize module requires 'dest'"));
    };
    let mode = get_str_arg(args, &["mode"]).unwrap_or_else(|| "push".to_string());
    if mode != "push" && mode != "pull" {
        return Ok(ModuleOutput::failed(format!(
            "synchronize: invalid mode '{mode}' (expected 'push' or 'pull')"
        )));
    }
    let archive = get_bool_arg(args, "archive", true);
    let recursive = args
        .get("recursive")
        .filter(|v| !v.is_null())
        .map(to_ansible_bool)
        .unwrap_or(archive);
    let links = args
        .get("links")
        .filter(|v| !v.is_null())
        .map(to_ansible_bool)
        .unwrap_or(archive);
    let perms = args
        .get("perms")
        .filter(|v| !v.is_null())
        .map(to_ansible_bool)
        .unwrap_or(archive);
    let delete = get_bool_arg(args, "delete", false);
    let copy_links = get_bool_arg(args, "copy_links", false);
    let _checksum = get_bool_arg(args, "checksum", false);
    let excludes = extract_sync_excludes(args);

    let src_trailing_slash = raw_src.ends_with('/');
    let dest_trailing_slash = raw_dest.ends_with('/');

    let src_is_remote = ctx.transport.is_some() && mode == "pull";
    let dest_is_remote = ctx.transport.is_some() && mode == "push";

    let src_path: PathBuf = if src_is_remote {
        PathBuf::from(raw_src.trim_end_matches('/'))
    } else if ctx.transport.is_some() {
        resolve_sync_controller_path(raw_src.trim_end_matches('/'), ctx)
    } else {
        let cand =
            resolve_target_path(raw_src.trim_end_matches('/'), ctx.target_root, ctx.base_dir)?;
        if cand.exists() || fs::symlink_metadata(&cand).is_ok() {
            cand
        } else {
            resolve_sync_controller_path(raw_src.trim_end_matches('/'), ctx)
        }
    };

    let dest_path: PathBuf = if dest_is_remote {
        PathBuf::from(raw_dest.trim_end_matches('/'))
    } else if ctx.transport.is_some() {
        resolve_sync_controller_path(raw_dest.trim_end_matches('/'), ctx)
    } else {
        resolve_target_path(
            raw_dest.trim_end_matches('/'),
            ctx.target_root,
            ctx.base_dir,
        )?
    };

    let src_snap = if src_is_remote {
        if let Some(t) = ctx.transport {
            collect_remote_sync_tree(t, &src_path, recursive, links, copy_links, &excludes, ctx)?
        } else {
            return Ok(ModuleOutput::failed("synchronize: missing SSH transport"));
        }
    } else {
        collect_local_sync_tree(&src_path, recursive, links, copy_links, &excludes)?
    };

    if !src_snap.exists {
        return Ok(ModuleOutput::failed(format!(
            "synchronize: source path '{raw_src}' does not exist"
        )));
    }

    let mut diff_lines: Vec<String> = Vec::new();
    let mut changed = false;

    // Single-file (or single-symlink) synchronization
    if src_snap.isreg || src_snap.islnk {
        let dest_probe = if dest_is_remote {
            if let Some(t) = ctx.transport {
                collect_remote_sync_tree(t, &dest_path, false, true, false, &[], ctx)?
            } else {
                return Ok(ModuleOutput::failed("synchronize: missing SSH transport"));
            }
        } else {
            collect_local_sync_tree(&dest_path, false, true, false, &[])?
        };
        let target_file = if dest_trailing_slash || dest_probe.isdir {
            let fname = src_path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "file".to_string());
            dest_path.join(fname)
        } else {
            dest_path.clone()
        };
        let existing = if dest_is_remote {
            if let Some(t) = ctx.transport {
                collect_remote_sync_tree(t, &target_file, false, true, false, &[], ctx)?
            } else {
                return Ok(ModuleOutput::failed("synchronize: missing SSH transport"));
            }
        } else {
            collect_local_sync_tree(&target_file, false, true, false, &[])?
        };

        if src_snap.islnk {
            let want_target = src_snap.link_target.clone().unwrap_or_default();
            if !existing.islnk || existing.link_target.as_deref() != Some(want_target.as_str()) {
                changed = true;
                diff_lines.push(format!("cL+++++++++ {}", target_file.display()));
                if !ctx.check_mode {
                    if dest_is_remote {
                        if let Some(t) = ctx.transport {
                            t.symlink(
                                Path::new(&want_target),
                                &target_file,
                                ctx.use_become,
                                ctx.become_user,
                            )?;
                        }
                    } else {
                        if existing.exists {
                            let _ = fs::remove_file(&target_file);
                        }
                        if let Some(parent) = target_file.parent() {
                            fs::create_dir_all(parent)
                                .map_err(|e| AnsibleError::io(parent.display().to_string(), e))?;
                        }
                        create_symlink(Path::new(&want_target), &target_file)?;
                    }
                }
            }
        } else {
            let content_diff = !existing.isreg || existing.sha256 != src_snap.sha256;
            let mode_diff = perms && existing.isreg && existing.mode != src_snap.mode;
            if content_diff || mode_diff {
                changed = true;
                diff_lines.push(format!(">f+++++++++ {}", target_file.display()));
                if !ctx.check_mode {
                    if content_diff {
                        let bytes = if src_is_remote {
                            if let Some(t) = ctx.transport {
                                t.read_file(&src_path, ctx.use_become, ctx.become_user)?
                                    .unwrap_or_default()
                            } else {
                                Vec::new()
                            }
                        } else {
                            fs::read(&src_path)
                                .map_err(|e| AnsibleError::io(src_path.display().to_string(), e))?
                        };
                        let write_mode = if perms { Some(src_snap.mode) } else { None };
                        if dest_is_remote {
                            if let Some(t) = ctx.transport {
                                t.write_file(
                                    &target_file,
                                    &bytes,
                                    write_mode,
                                    ctx.use_become,
                                    ctx.become_user,
                                )?;
                            }
                        } else {
                            if let Some(parent) = target_file.parent() {
                                fs::create_dir_all(parent).map_err(|e| {
                                    AnsibleError::io(parent.display().to_string(), e)
                                })?;
                            }
                            fs::write(&target_file, &bytes).map_err(|e| {
                                AnsibleError::io(target_file.display().to_string(), e)
                            })?;
                            #[cfg(unix)]
                            if let Some(m) = write_mode {
                                fs::set_permissions(&target_file, fs::Permissions::from_mode(m))
                                    .map_err(|e| {
                                        AnsibleError::io(target_file.display().to_string(), e)
                                    })?;
                            }
                        }
                    } else if perms {
                        if dest_is_remote {
                            if let Some(t) = ctx.transport {
                                t.set_mode(
                                    &target_file,
                                    src_snap.mode,
                                    ctx.use_become,
                                    ctx.become_user,
                                )?;
                            }
                        } else {
                            #[cfg(unix)]
                            fs::set_permissions(
                                &target_file,
                                fs::Permissions::from_mode(src_snap.mode),
                            )
                            .map_err(|e| AnsibleError::io(target_file.display().to_string(), e))?;
                        }
                    }
                }
            }
        }
    } else if src_snap.isdir {
        // Directory synchronization (honoring rsync trailing-slash rule).
        let eff_dest = if src_trailing_slash {
            dest_path.clone()
        } else {
            let base = src_path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            if base.is_empty() {
                dest_path.clone()
            } else {
                dest_path.join(base)
            }
        };

        let dest_snap = if dest_is_remote {
            if let Some(t) = ctx.transport {
                collect_remote_sync_tree(t, &eff_dest, recursive, true, false, &[], ctx)?
            } else {
                return Ok(ModuleOutput::failed("synchronize: missing SSH transport"));
            }
        } else {
            collect_local_sync_tree(&eff_dest, recursive, true, false, &[])?
        };

        if !dest_snap.isdir {
            changed = true;
            diff_lines.push("cd+++++++++ ./".to_string());
            if !ctx.check_mode {
                let dmode = if perms { Some(src_snap.mode) } else { None };
                if dest_is_remote {
                    if let Some(t) = ctx.transport {
                        if dest_snap.exists {
                            t.remove_path(&eff_dest, ctx.use_become, ctx.become_user)?;
                        }
                        t.mkdir_all(&eff_dest, dmode, ctx.use_become, ctx.become_user)?;
                    }
                } else {
                    if dest_snap.exists {
                        let _ = fs::remove_file(&eff_dest);
                    }
                    fs::create_dir_all(&eff_dest)
                        .map_err(|e| AnsibleError::io(eff_dest.display().to_string(), e))?;
                    #[cfg(unix)]
                    if let Some(m) = dmode {
                        fs::set_permissions(&eff_dest, fs::Permissions::from_mode(m))
                            .map_err(|e| AnsibleError::io(eff_dest.display().to_string(), e))?;
                    }
                }
            }
        } else if perms && dest_snap.mode != src_snap.mode {
            changed = true;
            diff_lines.push(".d..p...... ./".to_string());
            if !ctx.check_mode {
                if dest_is_remote {
                    if let Some(t) = ctx.transport {
                        t.set_mode(&eff_dest, src_snap.mode, ctx.use_become, ctx.become_user)?;
                    }
                } else {
                    #[cfg(unix)]
                    fs::set_permissions(&eff_dest, fs::Permissions::from_mode(src_snap.mode))
                        .map_err(|e| AnsibleError::io(eff_dest.display().to_string(), e))?;
                }
            }
        }

        if recursive {
            // 1. Apply additions, updates, and permission changes in deterministic sorted order.
            for (rel, src_ent) in &src_snap.entries {
                let dst_full = eff_dest.join(rel);
                let src_full = src_path.join(rel);
                let existing = dest_snap.entries.get(rel);

                match &src_ent.kind {
                    SyncEntryKind::Dir => {
                        let need_create =
                            !matches!(existing.map(|e| &e.kind), Some(SyncEntryKind::Dir));
                        let need_chmod = !need_create
                            && perms
                            && existing.is_some_and(|e| e.mode != src_ent.mode);
                        if need_create || need_chmod {
                            changed = true;
                            diff_lines.push(if need_create {
                                format!("cd+++++++++ {rel}/")
                            } else {
                                format!(".d..p...... {rel}/")
                            });
                            if !ctx.check_mode {
                                if dest_is_remote {
                                    if let Some(t) = ctx.transport {
                                        if need_create {
                                            if existing.is_some() {
                                                t.remove_path(
                                                    &dst_full,
                                                    ctx.use_become,
                                                    ctx.become_user,
                                                )?;
                                            }
                                            t.mkdir_all(
                                                &dst_full,
                                                if perms { Some(src_ent.mode) } else { None },
                                                ctx.use_become,
                                                ctx.become_user,
                                            )?;
                                        } else if need_chmod {
                                            t.set_mode(
                                                &dst_full,
                                                src_ent.mode,
                                                ctx.use_become,
                                                ctx.become_user,
                                            )?;
                                        }
                                    }
                                } else {
                                    if need_create {
                                        if existing.is_some() {
                                            let _ = fs::remove_file(&dst_full);
                                        }
                                        fs::create_dir_all(&dst_full).map_err(|e| {
                                            AnsibleError::io(dst_full.display().to_string(), e)
                                        })?;
                                    }
                                    #[cfg(unix)]
                                    if perms {
                                        fs::set_permissions(
                                            &dst_full,
                                            fs::Permissions::from_mode(src_ent.mode),
                                        )
                                        .map_err(|e| {
                                            AnsibleError::io(dst_full.display().to_string(), e)
                                        })?;
                                    }
                                }
                            }
                        }
                    }
                    SyncEntryKind::Symlink { target } => {
                        let same = matches!(
                            existing.map(|e| &e.kind),
                            Some(SyncEntryKind::Symlink { target: cur }) if cur == target
                        );
                        if !same {
                            changed = true;
                            diff_lines.push(format!("cL+++++++++ {rel} -> {target}"));
                            if !ctx.check_mode {
                                if dest_is_remote {
                                    if let Some(t) = ctx.transport {
                                        if matches!(
                                            existing.map(|e| &e.kind),
                                            Some(SyncEntryKind::Dir)
                                        ) {
                                            t.remove_path(
                                                &dst_full,
                                                ctx.use_become,
                                                ctx.become_user,
                                            )?;
                                        }
                                        t.symlink(
                                            Path::new(target),
                                            &dst_full,
                                            ctx.use_become,
                                            ctx.become_user,
                                        )?;
                                    }
                                } else {
                                    if let Some(ex) = existing {
                                        if matches!(ex.kind, SyncEntryKind::Dir) {
                                            let _ = fs::remove_dir_all(&dst_full);
                                        } else {
                                            let _ = fs::remove_file(&dst_full);
                                        }
                                    }
                                    if let Some(parent) = dst_full.parent() {
                                        fs::create_dir_all(parent).map_err(|e| {
                                            AnsibleError::io(parent.display().to_string(), e)
                                        })?;
                                    }
                                    create_symlink(Path::new(target), &dst_full)?;
                                }
                            }
                        }
                    }
                    SyncEntryKind::File { sha256 } => {
                        let content_diff = !matches!(
                            existing.map(|e| &e.kind),
                            Some(SyncEntryKind::File { sha256: cur }) if cur == sha256
                        );
                        let mode_diff = !content_diff
                            && perms
                            && existing.is_some_and(|e| e.mode != src_ent.mode);
                        if content_diff || mode_diff {
                            changed = true;
                            diff_lines.push(if existing.is_none() {
                                format!(">f+++++++++ {rel}")
                            } else if content_diff {
                                format!(">f.st...... {rel}")
                            } else {
                                format!(".f..p...... {rel}")
                            });
                            if !ctx.check_mode {
                                if content_diff {
                                    let bytes = if src_is_remote {
                                        if let Some(t) = ctx.transport {
                                            t.read_file(&src_full, ctx.use_become, ctx.become_user)?
                                                .unwrap_or_default()
                                        } else {
                                            Vec::new()
                                        }
                                    } else {
                                        fs::read(&src_full).map_err(|e| {
                                            AnsibleError::io(src_full.display().to_string(), e)
                                        })?
                                    };
                                    let write_mode = if perms { Some(src_ent.mode) } else { None };
                                    if dest_is_remote {
                                        if let Some(t) = ctx.transport {
                                            if matches!(
                                                existing.map(|e| &e.kind),
                                                Some(SyncEntryKind::Dir)
                                            ) {
                                                t.remove_path(
                                                    &dst_full,
                                                    ctx.use_become,
                                                    ctx.become_user,
                                                )?;
                                            }
                                            t.write_file(
                                                &dst_full,
                                                &bytes,
                                                write_mode,
                                                ctx.use_become,
                                                ctx.become_user,
                                            )?;
                                        }
                                    } else {
                                        if let Some(ex) = existing {
                                            if matches!(ex.kind, SyncEntryKind::Dir) {
                                                let _ = fs::remove_dir_all(&dst_full);
                                            } else if matches!(
                                                ex.kind,
                                                SyncEntryKind::Symlink { .. }
                                            ) {
                                                let _ = fs::remove_file(&dst_full);
                                            }
                                        }
                                        if let Some(parent) = dst_full.parent() {
                                            fs::create_dir_all(parent).map_err(|e| {
                                                AnsibleError::io(parent.display().to_string(), e)
                                            })?;
                                        }
                                        fs::write(&dst_full, &bytes).map_err(|e| {
                                            AnsibleError::io(dst_full.display().to_string(), e)
                                        })?;
                                        #[cfg(unix)]
                                        if let Some(m) = write_mode {
                                            fs::set_permissions(
                                                &dst_full,
                                                fs::Permissions::from_mode(m),
                                            )
                                            .map_err(
                                                |e| {
                                                    AnsibleError::io(
                                                        dst_full.display().to_string(),
                                                        e,
                                                    )
                                                },
                                            )?;
                                        }
                                    }
                                } else if mode_diff {
                                    if dest_is_remote {
                                        if let Some(t) = ctx.transport {
                                            t.set_mode(
                                                &dst_full,
                                                src_ent.mode,
                                                ctx.use_become,
                                                ctx.become_user,
                                            )?;
                                        }
                                    } else {
                                        #[cfg(unix)]
                                        fs::set_permissions(
                                            &dst_full,
                                            fs::Permissions::from_mode(src_ent.mode),
                                        )
                                        .map_err(|e| {
                                            AnsibleError::io(dst_full.display().to_string(), e)
                                        })?;
                                    }
                                }
                            }
                        }
                    }
                }
            }

            // 2. If `delete: true`, remove extraneous entries in destination deepest-first.
            if delete {
                let mut to_delete: Vec<(&String, &SyncTreeEntry)> = dest_snap
                    .entries
                    .iter()
                    .filter(|(rel, _)| {
                        !src_snap.entries.contains_key(*rel)
                            && (excludes.is_empty()
                                || !archive_entry_matches_patterns(rel, &excludes))
                    })
                    .collect();
                to_delete.sort_by(|(a, _), (b, _)| {
                    let da = a.matches('/').count();
                    let db = b.matches('/').count();
                    db.cmp(&da).then_with(|| b.cmp(a))
                });
                let mut removed_dirs: BTreeSet<String> = BTreeSet::new();
                for (rel, ent) in to_delete {
                    let covered_by_parent = removed_dirs
                        .iter()
                        .any(|d| rel.starts_with(&format!("{d}/")));
                    if covered_by_parent {
                        continue;
                    }
                    changed = true;
                    diff_lines.push(format!("*deleting   {rel}"));
                    if !ctx.check_mode {
                        let dst_full = eff_dest.join(rel);
                        if dest_is_remote {
                            if let Some(t) = ctx.transport {
                                t.remove_path(&dst_full, ctx.use_become, ctx.become_user)?;
                            }
                        } else if matches!(ent.kind, SyncEntryKind::Dir) {
                            if dst_full.exists() {
                                fs::remove_dir_all(&dst_full).map_err(|e| {
                                    AnsibleError::io(dst_full.display().to_string(), e)
                                })?;
                            }
                            removed_dirs.insert(rel.clone());
                        } else if dst_full.exists() || fs::symlink_metadata(&dst_full).is_ok() {
                            fs::remove_file(&dst_full)
                                .map_err(|e| AnsibleError::io(dst_full.display().to_string(), e))?;
                        }
                    }
                }
            }
        }
    }

    let mut out = ModuleOutput::ok();
    out.changed = changed;
    let msg_body = if diff_lines.is_empty() {
        String::new()
    } else {
        let mut s = diff_lines.join("\n");
        s.push('\n');
        s
    };
    out.msg = Some(msg_body.clone());
    out.data.insert("src".to_string(), Value::String(raw_src));
    out.data.insert("dest".to_string(), Value::String(raw_dest));
    out.data.insert("mode".to_string(), Value::String(mode));
    out.data.insert(
        "stdout_lines".to_string(),
        Value::Array(diff_lines.iter().cloned().map(Value::String).collect()),
    );
    if ctx.diff_mode && changed {
        out.diff = Some(msg_body);
    }
    Ok(out)
}

// ---------- Module: mount (`ansible.posix.mount`) ----------

fn escape_fstab_field(v: &str) -> String {
    v.replace('\\', "\\134")
        .replace(' ', "\\040")
        .replace('&', "\\046")
}

/// `ansible.posix.mount`: idempotent `/etc/fstab` (or custom `fstab:`) entry management
/// (`present`, `absent`, `absent_from_fstab`, plus live `mounted`/`unmounted`/`remounted`/`ephemeral`),
/// supporting `path`, `src`, `fstype`, `opts`, `opts_no_log`, `dump`, `passno`, `boot`, `backup`,
/// `--check`, `--diff`, and both local and SSH transport.
fn mod_mount(
    args: &Map<String, Value>,
    ctx: &ModuleContext<'_>,
) -> Result<ModuleOutput, AnsibleError> {
    let Some(raw_name) = get_str_arg(args, &["path", "name"]).filter(|s| !s.trim().is_empty())
    else {
        return Ok(ModuleOutput::failed(
            "mount module requires 'path' (or 'name')".to_string(),
        ));
    };
    let Some(state) = get_str_arg(args, &["state"]).filter(|s| !s.trim().is_empty()) else {
        return Ok(ModuleOutput::failed(
            "mount module requires 'state'".to_string(),
        ));
    };
    if !matches!(
        state.as_str(),
        "absent"
            | "absent_from_fstab"
            | "mounted"
            | "present"
            | "unmounted"
            | "remounted"
            | "ephemeral"
    ) {
        return Ok(ModuleOutput::failed(format!(
            "mount: invalid state '{state}'"
        )));
    }

    let raw_src = args
        .get("src")
        .filter(|v| !v.is_null())
        .map(value_to_string)
        .filter(|s| !s.is_empty());
    let raw_fstype = args
        .get("fstype")
        .filter(|v| !v.is_null())
        .map(value_to_string)
        .filter(|s| !s.is_empty());
    if matches!(state.as_str(), "present" | "mounted" | "ephemeral")
        && (raw_src.is_none() || raw_fstype.is_none())
    {
        return Ok(ModuleOutput::failed(format!(
            "state is {state} but all of the following are missing: src, fstype"
        )));
    }

    let raw_fstab = get_str_arg(args, &["fstab"]).unwrap_or_else(|| "/etc/fstab".to_string());
    let boot = get_bool_arg(args, "boot", true);
    let backup = get_bool_arg(args, "backup", false);
    let opts_no_log = get_bool_arg(args, "opts_no_log", false);
    let dump = args
        .get("dump")
        .filter(|v| !v.is_null())
        .map(value_to_string)
        .unwrap_or_else(|| "0".to_string());
    let passno = args
        .get("passno")
        .filter(|v| !v.is_null())
        .map(value_to_string)
        .unwrap_or_else(|| "0".to_string());

    let mut effective_opts = args
        .get("opts")
        .filter(|v| !v.is_null())
        .map(value_to_string)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "defaults".to_string());
    let mut boot_str = "yes".to_string();
    if !boot {
        boot_str = "no".to_string();
        let mut opt_parts: Vec<&str> = effective_opts.split(',').collect();
        opt_parts.push("noauto");
        effective_opts = opt_parts.join(",");
    }

    let escaped_name = escape_fstab_field(&raw_name);
    let escaped_src = raw_src.as_deref().map(escape_fstab_field);
    let escaped_fstype = raw_fstype.as_deref().map(escape_fstab_field);
    let escaped_opts = escape_fstab_field(&effective_opts);
    let escaped_dump = escape_fstab_field(&dump);
    let escaped_passno = escape_fstab_field(&passno);

    let existing_bytes = if state != "ephemeral" {
        read_target_bytes(&raw_fstab, ctx)?
    } else {
        None
    };
    let fstab_existed = existing_bytes.is_some();
    let existing_content = existing_bytes
        .as_ref()
        .map(|b| String::from_utf8_lossy(b).into_owned())
        .unwrap_or_default();

    let mut out = ModuleOutput::ok();
    out.data
        .insert("name".to_string(), Value::String(raw_name.clone()));
    out.data
        .insert("fstab".to_string(), Value::String(raw_fstab.clone()));
    out.data.insert("boot".to_string(), Value::String(boot_str));
    out.data
        .insert("dump".to_string(), Value::String(dump.clone()));
    out.data
        .insert("passno".to_string(), Value::String(passno.clone()));
    if !opts_no_log {
        out.data
            .insert("opts".to_string(), Value::String(effective_opts.clone()));
    }
    if let Some(ref s) = raw_src {
        out.data.insert("src".to_string(), Value::String(s.clone()));
    }
    if let Some(ref fs_t) = raw_fstype {
        out.data
            .insert("fstype".to_string(), Value::String(fs_t.clone()));
    }
    out.data
        .insert("backup_file".to_string(), Value::String(String::new()));

    // Helper: update or insert entry in `fstab` matching upstream `_set_mount_save_old()`.
    let compute_set_mount = |content: &str| -> (String, bool) {
        let esc_src = escaped_src.as_deref().unwrap_or("");
        let esc_fs = escaped_fstype.as_deref().unwrap_or("");
        let desired_line = format!(
            "{esc_src} {escaped_name} {esc_fs} {escaped_opts} {escaped_dump} {escaped_passno}\n"
        );
        let mut to_write: Vec<String> = Vec::new();
        let mut exists = false;
        let mut changed = false;

        for raw_line in split_lines_keepends(content) {
            let line = if raw_line.ends_with('\n') {
                raw_line
            } else {
                format!("{raw_line}\n")
            };
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                to_write.push(line);
                continue;
            }
            let active_part = line.split('#').next().unwrap_or("");
            let fields: Vec<&str> = active_part.split_whitespace().collect();
            if !matches!(fields.len(), 4..=6) {
                to_write.push(line);
                continue;
            }
            let ld_src = fields.first().copied().unwrap_or("");
            let ld_name = fields.get(1).copied().unwrap_or("");
            let ld_fs = fields.get(2).copied().unwrap_or("");
            let ld_opts = fields.get(3).copied().unwrap_or("");
            // Note: on Linux, 4/5-field fstab lines omit dump/passno; upstream fills int 0
            // which compares unequal to string `'0'`, canonicalizing to a 6-field entry.
            let ld_dump = fields.get(4).copied();
            let ld_passno = fields.get(5).copied();

            let swap_src_mismatch = raw_src
                .as_deref()
                .is_some_and(|rs| ld_name == "none" && ld_fs == "swap" && ld_src != rs);
            if ld_name != escaped_name || swap_src_mismatch {
                to_write.push(line);
                continue;
            }

            exists = true;
            let row_differs = ld_src != esc_src
                || ld_fs != esc_fs
                || ld_opts != escaped_opts.as_str()
                || ld_dump != Some(escaped_dump.as_str())
                || ld_passno != Some(escaped_passno.as_str());
            if row_differs {
                changed = true;
                to_write.push(desired_line.clone());
            } else {
                to_write.push(line);
            }
        }

        if !exists {
            to_write.push(desired_line);
            changed = true;
        }
        (to_write.concat(), changed)
    };

    // Helper: remove matching entry from `fstab` matching upstream `unset_mount()`.
    let compute_unset_mount = |content: &str| -> (String, bool) {
        let mut to_write: Vec<String> = Vec::new();
        let mut changed = false;
        for line in split_lines_keepends(content) {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                to_write.push(line);
                continue;
            }
            let fields: Vec<&str> = trimmed.split_whitespace().collect();
            if fields.len() != 6 {
                to_write.push(line);
                continue;
            }
            let ld_src = fields.first().copied().unwrap_or("");
            let ld_name = fields.get(1).copied().unwrap_or("");
            let ld_fs = fields.get(2).copied().unwrap_or("");
            let swap_src_mismatch = raw_src
                .as_deref()
                .is_some_and(|rs| ld_name == "none" && ld_fs == "swap" && ld_src != rs);
            if ld_name != escaped_name || swap_src_mismatch {
                to_write.push(line);
                continue;
            }
            changed = true;
        }
        (to_write.concat(), changed)
    };

    let write_fstab_checked =
        |new_content: &str, out: &mut ModuleOutput| -> Result<(), AnsibleError> {
            if backup && fstab_existed {
                let backup_path = format_backup_path(&raw_fstab);
                let existing_mode = if ctx.transport.is_none() {
                    resolve_target_path(&raw_fstab, ctx.target_root, ctx.base_dir)
                        .ok()
                        .and_then(|p| current_mode(&p).ok())
                } else {
                    None
                };
                write_target_bytes(
                    &backup_path,
                    existing_content.as_bytes(),
                    existing_mode,
                    ctx,
                )?;
                out.data
                    .insert("backup_file".to_string(), Value::String(backup_path));
            }
            write_target_bytes(&raw_fstab, new_content.as_bytes(), None, ctx)
        };

    // Match upstream `mount.py` lines 855-860: ensure `fstab` exists when not `ephemeral`
    // and not in `--check` mode.
    if state != "ephemeral" && !fstab_existed && !ctx.check_mode {
        write_target_bytes(&raw_fstab, b"", None, ctx)?;
    }

    match state.as_str() {
        "present" => {
            let (new_content, changed) = compute_set_mount(&existing_content);
            if changed {
                out.changed = true;
                if ctx.diff_mode {
                    out.diff = Some(compute_unified_diff(
                        &format!("before: {raw_fstab}"),
                        &existing_content,
                        &format!("after: {raw_fstab}"),
                        &new_content,
                    ));
                }
                if !ctx.check_mode {
                    write_fstab_checked(&new_content, &mut out)?;
                }
            }
        }
        "absent_from_fstab" => {
            let (new_content, changed) = compute_unset_mount(&existing_content);
            if changed {
                out.changed = true;
                if ctx.diff_mode {
                    out.diff = Some(compute_unified_diff(
                        &format!("before: {raw_fstab}"),
                        &existing_content,
                        &format!("after: {raw_fstab}"),
                        &new_content,
                    ));
                }
                if !ctx.check_mode {
                    write_fstab_checked(&new_content, &mut out)?;
                }
            }
        }
        "absent" => {
            let (new_content, changed) = compute_unset_mount(&existing_content);
            if changed {
                out.changed = true;
                if ctx.diff_mode {
                    out.diff = Some(compute_unified_diff(
                        &format!("before: {raw_fstab}"),
                        &existing_content,
                        &format!("after: {raw_fstab}"),
                        &new_content,
                    ));
                }
                if !ctx.check_mode {
                    write_fstab_checked(&new_content, &mut out)?;
                    // Remove empty mountpoint directory if it exists on target (matching upstream `mount.py`).
                    if let Some(transport) = ctx.transport {
                        let st = transport.stat_path(
                            Path::new(&raw_name),
                            false,
                            ctx.use_become,
                            ctx.become_user,
                        )?;
                        if st.exists && st.isdir {
                            let res = transport.exec_argv(
                                &["rmdir".to_string(), raw_name.clone()],
                                None,
                                ctx.use_become,
                                ctx.become_user,
                            )?;
                            if res.rc != 0 {
                                return Ok(ModuleOutput::failed(format!(
                                    "Error rmdir {raw_name}: {}{}",
                                    res.stdout, res.stderr
                                )));
                            }
                        }
                    } else {
                        let mp_target =
                            resolve_target_path(&raw_name, ctx.target_root, ctx.base_dir)?;
                        if mp_target.is_dir() {
                            fs::remove_dir(&mp_target).map_err(|e| {
                                AnsibleError::module(
                                    "mount",
                                    format!("Error rmdir {raw_name}: {e}"),
                                )
                            })?;
                        }
                    }
                }
            }
        }
        "mounted" => {
            let (new_content, fstab_changed) = compute_set_mount(&existing_content);
            out.changed = true;
            if ctx.diff_mode && fstab_changed {
                out.diff = Some(compute_unified_diff(
                    &format!("before: {raw_fstab}"),
                    &existing_content,
                    &format!("after: {raw_fstab}"),
                    &new_content,
                ));
            }
            if !ctx.check_mode {
                if fstab_changed {
                    write_fstab_checked(&new_content, &mut out)?;
                }
                if ctx.target_root.is_none() {
                    let mut argv = vec!["mount".to_string()];
                    if raw_fstab != "/etc/fstab" {
                        argv.push("-T".to_string());
                        argv.push(raw_fstab.clone());
                    }
                    argv.push(raw_name.clone());
                    let res = if let Some(transport) = ctx.transport {
                        transport.mkdir_all(
                            Path::new(&raw_name),
                            None,
                            ctx.use_become,
                            ctx.become_user,
                        )?;
                        transport.exec_argv(&argv, None, ctx.use_become, ctx.become_user)?
                    } else {
                        let _ = fs::create_dir_all(&raw_name);
                        let o = Command::new("mount")
                            .args(argv.get(1..).unwrap_or(&[]))
                            .output()
                            .map_err(|e| {
                                AnsibleError::module("mount", format!("mount exec failed: {e}"))
                            })?;
                        crate::ssh::CommandResult {
                            rc: o.status.code().unwrap_or(-1),
                            stdout: String::from_utf8_lossy(&o.stdout).into_owned(),
                            stderr: String::from_utf8_lossy(&o.stderr).into_owned(),
                        }
                    };
                    if res.rc != 0 {
                        if fstab_changed {
                            let _ = write_target_bytes(
                                &raw_fstab,
                                existing_content.as_bytes(),
                                None,
                                ctx,
                            );
                        }
                        return Ok(ModuleOutput::failed(format!(
                            "Error mounting {raw_name}: {}{}",
                            res.stdout, res.stderr
                        )));
                    }
                }
            }
        }
        "unmounted" => {
            if !ctx.check_mode && ctx.target_root.is_none() {
                let argv = vec!["umount".to_string(), raw_name.clone()];
                let res = if let Some(transport) = ctx.transport {
                    transport.exec_argv(&argv, None, ctx.use_become, ctx.become_user)?
                } else {
                    let o = Command::new("umount")
                        .arg(&raw_name)
                        .output()
                        .map_err(|e| {
                            AnsibleError::module("mount", format!("umount exec failed: {e}"))
                        })?;
                    crate::ssh::CommandResult {
                        rc: o.status.code().unwrap_or(-1),
                        stdout: String::from_utf8_lossy(&o.stdout).into_owned(),
                        stderr: String::from_utf8_lossy(&o.stderr).into_owned(),
                    }
                };
                if res.rc == 0 {
                    out.changed = true;
                }
            }
        }
        "remounted" | "ephemeral" => {
            out.changed = true;
            if !ctx.check_mode && ctx.target_root.is_none() {
                let mut argv = vec!["mount".to_string()];
                if state == "remounted" {
                    let ropts = if effective_opts == "defaults" {
                        "remount".to_string()
                    } else {
                        format!("remount,{effective_opts}")
                    };
                    argv.push("-o".to_string());
                    argv.push(ropts);
                    if raw_fstab != "/etc/fstab" {
                        argv.push("-T".to_string());
                        argv.push(raw_fstab.clone());
                    }
                } else {
                    argv.push("-t".to_string());
                    argv.push(raw_fstype.clone().unwrap_or_default());
                    if effective_opts != "defaults" {
                        argv.push("-o".to_string());
                        argv.push(effective_opts.clone());
                    }
                    argv.push(raw_src.clone().unwrap_or_default());
                }
                argv.push(raw_name.clone());
                let res = if let Some(transport) = ctx.transport {
                    transport.exec_argv(&argv, None, ctx.use_become, ctx.become_user)?
                } else {
                    let o = Command::new("mount")
                        .args(argv.get(1..).unwrap_or(&[]))
                        .output()
                        .map_err(|e| {
                            AnsibleError::module("mount", format!("mount exec failed: {e}"))
                        })?;
                    crate::ssh::CommandResult {
                        rc: o.status.code().unwrap_or(-1),
                        stdout: String::from_utf8_lossy(&o.stdout).into_owned(),
                        stderr: String::from_utf8_lossy(&o.stderr).into_owned(),
                    }
                };
                if res.rc != 0 {
                    return Ok(ModuleOutput::failed(format!(
                        "Error mounting {raw_name}: {}{}",
                        res.stdout, res.stderr
                    )));
                }
            }
        }
        _ => {}
    }

    Ok(out)
}
