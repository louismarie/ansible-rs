use crate::error::AnsibleError;
use crate::value::{parse_ini_value, split_tokens, yaml_to_json_with_keyring};
use crate::vault::{self, VaultKeyring};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

/// A parsed Ansible playbook (list of plays and optional `import_playbook` entries).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Playbook {
    pub plays: Vec<Play>,
}

/// A role reference inside a play's `roles:` list or role `meta/main.yml` `dependencies:`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RoleRef {
    pub name: String,
    pub vars: BTreeMap<String, Value>,
    pub when: Vec<Value>,
    pub tags: Vec<String>,
}

/// Parsed `roles/<role>/meta/main.yml` metadata.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct RoleMeta {
    pub allow_duplicates: bool,
    pub dependencies: Vec<RoleRef>,
}

/// Which Ansible loop directive was used on a task (`loop`, `with_items`, `with_dict`, etc.).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum LoopKind {
    /// Modern `loop:` directive (no implicit flattening).
    #[default]
    Loop,
    /// Legacy `with_items:` (1-level flattening, matching `ansible.builtin.items`).
    WithItems,
    /// Legacy `with_list:` (no flattening, matching `ansible.builtin.list`).
    WithList,
    /// Legacy `with_dict:` (converts mapping(s) into `[{"key": k, "value": v}, ...]`).
    WithDict,
    /// Legacy `with_indexed_items:` (1-level flattening + `[index, value]` pairs).
    WithIndexedItems,
    /// Legacy `with_together:` (zip_longest across lists, padding missing slots with `null`).
    WithTogether,
    /// Legacy `with_subelements:` (traverses nested dotted subkey list, emitting `[parent, child]`).
    WithSubelements,
    /// Legacy `with_fileglob:` (controller-side file glob matching regular files).
    WithFileglob,
    /// Legacy `with_sequence:` (`start=1 end=5 stride=2 format=...` or `[start-]end[/stride][:format]`).
    WithSequence,
}

impl LoopKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Loop => "loop",
            Self::WithItems => "with_items",
            Self::WithList => "with_list",
            Self::WithDict => "with_dict",
            Self::WithIndexedItems => "with_indexed_items",
            Self::WithTogether => "with_together",
            Self::WithSubelements => "with_subelements",
            Self::WithFileglob => "with_fileglob",
            Self::WithSequence => "with_sequence",
        }
    }
}

/// Parsed `loop_control:` options on a task.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LoopControl {
    pub loop_var: String,
    pub index_var: Option<String>,
    pub label: Option<Value>,
    pub extended: bool,
    pub pause: Option<f64>,
}

impl Default for LoopControl {
    fn default() -> Self {
        Self {
            loop_var: "item".to_string(),
            index_var: None,
            label: None,
            extended: false,
            pause: None,
        }
    }
}

/// A single rolling-deployment batch size specification for play-level `serial:`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum SerialSpec {
    /// Fixed number of hosts per batch (e.g. `serial: 2`).
    Count(usize),
    /// Percentage of total play hosts per batch (e.g. `serial: "50%"`).
    Percent(f64),
}

/// Partition `hosts` into sequential rolling-deployment batches according to Ansible's `serial:` rules.
///
/// - Empty `serial` runs all hosts in a single batch.
/// - Percentages apply to the total play host count (`floor(total * pct / 100)`), minimum 1 host.
/// - When `serial` is a list (e.g. `[1, 2, "100%"]`), the last entry repeats until all hosts are assigned.
pub fn compute_serial_batches(hosts: &[String], serial: &[SerialSpec]) -> Vec<Vec<String>> {
    if hosts.is_empty() {
        return Vec::new();
    }
    if serial.is_empty() {
        return vec![hosts.to_vec()];
    }
    let total = hosts.len();
    let mut batches = Vec::new();
    let mut offset = 0usize;
    let mut spec_idx = 0usize;
    let default_spec = SerialSpec::Count(total);
    while offset < total {
        let spec = serial
            .get(spec_idx)
            .or_else(|| serial.last())
            .unwrap_or(&default_spec);
        let size = match spec {
            SerialSpec::Count(0) => total,
            SerialSpec::Count(n) => *n,
            SerialSpec::Percent(pct) => {
                let raw = ((total as f64) * (*pct / 100.0)).floor();
                if raw < 1.0 {
                    1
                } else {
                    raw as usize
                }
            }
        }
        .max(1);
        let end = (offset + size).min(total);
        if let Some(slice) = hosts.get(offset..end) {
            batches.push(slice.to_vec());
        }
        offset = end;
        if spec_idx + 1 < serial.len() {
            spec_idx += 1;
        }
    }
    batches
}

