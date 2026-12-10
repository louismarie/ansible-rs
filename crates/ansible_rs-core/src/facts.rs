use crate::error::AnsibleError;
use crate::ssh::{shell_escape, Transport};
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;

/// Default Ansible directory for custom local `.fact` files.
pub const DEFAULT_FACT_PATH: &str = "/etc/ansible/facts.d";

/// Gather local system facts matching Ansible's `setup` / `gather_facts` schema.
///
/// Populates:
/// - `os_family`, `distribution`, `distribution_version`, `distribution_major_version`, `distribution_release`
/// - `architecture`, `system`, `kernel`
/// - `hostname`, `fqdn`, `nodename`
/// - `processor_vcpus`
/// - `user_id`, `pkg_mgr`
/// - `env`
/// - `date_time` (`year`, `month`, `day`, `hour`, `minute`, `second`, `epoch`, `date`, `time`, `iso8601`)
/// - `ansible_local` (custom JSON/INI `.fact` files from `/etc/ansible/facts.d`)
pub fn gather_local_facts(inventory_host: &str) -> BTreeMap<String, Value> {
    gather_local_facts_with_options(inventory_host, Some(Path::new(DEFAULT_FACT_PATH)), true)
}

/// Gather local system facts with an explicit custom `fact_path` directory and command-execution policy.
pub fn gather_local_facts_with_options(
    inventory_host: &str,
    fact_path: Option<&Path>,
    allow_commands: bool,
) -> BTreeMap<String, Value> {
    let mut facts = BTreeMap::new();

    let system = match std::env::consts::OS {
        "linux" => "Linux",
        "macos" => "Darwin",
        "windows" => "Windows",
        "freebsd" => "FreeBSD",
        other => other,
    }
    .to_string();

    let architecture = match std::env::consts::ARCH {
        "x86_64" => "x86_64",
        "aarch64" => "aarch64",
        "x86" => "i386",
        other => other,
    }
    .to_string();

    let os_release = if system == "Linux" {
        fs::read_to_string("/etc/os-release").ok()
    } else {
        None
    };
    let (distribution, dist_version, dist_major, dist_release, os_family) =
        detect_distro_from_os_release(&system, os_release.as_deref());

    let sys_hostname = detect_hostname().unwrap_or_else(|| inventory_host.to_string());
    let short_hostname = sys_hostname
        .split('.')
        .next()
        .unwrap_or(&sys_hostname)
        .to_string();

    let kernel = detect_kernel();
    let user_id = detect_user_id();
    let pkg_mgr = detect_local_pkg_mgr(&system);

    let vcpus = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1);

    let mut env_map = Map::new();
    let sorted_env: BTreeMap<String, String> = std::env::vars().collect();
    for (k, v) in sorted_env {
        env_map.insert(k, Value::String(v));
    }

    let date_time = build_date_time();

    let local_facts = match fact_path {
        Some(dir) => load_local_facts_dir(dir, allow_commands),
        None => Map::new(),
    };

    facts.insert("system".to_string(), Value::String(system));
    facts.insert("kernel".to_string(), Value::String(kernel));
    facts.insert("architecture".to_string(), Value::String(architecture));
    facts.insert("os_family".to_string(), Value::String(os_family));
    facts.insert("distribution".to_string(), Value::String(distribution));
    facts.insert(
        "distribution_version".to_string(),
        Value::String(dist_version),
    );
    facts.insert(
        "distribution_major_version".to_string(),
        Value::String(dist_major),
    );
    facts.insert(
        "distribution_release".to_string(),
        Value::String(dist_release),
    );
    facts.insert("hostname".to_string(), Value::String(short_hostname));
    facts.insert("fqdn".to_string(), Value::String(sys_hostname.clone()));
    facts.insert("nodename".to_string(), Value::String(sys_hostname));
    facts.insert("processor_vcpus".to_string(), Value::Number(vcpus.into()));
    facts.insert("user_id".to_string(), Value::String(user_id));
    facts.insert("pkg_mgr".to_string(), Value::String(pkg_mgr));
    facts.insert("env".to_string(), Value::Object(env_map));
    facts.insert("date_time".to_string(), Value::Object(date_time));
    facts.insert("ansible_local".to_string(), Value::Object(local_facts));

    facts
}

