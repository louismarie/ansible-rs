use crate::error::AnsibleError;
use crate::modules::sha256_hex;
use crate::value::split_tokens;
use base64::engine::general_purpose::STANDARD as BASE64_STD;
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

static SSH_CONTROL_DIR_COUNTER: AtomicU64 = AtomicU64::new(1);

fn default_true() -> bool {
    true
}

fn short_control_hash(host: &str, port: u16, user: Option<&str>) -> String {
    let raw = format!("{}@{}:{}", user.unwrap_or(""), host, port);
    let hex = sha256_hex(raw.as_bytes());
    hex.chars().take(12).collect()
}

fn create_private_dir(dir: &Path) -> Result<(), AnsibleError> {
    if !dir.exists() {
        fs::create_dir_all(dir).map_err(|e| AnsibleError::io(dir.display().to_string(), e))?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o700));
    }
    Ok(())
}

/// Result of executing a command over a transport (local, SSH, or mock).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CommandResult {
    pub rc: i32,
    pub stdout: String,
    pub stderr: String,
}

/// Metadata returned by `Transport::stat_path`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct RemoteStat {
    pub exists: bool,
    pub isdir: bool,
    pub isreg: bool,
    pub islnk: bool,
    pub size: u64,
    pub mode: Option<String>,
    pub link_target: Option<String>,
    pub checksum: Option<String>,
}

/// A single directory entry returned by `Transport::list_dir`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RemoteDirEntry {
    pub path: String,
    pub name: String,
    pub isdir: bool,
    pub isreg: bool,
    pub islnk: bool,
    pub size: u64,
    pub mtime: f64,
    pub mode: String,
}

/// Abstract host transport supporting command execution, atomic file transfer, and POSIX file ops.
pub trait Transport: Send + Sync {
    fn exec_command(
        &self,
        cmd: &str,
        chdir: Option<&Path>,
        use_become: bool,
        become_user: Option<&str>,
    ) -> Result<CommandResult, AnsibleError>;

    /// Execute a command directly from an argv vector without shell pipe/redirection expansion.
    fn exec_argv(
        &self,
        argv: &[String],
        chdir: Option<&Path>,
        use_become: bool,
        become_user: Option<&str>,
    ) -> Result<CommandResult, AnsibleError> {
        let Some(first) = argv.first() else {
            return Err(AnsibleError::Ssh("empty argv command".to_string()));
        };
        for a in argv {
            validate_no_nul(a, "argv")?;
        }
        let escaped: Vec<String> = argv.iter().map(|a| shell_escape(a)).collect();
        let cmd = if first.starts_with('-') {
            format!("exec env -- {}", escaped.join(" "))
        } else {
            format!("exec {}", escaped.join(" "))
        };
        self.exec_command(&cmd, chdir, use_become, become_user)
    }

    fn write_file(
        &self,
        remote_path: &Path,
        content: &[u8],
        mode: Option<u32>,
        use_become: bool,
        become_user: Option<&str>,
    ) -> Result<(), AnsibleError>;

    fn read_file(
        &self,
        remote_path: &Path,
        use_become: bool,
        become_user: Option<&str>,
    ) -> Result<Option<Vec<u8>>, AnsibleError>;

    /// Stat a path on the target host (existence, type, size, octal mode, symlink target, optional sha256).
    fn stat_path(
        &self,
        remote_path: &Path,
        get_checksum: bool,
        use_become: bool,
        become_user: Option<&str>,
    ) -> Result<RemoteStat, AnsibleError> {
        let path_str = remote_path.display().to_string();
        validate_no_nul(&path_str, "stat_path")?;
        let escaped = shell_escape(&path_str);
        let want_sum = if get_checksum { "1" } else { "0" };
        // Prefer Python3 when available (100% portable across BusyBox/GNU/BSD); fall back to POSIX sh.
        let py_stat = "\
import os, sys, stat, hashlib
p = sys.argv[1]
cs = sys.argv[2] == '1'
try:
    st = os.lstat(p)
except OSError:
    print('exists=0')
    sys.exit(0)
isdir = stat.S_ISDIR(st.st_mode)
isreg = stat.S_ISREG(st.st_mode)
islnk = stat.S_ISLNK(st.st_mode)
print('exists=1')
print(f'isdir={int(isdir)}')
print(f'isreg={int(isreg)}')
print(f'islnk={int(islnk)}')
print(f'size={st.st_size}')
print(f'mode={stat.S_IMODE(st.st_mode):04o}')
if islnk:
    print(f'link_target={os.readlink(p)}')
if isreg and cs:
    h = hashlib.sha256()
    with open(p, 'rb') as f:
        for b in iter(lambda: f.read(65536), b''):
            h.update(b)
    print(f'checksum={h.hexdigest()}')
";
        let escaped_py = shell_escape(py_stat);
        let script = format!(
            "P={escaped}; CS={want_sum}; \
if command -v python3 >/dev/null 2>&1; then \
  python3 -c {escaped_py} \"$P\" \"$CS\"; \
else \
  if [ ! -e \"$P\" ] && [ ! -L \"$P\" ]; then echo exists=0; exit 0; fi; \
  echo exists=1; \
  if [ -L \"$P\" ]; then echo islnk=1; echo isdir=0; echo isreg=0; printf 'link_target=%s\\n' \"$(readlink -- \"$P\")\"; \
  elif [ -d \"$P\" ]; then echo islnk=0; echo isdir=1; echo isreg=0; \
  elif [ -f \"$P\" ]; then echo islnk=0; echo isdir=0; echo isreg=1; \
    echo \"size=$(wc -c < \"$P\" | tr -d ' ')\"; \
    if [ \"$CS\" = \"1\" ]; then echo \"checksum=$(sha256sum < \"$P\" | awk '{{print $1}}')\"; fi; \
  else echo islnk=0; echo isdir=0; echo isreg=0; fi; \
  M=$(stat -c '%a' -- \"$P\" 2>/dev/null || echo 644); \
  printf 'mode=%04d\\n' \"$M\"; \
fi"
        );
        let res = self.exec_command(&script, None, use_become, become_user)?;
        if res.rc != 0 {
            return Err(AnsibleError::Ssh(format!(
                "remote stat on '{}' failed (rc={}): {}",
                remote_path.display(),
                res.rc,
                res.stderr.trim()
            )));
        }
        Ok(parse_remote_stat_output(&res.stdout))
    }

    fn path_exists(
        &self,
        remote_path: &Path,
        use_become: bool,
        become_user: Option<&str>,
    ) -> Result<bool, AnsibleError> {
        let path_str = remote_path.display().to_string();
        validate_no_nul(&path_str, "path_exists")?;
        let escaped = shell_escape(&path_str);
        let cmd = format!("if [ -e {escaped} ] || [ -L {escaped} ]; then exit 0; else exit 1; fi");
        let res = self.exec_command(&cmd, None, use_become, become_user)?;
        Ok(res.rc == 0)
    }

    fn set_mode(
        &self,
        remote_path: &Path,
        mode: u32,
        use_become: bool,
        become_user: Option<&str>,
    ) -> Result<(), AnsibleError> {
        let path_str = remote_path.display().to_string();
        validate_no_nul(&path_str, "set_mode")?;
        let escaped = shell_escape(&path_str);
        let cmd = format!("chmod {:04o} -- {escaped}", mode & 0o7777);
        let res = self.exec_command(&cmd, None, use_become, become_user)?;
        if res.rc != 0 {
            return Err(AnsibleError::Ssh(format!(
                "remote chmod on '{}' failed (rc={}): {}",
                remote_path.display(),
                res.rc,
                res.stderr.trim()
            )));
        }
        Ok(())
    }