/// A single Ansible play (or `import_playbook` directive).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Play {
    pub name: String,
    pub hosts: String,
    /// When set, this entry imports another playbook file instead of executing inline tasks.
    pub import_playbook: Option<String>,
    /// Optional `when` conditions attached to `import_playbook`.
    pub when: Vec<Value>,
    pub vars: BTreeMap<String, Value>,
    /// Flattened `vars_files` list (for compatibility).
    pub vars_files: Vec<String>,
    /// Structured `vars_files` entries supporting Ansible's fallback lists (`- [first.yml, fallback.yml]`).
    pub vars_file_groups: Vec<Vec<String>>,
    pub gather_facts: bool,
    #[serde(default)]
    pub gather_facts_explicit: Option<bool>,
    #[serde(default)]
    pub fact_path: Option<String>,
    pub r#become: bool,
    pub become_user: Option<String>,
    pub tags: Vec<String>,
    pub roles: Vec<RoleRef>,
    pub pre_tasks: Vec<TaskSpec>,
    pub tasks: Vec<TaskSpec>,
    pub post_tasks: Vec<TaskSpec>,
    pub handlers: Vec<TaskSpec>,
    pub connection: Option<String>,
    pub check_mode: Option<bool>,
    #[serde(default)]
    pub any_errors_fatal: Option<bool>,
    #[serde(default)]
    pub no_log: Option<Value>,
    #[serde(default)]
    pub serial: Vec<SerialSpec>,
    #[serde(default)]
    pub max_fail_percentage: Option<f64>,
}

/// Action to perform inside a task (either a module call or a block/rescue/always structure).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum TaskAction {
    Module {
        name: String,
        args: Value,
    },
    Block {
        block: Vec<TaskSpec>,
        rescue: Vec<TaskSpec>,
        always: Vec<TaskSpec>,
    },
}

/// A parsed Ansible task or handler specification.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TaskSpec {
    pub name: String,
    pub action: TaskAction,
    pub when: Vec<Value>,
    pub loop_items: Option<Value>,
    #[serde(default)]
    pub loop_kind: LoopKind,
    pub loop_var: String,
    pub loop_control: LoopControl,
    pub register: Option<String>,
    pub changed_when: Option<Vec<Value>>,
    pub failed_when: Option<Vec<Value>>,
    pub until: Option<Vec<Value>>,
    pub retries: Option<usize>,
    pub delay: Option<f64>,
    pub delegate_to: Option<String>,
    pub delegate_facts: Option<bool>,
    pub run_once: bool,
    pub notify: Vec<String>,
    pub listen: Vec<String>,
    pub tags: Vec<String>,
    pub ignore_errors: bool,
    pub vars: BTreeMap<String, Value>,
    pub check_mode: Option<bool>,
    pub r#become: Option<bool>,
    pub become_user: Option<String>,
    #[serde(default)]
    pub no_log: Option<Value>,
    #[serde(default)]
    pub any_errors_fatal: Option<bool>,
}

/// Known task directive keys that are NOT module names.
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
    "changed_when",
    "failed_when",
    "until",
    "retries",
    "delay",
    "notify",
    "listen",
    "tags",
    "ignore_errors",
    "vars",
    "check_mode",
    "become",
    "become_user",
    "become_method",
    "block",
    "rescue",
    "always",
    "delegate_to",
    "delegate_facts",
    "run_once",
    "environment",
    "no_log",
    "any_errors_fatal",
    "diff",
    "args",
];

/// Parse a playbook YAML string into a `Playbook`.
pub fn parse_playbook(yaml_str: &str) -> Result<Playbook, AnsibleError> {
    parse_playbook_with_keyring(yaml_str, None)
}

/// Parse a playbook YAML string into a `Playbook`, decrypting full-file or inline `!vault` secrets.
pub fn parse_playbook_with_vault(
    yaml_str: &str,
    vault_password: Option<&str>,
) -> Result<Playbook, AnsibleError> {
    let kr = VaultKeyring::from_optional_password(vault_password);
    parse_playbook_with_keyring(yaml_str, if kr.is_empty() { None } else { Some(&kr) })
}