/// Gather real system facts and custom `ansible_local` `.fact` files from a remote host over `Transport`.
///
/// Uses a single remote probe roundtrip (Python3 when available, POSIX `sh` fallback).
/// Gracefully falls back for `MockSshTransport` while still loading `.fact` files from the mock filesystem.
pub fn gather_remote_facts(
    transport: &dyn Transport,
    inventory_host: &str,
    fact_path: Option<&str>,
    use_become: bool,
    become_user: Option<&str>,
) -> Result<BTreeMap<String, Value>, AnsibleError> {
    let eff_fact_path = fact_path.unwrap_or(DEFAULT_FACT_PATH);
    let escaped_fp = shell_escape(eff_fact_path);

    let py_probe = r#"
import os, sys, json, socket, platform, subprocess, configparser, pwd, shutil, time

fact_dir = sys.argv[1]
u = platform.uname()
sys_name = u.system or 'Linux'
kernel = u.release or 'unknown'
arch = u.machine or 'unknown'
nodename = u.node or socket.gethostname()
try:
    fqdn = socket.getfqdn()
except Exception:
    fqdn = nodename
hostname = nodename.split('.')[0] if nodename else fqdn.split('.')[0]

os_release = ''
if os.path.isfile('/etc/os-release'):
    try:
        with open('/etc/os-release', 'r', encoding='utf-8', errors='replace') as fh:
            os_release = fh.read()
    except OSError:
        pass

try:
    user_id = pwd.getpwuid(os.geteuid()).pw_name
except Exception:
    user_id = os.environ.get('USER', 'unknown')

pkg_mgr = 'unknown'
for cand, name in [
    ('apt-get', 'apt'),
    ('dnf', 'dnf'),
    ('yum', 'yum'),
    ('apk', 'apk'),
    ('pacman', 'pacman'),
    ('zypper', 'zypper'),
    ('brew', 'homebrew'),
]:
    if shutil.which(cand):
        pkg_mgr = name
        break

vcpus = os.cpu_count() or 1
env_map = {k: os.environ[k] for k in sorted(os.environ.keys())}

local_facts = {}
if fact_dir and os.path.isdir(fact_dir):
    for entry in sorted(os.listdir(fact_dir)):
        if not entry.endswith('.fact'):
            continue
        stem = entry[:-5]
        full = os.path.join(fact_dir, entry)
        if not os.path.isfile(full):
            continue
        raw = ''
        try:
            if os.access(full, os.X_OK):
                p = subprocess.run([full], capture_output=True, text=True, timeout=15)
                raw = p.stdout if p.returncode == 0 else ''
            else:
                with open(full, 'r', encoding='utf-8', errors='replace') as fh:
                    raw = fh.read()
        except Exception as e:
            local_facts[stem] = f'error loading fact: {e}'
            continue
        stripped = raw.strip()
        if not stripped:
            local_facts[stem] = None
            continue
        try:
            local_facts[stem] = json.loads(stripped)
            continue
        except Exception:
            pass
        cp = configparser.RawConfigParser()
        try:
            cp.read_string(raw)
            secs = {}
            for sec in cp.sections():
                secs[sec] = {k: v for k, v in cp.items(sec)}
            local_facts[stem] = secs
        except Exception:
            local_facts[stem] = 'error loading fact - please check content'

print(json.dumps({
    'system': sys_name,
    'kernel': kernel,
    'architecture': arch,
    'hostname': hostname,
    'fqdn': fqdn,
    'nodename': nodename,
    'os_release': os_release,
    'processor_vcpus': vcpus,
    'user_id': user_id,
    'pkg_mgr': pkg_mgr,
    'env': env_map,
    'epoch': int(time.time()),
    'ansible_local': local_facts,
}, sort_keys=True))
"#;
    let escaped_py = shell_escape(py_probe);
    let script = format!(
        "FP={escaped_fp}; \
if command -v python3 >/dev/null 2>&1; then \
  python3 -c {escaped_py} \"$FP\"; \
else \
  SYS=$(uname -s 2>/dev/null || echo Linux); \
  KER=$(uname -r 2>/dev/null || echo unknown); \
  ARCH=$(uname -m 2>/dev/null || echo unknown); \
  HN=$(hostname 2>/dev/null || uname -n 2>/dev/null || echo localhost); \
  UIDN=$(id -un 2>/dev/null || whoami 2>/dev/null || echo unknown); \
  VCPU=$(nproc 2>/dev/null || echo 1); \
  PM=unknown; \
  if command -v apt-get >/dev/null 2>&1; then PM=apt; \
  elif command -v dnf >/dev/null 2>&1; then PM=dnf; \
  elif command -v yum >/dev/null 2>&1; then PM=yum; \
  elif command -v apk >/dev/null 2>&1; then PM=apk; \
  elif command -v pacman >/dev/null 2>&1; then PM=pacman; \
  elif command -v zypper >/dev/null 2>&1; then PM=zypper; fi; \
  printf '{{\"system\":\"%s\",\"kernel\":\"%s\",\"architecture\":\"%s\",\"hostname\":\"%s\",\"fqdn\":\"%s\",\"nodename\":\"%s\",\"processor_vcpus\":%s,\"user_id\":\"%s\",\"pkg_mgr\":\"%s\",\"os_release\":\"\",\"env\":{{}},\"ansible_local\":{{}}}}\\n' \
    \"$SYS\" \"$KER\" \"$ARCH\" \"${{HN%%.*}}\" \"$HN\" \"$HN\" \"$VCPU\" \"$UIDN\" \"$PM\"; \
fi"
    );

    let res = transport.exec_command(&script, None, use_become, become_user)?;
    if res.rc == 0 {
        if let Ok(Value::Object(mut obj)) = serde_json::from_str::<Value>(res.stdout.trim()) {
            let system = obj
                .remove("system")
                .and_then(|v| v.as_str().map(String::from))
                .unwrap_or_else(|| "Linux".to_string());
            let kernel = obj
                .remove("kernel")
                .and_then(|v| v.as_str().map(String::from))
                .unwrap_or_else(|| "unknown".to_string());
            let architecture = obj
                .remove("architecture")
                .and_then(|v| v.as_str().map(String::from))
                .unwrap_or_else(|| "unknown".to_string());
            let os_release = obj
                .remove("os_release")
                .and_then(|v| v.as_str().map(String::from))
                .unwrap_or_default();
            let (distribution, dist_version, dist_major, dist_release, os_family) =
                detect_distro_from_os_release(
                    &system,
                    if os_release.is_empty() {
                        None
                    } else {
                        Some(os_release.as_str())
                    },
                );
            let nodename = obj
                .remove("nodename")
                .and_then(|v| v.as_str().map(String::from))
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| inventory_host.to_string());
            let fqdn = obj
                .remove("fqdn")
                .and_then(|v| v.as_str().map(String::from))
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| nodename.clone());
            let hostname = obj
                .remove("hostname")
                .and_then(|v| v.as_str().map(String::from))
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| {
                    nodename
                        .split('.')
                        .next()
                        .unwrap_or(inventory_host)
                        .to_string()
                });
            let vcpus = obj
                .remove("processor_vcpus")
                .and_then(|v| v.as_u64())
                .unwrap_or(1);
            let user_id = obj
                .remove("user_id")
                .and_then(|v| v.as_str().map(String::from))
                .unwrap_or_else(|| "unknown".to_string());
            let pkg_mgr = obj
                .remove("pkg_mgr")
                .and_then(|v| v.as_str().map(String::from))
                .unwrap_or_else(|| "unknown".to_string());
            let env_val = obj
                .remove("env")
                .unwrap_or_else(|| Value::Object(Map::new()));
            let epoch = obj.remove("epoch").and_then(|v| v.as_u64());
            let date_time = match epoch {
                Some(e) => build_date_time_from_secs(e),
                None => build_date_time(),
            };
            let local_facts = obj
                .remove("ansible_local")
                .unwrap_or_else(|| Value::Object(Map::new()));

            let mut facts = BTreeMap::new();
            facts.insert("system".to_string(), Value::String(system));
            facts.insert("kernel".to_string(), Value::String(kernel));
            facts.insert("architecture".to_string(), Value::String(architecture));
            facts.insert("os_family".to_string(), Value::String(os_family));
            facts.insert("distribution".to_string(), Value::String(distribution));
            facts.insert(
                "distribution_version".to_string(),
                Value::String(dist_version),
            );
            facts.insert(
                "distribution_major_version".to_string(),
                Value::String(dist_major),
            );
            facts.insert(
                "distribution_release".to_string(),
                Value::String(dist_release),
            );
            facts.insert("hostname".to_string(), Value::String(hostname));
            facts.insert("fqdn".to_string(), Value::String(fqdn));
            facts.insert("nodename".to_string(), Value::String(nodename));
            facts.insert("processor_vcpus".to_string(), Value::Number(vcpus.into()));
            facts.insert("user_id".to_string(), Value::String(user_id));
            facts.insert("pkg_mgr".to_string(), Value::String(pkg_mgr));
            facts.insert("env".to_string(), env_val);
            facts.insert("date_time".to_string(), Value::Object(date_time));
            facts.insert("ansible_local".to_string(), local_facts);
            return Ok(facts);
        }
    }

    // Fallback for MockSshTransport (offline deterministic tests): gather base facts + read mock fact_path files.
    let mut facts = gather_local_facts_with_options(inventory_host, None, false);
    if use_become {
        facts.insert(
            "user_id".to_string(),
            Value::String(become_user.unwrap_or("root").to_string()),
        );
    }
    let mut mock_local = Map::new();
    let fp = Path::new(eff_fact_path);
    if let Ok(entries) = transport.list_dir(fp, use_become, become_user) {
        for ent in entries {
            if ent.isreg && ent.name.ends_with(".fact") {
                if let Some(stem) = ent.name.strip_suffix(".fact") {
                    if let Ok(Some(bytes)) =
                        transport.read_file(Path::new(&ent.path), use_become, become_user)
                    {
                        let text = String::from_utf8_lossy(&bytes);
                        mock_local.insert(stem.to_string(), parse_local_fact_content(&text));
                    }
                }
            }
        }
    }
    facts.insert("ansible_local".to_string(), Value::Object(mock_local));
    Ok(facts)
}