    fn mkdir_all(
        &self,
        remote_path: &Path,
        mode: Option<u32>,
        use_become: bool,
        become_user: Option<&str>,
    ) -> Result<(), AnsibleError> {
        let path_str = remote_path.display().to_string();
        validate_no_nul(&path_str, "mkdir_all")?;
        let escaped = shell_escape(&path_str);
        let cmd = match mode {
            Some(m) => {
                // Apply `mode` to every newly created intermediate directory (matching Ansible `file`).
                let py_mkdir = "\
import os, sys
p = sys.argv[1]
m = int(sys.argv[2], 8)
to_mk = []
cur = p
while cur and cur != '/' and not os.path.exists(cur):
    to_mk.append(cur)
    nxt = os.path.dirname(cur)
    if nxt == cur:
        break
    cur = nxt
os.makedirs(p, exist_ok=True)
for d in reversed(to_mk):
    os.chmod(d, m)
";
                let escaped_py = shell_escape(py_mkdir);
                format!(
                    "if command -v python3 >/dev/null 2>&1; then \
python3 -c {escaped_py} {escaped} {:04o}; \
else mkdir -p -- {escaped} && chmod {:04o} -- {escaped}; fi",
                    m & 0o7777,
                    m & 0o7777
                )
            }
            None => format!("mkdir -p -- {escaped}"),
        };
        let res = self.exec_command(&cmd, None, use_become, become_user)?;
        if res.rc != 0 {
            return Err(AnsibleError::Ssh(format!(
                "remote mkdir '{}' failed (rc={}): {}",
                remote_path.display(),
                res.rc,
                res.stderr.trim()
            )));
        }
        Ok(())
    }

    fn remove_path(
        &self,
        remote_path: &Path,
        use_become: bool,
        become_user: Option<&str>,
    ) -> Result<(), AnsibleError> {
        let path_str = remote_path.display().to_string();
        validate_no_nul(&path_str, "remove_path")?;
        let escaped = shell_escape(&path_str);
        let cmd = format!("rm -rf -- {escaped}");
        let res = self.exec_command(&cmd, None, use_become, become_user)?;
        if res.rc != 0 {
            return Err(AnsibleError::Ssh(format!(
                "remote rm '{}' failed (rc={}): {}",
                remote_path.display(),
                res.rc,
                res.stderr.trim()
            )));
        }
        Ok(())
    }

    fn symlink(
        &self,
        src: &Path,
        dst: &Path,
        use_become: bool,
        become_user: Option<&str>,
    ) -> Result<(), AnsibleError> {
        let src_str = src.display().to_string();
        let dst_str = dst.display().to_string();
        validate_no_nul(&src_str, "symlink src")?;
        validate_no_nul(&dst_str, "symlink dst")?;
        let escaped_src = shell_escape(&src_str);
        let escaped_dst = shell_escape(&dst_str);
        let parent_cmd = dst
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map(|p| format!("mkdir -p -- {} && ", shell_escape(&p.display().to_string())))
            .unwrap_or_default();
        let cmd = format!("{parent_cmd}ln -sfn -- {escaped_src} {escaped_dst}");
        let res = self.exec_command(&cmd, None, use_become, become_user)?;
        if res.rc != 0 {
            return Err(AnsibleError::Ssh(format!(
                "remote symlink '{}' -> '{}' failed (rc={}): {}",
                dst.display(),
                src.display(),
                res.rc,
                res.stderr.trim()
            )));
        }
        Ok(())
    }

    fn touch(
        &self,
        remote_path: &Path,
        mode: Option<u32>,
        use_become: bool,
        become_user: Option<&str>,
    ) -> Result<(), AnsibleError> {
        let path_str = remote_path.display().to_string();
        validate_no_nul(&path_str, "touch")?;
        let escaped = shell_escape(&path_str);
        let parent_cmd = remote_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map(|p| format!("mkdir -p -- {} && ", shell_escape(&p.display().to_string())))
            .unwrap_or_default();
        let chmod_cmd = mode
            .map(|m| format!(" && chmod {:04o} -- {escaped}", m & 0o7777))
            .unwrap_or_default();
        let cmd = format!("{parent_cmd}touch -- {escaped}{chmod_cmd}");
        let res = self.exec_command(&cmd, None, use_become, become_user)?;
        if res.rc != 0 {
            return Err(AnsibleError::Ssh(format!(
                "remote touch '{}' failed (rc={}): {}",
                remote_path.display(),
                res.rc,
                res.stderr.trim()
            )));
        }
        Ok(())
    }

    /// List immediate children of `remote_dir` with stat metadata (sorted by name).
    fn list_dir(
        &self,
        remote_dir: &Path,
        use_become: bool,
        become_user: Option<&str>,
    ) -> Result<Vec<RemoteDirEntry>, AnsibleError> {
        let dir_str = remote_dir.display().to_string();
        validate_no_nul(&dir_str, "list_dir")?;
        let escaped = shell_escape(&dir_str);
        let py_list = "\
import os, sys, stat, json
d = sys.argv[1]
if not os.path.isdir(d):
    sys.stderr.write('not a directory: ' + d + '\\n')
    sys.exit(2)
out = []
for name in sorted(os.listdir(d)):
    full = os.path.join(d, name)
    try:
        st = os.lstat(full)
    except OSError:
        continue
    out.append({
        'path': full,
        'name': name,
        'isdir': stat.S_ISDIR(st.st_mode),
        'isreg': stat.S_ISREG(st.st_mode),
        'islnk': stat.S_ISLNK(st.st_mode),
        'size': st.st_size,
        'mtime': float(st.st_mtime),
        'mode': f'{stat.S_IMODE(st.st_mode):04o}',
    })
print(json.dumps(out))
";
        let escaped_py = shell_escape(py_list);
        let script = format!(
            "D={escaped}; \
if command -v python3 >/dev/null 2>&1; then \
  python3 -c {escaped_py} \"$D\"; \
else \
  [ -d \"$D\" ] || {{ echo \"not a directory: $D\" >&2; exit 2; }}; \
  printf '['; first=1; \
  for f in \"$D\"/* \"$D\"/.*; do \
    [ -e \"$f\" ] || [ -L \"$f\" ] || continue; \
    b=$(basename -- \"$f\"); \
    [ \"$b\" = \".\" ] || [ \"$b\" = \"..\" ] && continue; \
    isdir=false; isreg=false; islnk=false; sz=0; \
    if [ -L \"$f\" ]; then islnk=true; \
    elif [ -d \"$f\" ]; then isdir=true; \
    elif [ -f \"$f\" ]; then isreg=true; sz=$(wc -c < \"$f\" | tr -d ' '); fi; \
    [ \"$first\" = \"1\" ] && first=0 || printf ','; \
    esc_p=$(printf '%s' \"$f\" | sed 's/\\\\/\\\\\\\\/g; s/\"/\\\\\"/g'); \
    esc_b=$(printf '%s' \"$b\" | sed 's/\\\\/\\\\\\\\/g; s/\"/\\\\\"/g'); \
    printf '{{\"path\":\"%s\",\"name\":\"%s\",\"isdir\":%s,\"isreg\":%s,\"islnk\":%s,\"size\":%s,\"mtime\":0.0,\"mode\":\"0644\"}}' \"$esc_p\" \"$esc_b\" \"$isdir\" \"$isreg\" \"$islnk\" \"$sz\"; \
  done; \
  printf ']\\n'; \
fi"
        );
        let res = self.exec_command(&script, None, use_become, become_user)?;
        if res.rc != 0 {
            return Err(AnsibleError::Ssh(format!(
                "remote list_dir on '{}' failed (rc={}): {}",
                remote_dir.display(),
                res.rc,
                res.stderr.trim()
            )));
        }
        let mut entries: Vec<RemoteDirEntry> =
            serde_json::from_str(res.stdout.trim()).map_err(|e| {
                AnsibleError::Ssh(format!(
                    "failed to parse remote list_dir JSON for '{}': {e}",
                    remote_dir.display()
                ))
            })?;
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(entries)
    }
}

fn parse_remote_stat_output(stdout: &str) -> RemoteStat {
    let mut st = RemoteStat::default();
    for line in stdout.lines() {
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        match k.trim() {
            "exists" => st.exists = v.trim() == "1",
            "isdir" => st.isdir = v.trim() == "1",
            "isreg" => st.isreg = v.trim() == "1",
            "islnk" => st.islnk = v.trim() == "1",
            "size" => st.size = v.trim().parse().unwrap_or(0),
            "mode" => st.mode = Some(v.trim().to_string()),
            "link_target" => st.link_target = Some(v.to_string()),
            "checksum" => st.checksum = Some(v.trim().to_string()),
            _ => {}
        }
    }
    st
}