/// Parse a playbook YAML string into a `Playbook`, decrypting full-file or inline `!vault` secrets
/// using a multi-ID `VaultKeyring`.
pub fn parse_playbook_with_keyring(
    yaml_str: &str,
    keyring: Option<&VaultKeyring>,
) -> Result<Playbook, AnsibleError> {
    let decrypted_owned;
    let source = if vault::is_vault_encrypted(yaml_str) {
        let Some(kr) = keyring.filter(|k| !k.is_empty()) else {
            return Err(AnsibleError::Vault(
                "playbook is vault-encrypted but no vault password was provided".to_string(),
            ));
        };
        decrypted_owned = kr.decrypt_string(yaml_str)?;
        decrypted_owned.as_str()
    } else {
        yaml_str
    };
    let raw: serde_yaml::Value = serde_yaml::from_str(source)?;
    let json = yaml_to_json_with_keyring(raw, keyring)?;
    let Value::Array(items) = json else {
        return Err(AnsibleError::Playbook(
            "playbook root must be a YAML list of plays".to_string(),
        ));
    };

    let mut plays = Vec::with_capacity(items.len());
    for (idx, item) in items.into_iter().enumerate() {
        plays.push(parse_play(item, idx)?);
    }
    Ok(Playbook { plays })
}

/// Parse a playbook YAML file from disk.
pub fn parse_playbook_file(path: &Path) -> Result<Playbook, AnsibleError> {
    parse_playbook_file_with_keyring(path, None)
}

/// Parse a playbook YAML file from disk with optional vault decryption.
pub fn parse_playbook_file_with_vault(
    path: &Path,
    vault_password: Option<&str>,
) -> Result<Playbook, AnsibleError> {
    let kr = VaultKeyring::from_optional_password(vault_password);
    parse_playbook_file_with_keyring(path, if kr.is_empty() { None } else { Some(&kr) })
}

/// Parse a playbook YAML file from disk with a multi-ID `VaultKeyring`.
pub fn parse_playbook_file_with_keyring(
    path: &Path,
    keyring: Option<&VaultKeyring>,
) -> Result<Playbook, AnsibleError> {
    let content =
        fs::read_to_string(path).map_err(|e| AnsibleError::io(path.display().to_string(), e))?;
    parse_playbook_with_keyring(&content, keyring)
}

/// Parse a standalone task list YAML (used by roles `tasks/main.yml`, `handlers/main.yml`,
/// `include_tasks`, and `import_tasks`).
pub fn parse_tasks_yaml_with_vault(
    yaml_str: &str,
    context_name: &str,
    vault_password: Option<&str>,
) -> Result<Vec<TaskSpec>, AnsibleError> {
    let kr = VaultKeyring::from_optional_password(vault_password);
    parse_tasks_yaml_with_keyring(
        yaml_str,
        context_name,
        if kr.is_empty() { None } else { Some(&kr) },
    )
}

/// Parse a standalone task list YAML with a multi-ID `VaultKeyring`.
pub fn parse_tasks_yaml_with_keyring(
    yaml_str: &str,
    context_name: &str,
    keyring: Option<&VaultKeyring>,
) -> Result<Vec<TaskSpec>, AnsibleError> {
    let decrypted_owned;
    let source = if vault::is_vault_encrypted(yaml_str) {
        let Some(kr) = keyring.filter(|k| !k.is_empty()) else {
            return Err(AnsibleError::Vault(format!(
                "task file '{context_name}' is vault-encrypted but no vault password was provided"
            )));
        };
        decrypted_owned = kr.decrypt_string(yaml_str)?;
        decrypted_owned.as_str()
    } else {
        yaml_str
    };
    let raw: serde_yaml::Value = serde_yaml::from_str(source)?;
    let json = yaml_to_json_with_keyring(raw, keyring)?;
    parse_task_list(Some(json), context_name, "tasks")
}

/// Parse a YAML mapping of variables (used by role `defaults/main.yml`, `vars/main.yml`, `vars_files`).
pub fn parse_vars_yaml_with_vault(
    yaml_str: &str,
    context_name: &str,
    vault_password: Option<&str>,
) -> Result<BTreeMap<String, Value>, AnsibleError> {
    let kr = VaultKeyring::from_optional_password(vault_password);
    parse_vars_yaml_with_keyring(
        yaml_str,
        context_name,
        if kr.is_empty() { None } else { Some(&kr) },
    )
}