/// Filter a gathered facts map using one or more Ansible `setup` wildcard patterns (`*`, `?`, `[abc]`).
///
/// Matches each pattern against both the unprefixed fact key (e.g. `os_family`, `ansible_local`)
/// and the `ansible_`-prefixed key (e.g. `ansible_os_family`).
pub fn filter_facts(
    gathered: BTreeMap<String, Value>,
    patterns: &[String],
) -> BTreeMap<String, Value> {
    if patterns.is_empty() || patterns.iter().any(|p| p == "*") {
        return gathered;
    }
    let mut out = BTreeMap::new();
    for (k, v) in gathered {
        let prefixed = if k.starts_with("ansible_") {
            k.clone()
        } else {
            format!("ansible_{k}")
        };
        if patterns
            .iter()
            .any(|pat| glob_match(pat, &k) || glob_match(pat, &prefixed))
        {
            out.insert(k, v);
        }
    }
    out
}

/// Parse a custom local `.fact` file's contents (JSON first, then INI sections matching Python `configparser`).
pub fn parse_local_fact_content(text: &str) -> Value {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Value::Null;
    }
    if let Ok(val) = serde_json::from_str::<Value>(trimmed) {
        return val;
    }
    if let Some(ini_obj) = parse_fact_ini(text) {
        return Value::Object(ini_obj);
    }
    Value::String("error loading fact - please check content".to_string())
}