/// Local execution transport (uses local filesystem and `sh -c`).
#[derive(Debug, Default, Clone)]
pub struct LocalTransport;

impl Transport for LocalTransport {
    fn exec_command(
        &self,
        cmd: &str,
        chdir: Option<&Path>,
        use_become: bool,
        become_user: Option<&str>,
    ) -> Result<CommandResult, AnsibleError> {
        let mut command = if use_become {
            let mut c = Command::new("sudo");
            c.arg("-n");
            if let Some(user) = become_user {
                c.arg("-u").arg(user);
            }
            c.arg("--").arg("sh").arg("-c").arg(cmd);
            c
        } else {
            let mut c = Command::new("sh");
            c.arg("-c").arg(cmd);
            c
        };
        if let Some(dir) = chdir {
            command.current_dir(dir);
        }
        let out = command
            .output()
            .map_err(|e| AnsibleError::Ssh(format!("local command failed: {e}")))?;
        Ok(CommandResult {
            rc: out.status.code().unwrap_or(-1),
            stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        })
    }

    fn write_file(
        &self,
        remote_path: &Path,
        content: &[u8],
        mode: Option<u32>,
        _use_become: bool,
        _become_user: Option<&str>,
    ) -> Result<(), AnsibleError> {
        if let Some(parent) = remote_path.parent() {
            if !parent.exists() {
                fs::create_dir_all(parent)
                    .map_err(|e| AnsibleError::io(parent.display().to_string(), e))?;
            }
        }
        fs::write(remote_path, content)
            .map_err(|e| AnsibleError::io(remote_path.display().to_string(), e))?;
        #[cfg(unix)]
        if let Some(m) = mode {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(remote_path, fs::Permissions::from_mode(m))
                .map_err(|e| AnsibleError::io(remote_path.display().to_string(), e))?;
        }
        Ok(())
    }

    fn read_file(
        &self,
        remote_path: &Path,
        _use_become: bool,
        _become_user: Option<&str>,
    ) -> Result<Option<Vec<u8>>, AnsibleError> {
        if !remote_path.exists() {
            return Ok(None);
        }
        let bytes = fs::read(remote_path)
            .map_err(|e| AnsibleError::io(remote_path.display().to_string(), e))?;
        Ok(Some(bytes))
    }
}

/// Configuration for OpenSSH ControlMaster multiplexed execution.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SshConfig {
    pub host: String,
    pub port: u16,
    pub user: Option<String>,
    pub private_key: Option<PathBuf>,
    pub control_path: PathBuf,
    #[serde(default = "default_true")]
    pub control_master: bool,
    pub control_persist_secs: u64,
    pub connect_timeout_secs: u64,
    pub strict_host_key_checking: String,
    pub extra_args: Vec<String>,
    #[serde(default)]
    pub retries: usize,
    #[serde(default)]
    pub pipelining: bool,
}

impl SshConfig {
    /// Build an `SshConfig` from Ansible host variables (`ansible_host`, `ansible_port`,
    /// `ansible_user`, `ansible_ssh_private_key_file`, `ansible_ssh_common_args`,
    /// `ansible_ssh_extra_args`).
    pub fn from_host_vars(
        inventory_hostname: &str,
        vars: &BTreeMap<String, Value>,
        control_dir: &Path,
    ) -> Self {
        let host = vars
            .get("ansible_host")
            .or_else(|| vars.get("ansible_ssh_host"))
            .and_then(|v| v.as_str())
            .unwrap_or(inventory_hostname)
            .to_string();
        let port = vars
            .get("ansible_port")
            .or_else(|| vars.get("ansible_ssh_port"))
            .and_then(|v| {
                v.as_u64()
                    .and_then(|n| u16::try_from(n).ok())
                    .or_else(|| v.as_str().and_then(|s| s.parse::<u16>().ok()))
            })
            .unwrap_or(22);
        let user = vars
            .get("ansible_user")
            .or_else(|| vars.get("ansible_ssh_user"))
            .and_then(|v| v.as_str())
            .map(String::from);
        let private_key = vars
            .get("ansible_ssh_private_key_file")
            .or_else(|| vars.get("ansible_private_key_file"))
            .and_then(|v| v.as_str())
            .map(PathBuf::from);
        let mut extra_args: Vec<String> = Vec::new();
        for key in ["ansible_ssh_common_args", "ansible_ssh_extra_args"] {
            if let Some(s) = vars.get(key).and_then(|v| v.as_str()) {
                for tok in split_tokens(s) {
                    let unquoted = if tok.len() >= 2
                        && ((tok.starts_with('\'') && tok.ends_with('\''))
                            || (tok.starts_with('"') && tok.ends_with('"')))
                    {
                        tok[1..tok.len() - 1].to_string()
                    } else {
                        tok
                    };
                    if !unquoted.is_empty() {
                        extra_args.push(unquoted);
                    }
                }
            }
        }

        let explicit_disable = extra_args.iter().any(|a| {
            let lower = a.to_ascii_lowercase();
            lower == "controlmaster=no" || lower == "controlpath=none"
        });
        let sock_name = format!("cm-{}", short_control_hash(&host, port, user.as_deref()));

        Self {
            host,
            port,
            user,
            private_key,
            control_path: control_dir.join(sock_name),
            control_master: !explicit_disable,
            control_persist_secs: 60,
            connect_timeout_secs: 10,
            strict_host_key_checking: "accept-new".to_string(),
            extra_args,
            retries: 0,
            pipelining: false,
        }
    }