/// Parse a YAML mapping of variables with a multi-ID `VaultKeyring`.
pub fn parse_vars_yaml_with_keyring(
    yaml_str: &str,
    context_name: &str,
    keyring: Option<&VaultKeyring>,
) -> Result<BTreeMap<String, Value>, AnsibleError> {
    let decrypted_owned;
    let source = if vault::is_vault_encrypted(yaml_str) {
        let Some(kr) = keyring.filter(|k| !k.is_empty()) else {
            return Err(AnsibleError::Vault(format!(
                "vars file '{context_name}' is vault-encrypted but no vault password was provided"
            )));
        };
        decrypted_owned = kr.decrypt_string(yaml_str)?;
        decrypted_owned.as_str()
    } else {
        yaml_str
    };
    let raw: serde_yaml::Value = serde_yaml::from_str(source)?;
    let json = yaml_to_json_with_keyring(raw, keyring)?;
    match json {
        Value::Null => Ok(BTreeMap::new()),
        Value::Object(m) => Ok(m.into_iter().collect()),
        other => Err(AnsibleError::Playbook(format!(
            "vars file '{context_name}' must be a YAML mapping, got {other}"
        ))),
    }
}

/// Parse a role's `meta/main.yml` file (`allow_duplicates` + `dependencies`).
pub fn parse_role_meta_yaml_with_vault(
    yaml_str: &str,
    role_name: &str,
    vault_password: Option<&str>,
) -> Result<RoleMeta, AnsibleError> {
    let kr = VaultKeyring::from_optional_password(vault_password);
    parse_role_meta_yaml_with_keyring(
        yaml_str,
        role_name,
        if kr.is_empty() { None } else { Some(&kr) },
    )
}

/// Parse a role's `meta/main.yml` file with a multi-ID `VaultKeyring`.
pub fn parse_role_meta_yaml_with_keyring(
    yaml_str: &str,
    role_name: &str,
    keyring: Option<&VaultKeyring>,
) -> Result<RoleMeta, AnsibleError> {
    let decrypted_owned;
    let source = if vault::is_vault_encrypted(yaml_str) {
        let Some(kr) = keyring.filter(|k| !k.is_empty()) else {
            return Err(AnsibleError::Vault(format!(
                "role '{role_name}' meta/main.yml is vault-encrypted but no vault password was provided"
            )));
        };
        decrypted_owned = kr.decrypt_string(yaml_str)?;
        decrypted_owned.as_str()
    } else {
        yaml_str
    };
    let raw: serde_yaml::Value = serde_yaml::from_str(source)?;
    let json = yaml_to_json_with_keyring(raw, keyring)?;
    let Value::Object(mut map) = json else {
        return Ok(RoleMeta::default());
    };
    let allow_duplicates = map
        .remove("allow_duplicates")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let dependencies = parse_roles_list(map.remove("dependencies"), role_name)?;
    Ok(RoleMeta {
        allow_duplicates,
        dependencies,
    })
}

