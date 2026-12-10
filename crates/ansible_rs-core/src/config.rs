use crate::error::AnsibleError;
use crate::value::to_ansible_bool;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path, PathBuf};

/// Ansible `[defaults] gathering` policy controlling implicit fact gathering.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum GatheringPolicy {
    #[default]
    Implicit,
    Explicit,
    Smart,
}

impl GatheringPolicy {
    pub fn parse(raw: &str) -> Result<Self, AnsibleError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "implicit" => Ok(Self::Implicit),
            "explicit" => Ok(Self::Explicit),
            "smart" => Ok(Self::Smart),
            other => Err(AnsibleError::Config(format!(
                "invalid gathering policy '{other}': expected 'implicit', 'explicit', or 'smart'"
            ))),
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Implicit => "implicit",
            Self::Explicit => "explicit",
            Self::Smart => "smart",
        }
    }
}

/// Resolved `[ssh_connection]` configuration from `ansible.cfg` and `ANSIBLE_SSH_*` env vars.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct SshConnectionConfig {
    pub pipelining: bool,
    pub ssh_args: Option<String>,
    pub control_path: Option<String>,
    pub retries: usize,
}

/// Full resolved Ansible configuration following upstream precedence:
/// `ANSIBLE_CONFIG` -> `./ansible.cfg` -> `~/.ansible.cfg` -> `/etc/ansible/ansible.cfg`,
/// overridden by `ANSIBLE_*` environment variables.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnsibleConfig {
    /// Path to the `ansible.cfg` file that was loaded, if any.
    pub source_file: Option<PathBuf>,
    /// `[defaults] inventory` / `ANSIBLE_INVENTORY`
    pub inventory: Option<PathBuf>,
    /// `[defaults] roles_path` / `ANSIBLE_ROLES_PATH`
    pub roles_path: Vec<PathBuf>,
    /// `[defaults] forks` / `ANSIBLE_FORKS`
    pub forks: usize,
    /// `[defaults] timeout` / `ANSIBLE_TIMEOUT`
    pub timeout: u64,
    /// `[defaults] stdout_callback` / `ANSIBLE_STDOUT_CALLBACK`
    pub stdout_callback: String,
    /// `[defaults] gathering` / `ANSIBLE_GATHERING`
    pub gathering: GatheringPolicy,
    /// `[defaults] fact_path` / `ANSIBLE_FACT_PATH`
    pub fact_path: Option<PathBuf>,
    /// `[defaults] host_key_checking` / `ANSIBLE_HOST_KEY_CHECKING`
    pub host_key_checking: bool,
    /// `[defaults] vault_password_file` / `ANSIBLE_VAULT_PASSWORD_FILE`
    pub vault_password_file: Option<PathBuf>,
    /// `[defaults] vault_identity_list` / `ANSIBLE_VAULT_IDENTITY_LIST`
    pub vault_identity_list: Vec<String>,
    /// `[defaults] remote_user` / `ANSIBLE_REMOTE_USER`
    pub remote_user: Option<String>,
    /// `[defaults] private_key_file` / `ANSIBLE_PRIVATE_KEY_FILE`
    pub private_key_file: Option<PathBuf>,
    /// `[defaults] allow_broken_conditionals` / `ANSIBLE_ALLOW_BROKEN_CONDITIONALS`
    pub allow_broken_conditionals: bool,
    /// `[ssh_connection]` settings
    pub ssh_connection: SshConnectionConfig,
    /// All parsed INI sections & raw key/value pairs (deterministic order).
    pub raw_sections: BTreeMap<String, BTreeMap<String, String>>,
}

impl Default for AnsibleConfig {
    fn default() -> Self {
        Self {
            source_file: None,
            inventory: None,
            roles_path: Vec::new(),
            forks: 5,
            timeout: 10,
            stdout_callback: "default".to_string(),
            gathering: GatheringPolicy::Implicit,
            fact_path: None,
            host_key_checking: true,
            vault_password_file: None,
            vault_identity_list: Vec::new(),
            remote_user: None,
            private_key_file: None,
            allow_broken_conditionals: false,
            ssh_connection: SshConnectionConfig::default(),
            raw_sections: BTreeMap::new(),
        }
    }
}

impl AnsibleConfig {
    /// Discover and load `ansible.cfg` using the process environment and optional working directory.
    pub fn load(cwd: Option<&Path>) -> Result<Self, AnsibleError> {
        let env: BTreeMap<String, String> = std::env::vars().collect();
        Self::load_with_env(cwd, &env)
    }