    /// Apply `[defaults]` / `[ssh_connection]` overrides from `ansible.cfg` / env onto this `SshConfig`.
    pub fn apply_ssh_defaults(
        &mut self,
        timeout_secs: u64,
        host_key_checking: bool,
        pipelining: bool,
        ssh_args: Option<&str>,
        control_path: Option<&str>,
        retries: usize,
    ) {
        self.connect_timeout_secs = timeout_secs;
        self.pipelining = pipelining;
        self.retries = retries;
        if !host_key_checking {
            self.strict_host_key_checking = "no".to_string();
            if !self
                .extra_args
                .iter()
                .any(|a| a.contains("UserKnownHostsFile"))
            {
                self.extra_args.push("-o".to_string());
                self.extra_args
                    .push("UserKnownHostsFile=/dev/null".to_string());
            }
        }
        if let Some(raw_args) = ssh_args {
            let mut prefix_args = Vec::new();
            for tok in split_tokens(raw_args) {
                let unquoted = if tok.len() >= 2
                    && ((tok.starts_with('\'') && tok.ends_with('\''))
                        || (tok.starts_with('"') && tok.ends_with('"')))
                {
                    tok[1..tok.len() - 1].to_string()
                } else {
                    tok
                };
                if !unquoted.is_empty() {
                    prefix_args.push(unquoted);
                }
            }
            if !prefix_args.is_empty() {
                prefix_args.extend(std::mem::take(&mut self.extra_args));
                self.extra_args = prefix_args;
                let explicit_disable = self.extra_args.iter().any(|a| {
                    let lower = a.to_ascii_lowercase();
                    lower == "controlmaster=no" || lower == "controlpath=none"
                });
                if explicit_disable {
                    self.control_master = false;
                }
            }
        }
        if let Some(cp) = control_path {
            let trimmed = cp.trim();
            if trimmed.eq_ignore_ascii_case("none") {
                self.control_master = false;
            } else if !trimmed.is_empty() {
                let parent_dir = self
                    .control_path
                    .parent()
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|| "/tmp".to_string());
                let expanded = trimmed
                    .replace("%(directory)s", &parent_dir)
                    .replace("%%", "%");
                self.control_path = PathBuf::from(expanded);
            }
        }
    }

    /// Return a copy of this configuration with ControlMaster multiplexing explicitly enabled or disabled.
    pub fn with_control_master(mut self, enabled: bool) -> Self {
        self.control_master = enabled;
        self
    }

    /// Format the `[user@]host` target string for OpenSSH invocations.
    pub fn target(&self) -> String {
        match &self.user {
            Some(u) => format!("{u}@{}", self.host),
            None => self.host.clone(),
        }
    }

    /// Whether ControlMaster socket multiplexing is active for this configuration.
    pub fn multiplexing_enabled(&self) -> bool {
        self.control_master
            && self.control_persist_secs > 0
            && !self.control_path.as_os_str().is_empty()
    }

    /// Build deterministic OpenSSH CLI arguments for ControlMaster multiplexed execution.
    /// Places `extra_args` before default `-o` options because OpenSSH uses the first matching value.
    pub fn build_ssh_args(&self, remote_cmd: &str) -> Vec<String> {
        let mut args = Vec::new();
        for extra in &self.extra_args {
            args.push(extra.clone());
        }
        args.extend([
            "-o".to_string(),
            "BatchMode=yes".to_string(),
            "-o".to_string(),
            format!("ConnectTimeout={}", self.connect_timeout_secs),
            "-o".to_string(),
            format!("StrictHostKeyChecking={}", self.strict_host_key_checking),
        ]);
        if self.multiplexing_enabled() {
            args.extend([
                "-o".to_string(),
                "ControlMaster=auto".to_string(),
                "-o".to_string(),
                format!("ControlPersist={}s", self.control_persist_secs),
                "-o".to_string(),
                format!("ControlPath={}", self.control_path.display()),
            ]);
        } else {
            args.extend([
                "-o".to_string(),
                "ControlMaster=no".to_string(),
                "-o".to_string(),
                "ControlPersist=no".to_string(),
                "-o".to_string(),
                "ControlPath=none".to_string(),
            ]);
        }
        args.extend(["-p".to_string(), self.port.to_string()]);
        if let Some(key) = &self.private_key {
            args.push("-i".to_string());
            args.push(key.display().to_string());
        }
        args.push("--".to_string());
        args.push(self.target());
        args.push(remote_cmd.to_string());
        args
    }

    /// Build OpenSSH control-socket management arguments (`-O check`, `-O exit`, etc.).
    pub fn build_control_args(&self, control_cmd: &str) -> Vec<String> {
        vec![
            "-O".to_string(),
            control_cmd.to_string(),
            "-o".to_string(),
            format!("ControlPath={}", self.control_path.display()),
            "-p".to_string(),
            self.port.to_string(),
            "--".to_string(),
            self.target(),
        ]
    }

    /// Build SFTP batch arguments using the same ControlMaster socket.
    pub fn build_sftp_args(&self) -> Vec<String> {
        let mut args = Vec::new();
        for extra in &self.extra_args {
            args.push(extra.clone());
        }
        args.extend(["-o".to_string(), "BatchMode=yes".to_string()]);
        if self.multiplexing_enabled() {
            args.extend([
                "-o".to_string(),
                format!("ControlPath={}", self.control_path.display()),
            ]);
        }
        args.extend(["-P".to_string(), self.port.to_string()]);
        if let Some(key) = &self.private_key {
            args.push("-i".to_string());
            args.push(key.display().to_string());
        }
        args.push("--".to_string());
        args.push(self.target());
        args
    }
}

/// Shared RAII guard owning an OpenSSH ControlMaster socket's lifecycle and telemetry.
/// When the last `SshTransport` clone drops, cleanly executes `ssh -O exit` and removes
/// any auto-created temporary control directory.
#[derive(Debug)]
struct ControlMasterGuard {
    config: SshConfig,
    ssh_binary: String,
    owned_control_dir: Option<PathBuf>,
    dir_ready: AtomicBool,
    master_active: AtomicBool,
    commands_executed: AtomicU64,
    mux_reuses: AtomicU64,
}

impl ControlMasterGuard {
    fn ensure_control_dir(&self) -> Result<(), AnsibleError> {
        if !self.config.multiplexing_enabled() {
            return Ok(());
        }
        if !self.dir_ready.load(Ordering::Acquire) {
            if let Some(parent) = self.config.control_path.parent() {
                if !parent.as_os_str().is_empty() {
                    create_private_dir(parent)?;
                }
            }
            self.dir_ready.store(true, Ordering::Release);
        }
        Ok(())
    }

    fn close_master_once(&self) {
        if !self.config.multiplexing_enabled() {
            return;
        }
        let was_active = self.master_active.swap(false, Ordering::SeqCst);
        let socket_exists = self.config.control_path.exists();
        if was_active || socket_exists {
            let args = self.config.build_control_args("exit");
            let _ = Command::new(&self.ssh_binary)
                .args(&args)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
            if self.config.control_path.exists() {
                let _ = fs::remove_file(&self.config.control_path);
            }
        }
    }
}

impl Drop for ControlMasterGuard {
    fn drop(&mut self) {
        self.close_master_once();
        if let Some(ref dir) = self.owned_control_dir {
            let _ = fs::remove_dir_all(dir);
        }
    }
}

/// Real OpenSSH ControlMaster multiplexed transport with RAII `Drop` teardown,
/// `become`/`sudo` escalation, and atomic stdin-piped base64 file transfer.
#[derive(Debug, Clone)]
pub struct SshTransport {
    pub config: SshConfig,
    pub ssh_binary: String,
    master: Arc<ControlMasterGuard>,
}

impl SshTransport {
    /// Create a new `SshTransport` managing its ControlMaster socket automatically with RAII `Drop`.
    pub fn new(config: SshConfig) -> Self {
        let ssh_binary = "ssh".to_string();
        let master = Arc::new(ControlMasterGuard {
            config: config.clone(),
            ssh_binary: ssh_binary.clone(),
            owned_control_dir: None,
            dir_ready: AtomicBool::new(false),
            master_active: AtomicBool::new(false),
            commands_executed: AtomicU64::new(0),
            mux_reuses: AtomicU64::new(0),
        });
        Self {
            config,
            ssh_binary,
            master,
        }
    }