fn parse_play(val: Value, idx: usize) -> Result<Play, AnsibleError> {
    let Value::Object(mut map) = val else {
        return Err(AnsibleError::Playbook(format!(
            "play #{idx} must be a YAML mapping"
        )));
    };

    // Check for `import_playbook` / `ansible.builtin.import_playbook`
    let import_pb = map
        .remove("import_playbook")
        .or_else(|| map.remove("ansible.builtin.import_playbook"))
        .or_else(|| map.remove("ansible.legacy.import_playbook"));

    if let Some(imp_val) = import_pb {
        let path = match imp_val {
            Value::String(s) if !s.trim().is_empty() => s.trim().to_string(),
            Value::Object(mut m) => m
                .remove("file")
                .or_else(|| m.remove("_raw_params"))
                .and_then(|v| v.as_str().map(|s| s.trim().to_string()))
                .ok_or_else(|| {
                    AnsibleError::Playbook(format!("play #{idx} 'import_playbook' missing file"))
                })?,
            other => {
                return Err(AnsibleError::Playbook(format!(
                    "play #{idx} 'import_playbook' must be a path string, got {other}"
                )));
            }
        };
        let name = map
            .remove("name")
            .and_then(|v| v.as_str().map(String::from))
            .unwrap_or_else(|| format!("import_playbook: {path}"));
        let vars = match map.remove("vars") {
            Some(Value::Object(m)) => m.into_iter().collect(),
            Some(Value::Null) | None => BTreeMap::new(),
            Some(_) => {
                return Err(AnsibleError::Playbook(format!(
                    "import_playbook '{name}' 'vars' must be a mapping"
                )));
            }
        };
        let tags = extract_string_list(map.remove("tags"))?;
        let when = extract_conditions(map.remove("when"));
        return Ok(Play {
            name,
            hosts: String::new(),
            import_playbook: Some(path),
            when,
            vars,
            vars_files: Vec::new(),
            vars_file_groups: Vec::new(),
            gather_facts: false,
            gather_facts_explicit: None,
            fact_path: None,
            r#become: false,
            become_user: None,
            tags,
            roles: Vec::new(),
            pre_tasks: Vec::new(),
            tasks: Vec::new(),
            post_tasks: Vec::new(),
            handlers: Vec::new(),
            connection: None,
            check_mode: None,
            any_errors_fatal: None,
            no_log: None,
            serial: Vec::new(),
            max_fail_percentage: None,
        });
    }

    let hosts = match map.remove("hosts") {
        Some(Value::String(s)) => s,
        Some(Value::Array(arr)) => arr
            .into_iter()
            .filter_map(|v| v.as_str().map(String::from))
            .collect::<Vec<_>>()
            .join(":"),
        Some(_) => {
            return Err(AnsibleError::Playbook(format!(
                "play #{idx} 'hosts' must be a string or list"
            )));
        }
        None => {
            return Err(AnsibleError::Playbook(format!(
                "play #{idx} is missing required 'hosts' field"
            )));
        }
    };

    let name = map
        .remove("name")
        .and_then(|v| v.as_str().map(String::from))
        .unwrap_or_else(|| hosts.clone());

    let vars = match map.remove("vars") {
        Some(Value::Object(m)) => m.into_iter().collect(),
        Some(Value::Null) | None => BTreeMap::new(),
        Some(_) => {
            return Err(AnsibleError::Playbook(format!(
                "play '{name}' 'vars' must be a mapping"
            )));
        }
    };

    let (vars_files, vars_file_groups) = parse_vars_files(map.remove("vars_files"))?;

    let gather_facts_explicit = map.remove("gather_facts").and_then(|v| v.as_bool());
    let gather_facts = gather_facts_explicit.unwrap_or(false);
    let fact_path = map
        .remove("fact_path")
        .and_then(|v| v.as_str().map(String::from));

    let r#become = map
        .remove("become")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let become_user = map
        .remove("become_user")
        .and_then(|v| v.as_str().map(String::from));

    let tags = extract_string_list(map.remove("tags"))?;
    let roles = parse_roles_list(map.remove("roles"), &name)?;
    let pre_tasks = parse_task_list(map.remove("pre_tasks"), &name, "pre_tasks")?;
    let tasks = parse_task_list(map.remove("tasks"), &name, "tasks")?;
    let post_tasks = parse_task_list(map.remove("post_tasks"), &name, "post_tasks")?;
    let handlers = parse_task_list(map.remove("handlers"), &name, "handlers")?;

    let connection = map
        .remove("connection")
        .and_then(|v| v.as_str().map(String::from));
    let check_mode = map.remove("check_mode").and_then(|v| v.as_bool());
    let any_errors_fatal = map.remove("any_errors_fatal").and_then(|v| v.as_bool());
    let no_log = map.remove("no_log");
    let serial = parse_serial_spec(map.remove("serial"), &name)?;
    let max_fail_percentage = match map.remove("max_fail_percentage") {
        None | Some(Value::Null) => None,
        Some(Value::Number(n)) => n.as_f64(),
        Some(Value::String(s)) => s.trim().parse::<f64>().ok(),
        Some(other) => {
            return Err(AnsibleError::Playbook(format!(
                "play '{name}' 'max_fail_percentage' must be numeric, got {other}"
            )));
        }
    };

    Ok(Play {
        name,
        hosts,
        import_playbook: None,
        when: Vec::new(),
        vars,
        vars_files,
        vars_file_groups,
        gather_facts,
        gather_facts_explicit,
        fact_path,
        r#become,
        become_user,
        tags,
        roles,
        pre_tasks,
        tasks,
        post_tasks,
        handlers,
        connection,
        check_mode,
        any_errors_fatal,
        no_log,
        serial,
        max_fail_percentage,
    })
}

fn parse_single_serial_entry(val: Value, play_name: &str) -> Result<SerialSpec, AnsibleError> {
    match val {
        Value::Number(n) => {
            let count = n
                .as_u64()
                .and_then(|u| usize::try_from(u).ok())
                .ok_or_else(|| {
                    AnsibleError::Playbook(format!(
                        "play '{play_name}' 'serial' integer must be non-negative, got {n}"
                    ))
                })?;
            Ok(SerialSpec::Count(count))
        }
        Value::String(s) => {
            let trimmed = s.trim();
            if let Some(pct_str) = trimmed.strip_suffix('%') {
                let pct = pct_str.trim().parse::<f64>().map_err(|e| {
                    AnsibleError::Playbook(format!(
                        "play '{play_name}' invalid serial percentage '{trimmed}': {e}"
                    ))
                })?;
                if pct < 0.0 {
                    return Err(AnsibleError::Playbook(format!(
                        "play '{play_name}' serial percentage must be non-negative, got '{trimmed}'"
                    )));
                }
                Ok(SerialSpec::Percent(pct))
            } else {
                let count = trimmed.parse::<usize>().map_err(|e| {
                    AnsibleError::Playbook(format!(
                        "play '{play_name}' invalid serial value '{trimmed}': {e}"
                    ))
                })?;
                Ok(SerialSpec::Count(count))
            }
        }
        other => Err(AnsibleError::Playbook(format!(
            "play '{play_name}' 'serial' entry must be integer or percentage string, got {other}"
        ))),
    }
}