    /// Discover and load `ansible.cfg` using an explicit environment map (deterministic & testable).
    pub fn load_with_env(
        cwd: Option<&Path>,
        env: &BTreeMap<String, String>,
    ) -> Result<Self, AnsibleError> {
        Self::load_with_env_and_system_path(cwd, env, Path::new("/etc/ansible/ansible.cfg"))
    }

    /// Discover and load `ansible.cfg` with an injectable system `/etc/ansible/ansible.cfg` path (for isolated tests).
    pub fn load_with_env_and_system_path(
        cwd: Option<&Path>,
        env: &BTreeMap<String, String>,
        system_cfg_path: &Path,
    ) -> Result<Self, AnsibleError> {
        let cfg_path = discover_config_path_with_system(cwd, env, system_cfg_path);
        let home = env.get("HOME").map(String::as_str);
        let mut cfg = match cfg_path {
            Some(path) => {
                let text = fs::read_to_string(&path)
                    .map_err(|e| AnsibleError::io(path.display().to_string(), e))?;
                let base_dir = path.parent();
                let mut parsed = parse_ansible_cfg_with_home(&text, base_dir, home)?;
                parsed.source_file = Some(path);
                parsed
            }
            None => Self::default(),
        };
        let eff_cwd: Option<PathBuf> = cwd
            .map(Path::to_path_buf)
            .or_else(|| std::env::current_dir().ok());
        cfg.apply_env_overrides(env, eff_cwd.as_deref())?;
        Ok(cfg)
    }

    /// Apply `ANSIBLE_*` environment variable overrides onto this configuration.
    /// Environment variables always take precedence over `ansible.cfg` values.
    pub fn apply_env_overrides(
        &mut self,
        env: &BTreeMap<String, String>,
        cwd: Option<&Path>,
    ) -> Result<(), AnsibleError> {
        let home = env.get("HOME").map(String::as_str);

        if let Some(v) = non_empty_env(env, "ANSIBLE_INVENTORY") {
            self.inventory = Some(resolve_cfg_path(v, cwd, home));
        }
        if let Some(v) = non_empty_env(env, "ANSIBLE_ROLES_PATH") {
            self.roles_path = parse_path_list(v, cwd, home);
        }
        if let Some(v) = non_empty_env(env, "ANSIBLE_FORKS") {
            self.forks = parse_positive_usize(v, "ANSIBLE_FORKS")?;
        }
        if let Some(v) = non_empty_env(env, "ANSIBLE_TIMEOUT") {
            self.timeout = parse_u64(v, "ANSIBLE_TIMEOUT")?;
        }
        if let Some(v) = non_empty_env(env, "ANSIBLE_STDOUT_CALLBACK") {
            self.stdout_callback = v.to_string();
        }
        if let Some(v) = non_empty_env(env, "ANSIBLE_GATHERING") {
            self.gathering = GatheringPolicy::parse(v)?;
        }
        if let Some(v) = non_empty_env(env, "ANSIBLE_FACT_PATH") {
            self.fact_path = Some(resolve_cfg_path(v, cwd, home));
        }
        if let Some(v) = non_empty_env(env, "ANSIBLE_HOST_KEY_CHECKING") {
            self.host_key_checking = parse_cfg_bool(v);
        }
        if let Some(v) = non_empty_env(env, "ANSIBLE_VAULT_PASSWORD_FILE") {
            self.vault_password_file = Some(resolve_cfg_path(v, cwd, home));
        }
        if let Some(v) = non_empty_env(env, "ANSIBLE_VAULT_IDENTITY_LIST") {
            self.vault_identity_list = parse_vault_identity_list(v, cwd, home);
        }
        if let Some(v) = non_empty_env(env, "ANSIBLE_REMOTE_USER") {
            self.remote_user = Some(v.to_string());
        }
        if let Some(v) = non_empty_env(env, "ANSIBLE_PRIVATE_KEY_FILE") {
            self.private_key_file = Some(resolve_cfg_path(v, cwd, home));
        }
        if let Some(v) = non_empty_env(env, "ANSIBLE_ALLOW_BROKEN_CONDITIONALS") {
            self.allow_broken_conditionals = parse_cfg_bool(v);
        }

        // [ssh_connection] env overrides
        if let Some(v) = non_empty_env(env, "ANSIBLE_SSH_PIPELINING")
            .or_else(|| non_empty_env(env, "ANSIBLE_PIPELINING"))
        {
            self.ssh_connection.pipelining = parse_cfg_bool(v);
        }
        if let Some(v) = non_empty_env(env, "ANSIBLE_SSH_ARGS") {
            self.ssh_connection.ssh_args = Some(v.to_string());
        }
        if let Some(v) = non_empty_env(env, "ANSIBLE_SSH_CONTROL_PATH") {
            self.ssh_connection.control_path = Some(v.to_string());
        }
        if let Some(v) = non_empty_env(env, "ANSIBLE_SSH_RETRIES") {
            self.ssh_connection.retries = parse_usize(v, "ANSIBLE_SSH_RETRIES")?;
        }

        Ok(())
    }