    /// Create a standalone `SshTransport` with an automatically allocated private ControlMaster
    /// directory that is cleanly torn down (`ssh -O exit` + directory removal) on `Drop`.
    pub fn for_host(inventory_hostname: &str, vars: &BTreeMap<String, Value>) -> Self {
        let seq = SSH_CONTROL_DIR_COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("ars-cm-{}-{seq}", std::process::id()));
        let config = SshConfig::from_host_vars(inventory_hostname, vars, &dir);
        let ssh_binary = "ssh".to_string();
        let master = Arc::new(ControlMasterGuard {
            config: config.clone(),
            ssh_binary: ssh_binary.clone(),
            owned_control_dir: Some(dir),
            dir_ready: AtomicBool::new(false),
            master_active: AtomicBool::new(false),
            commands_executed: AtomicU64::new(0),
            mux_reuses: AtomicU64::new(0),
        });
        Self {
            config,
            ssh_binary,
            master,
        }
    }

    /// Return a new `SshTransport` using a custom SSH binary path (useful for tests).
    pub fn with_ssh_binary(self, ssh_binary: impl Into<String>) -> Self {
        let bin = ssh_binary.into();
        let owned = self.master.owned_control_dir.clone();
        let master = Arc::new(ControlMasterGuard {
            config: self.config.clone(),
            ssh_binary: bin.clone(),
            owned_control_dir: owned,
            dir_ready: AtomicBool::new(false),
            master_active: AtomicBool::new(false),
            commands_executed: AtomicU64::new(0),
            mux_reuses: AtomicU64::new(0),
        });
        Self {
            config: self.config,
            ssh_binary: bin,
            master,
        }
    }

    /// Check whether the persistent ControlMaster socket for this host is currently alive (`ssh -O check`).
    pub fn is_master_running(&self) -> bool {
        if !self.config.multiplexing_enabled() || !self.config.control_path.exists() {
            return false;
        }
        let args = self.config.build_control_args("check");
        Command::new(&self.ssh_binary)
            .args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    }

    /// Total SSH commands executed through this transport (and its clones).
    pub fn commands_executed(&self) -> u64 {
        self.master.commands_executed.load(Ordering::Relaxed)
    }

    /// Total SSH commands that reused an existing live ControlMaster socket.
    pub fn mux_reuses(&self) -> u64 {
        self.master.mux_reuses.load(Ordering::Relaxed)
    }

    /// Wrap a shell command with optional `chdir` and `sudo -n` privilege escalation.
    pub fn wrap_remote_command(
        cmd: &str,
        chdir: Option<&Path>,
        use_become: bool,
        become_user: Option<&str>,
    ) -> String {
        let inner = match chdir {
            Some(dir) => format!(
                "cd -- {} && {}",
                shell_escape(&dir.display().to_string()),
                cmd
            ),
            None => cmd.to_string(),
        };
        if use_become {
            let user_flag = match become_user {
                Some(u) if !u.is_empty() => format!("-u {} ", shell_escape(u)),
                _ => String::new(),
            };
            format!("sudo -n {user_flag}sh -c {}", shell_escape(&inner))
        } else {
            format!("sh -c {}", shell_escape(&inner))
        }
    }

    /// Build an atomic inline base64 file write command suitable for remote SSH execution.
    /// Applies explicit `mode` on the temp file BEFORE `mv -f --` (avoiding TOCTOU permission leaks),
    /// or preserves existing file mode when `mode` is `None`.
    pub fn build_base64_write_command(
        remote_path: &Path,
        content: &[u8],
        mode: Option<u32>,
    ) -> String {
        let b64 = BASE64_STD.encode(content);
        let raw_path = remote_path.display().to_string();
        let tmp_path = format!("{raw_path}.ansible_rs_tmp");
        let escaped_path = shell_escape(&raw_path);
        let escaped_tmp = shell_escape(&tmp_path);
        let parent_cmd = remote_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map(|p| format!("mkdir -p -- {} && ", shell_escape(&p.display().to_string())))
            .unwrap_or_default();
        let mode_cmd = match mode {
            Some(m) => format!("chmod {:04o} -- {escaped_tmp}", m & 0o7777),
            None => format!(
                "(if [ -e {escaped_path} ] && [ ! -L {escaped_path} ]; then _m=$(stat -c '%a' -- {escaped_path} 2>/dev/null); if [ -n \"$_m\" ]; then chmod \"$_m\" -- {escaped_tmp}; else chmod 0644 -- {escaped_tmp}; fi; else chmod 0644 -- {escaped_tmp}; fi)"
            ),
        };
        format!(
            "{parent_cmd}(umask 077; printf '%s' '{}' | base64 -d > {escaped_tmp}) && {mode_cmd} && mv -f -- {escaped_tmp} {escaped_path}",
            b64
        )
    }

    /// Build an atomic stdin-piped base64 write command (handles arbitrarily large payloads without ARG_MAX limits).
    /// Applies explicit `mode` (or preserves existing file mode) on the temp file BEFORE atomic rename.
    pub fn build_stdin_write_command(remote_path: &Path, mode: Option<u32>) -> String {
        let raw_path = remote_path.display().to_string();
        let tmp_path = format!("{raw_path}.ansible_rs_tmp");
        let escaped_path = shell_escape(&raw_path);
        let escaped_tmp = shell_escape(&tmp_path);
        let parent_cmd = remote_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map(|p| format!("mkdir -p -- {} && ", shell_escape(&p.display().to_string())))
            .unwrap_or_default();
        let mode_cmd = match mode {
            Some(m) => format!("chmod {:04o} -- {escaped_tmp}", m & 0o7777),
            None => format!(
                "(if [ -e {escaped_path} ] && [ ! -L {escaped_path} ]; then _m=$(stat -c '%a' -- {escaped_path} 2>/dev/null); if [ -n \"$_m\" ]; then chmod \"$_m\" -- {escaped_tmp}; else chmod 0644 -- {escaped_tmp}; fi; else chmod 0644 -- {escaped_tmp}; fi)"
            ),
        };
        format!(
            "{parent_cmd}(umask 077; base64 -d > {escaped_tmp}) && {mode_cmd} && mv -f -- {escaped_tmp} {escaped_path}"
        )
    }

    /// Execute a command over SSH while streaming `stdin_bytes` to remote stdin.
    pub fn exec_command_with_stdin(
        &self,
        cmd: &str,
        stdin_bytes: &[u8],
        chdir: Option<&Path>,
        use_become: bool,
        become_user: Option<&str>,
    ) -> Result<CommandResult, AnsibleError> {
        self.master.ensure_control_dir()?;
        let had_socket = self.config.multiplexing_enabled() && self.config.control_path.exists();
        let wrapped = Self::wrap_remote_command(cmd, chdir, use_become, become_user);
        let args = self.config.build_ssh_args(&wrapped);
        let mut child = Command::new(&self.ssh_binary)
            .args(&args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| {
                AnsibleError::Ssh(format!(
                    "failed to spawn '{}' for host '{}': {e}",
                    self.ssh_binary, self.config.host
                ))
            })?;
        if self.config.multiplexing_enabled() {
            self.master.master_active.store(true, Ordering::SeqCst);
        }
        if let Some(mut stdin) = child.stdin.take() {
            stdin.write_all(stdin_bytes).map_err(|e| {
                AnsibleError::Ssh(format!(
                    "failed writing stdin to '{}' for host '{}': {e}",
                    self.ssh_binary, self.config.host
                ))
            })?;
        }
        let out = child.wait_with_output().map_err(|e| {
            AnsibleError::Ssh(format!(
                "failed waiting for '{}' on host '{}': {e}",
                self.ssh_binary, self.config.host
            ))
        })?;
        self.master
            .commands_executed
            .fetch_add(1, Ordering::Relaxed);
        if had_socket {
            self.master.mux_reuses.fetch_add(1, Ordering::Relaxed);
        }
        Ok(CommandResult {
            rc: out.status.code().unwrap_or(-1),
            stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        })
    }

    /// Close an active ControlMaster socket cleanly (idempotent, best-effort).
    pub fn close_master(&self) {
        self.master.close_master_once();
    }
}

type SshPoolKey = (String, u16, Option<String>, Option<PathBuf>, bool);

#[derive(Debug, Clone)]
pub struct SshPoolDefaults {
    pub timeout_secs: u64,
    pub host_key_checking: bool,
    pub pipelining: bool,
    pub ssh_args: Option<String>,
    pub control_path: Option<String>,
    pub retries: usize,
}

impl Default for SshPoolDefaults {
    fn default() -> Self {
        Self {
            timeout_secs: 10,
            host_key_checking: true,
            pipelining: false,
            ssh_args: None,
            control_path: None,
            retries: 0,
        }
    }
}

/// Per-run SSH ControlMaster connection pool that reuses a single persistent ControlMaster
/// socket per target host across all tasks, handlers, and facts, and guarantees clean
/// RAII `ssh -O exit` teardown + socket directory cleanup on `Drop`.
#[derive(Debug)]
pub struct SshControlPool {
    control_dir: PathBuf,
    created: AtomicBool,
    defaults: SshPoolDefaults,
    transports: Mutex<BTreeMap<SshPoolKey, SshTransport>>,
}

impl Default for SshControlPool {
    fn default() -> Self {
        Self::new()
    }
}

impl SshControlPool {
    pub fn new() -> Self {
        Self::with_defaults(SshPoolDefaults::default())
    }