fn parse_serial_spec(val: Option<Value>, play_name: &str) -> Result<Vec<SerialSpec>, AnsibleError> {
    match val {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(arr)) => {
            let mut out = Vec::with_capacity(arr.len());
            for item in arr {
                out.push(parse_single_serial_entry(item, play_name)?);
            }
            Ok(out)
        }
        Some(single) => Ok(vec![parse_single_serial_entry(single, play_name)?]),
    }
}

fn parse_vars_files(val: Option<Value>) -> Result<(Vec<String>, Vec<Vec<String>>), AnsibleError> {
    match val {
        None | Some(Value::Null) => Ok((Vec::new(), Vec::new())),
        Some(Value::String(s)) => Ok((vec![s.clone()], vec![vec![s]])),
        Some(Value::Array(arr)) => {
            let mut flat = Vec::new();
            let mut groups = Vec::new();
            for item in arr {
                match item {
                    Value::String(s) => {
                        flat.push(s.clone());
                        groups.push(vec![s]);
                    }
                    Value::Array(sub) => {
                        let mut grp = Vec::new();
                        for sub_item in sub {
                            if let Value::String(s) = sub_item {
                                flat.push(s.clone());
                                grp.push(s);
                            }
                        }
                        if !grp.is_empty() {
                            groups.push(grp);
                        }
                    }
                    other => {
                        return Err(AnsibleError::Playbook(format!(
                            "vars_files entry must be string or list of strings, got {other}"
                        )));
                    }
                }
            }
            Ok((flat, groups))
        }
        Some(other) => Err(AnsibleError::Playbook(format!(
            "vars_files must be string or list, got {other}"
        ))),
    }
}

fn parse_roles_list(val: Option<Value>, play_name: &str) -> Result<Vec<RoleRef>, AnsibleError> {
    match val {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(arr)) => {
            let mut out = Vec::with_capacity(arr.len());
            for (i, item) in arr.into_iter().enumerate() {
                match item {
                    Value::String(name) => out.push(RoleRef {
                        name,
                        vars: BTreeMap::new(),
                        when: Vec::new(),
                        tags: Vec::new(),
                    }),
                    Value::Object(mut m) => {
                        let role_name = m
                            .remove("role")
                            .or_else(|| m.remove("name"))
                            .and_then(|v| v.as_str().map(String::from))
                            .ok_or_else(|| {
                                AnsibleError::Playbook(format!(
                                    "play '{play_name}' roles[{i}] mapping missing 'role' or 'name'"
                                ))
                            })?;
                        let when = extract_conditions(m.remove("when"));
                        let tags = extract_string_list(m.remove("tags"))?;
                        let mut vars: BTreeMap<String, Value> = match m.remove("vars") {
                            Some(Value::Object(vm)) => vm.into_iter().collect(),
                            Some(Value::Null) | None => BTreeMap::new(),
                            Some(_) => {
                                return Err(AnsibleError::Playbook(format!(
                                    "play '{play_name}' role '{role_name}' 'vars' must be a mapping"
                                )));
                            }
                        };
                        // Any remaining non-keyword keys are role parameters (e.g. `{ role: nginx, port: 80 }`).
                        for (k, v) in m {
                            if !TASK_KEYWORDS.contains(&k.as_str()) {
                                vars.insert(k, v);
                            }
                        }
                        out.push(RoleRef {
                            name: role_name,
                            vars,
                            when,
                            tags,
                        });
                    }
                    other => {
                        return Err(AnsibleError::Playbook(format!(
                            "play '{play_name}' roles[{i}] must be a string or mapping, got {other}"
                        )));
                    }
                }
            }
            Ok(out)
        }
        Some(_) => Err(AnsibleError::Playbook(format!(
            "play '{play_name}' 'roles' must be a list"
        ))),
    }
}

fn parse_task_list(
    val: Option<Value>,
    play_name: &str,
    section: &str,
) -> Result<Vec<TaskSpec>, AnsibleError> {
    match val {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(arr)) => {
            let mut out = Vec::with_capacity(arr.len());
            for (i, item) in arr.into_iter().enumerate() {
                out.push(parse_task(item, play_name, section, i)?);
            }
            Ok(out)
        }
        Some(_) => Err(AnsibleError::Playbook(format!(
            "play '{play_name}' '{section}' must be a list of tasks"
        ))),
    }
}