    /// Look up an arbitrary raw INI value in `[section] key`.
    pub fn get_raw(&self, section: &str, key: &str) -> Option<&str> {
        self.raw_sections
            .get(section)
            .and_then(|sec| sec.get(key))
            .map(String::as_str)
    }
}

/// Resolve the active `ansible.cfg` file following upstream Ansible precedence:
/// 1. `ANSIBLE_CONFIG` env var (file path, or `<dir>/ansible.cfg` if it points to a directory)
/// 2. `./ansible.cfg` (in `cwd` or current working directory)
/// 3. `~/.ansible.cfg`
/// 4. `/etc/ansible/ansible.cfg`
pub fn discover_config_path(
    cwd: Option<&Path>,
    env: Option<&BTreeMap<String, String>>,
) -> Option<PathBuf> {
    let owned_env;
    let env_map = match env {
        Some(m) => m,
        None => {
            owned_env = std::env::vars().collect();
            &owned_env
        }
    };
    discover_config_path_with_system(cwd, env_map, Path::new("/etc/ansible/ansible.cfg"))
}

/// Same as `discover_config_path` with a custom system config path (for testing `/etc/ansible/ansible.cfg` fallback).
pub fn discover_config_path_with_system(
    cwd: Option<&Path>,
    env: &BTreeMap<String, String>,
    system_cfg_path: &Path,
) -> Option<PathBuf> {
    let home = env.get("HOME").map(String::as_str);

    // 1. ANSIBLE_CONFIG environment variable
    if let Some(raw) = non_empty_env(env, "ANSIBLE_CONFIG") {
        let p = expand_tilde_with_home(raw, home);
        let candidate = if p.is_dir() { p.join("ansible.cfg") } else { p };
        if candidate.is_file() {
            return Some(normalize_lexical_path(&candidate));
        }
    }

    // 2. ./ansible.cfg in current working directory
    let work_dir = cwd
        .map(Path::to_path_buf)
        .or_else(|| std::env::current_dir().ok());
    if let Some(dir) = work_dir {
        let candidate = dir.join("ansible.cfg");
        if candidate.is_file() {
            return Some(normalize_lexical_path(&candidate));
        }
    }

    // 3. ~/.ansible.cfg
    if let Some(h) = home {
        let candidate = Path::new(h).join(".ansible.cfg");
        if candidate.is_file() {
            return Some(normalize_lexical_path(&candidate));
        }
    }

    // 4. /etc/ansible/ansible.cfg
    if system_cfg_path.is_file() {
        return Some(normalize_lexical_path(system_cfg_path));
    }

    None
}

/// Parse an `ansible.cfg` INI string into an `AnsibleConfig`.
/// Relative paths (such as `inventory`, `roles_path`, `vault_password_file`, `vault_identity_list`)
/// are resolved relative to `base_dir` (the directory containing `ansible.cfg`) when provided.
pub fn parse_ansible_cfg(
    content: &str,
    base_dir: Option<&Path>,
) -> Result<AnsibleConfig, AnsibleError> {
    let home = std::env::var("HOME").ok();
    parse_ansible_cfg_with_home(content, base_dir, home.as_deref())
}