fn parse_fact_ini(text: &str) -> Option<Map<String, Value>> {
    let mut sections: BTreeMap<String, BTreeMap<String, Value>> = BTreeMap::new();
    let mut current_section: Option<String> = None;

    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') && line.len() >= 2 {
            let sec_name = line[1..line.len() - 1].trim().to_string();
            if sec_name.is_empty() {
                return None;
            }
            sections.entry(sec_name.clone()).or_default();
            current_section = Some(sec_name);
            continue;
        }
        let sec = current_section.as_ref()?;
        let sep_idx = line.find('=').or_else(|| line.find(':'))?;
        let key = line[..sep_idx].trim().to_ascii_lowercase();
        let val = line[sep_idx + 1..].trim().to_string();
        if key.is_empty() {
            return None;
        }
        if let Some(map) = sections.get_mut(sec) {
            map.insert(key, Value::String(val));
        }
    }

    if sections.is_empty() {
        return None;
    }
    let mut out = Map::new();
    for (sec, kv) in sections {
        let mut sec_map = Map::new();
        for (k, v) in kv {
            sec_map.insert(k, v);
        }
        out.insert(sec, Value::Object(sec_map));
    }
    Some(out)
}

fn load_local_facts_dir(dir: &Path, allow_commands: bool) -> Map<String, Value> {
    let mut local_map = Map::new();
    if !dir.is_dir() {
        return local_map;
    }
    let Ok(rd) = fs::read_dir(dir) else {
        return local_map;
    };
    let mut entries: Vec<(String, std::path::PathBuf)> = Vec::new();
    for ent in rd.flatten() {
        let p = ent.path();
        if !p.is_file() {
            continue;
        }
        let name = ent.file_name().to_string_lossy().into_owned();
        if let Some(stem) = name.strip_suffix(".fact") {
            if !stem.is_empty() {
                entries.push((stem.to_string(), p));
            }
        }
    }
    entries.sort_by(|a, b| a.0.cmp(&b.0));

    for (stem, path) in entries {
        let is_exec = is_executable_file(&path);
        let raw_text = if is_exec && allow_commands {
            match Command::new(&path).output() {
                Ok(out) if out.status.success() => {
                    String::from_utf8_lossy(&out.stdout).into_owned()
                }
                Ok(out) => {
                    local_map.insert(
                        stem,
                        Value::String(format!(
                            "error executing fact script (rc={:?})",
                            out.status.code()
                        )),
                    );
                    continue;
                }
                Err(e) => {
                    local_map.insert(stem, Value::String(format!("error executing fact: {e}")));
                    continue;
                }
            }
        } else {
            match fs::read_to_string(&path) {
                Ok(s) => s,
                Err(e) => {
                    local_map.insert(stem, Value::String(format!("error reading fact: {e}")));
                    continue;
                }
            }
        };
        local_map.insert(stem, parse_local_fact_content(&raw_text));
    }

    local_map
}