fn parse_loop_control(val: Option<Value>) -> LoopControl {
    let mut lc = LoopControl::default();
    if let Some(Value::Object(mut m)) = val {
        if let Some(lv) = m
            .remove("loop_var")
            .and_then(|v| v.as_str().map(String::from))
        {
            if !lv.is_empty() {
                lc.loop_var = lv;
            }
        }
        lc.index_var = m
            .remove("index_var")
            .and_then(|v| v.as_str().map(String::from));
        lc.label = m.remove("label");
        lc.extended = m
            .remove("extended")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        lc.pause = m.remove("pause").and_then(|v| v.as_f64());
    }
    lc
}

fn parse_task(
    val: Value,
    play_name: &str,
    section: &str,
    idx: usize,
) -> Result<TaskSpec, AnsibleError> {
    let Value::Object(mut map) = val else {
        return Err(AnsibleError::Playbook(format!(
            "play '{play_name}' {section}[{idx}] must be a mapping"
        )));
    };

    let explicit_name = map
        .remove("name")
        .and_then(|v| v.as_str().map(String::from));

    let when = extract_conditions(map.remove("when"));
    let changed_when = map
        .remove("changed_when")
        .map(|v| extract_conditions(Some(v)));
    let failed_when = map
        .remove("failed_when")
        .map(|v| extract_conditions(Some(v)));
    let until = map.remove("until").map(|v| extract_conditions(Some(v)));
    let retries = map
        .remove("retries")
        .and_then(|v| v.as_u64().and_then(|n| usize::try_from(n).ok()));
    let delay = map.remove("delay").and_then(|v| v.as_f64());

    let delegate_to = map
        .remove("delegate_to")
        .and_then(|v| v.as_str().map(String::from));
    let delegate_facts = map.remove("delegate_facts").and_then(|v| v.as_bool());
    let run_once = map
        .remove("run_once")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let loop_directives: [(&str, LoopKind); 9] = [
        ("loop", LoopKind::Loop),
        ("with_items", LoopKind::WithItems),
        ("with_list", LoopKind::WithList),
        ("with_dict", LoopKind::WithDict),
        ("with_indexed_items", LoopKind::WithIndexedItems),
        ("with_together", LoopKind::WithTogether),
        ("with_subelements", LoopKind::WithSubelements),
        ("with_fileglob", LoopKind::WithFileglob),
        ("with_sequence", LoopKind::WithSequence),
    ];
    let mut loop_items: Option<Value> = None;
    let mut loop_kind = LoopKind::Loop;
    for (kw, kind) in loop_directives {
        if let Some(val) = map.remove(kw) {
            if loop_items.is_some() {
                return Err(AnsibleError::Playbook(format!(
                    "play '{play_name}' {section}[{idx}] cannot specify multiple loop directives ('{}' and '{kw}')",
                    loop_kind.as_str()
                )));
            }
            loop_items = Some(val);
            loop_kind = kind;
        }
    }
    let loop_control = parse_loop_control(map.remove("loop_control"));
    let loop_var = loop_control.loop_var.clone();

    let register = map
        .remove("register")
        .and_then(|v| v.as_str().map(String::from));
    let notify = extract_string_list(map.remove("notify"))?;
    let listen = extract_string_list(map.remove("listen"))?;
    let tags = extract_string_list(map.remove("tags"))?;
    let ignore_errors = map
        .remove("ignore_errors")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let check_mode = map.remove("check_mode").and_then(|v| v.as_bool());
    let r#become = map.remove("become").and_then(|v| v.as_bool());
    let become_user = map
        .remove("become_user")
        .and_then(|v| v.as_str().map(String::from));
    let no_log = map.remove("no_log");
    let any_errors_fatal = map.remove("any_errors_fatal").and_then(|v| v.as_bool());

    let vars = match map.remove("vars") {
        Some(Value::Object(m)) => m.into_iter().collect(),
        Some(Value::Null) | None => BTreeMap::new(),
        Some(_) => {
            return Err(AnsibleError::Playbook(format!(
                "task '{section}[{idx}]' 'vars' must be a mapping"
            )));
        }
    };

    let extra_args = map.remove("args");

    // Check for block/rescue/always
    if map.contains_key("block") {
        let block = parse_task_list(map.remove("block"), play_name, "block")?;
        let rescue = parse_task_list(map.remove("rescue"), play_name, "rescue")?;
        let always = parse_task_list(map.remove("always"), play_name, "always")?;
        let name = explicit_name.unwrap_or_else(|| "block".to_string());
        return Ok(TaskSpec {
            name,
            action: TaskAction::Block {
                block,
                rescue,
                always,
            },
            when,
            loop_items,
            loop_kind,
            loop_var,
            loop_control,
            register,
            changed_when,
            failed_when,
            until,
            retries,
            delay,
            delegate_to,
            delegate_facts,
            run_once,
            notify,
            listen,
            tags,
            ignore_errors,
            vars,
            check_mode,
            r#become,
            become_user,
            no_log,
            any_errors_fatal,
        });
    }

    // Find the module key (any remaining key not in TASK_KEYWORDS).
    let mut found_module: Option<(String, Value)> = None;
    for (k, v) in map {
        if !TASK_KEYWORDS.contains(&k.as_str()) {
            found_module = Some((k, v));
            break;
        }
    }

    let Some((raw_module, mut raw_args)) = found_module else {
        return Err(AnsibleError::Playbook(format!(
            "play '{play_name}' {section}[{idx}] has no module action or block"
        )));
    };

    let module_name = normalize_module_name(&raw_module);

    // Merge `args:` mapping if provided alongside a free-form command (e.g. command: ... args: chdir: ...)
    if let Some(Value::Object(extra)) = extra_args {
        raw_args = merge_extra_task_args(&module_name, raw_args, extra);
    }

    let name = explicit_name.unwrap_or_else(|| module_name.clone());

    Ok(TaskSpec {
        name,
        action: TaskAction::Module {
            name: module_name,
            args: raw_args,
        },
        when,
        loop_items,
        loop_kind,
        loop_var,
        loop_control,
        register,
        changed_when,
        failed_when,
        until,
        retries,
        delay,
        delegate_to,
        delegate_facts,
        run_once,
        notify,
        listen,
        tags,
        ignore_errors,
        vars,
        check_mode,
        r#become,
        become_user,
        no_log,
        any_errors_fatal,
    })
}