    pub fn with_defaults(defaults: SshPoolDefaults) -> Self {
        let seq = SSH_CONTROL_DIR_COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("ars-{}-{seq}", std::process::id()));
        Self {
            control_dir: dir,
            created: AtomicBool::new(false),
            defaults,
            transports: Mutex::new(BTreeMap::new()),
        }
    }

    /// Obtain (or reuse) a ControlMaster-backed `SshTransport` for `host`.
    pub fn transport_for_host(
        &self,
        host: &str,
        vars: &BTreeMap<String, Value>,
    ) -> Result<SshTransport, AnsibleError> {
        if !self.created.swap(true, Ordering::SeqCst) {
            create_private_dir(&self.control_dir)?;
        }
        let mut cfg = SshConfig::from_host_vars(host, vars, &self.control_dir);
        cfg.apply_ssh_defaults(
            self.defaults.timeout_secs,
            self.defaults.host_key_checking,
            self.defaults.pipelining,
            self.defaults.ssh_args.as_deref(),
            self.defaults.control_path.as_deref(),
            self.defaults.retries,
        );
        let key = (
            cfg.host.clone(),
            cfg.port,
            cfg.user.clone(),
            cfg.private_key.clone(),
            cfg.control_master,
        );
        if let Ok(mut map) = self.transports.lock() {
            let transport = map.entry(key).or_insert_with(|| SshTransport::new(cfg));
            return Ok(transport.clone());
        }
        Ok(SshTransport::new(cfg))
    }

    /// Number of distinct target hosts managed by this pool.
    pub fn active_host_count(&self) -> usize {
        self.transports.lock().map(|m| m.len()).unwrap_or(0)
    }

    /// Total SSH commands executed across all pooled hosts.
    pub fn total_commands(&self) -> u64 {
        self.transports
            .lock()
            .map(|m| m.values().map(SshTransport::commands_executed).sum())
            .unwrap_or(0)
    }

    /// Total SSH commands that reused an existing ControlMaster socket across all pooled hosts.
    pub fn total_mux_reuses(&self) -> u64 {
        self.transports
            .lock()
            .map(|m| m.values().map(SshTransport::mux_reuses).sum())
            .unwrap_or(0)
    }
}

impl Drop for SshControlPool {
    fn drop(&mut self) {
        if let Ok(mut map) = self.transports.lock() {
            for transport in map.values() {
                transport.close_master();
            }
            map.clear();
        }
        if self.created.load(Ordering::SeqCst) {
            let _ = fs::remove_dir_all(&self.control_dir);
        }
    }
}

impl Transport for SshTransport {
    fn exec_command(
        &self,
        cmd: &str,
        chdir: Option<&Path>,
        use_become: bool,
        become_user: Option<&str>,
    ) -> Result<CommandResult, AnsibleError> {
        self.master.ensure_control_dir()?;
        let wrapped = Self::wrap_remote_command(cmd, chdir, use_become, become_user);
        let args = self.config.build_ssh_args(&wrapped);
        let max_attempts = self.config.retries.saturating_add(1);
        let mut last_result = CommandResult {
            rc: -1,
            stdout: String::new(),
            stderr: String::new(),
        };
        for attempt in 0..max_attempts {
            let had_socket =
                self.config.multiplexing_enabled() && self.config.control_path.exists();
            let out = Command::new(&self.ssh_binary)
                .args(&args)
                .stdin(Stdio::null())
                .output()
                .map_err(|e| {
                    AnsibleError::Ssh(format!(
                        "failed to spawn '{}' for host '{}': {e}",
                        self.ssh_binary, self.config.host
                    ))
                })?;
            if self.config.multiplexing_enabled() {
                self.master.master_active.store(true, Ordering::SeqCst);
            }
            self.master
                .commands_executed
                .fetch_add(1, Ordering::Relaxed);
            if had_socket {
                self.master.mux_reuses.fetch_add(1, Ordering::Relaxed);
            }
            let rc = out.status.code().unwrap_or(-1);
            last_result = CommandResult {
                rc,
                stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
                stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
            };
            if rc != 255 || attempt + 1 >= max_attempts {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
        Ok(last_result)
    }

    fn write_file(
        &self,
        remote_path: &Path,
        content: &[u8],
        mode: Option<u32>,
        use_become: bool,
        become_user: Option<&str>,
    ) -> Result<(), AnsibleError> {
        validate_no_nul(&remote_path.display().to_string(), "write_file")?;
        let b64 = BASE64_STD.encode(content);
        let script = Self::build_stdin_write_command(remote_path, mode);
        let res =
            self.exec_command_with_stdin(&script, b64.as_bytes(), None, use_become, become_user)?;
        if res.rc != 0 {
            return Err(AnsibleError::Ssh(format!(
                "remote write to '{}' failed (rc={}): {}",
                remote_path.display(),
                res.rc,
                res.stderr.trim()
            )));
        }
        Ok(())
    }

    fn read_file(
        &self,
        remote_path: &Path,
        use_become: bool,
        become_user: Option<&str>,
    ) -> Result<Option<Vec<u8>>, AnsibleError> {
        let path_str = remote_path.display().to_string();
        validate_no_nul(&path_str, "read_file")?;
        let escaped = shell_escape(&path_str);
        let cmd = format!("if [ -f {escaped} ]; then base64 < {escaped}; else exit 44; fi");
        let res = self.exec_command(&cmd, None, use_become, become_user)?;
        if res.rc == 44 {
            return Ok(None);
        }
        if res.rc != 0 {
            return Err(AnsibleError::Ssh(format!(
                "remote read from '{}' failed (rc={}): {}",
                remote_path.display(),
                res.rc,
                res.stderr.trim()
            )));
        }
        let compact: String = res.stdout.chars().filter(|c| !c.is_whitespace()).collect();
        let bytes = BASE64_STD
            .decode(compact.as_bytes())
            .map_err(|e| AnsibleError::Ssh(format!("invalid base64 from remote host: {e}")))?;
        Ok(Some(bytes))
    }
}

/// Reject embedded NUL bytes before handing paths or arguments to POSIX shell / exec.
fn validate_no_nul(s: &str, context: &str) -> Result<(), AnsibleError> {
    if s.contains('\0') {
        return Err(AnsibleError::Ssh(format!(
            "invalid NUL byte in SSH {context}"
        )));
    }
    Ok(())
}

/// POSIX single-quote shell escaping (safe against arbitrary special characters).
pub fn shell_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('\'');
    for ch in s.chars() {
        if ch == '\'' {
            out.push_str("'\\''");
        } else {
            out.push(ch);
        }
    }
    out.push('\'');
    out
}

/// In-memory mock SSH transport for deterministic unit & offline parity testing without a live SSH daemon.
#[derive(Debug, Default)]
pub struct MockSshTransport {
    pub files: std::sync::Mutex<BTreeMap<PathBuf, Vec<u8>>>,
    pub dirs: std::sync::Mutex<BTreeSet<PathBuf>>,
    pub symlinks: std::sync::Mutex<BTreeMap<PathBuf, PathBuf>>,
    pub modes: std::sync::Mutex<BTreeMap<PathBuf, u32>>,
    pub crontabs: std::sync::Mutex<BTreeMap<String, String>>,
    pub recorded_commands: std::sync::Mutex<Vec<String>>,
}

impl MockSshTransport {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn recorded(&self) -> Vec<String> {
        self.recorded_commands
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    pub fn file_contents(&self) -> BTreeMap<PathBuf, Vec<u8>> {
        self.files.lock().map(|g| g.clone()).unwrap_or_default()
    }

    pub fn file_modes(&self) -> BTreeMap<PathBuf, u32> {
        self.modes.lock().map(|g| g.clone()).unwrap_or_default()
    }

    fn record(&self, cmd: String) {
        if let Ok(mut log) = self.recorded_commands.lock() {
            log.push(cmd);
        }
    }