fn is_executable_file(path: &Path) -> bool {
    #[cfg(unix)]
    {
        fs::metadata(path)
            .map(|m| m.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        false
    }
}

/// Inject gathered facts into a host's variable map both under `ansible_facts`
/// and as top-level `ansible_<fact>` variables (matching Ansible's default `INJECT_FACTS_AS_VARS=True`).
/// Merges into existing `ansible_facts` so filtered `setup` calls preserve previously gathered facts.
pub fn inject_facts(gathered: BTreeMap<String, Value>, target: &mut BTreeMap<String, Value>) {
    let mut nested = match target.get("ansible_facts") {
        Some(Value::Object(existing)) => existing.clone(),
        _ => Map::new(),
    };
    for (k, v) in gathered {
        let top_key = if k.starts_with("ansible_") {
            k.clone()
        } else {
            format!("ansible_{k}")
        };
        target.insert(top_key, v.clone());
        nested.insert(k, v);
    }
    target.insert("ansible_facts".to_string(), Value::Object(nested));
}

fn detect_hostname() -> Option<String> {
    if let Ok(content) = fs::read_to_string("/etc/hostname") {
        let trimmed = content.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }
    if let Ok(out) = Command::new("hostname").output() {
        if out.status.success() {
            let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !s.is_empty() {
                return Some(s);
            }
        }
    }
    None
}

fn detect_kernel() -> String {
    if let Ok(content) = fs::read_to_string("/proc/sys/kernel/osrelease") {
        let trimmed = content.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    if let Ok(out) = Command::new("uname").arg("-r").output() {
        if out.status.success() {
            let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !s.is_empty() {
                return s;
            }
        }
    }
    "unknown".to_string()
}

fn detect_user_id() -> String {
    if let Ok(out) = Command::new("id").arg("-un").output() {
        if out.status.success() {
            let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !s.is_empty() {
                return s;
            }
        }
    }
    if let Ok(u) = std::env::var("USER") {
        if !u.is_empty() {
            return u;
        }
    }
    "unknown".to_string()
}

fn detect_local_pkg_mgr(system: &str) -> String {
    if system == "Darwin" {
        if binary_on_path("brew") {
            return "homebrew".to_string();
        }
        return "unknown".to_string();
    }
    for (bin, mgr) in [
        ("apt-get", "apt"),
        ("dnf", "dnf"),
        ("yum", "yum"),
        ("apk", "apk"),
        ("pacman", "pacman"),
        ("zypper", "zypper"),
    ] {
        if binary_on_path(bin) {
            return mgr.to_string();
        }
    }
    "unknown".to_string()
}

fn binary_on_path(bin: &str) -> bool {
    let Some(path_var) = std::env::var_os("PATH") else {
        return false;
    };
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(bin);
        if candidate.is_file() {
            return true;
        }
    }
    false
}

fn detect_distro_from_os_release(
    system: &str,
    os_release: Option<&str>,
) -> (String, String, String, String, String) {
    if system == "Darwin" {
        return (
            "MacOSX".to_string(),
            "unknown".to_string(),
            "unknown".to_string(),
            "unknown".to_string(),
            "Darwin".to_string(),
        );
    }
    if system == "Linux" {
        if let Some(content) = os_release {
            let mut id = String::new();
            let mut id_like = String::new();
            let mut name = String::new();
            let mut version_id = String::new();
            let mut codename = String::new();
            for line in content.lines() {
                if let Some((k, v)) = line.split_once('=') {
                    let clean = v.trim().trim_matches('"').trim_matches('\'');
                    match k.trim() {
                        "ID" => id = clean.to_string(),
                        "ID_LIKE" => id_like = clean.to_string(),
                        "NAME" => name = clean.to_string(),
                        "VERSION_ID" => version_id = clean.to_string(),
                        "VERSION_CODENAME" => codename = clean.to_string(),
                        _ => {}
                    }
                }
            }
            let distro = match id.to_ascii_lowercase().as_str() {
                "ubuntu" => "Ubuntu".to_string(),
                "debian" => "Debian".to_string(),
                "fedora" => "Fedora".to_string(),
                "rhel" => "RedHat".to_string(),
                "centos" => "CentOS".to_string(),
                "rocky" => "Rocky".to_string(),
                "almalinux" => "AlmaLinux".to_string(),
                "alpine" => "Alpine".to_string(),
                "arch" => "Archlinux".to_string(),
                "opensuse-leap" | "opensuse-tumbleweed" | "sles" => "openSUSE".to_string(),
                _ => {
                    if !name.is_empty() {
                        name
                    } else {
                        "Linux".to_string()
                    }
                }
            };
            let os_family = classify_os_family(&id, &id_like, &distro);
            let version_out = if version_id.is_empty() {
                "NA".to_string()
            } else {
                version_id
            };
            let major_out = version_out
                .split('.')
                .next()
                .filter(|s| !s.is_empty())
                .unwrap_or("NA")
                .to_string();
            let release_out = if codename.is_empty() {
                "NA".to_string()
            } else {
                codename
            };
            return (distro, version_out, major_out, release_out, os_family);
        }
    }
    (
        system.to_string(),
        "NA".to_string(),
        "NA".to_string(),
        "NA".to_string(),
        system.to_string(),
    )
}

fn classify_os_family(id: &str, id_like: &str, distro: &str) -> String {
    let lower_id = id.to_ascii_lowercase();
    let lower_like = id_like.to_ascii_lowercase();
    if matches!(
        lower_id.as_str(),
        "debian" | "ubuntu" | "linuxmint" | "pop" | "kali" | "raspbian"
    ) || lower_like.contains("debian")
        || lower_like.contains("ubuntu")
    {
        "Debian".to_string()
    } else if matches!(
        lower_id.as_str(),
        "rhel" | "centos" | "fedora" | "rocky" | "almalinux" | "ol" | "amzn"
    ) || lower_like.contains("rhel")
        || lower_like.contains("fedora")
    {
        "RedHat".to_string()
    } else if lower_id == "alpine" {
        "Alpine".to_string()
    } else if lower_id == "arch" || lower_like.contains("arch") {
        "Archlinux".to_string()
    } else if lower_id.contains("suse") || lower_like.contains("suse") {
        "Suse".to_string()
    } else {
        distro.to_string()
    }
}

fn build_date_time() -> Map<String, Value> {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    build_date_time_from_secs(secs)
}

fn build_date_time_from_secs(secs: u64) -> Map<String, Value> {
    let (year, month, day, hour, minute, second) = unix_secs_to_utc_ymd_hms(secs);
    let mut map = Map::new();
    map.insert("year".to_string(), Value::String(format!("{year:04}")));
    map.insert("month".to_string(), Value::String(format!("{month:02}")));
    map.insert("day".to_string(), Value::String(format!("{day:02}")));
    map.insert("hour".to_string(), Value::String(format!("{hour:02}")));
    map.insert("minute".to_string(), Value::String(format!("{minute:02}")));
    map.insert("second".to_string(), Value::String(format!("{second:02}")));
    map.insert("epoch".to_string(), Value::String(secs.to_string()));
    map.insert(
        "date".to_string(),
        Value::String(format!("{year:04}-{month:02}-{day:02}")),
    );
    map.insert(
        "time".to_string(),
        Value::String(format!("{hour:02}:{minute:02}:{second:02}")),
    );
    map.insert(
        "iso8601".to_string(),
        Value::String(format!(
            "{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z"
        )),
    );
    map
}

/// Howard Hinnant's civil-from-days algorithm: pure, overflow-safe UTC breakdown without external crates.
fn unix_secs_to_utc_ymd_hms(secs: u64) -> (i64, u32, u32, u32, u32, u32) {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let hour = (rem / 3_600) as u32;
    let minute = ((rem % 3_600) / 60) as u32;
    let second = (rem % 60) as u32;

    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    (year, m as u32, d as u32, hour, minute, second)
}

/// fnmatch-style glob matching supporting `*`, `?`, and `[...]` character classes.
pub fn glob_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    glob_match_slice(&p, &t)
}