/// Parse `ansible.cfg` with an explicit `HOME` value for `~` expansion.
pub fn parse_ansible_cfg_with_home(
    content: &str,
    base_dir: Option<&Path>,
    home: Option<&str>,
) -> Result<AnsibleConfig, AnsibleError> {
    let mut raw_sections: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    let mut current_section: Option<String> = None;

    for (line_idx, raw_line) in content.lines().enumerate() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with(';') {
            continue;
        }
        if trimmed.starts_with('[') {
            if let Some(end_idx) = trimmed.find(']') {
                let sec_name = trimmed[1..end_idx].trim();
                if sec_name.is_empty() {
                    return Err(AnsibleError::Config(format!(
                        "line {}: empty section header",
                        line_idx + 1
                    )));
                }
                let trailing = trimmed[end_idx + 1..].trim();
                if !trailing.is_empty() && !trailing.starts_with('#') && !trailing.starts_with(';')
                {
                    return Err(AnsibleError::Config(format!(
                        "line {}: unexpected trailing text after section header '[{sec_name}]'",
                        line_idx + 1
                    )));
                }
                current_section = Some(sec_name.to_string());
                raw_sections.entry(sec_name.to_string()).or_default();
                continue;
            }
            return Err(AnsibleError::Config(format!(
                "line {}: unclosed section header '{trimmed}'",
                line_idx + 1
            )));
        }

        let Some(sec) = current_section.as_deref() else {
            return Err(AnsibleError::Config(format!(
                "line {}: option outside of any [section]: '{trimmed}'",
                line_idx + 1
            )));
        };

        let Some((raw_key, raw_val)) = split_ini_kv(trimmed) else {
            return Err(AnsibleError::Config(format!(
                "line {}: expected 'key = value' in [{sec}], got '{trimmed}'",
                line_idx + 1
            )));
        };
        let key = raw_key.trim().to_ascii_lowercase();
        let val = strip_inline_comment(raw_val).trim();
        let unquoted = unquote_cfg_value(val);
        raw_sections
            .entry(sec.to_string())
            .or_default()
            .insert(key, unquoted);
    }

    let mut cfg = AnsibleConfig {
        raw_sections: raw_sections.clone(),
        ..Default::default()
    };

    if let Some(defaults) = raw_sections.get("defaults") {
        if let Some(v) = non_empty_str(defaults.get("inventory"))
            .or_else(|| non_empty_str(defaults.get("hostfile")))
        {
            cfg.inventory = Some(resolve_cfg_path(v, base_dir, home));
        }
        if let Some(v) = non_empty_str(defaults.get("roles_path")) {
            cfg.roles_path = parse_path_list(v, base_dir, home);
        }
        if let Some(v) = non_empty_str(defaults.get("forks")) {
            cfg.forks = parse_positive_usize(v, "[defaults] forks")?;
        }
        if let Some(v) = non_empty_str(defaults.get("timeout")) {
            cfg.timeout = parse_u64(v, "[defaults] timeout")?;
        }
        if let Some(v) = non_empty_str(defaults.get("stdout_callback")) {
            cfg.stdout_callback = v.to_string();
        }
        if let Some(v) = non_empty_str(defaults.get("gathering")) {
            cfg.gathering = GatheringPolicy::parse(v)?;
        }
        if let Some(v) = non_empty_str(defaults.get("fact_path")) {
            cfg.fact_path = Some(resolve_cfg_path(v, base_dir, home));
        }
        if let Some(v) = non_empty_str(defaults.get("host_key_checking")) {
            cfg.host_key_checking = parse_cfg_bool(v);
        }
        if let Some(v) = non_empty_str(defaults.get("vault_password_file")) {
            cfg.vault_password_file = Some(resolve_cfg_path(v, base_dir, home));
        }
        if let Some(v) = non_empty_str(defaults.get("vault_identity_list")) {
            cfg.vault_identity_list = parse_vault_identity_list(v, base_dir, home);
        }
        if let Some(v) = non_empty_str(defaults.get("remote_user")) {
            cfg.remote_user = Some(v.to_string());
        }
        if let Some(v) = non_empty_str(defaults.get("private_key_file")) {
            cfg.private_key_file = Some(resolve_cfg_path(v, base_dir, home));
        }
        if let Some(v) = non_empty_str(defaults.get("allow_broken_conditionals")) {
            cfg.allow_broken_conditionals = parse_cfg_bool(v);
        }
        // Ansible also accepts `pipelining` in `[defaults]` as a fallback to `[ssh_connection]`
        if let Some(v) = non_empty_str(defaults.get("pipelining")) {
            cfg.ssh_connection.pipelining = parse_cfg_bool(v);
        }
    }

    if let Some(ssh) = raw_sections.get("ssh_connection") {
        if let Some(v) = non_empty_str(ssh.get("pipelining")) {
            cfg.ssh_connection.pipelining = parse_cfg_bool(v);
        }
        if let Some(v) = non_empty_str(ssh.get("ssh_args")) {
            cfg.ssh_connection.ssh_args = Some(v.to_string());
        }
        if let Some(v) = non_empty_str(ssh.get("control_path")) {
            cfg.ssh_connection.control_path = Some(v.to_string());
        }
        if let Some(v) = non_empty_str(ssh.get("retries"))
            .or_else(|| non_empty_str(ssh.get("reconnection_retries")))
        {
            cfg.ssh_connection.retries = parse_usize(v, "[ssh_connection] retries")?;
        }
    }

    Ok(cfg)
}

fn non_empty_env<'a>(env: &'a BTreeMap<String, String>, key: &str) -> Option<&'a str> {
    env.get(key).map(|s| s.trim()).filter(|s| !s.is_empty())
}