    fn record_ancestors(&self, path: &Path) {
        if let Ok(mut dirs) = self.dirs.lock() {
            let mut cur = path.parent();
            while let Some(p) = cur {
                if p.as_os_str().is_empty() || p == Path::new("/") {
                    break;
                }
                dirs.insert(p.to_path_buf());
                cur = p.parent();
            }
        }
    }
}

impl Transport for MockSshTransport {
    fn exec_command(
        &self,
        cmd: &str,
        chdir: Option<&Path>,
        use_become: bool,
        become_user: Option<&str>,
    ) -> Result<CommandResult, AnsibleError> {
        let wrapped = SshTransport::wrap_remote_command(cmd, chdir, use_become, become_user);
        self.record(wrapped);
        // Simulate simple `echo <text> > <path>` and `echo <text>` deterministically for mock SSH tests.
        let trimmed = cmd.trim();
        let stdout = if trimmed.contains("crontab ") {
            // Simulate `crontab -l` and `printf '%s' '<b64>' | base64 -d | (... crontab ...)` in-memory.
            let target_user = trimmed
                .split("-u ")
                .nth(1)
                .and_then(|s| s.split_whitespace().next())
                .map(|s| s.trim_matches('\'').trim_matches('"').to_string())
                .unwrap_or_else(|| "deploy".to_string());
            if trimmed.contains("base64 -d") {
                if let Some(after_fmt) = trimmed.strip_prefix("printf '%s' '") {
                    if let Some((b64, _)) = after_fmt.split_once('\'') {
                        if let Ok(raw) = BASE64_STD.decode(b64) {
                            let text = String::from_utf8_lossy(&raw).into_owned();
                            if let Ok(mut tabs) = self.crontabs.lock() {
                                tabs.insert(target_user, text);
                            }
                        }
                    }
                }
                String::new()
            } else {
                self.crontabs
                    .lock()
                    .ok()
                    .and_then(|tabs| tabs.get(&target_user).cloned())
                    .unwrap_or_default()
            }
        } else if let Some((lhs, rhs)) = trimmed.split_once('>') {
            let dest = rhs.trim().trim_matches('\'').trim_matches('"');
            let body = if lhs.trim() == "whoami" {
                let u = if use_become {
                    become_user.unwrap_or("root")
                } else {
                    "deploy"
                };
                format!("{u}\n")
            } else {
                lhs.trim()
                    .strip_prefix("echo ")
                    .map(|s| format!("{}\n", s.trim().trim_matches('\'').trim_matches('"')))
                    .unwrap_or_default()
            };
            if !dest.is_empty() {
                let p = PathBuf::from(dest);
                self.record_ancestors(&p);
                if let Ok(mut files) = self.files.lock() {
                    files.insert(p.clone(), body.into_bytes());
                }
                if let Ok(mut modes) = self.modes.lock() {
                    modes.entry(p).or_insert(0o644);
                }
            }
            String::new()
        } else if trimmed == "uname -s" {
            "Linux\n".to_string()
        } else if trimmed == "whoami" {
            let u = if use_become {
                become_user.unwrap_or("root")
            } else {
                "deploy"
            };
            format!("{u}\n")
        } else if let Some(rest) = trimmed.strip_prefix("tar -C ") {
            // Simulate `tar -C '<dest>' -xf '<src>'` against MockSshTransport's in-memory file map.
            if let Some((dest_raw, src_raw)) = rest.split_once(" -xf ") {
                let dest = dest_raw.trim().trim_matches('\'').trim_matches('"');
                let src = src_raw.trim().trim_matches('\'').trim_matches('"');
                let archive_bytes = self
                    .files
                    .lock()
                    .ok()
                    .and_then(|f| f.get(&PathBuf::from(src)).cloned());
                if let Some(bytes) = archive_bytes {
                    let stage_base = std::env::temp_dir().join(format!(
                        "ars-mock-tar-{}-{}",
                        std::process::id(),
                        dest.len()
                    ));
                    let _ = fs::create_dir_all(&stage_base);
                    let arch_file = stage_base.join("archive.tar.gz");
                    let extract_dir = stage_base.join("out");
                    let _ = fs::create_dir_all(&extract_dir);
                    if fs::write(&arch_file, &bytes).is_ok() {
                        let _ = Command::new("tar")
                            .arg("-xf")
                            .arg(&arch_file)
                            .arg("-C")
                            .arg(&extract_dir)
                            .output();
                        let mut stack = vec![extract_dir.clone()];
                        while let Some(dir) = stack.pop() {
                            if let Ok(rd) = fs::read_dir(&dir) {
                                for ent in rd.flatten() {
                                    let ep = ent.path();
                                    if ep.is_dir() {
                                        stack.push(ep);
                                    } else if ep.is_file() {
                                        if let (Ok(rel), Ok(data)) =
                                            (ep.strip_prefix(&extract_dir), fs::read(&ep))
                                        {
                                            let virt = PathBuf::from(dest).join(rel);
                                            self.record_ancestors(&virt);
                                            if let Ok(mut files) = self.files.lock() {
                                                files.insert(virt.clone(), data);
                                            }
                                            if let Ok(mut modes) = self.modes.lock() {
                                                modes.entry(virt).or_insert(0o644);
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    let _ = fs::remove_dir_all(&stage_base);
                }
            }
            String::new()
        } else if let Some(rest) = trimmed.strip_prefix("echo ") {
            format!("{}\n", rest.trim_matches('\'').trim_matches('"'))
        } else {
            format!("mock-ssh: {cmd}\n")
        };
        Ok(CommandResult {
            rc: 0,
            stdout,
            stderr: String::new(),
        })
    }

    fn exec_argv(
        &self,
        argv: &[String],
        chdir: Option<&Path>,
        use_become: bool,
        become_user: Option<&str>,
    ) -> Result<CommandResult, AnsibleError> {
        let Some(first) = argv.first() else {
            return Err(AnsibleError::Ssh("empty argv command".to_string()));
        };
        for a in argv {
            validate_no_nul(a, "argv")?;
        }
        let escaped: Vec<String> = argv.iter().map(|a| shell_escape(a)).collect();
        let cmd = if first.starts_with('-') {
            format!("exec env -- {}", escaped.join(" "))
        } else {
            format!("exec {}", escaped.join(" "))
        };
        let wrapped = SshTransport::wrap_remote_command(&cmd, chdir, use_become, become_user);
        self.record(wrapped);
        let stdout = if argv.first().map(String::as_str) == Some("echo") {
            format!("{}\n", argv.get(1..).unwrap_or(&[]).join(" "))
        } else if argv.first().map(String::as_str) == Some("whoami") {
            let u = if use_become {
                become_user.unwrap_or("root")
            } else {
                "deploy"
            };
            format!("{u}\n")
        } else {
            format!("mock-ssh-argv: {}\n", argv.join(" "))
        };
        Ok(CommandResult {
            rc: 0,
            stdout,
            stderr: String::new(),
        })
    }

    fn write_file(
        &self,
        remote_path: &Path,
        content: &[u8],
        mode: Option<u32>,
        use_become: bool,
        become_user: Option<&str>,
    ) -> Result<(), AnsibleError> {
        let cmd = SshTransport::build_base64_write_command(remote_path, content, mode);
        let wrapped = SshTransport::wrap_remote_command(&cmd, None, use_become, become_user);
        self.record(wrapped);
        self.record_ancestors(remote_path);
        if let Ok(mut symlinks) = self.symlinks.lock() {
            symlinks.remove(remote_path);
        }
        if let Ok(mut files) = self.files.lock() {
            files.insert(remote_path.to_path_buf(), content.to_vec());
        }
        if let Ok(mut modes) = self.modes.lock() {
            if let Some(m) = mode {
                modes.insert(remote_path.to_path_buf(), m & 0o7777);
            } else {
                modes.entry(remote_path.to_path_buf()).or_insert(0o644);
            }
        }
        Ok(())
    }

    fn read_file(
        &self,
        remote_path: &Path,
        _use_become: bool,
        _become_user: Option<&str>,
    ) -> Result<Option<Vec<u8>>, AnsibleError> {
        let res = self
            .files
            .lock()
            .map(|files| files.get(remote_path).cloned())
            .unwrap_or(None);
        Ok(res)
    }

    fn stat_path(
        &self,
        remote_path: &Path,
        get_checksum: bool,
        _use_become: bool,
        _become_user: Option<&str>,
    ) -> Result<RemoteStat, AnsibleError> {
        let mode_val = self
            .modes
            .lock()
            .ok()
            .and_then(|m| m.get(remote_path).copied());
        if let Ok(symlinks) = self.symlinks.lock() {
            if let Some(target) = symlinks.get(remote_path) {
                return Ok(RemoteStat {
                    exists: true,
                    isdir: false,
                    isreg: false,
                    islnk: true,
                    size: target.display().to_string().len() as u64,
                    mode: Some(format!("{:04o}", mode_val.unwrap_or(0o777))),
                    link_target: Some(target.display().to_string()),
                    checksum: None,
                });
            }
        }
        if let Ok(files) = self.files.lock() {
            if let Some(bytes) = files.get(remote_path) {
                return Ok(RemoteStat {
                    exists: true,
                    isdir: false,
                    isreg: true,
                    islnk: false,
                    size: bytes.len() as u64,
                    mode: Some(format!("{:04o}", mode_val.unwrap_or(0o644))),
                    link_target: None,
                    checksum: if get_checksum {
                        Some(sha256_hex(bytes))
                    } else {
                        None
                    },
                });
            }
        }
        if let Ok(dirs) = self.dirs.lock() {
            if dirs.contains(remote_path) {
                return Ok(RemoteStat {
                    exists: true,
                    isdir: true,
                    isreg: false,
                    islnk: false,
                    size: 0,
                    mode: Some(format!("{:04o}", mode_val.unwrap_or(0o755))),
                    link_target: None,
                    checksum: None,
                });
            }
        }
        Ok(RemoteStat::default())
    }

    fn path_exists(
        &self,
        remote_path: &Path,
        use_become: bool,
        become_user: Option<&str>,
    ) -> Result<bool, AnsibleError> {
        Ok(self
            .stat_path(remote_path, false, use_become, become_user)?
            .exists)
    }

    fn set_mode(
        &self,
        remote_path: &Path,
        mode: u32,
        use_become: bool,
        become_user: Option<&str>,
    ) -> Result<(), AnsibleError> {
        let cmd = format!(
            "chmod {:04o} -- {}",
            mode & 0o7777,
            shell_escape(&remote_path.display().to_string())
        );
        self.record(SshTransport::wrap_remote_command(
            &cmd,
            None,
            use_become,
            become_user,
        ));
        if let Ok(mut modes) = self.modes.lock() {
            modes.insert(remote_path.to_path_buf(), mode & 0o7777);
        }
        Ok(())
    }

    fn mkdir_all(
        &self,
        remote_path: &Path,
        mode: Option<u32>,
        use_become: bool,
        become_user: Option<&str>,
    ) -> Result<(), AnsibleError> {
        let cmd = format!(
            "mkdir -p -- {}",
            shell_escape(&remote_path.display().to_string())
        );
        self.record(SshTransport::wrap_remote_command(
            &cmd,
            None,
            use_become,
            become_user,
        ));
        let mut to_create = Vec::new();
        {
            let dirs_guard = self.dirs.lock();
            if let Ok(dirs) = dirs_guard {
                let mut cur = Some(remote_path);
                while let Some(p) = cur {
                    if p.as_os_str().is_empty() || p == Path::new("/") {
                        break;
                    }
                    if !dirs.contains(p) {
                        to_create.push(p.to_path_buf());
                    }
                    cur = p.parent();
                }
            }
        }
        if let Ok(mut dirs) = self.dirs.lock() {
            for d in &to_create {
                dirs.insert(d.clone());
            }
        }
        if let Ok(mut modes) = self.modes.lock() {
            let m = mode.unwrap_or(0o755) & 0o7777;
            for d in &to_create {
                modes.insert(d.clone(), m);
            }
        }
        Ok(())
    }

    fn remove_path(
        &self,
        remote_path: &Path,
        use_become: bool,
        become_user: Option<&str>,
    ) -> Result<(), AnsibleError> {
        let cmd = format!(
            "rm -rf -- {}",
            shell_escape(&remote_path.display().to_string())
        );
        self.record(SshTransport::wrap_remote_command(
            &cmd,
            None,
            use_become,
            become_user,
        ));
        if let Ok(mut files) = self.files.lock() {
            files.retain(|k, _| k != remote_path && !k.starts_with(remote_path));
        }
        if let Ok(mut dirs) = self.dirs.lock() {
            dirs.retain(|k| k != remote_path && !k.starts_with(remote_path));
        }
        if let Ok(mut symlinks) = self.symlinks.lock() {
            symlinks.retain(|k, _| k != remote_path && !k.starts_with(remote_path));
        }
        if let Ok(mut modes) = self.modes.lock() {
            modes.retain(|k, _| k != remote_path && !k.starts_with(remote_path));
        }
        Ok(())
    }

    fn symlink(
        &self,
        src: &Path,
        dst: &Path,
        use_become: bool,
        become_user: Option<&str>,
    ) -> Result<(), AnsibleError> {
        let cmd = format!(
            "ln -sfn -- {} {}",
            shell_escape(&src.display().to_string()),
            shell_escape(&dst.display().to_string())
        );
        self.record(SshTransport::wrap_remote_command(
            &cmd,
            None,
            use_become,
            become_user,
        ));
        self.record_ancestors(dst);
        if let Ok(mut files) = self.files.lock() {
            files.remove(dst);
        }
        if let Ok(mut symlinks) = self.symlinks.lock() {
            symlinks.insert(dst.to_path_buf(), src.to_path_buf());
        }
        Ok(())
    }

    fn touch(
        &self,
        remote_path: &Path,
        mode: Option<u32>,
        use_become: bool,
        become_user: Option<&str>,
    ) -> Result<(), AnsibleError> {
        let cmd = format!(
            "touch -- {}",
            shell_escape(&remote_path.display().to_string())
        );
        self.record(SshTransport::wrap_remote_command(
            &cmd,
            None,
            use_become,
            become_user,
        ));
        self.record_ancestors(remote_path);
        if let Ok(mut files) = self.files.lock() {
            files.entry(remote_path.to_path_buf()).or_default();
        }
        if let Some(m) = mode {
            if let Ok(mut modes) = self.modes.lock() {
                modes.insert(remote_path.to_path_buf(), m & 0o7777);
            }
        }
        Ok(())
    }

    fn list_dir(
        &self,
        remote_dir: &Path,
        use_become: bool,
        become_user: Option<&str>,
    ) -> Result<Vec<RemoteDirEntry>, AnsibleError> {
        let cmd = format!(
            "list_dir -- {}",
            shell_escape(&remote_dir.display().to_string())
        );
        self.record(SshTransport::wrap_remote_command(
            &cmd,
            None,
            use_become,
            become_user,
        ));
        let mut by_name: BTreeMap<String, RemoteDirEntry> = BTreeMap::new();
        let modes_map = self.modes.lock().map(|g| g.clone()).unwrap_or_default();

        if let Ok(dirs) = self.dirs.lock() {
            for d in dirs.iter() {
                if d.parent() == Some(remote_dir) {
                    if let Some(name) = d.file_name().and_then(|s| s.to_str()) {
                        let m = modes_map.get(d).copied().unwrap_or(0o755);
                        by_name.insert(
                            name.to_string(),
                            RemoteDirEntry {
                                path: d.display().to_string(),
                                name: name.to_string(),
                                isdir: true,
                                isreg: false,
                                islnk: false,
                                size: 0,
                                mtime: 0.0,
                                mode: format!("{m:04o}"),
                            },
                        );
                    }
                }
            }
        }
        if let Ok(files) = self.files.lock() {
            for (f, data) in files.iter() {
                if f.parent() == Some(remote_dir) {
                    if let Some(name) = f.file_name().and_then(|s| s.to_str()) {
                        let m = modes_map.get(f).copied().unwrap_or(0o644);
                        by_name.insert(
                            name.to_string(),
                            RemoteDirEntry {
                                path: f.display().to_string(),
                                name: name.to_string(),
                                isdir: false,
                                isreg: true,
                                islnk: false,
                                size: data.len() as u64,
                                mtime: 0.0,
                                mode: format!("{m:04o}"),
                            },
                        );
                    }
                }
            }
        }
        if let Ok(symlinks) = self.symlinks.lock() {
            for l in symlinks.keys() {
                if l.parent() == Some(remote_dir) {
                    if let Some(name) = l.file_name().and_then(|s| s.to_str()) {
                        by_name.insert(
                            name.to_string(),
                            RemoteDirEntry {
                                path: l.display().to_string(),
                                name: name.to_string(),
                                isdir: false,
                                isreg: false,
                                islnk: true,
                                size: 0,
                                mtime: 0.0,
                                mode: "0777".to_string(),
                            },
                        );
                    }
                }
            }
        }
        Ok(by_name.into_values().collect())
    }
}