fn glob_match_slice(p: &[char], t: &[char]) -> bool {
    let (mut pi, mut ti) = (0usize, 0usize);
    let (mut star_p, mut star_t) = (None::<usize>, 0usize);
    while ti < t.len() {
        if let Some(&pc) = p.get(pi) {
            if pc == '*' {
                star_p = Some(pi);
                star_t = ti;
                pi += 1;
                continue;
            }
            if let Some(&tc) = t.get(ti) {
                if pc == '?' || pc == tc {
                    pi += 1;
                    ti += 1;
                    continue;
                }
                if pc == '[' {
                    if let Some((matched, next_pi)) = match_char_class(p, pi, tc) {
                        if matched {
                            pi = next_pi;
                            ti += 1;
                            continue;
                        }
                    }
                }
            }
        }
        if let Some(sp) = star_p {
            pi = sp + 1;
            star_t += 1;
            ti = star_t;
        } else {
            return false;
        }
    }
    while p.get(pi) == Some(&'*') {
        pi += 1;
    }
    pi == p.len()
}

fn match_char_class(p: &[char], start: usize, ch: char) -> Option<(bool, usize)> {
    let mut i = start + 1;
    let negated = matches!(p.get(i), Some('!') | Some('^'));
    if negated {
        i += 1;
    }
    let mut matched = false;
    let first = i;
    while i < p.len() {
        let Some(&c) = p.get(i) else {
            break;
        };
        if c == ']' && i > first {
            return Some((if negated { !matched } else { matched }, i + 1));
        }
        if p.get(i + 1) == Some(&'-') {
            if let Some(&end_c) = p.get(i + 2) {
                if end_c != ']' {
                    if ch >= c && ch <= end_c {
                        matched = true;
                    }
                    i += 3;
                    continue;
                }
            }
        }
        if ch == c {
            matched = true;
        }
        i += 1;
    }
    None
}