fn merge_extra_task_args(module_name: &str, raw_args: Value, extra: Map<String, Value>) -> Value {
    match raw_args {
        Value::Object(mut obj) => {
            for (k, v) in extra {
                obj.insert(k, v);
            }
            Value::Object(obj)
        }
        Value::String(s) => {
            let mut obj = if matches!(module_name, "command" | "shell" | "raw") {
                let mut m = Map::new();
                m.insert("cmd".to_string(), Value::String(s));
                m
            } else {
                parse_free_form_kv(&s)
            };
            for (k, v) in extra {
                obj.insert(k, v);
            }
            Value::Object(obj)
        }
        other => other,
    }
}

/// Strip standard `ansible.builtin.` / `ansible.legacy.` / `community.general.` / `ansible.posix.` FQCN prefix.
pub fn normalize_module_name(name: &str) -> String {
    name.strip_prefix("ansible.builtin.")
        .or_else(|| name.strip_prefix("ansible.legacy."))
        .or_else(|| name.strip_prefix("community.general."))
        .or_else(|| name.strip_prefix("ansible.posix."))
        .unwrap_or(name)
        .to_string()
}

/// Parse Ansible shorthand `key=value key2="val 2"` string into a JSON map.
pub fn parse_free_form_kv(s: &str) -> Map<String, Value> {
    let mut map = Map::new();
    for tok in split_tokens(s) {
        if let Some((k, v)) = tok.split_once('=') {
            let key = k.trim();
            if !key.is_empty() {
                map.insert(key.to_string(), parse_ini_value(v));
            }
        }
    }
    map
}

fn extract_string_list(val: Option<Value>) -> Result<Vec<String>, AnsibleError> {
    match val {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::String(s)) => Ok(vec![s]),
        Some(Value::Array(arr)) => {
            let mut out = Vec::with_capacity(arr.len());
            for item in arr {
                match item {
                    Value::String(s) => out.push(s),
                    Value::Number(n) => out.push(n.to_string()),
                    Value::Bool(b) => out.push(b.to_string()),
                    other => {
                        return Err(AnsibleError::Playbook(format!(
                            "expected string list element, got {other}"
                        )));
                    }
                }
            }
            Ok(out)
        }
        Some(other) => Err(AnsibleError::Playbook(format!(
            "expected string or list of strings, got {other}"
        ))),
    }
}

fn extract_conditions(val: Option<Value>) -> Vec<Value> {
    match val {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(arr)) => arr,
        Some(single) => vec![single],
    }
}