fn non_empty_str(opt: Option<&String>) -> Option<&str> {
    opt.map(|s| s.trim()).filter(|s| !s.is_empty())
}

fn split_ini_kv(line: &str) -> Option<(&str, &str)> {
    // Prefer `=` over `:` when both appear, unless `:` precedes `=` cleanly without spaces.
    let eq_pos = line.find('=');
    let col_pos = line.find(':');
    match (eq_pos, col_pos) {
        (Some(e), Some(c)) if c < e => Some((&line[..c], &line[c + 1..])),
        (Some(e), _) => Some((&line[..e], &line[e + 1..])),
        (None, Some(c)) => Some((&line[..c], &line[c + 1..])),
        (None, None) => None,
    }
}

/// Strip trailing inline comments starting with ` ;` or ` #` outside quotes (matching Ansible INI).
fn strip_inline_comment(val: &str) -> &str {
    let mut in_single = false;
    let mut in_double = false;
    let mut prev_ws = false;
    for (idx, ch) in val.char_indices() {
        match ch {
            '\'' if !in_double => {
                in_single = !in_single;
                prev_ws = false;
            }
            '"' if !in_single => {
                in_double = !in_double;
                prev_ws = false;
            }
            ';' | '#' if !in_single && !in_double && prev_ws => {
                return &val[..idx];
            }
            c if c.is_whitespace() => {
                prev_ws = true;
            }
            _ => {
                prev_ws = false;
            }
        }
    }
    val
}

fn unquote_cfg_value(val: &str) -> String {
    if val.len() >= 2
        && ((val.starts_with('"') && val.ends_with('"'))
            || (val.starts_with('\'') && val.ends_with('\'')))
    {
        val[1..val.len() - 1].to_string()
    } else {
        val.to_string()
    }
}

fn parse_cfg_bool(raw: &str) -> bool {
    to_ansible_bool(&Value::String(raw.trim().to_string()))
}

fn parse_positive_usize(raw: &str, name: &str) -> Result<usize, AnsibleError> {
    let n = parse_usize(raw, name)?;
    if n == 0 {
        return Err(AnsibleError::Config(format!("{name} must be >= 1, got 0")));
    }
    Ok(n)
}

fn parse_usize(raw: &str, name: &str) -> Result<usize, AnsibleError> {
    raw.trim()
        .parse::<usize>()
        .map_err(|_| AnsibleError::Config(format!("invalid integer for {name}: '{}'", raw.trim())))
}

fn parse_u64(raw: &str, name: &str) -> Result<u64, AnsibleError> {
    raw.trim()
        .parse::<u64>()
        .map_err(|_| AnsibleError::Config(format!("invalid integer for {name}: '{}'", raw.trim())))
}

fn expand_tilde_with_home(raw: &str, home: Option<&str>) -> PathBuf {
    let trimmed = raw.trim();
    if trimmed == "~" {
        if let Some(h) = home {
            return PathBuf::from(h);
        }
    } else if let Some(rest) = trimmed.strip_prefix("~/") {
        if let Some(h) = home {
            return Path::new(h).join(rest);
        }
    }
    PathBuf::from(trimmed)
}

fn resolve_cfg_path(raw: &str, base_dir: Option<&Path>, home: Option<&str>) -> PathBuf {
    let expanded = expand_tilde_with_home(raw, home);
    let joined = if expanded.is_absolute() {
        expanded
    } else if let Some(base) = base_dir {
        base.join(expanded)
    } else {
        expanded
    };
    normalize_lexical_path(&joined)
}

fn parse_path_list(raw: &str, base_dir: Option<&Path>, home: Option<&str>) -> Vec<PathBuf> {
    raw.split(':')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|entry| resolve_cfg_path(entry, base_dir, home))
        .collect()
}

fn parse_vault_identity_list(
    raw: &str,
    base_dir: Option<&Path>,
    home: Option<&str>,
) -> Vec<String> {
    raw.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|entry| {
            if let Some((label, path_part)) = entry.split_once('@') {
                let p_trim = path_part.trim();
                if p_trim.eq_ignore_ascii_case("prompt") {
                    format!("{}@prompt", label.trim())
                } else {
                    let resolved = resolve_cfg_path(p_trim, base_dir, home);
                    format!("{}@{}", label.trim(), resolved.display())
                }
            } else {
                resolve_cfg_path(entry, base_dir, home)
                    .display()
                    .to_string()
            }
        })
        .collect()
}

/// Lexically normalize `.` and `..` path components without requiring the path to exist on disk.
pub fn normalize_lexical_path(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push(comp.as_os_str());
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    if out.as_os_str().is_empty() {
        PathBuf::from(".")
    } else {
        out
    }
}
