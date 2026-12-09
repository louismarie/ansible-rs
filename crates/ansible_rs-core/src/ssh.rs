use crate::error::AnsibleError;
use base64::engine::general_purpose::STANDARD as BASE64_STD;
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Result of executing a command over a transport (local, SSH, or mock).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CommandResult {
    pub rc: i32,
    pub stdout: String,
    pub stderr: String,
}

/// Abstract host transport supporting command execution and atomic file transfer.
pub trait Transport: Send + Sync {
    fn exec_command(
        &self,
        cmd: &str,
        chdir: Option<&Path>,
        use_become: bool,
        become_user: Option<&str>,
    ) -> Result<CommandResult, AnsibleError>;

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
            c.arg("sh").arg("-c").arg(cmd);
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
    pub control_persist_secs: u64,
    pub connect_timeout_secs: u64,
    pub strict_host_key_checking: String,
    pub extra_args: Vec<String>,
}

impl SshConfig {
    /// Build an `SshConfig` from Ansible host variables (`ansible_host`, `ansible_port`,
    /// `ansible_user`, `ansible_ssh_private_key_file`, `ansible_ssh_common_args`).
    pub fn from_host_vars(
        inventory_hostname: &str,
        vars: &BTreeMap<String, Value>,
        control_dir: &Path,
    ) -> Self {
        let host = vars
            .get("ansible_host")
            .and_then(|v| v.as_str())
            .unwrap_or(inventory_hostname)
            .to_string();
        let port = vars
            .get("ansible_port")
            .and_then(|v| {
                v.as_u64()
                    .and_then(|n| u16::try_from(n).ok())
                    .or_else(|| v.as_str().and_then(|s| s.parse::<u16>().ok()))
            })
            .unwrap_or(22);
        let user = vars
            .get("ansible_user")
            .and_then(|v| v.as_str())
            .map(String::from);
        let private_key = vars
            .get("ansible_ssh_private_key_file")
            .and_then(|v| v.as_str())
            .map(PathBuf::from);
        let extra_args = vars
            .get("ansible_ssh_common_args")
            .and_then(|v| v.as_str())
            .map(|s| s.split_whitespace().map(String::from).collect())
            .unwrap_or_default();

        Self {
            host,
            port,
            user,
            private_key,
            control_path: control_dir.join("ansible-rs-cp-%C"),
            control_persist_secs: 60,
            connect_timeout_secs: 10,
            strict_host_key_checking: "accept-new".to_string(),
            extra_args,
        }
    }

    /// Build deterministic OpenSSH CLI arguments for ControlMaster multiplexed execution.
    pub fn build_ssh_args(&self, remote_cmd: &str) -> Vec<String> {
        let mut args = vec![
            "-o".to_string(),
            "BatchMode=yes".to_string(),
            "-o".to_string(),
            format!("ConnectTimeout={}", self.connect_timeout_secs),
            "-o".to_string(),
            format!("StrictHostKeyChecking={}", self.strict_host_key_checking),
            "-o".to_string(),
            "ControlMaster=auto".to_string(),
            "-o".to_string(),
            format!("ControlPersist={}s", self.control_persist_secs),
            "-o".to_string(),
            format!("ControlPath={}", self.control_path.display()),
            "-p".to_string(),
            self.port.to_string(),
        ];
        if let Some(key) = &self.private_key {
            args.push("-i".to_string());
            args.push(key.display().to_string());
        }
        for extra in &self.extra_args {
            args.push(extra.clone());
        }
        let target = match &self.user {
            Some(u) => format!("{u}@{}", self.host),
            None => self.host.clone(),
        };
        args.push(target);
        args.push(remote_cmd.to_string());
        args
    }

    /// Build SFTP batch arguments using the same ControlMaster socket.
    pub fn build_sftp_args(&self) -> Vec<String> {
        let mut args = vec![
            "-o".to_string(),
            "BatchMode=yes".to_string(),
            "-o".to_string(),
            format!("ControlPath={}", self.control_path.display()),
            "-P".to_string(),
            self.port.to_string(),
        ];
        if let Some(key) = &self.private_key {
            args.push("-i".to_string());
            args.push(key.display().to_string());
        }
        let target = match &self.user {
            Some(u) => format!("{u}@{}", self.host),
            None => self.host.clone(),
        };
        args.push(target);
        args
    }
}

/// Real OpenSSH ControlMaster multiplexed transport with `become`/`sudo` and atomic base64 transfer.
#[derive(Debug, Clone)]
pub struct SshTransport {
    pub config: SshConfig,
    pub ssh_binary: String,
}

impl SshTransport {
    pub fn new(config: SshConfig) -> Self {
        Self {
            config,
            ssh_binary: "ssh".to_string(),
        }
    }

    /// Wrap a shell command with optional `chdir` and `sudo -n` privilege escalation.
    pub fn wrap_remote_command(
        cmd: &str,
        chdir: Option<&Path>,
        use_become: bool,
        become_user: Option<&str>,
    ) -> String {
        let inner = match chdir {
            Some(dir) => format!("cd {} && {}", shell_escape(&dir.display().to_string()), cmd),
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

    /// Build an atomic base64 file write command suitable for remote SSH execution.
    pub fn build_base64_write_command(
        remote_path: &Path,
        content: &[u8],
        mode: Option<u32>,
    ) -> String {
        let b64 = BASE64_STD.encode(content);
        let escaped_path = shell_escape(&remote_path.display().to_string());
        let parent_cmd = remote_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map(|p| format!("mkdir -p {} && ", shell_escape(&p.display().to_string())))
            .unwrap_or_default();
        let chmod_cmd = mode
            .map(|m| format!(" && chmod {:04o} {escaped_path}", m & 0o7777))
            .unwrap_or_default();
        format!(
            "{parent_cmd}printf '%s' '{}' | base64 -d > {escaped_path}.ansible_rs_tmp && mv -f {escaped_path}.ansible_rs_tmp {escaped_path}{chmod_cmd}",
            b64
        )
    }

    /// Close an active ControlMaster socket cleanly (best-effort).
    pub fn close_master(&self) {
        let target = match &self.config.user {
            Some(u) => format!("{u}@{}", self.config.host),
            None => self.config.host.clone(),
        };
        let _ = Command::new(&self.ssh_binary)
            .args([
                "-O",
                "exit",
                "-o",
                &format!("ControlPath={}", self.config.control_path.display()),
                &target,
            ])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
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
        let wrapped = Self::wrap_remote_command(cmd, chdir, use_become, become_user);
        let args = self.config.build_ssh_args(&wrapped);
        let out = Command::new(&self.ssh_binary)
            .args(&args)
            .output()
            .map_err(|e| {
                AnsibleError::Ssh(format!(
                    "failed to spawn '{}' for host '{}': {e}",
                    self.ssh_binary, self.config.host
                ))
            })?;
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
        use_become: bool,
        become_user: Option<&str>,
    ) -> Result<(), AnsibleError> {
        let script = Self::build_base64_write_command(remote_path, content, mode);
        let res = self.exec_command(&script, None, use_become, become_user)?;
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
        let escaped = shell_escape(&remote_path.display().to_string());
        let cmd = format!("if [ -f {escaped} ]; then base64 {escaped}; else exit 44; fi");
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

/// In-memory mock SSH transport for deterministic unit testing without a live SSH daemon.
#[derive(Debug, Default)]
pub struct MockSshTransport {
    pub files: std::sync::Mutex<BTreeMap<PathBuf, Vec<u8>>>,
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
        if let Ok(mut log) = self.recorded_commands.lock() {
            log.push(wrapped);
        }
        Ok(CommandResult {
            rc: 0,
            stdout: format!("mock-ssh: {cmd}\n"),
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
        if let Ok(mut log) = self.recorded_commands.lock() {
            log.push(wrapped);
        }
        if let Ok(mut files) = self.files.lock() {
            files.insert(remote_path.to_path_buf(), content.to_vec());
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
}
