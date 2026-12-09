use crate::error::AnsibleError;
use crate::value::{parse_ini_value, split_tokens, yaml_to_json};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

/// A parsed Ansible playbook (list of plays).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Playbook {
    pub plays: Vec<Play>,
}

/// A single Ansible play.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Play {
    pub name: String,
    pub hosts: String,
    pub vars: BTreeMap<String, Value>,
    pub gather_facts: bool,
    pub r#become: bool,
    pub tags: Vec<String>,
    pub pre_tasks: Vec<TaskSpec>,
    pub tasks: Vec<TaskSpec>,
    pub post_tasks: Vec<TaskSpec>,
    pub handlers: Vec<TaskSpec>,
    pub connection: Option<String>,
    pub check_mode: Option<bool>,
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
    pub loop_var: String,
    pub register: Option<String>,
    pub changed_when: Option<Vec<Value>>,
    pub failed_when: Option<Vec<Value>>,
    pub notify: Vec<String>,
    pub listen: Vec<String>,
    pub tags: Vec<String>,
    pub ignore_errors: bool,
    pub vars: BTreeMap<String, Value>,
    pub check_mode: Option<bool>,
    pub r#become: Option<bool>,
}

/// Known task directive keys that are NOT module names.
const TASK_KEYWORDS: &[&str] = &[
    "name",
    "when",
    "loop",
    "with_items",
    "loop_control",
    "register",
    "changed_when",
    "failed_when",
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
    "run_once",
    "environment",
    "no_log",
    "diff",
    "args",
];

/// Parse a playbook YAML string into a `Playbook`.
pub fn parse_playbook(yaml_str: &str) -> Result<Playbook, AnsibleError> {
    let raw: serde_yaml::Value = serde_yaml::from_str(yaml_str)?;
    let json = yaml_to_json(raw)?;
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
    let content =
        fs::read_to_string(path).map_err(|e| AnsibleError::io(path.display().to_string(), e))?;
    parse_playbook(&content)
}

fn parse_play(val: Value, idx: usize) -> Result<Play, AnsibleError> {
    let Value::Object(mut map) = val else {
        return Err(AnsibleError::Playbook(format!(
            "play #{idx} must be a YAML mapping"
        )));
    };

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

    let gather_facts = map
        .remove("gather_facts")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let r#become = map
        .remove("become")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let tags = extract_string_list(map.remove("tags"))?;
    let pre_tasks = parse_task_list(map.remove("pre_tasks"), &name, "pre_tasks")?;
    let tasks = parse_task_list(map.remove("tasks"), &name, "tasks")?;
    let post_tasks = parse_task_list(map.remove("post_tasks"), &name, "post_tasks")?;
    let handlers = parse_task_list(map.remove("handlers"), &name, "handlers")?;

    let connection = map
        .remove("connection")
        .and_then(|v| v.as_str().map(String::from));
    let check_mode = map.remove("check_mode").and_then(|v| v.as_bool());

    Ok(Play {
        name,
        hosts,
        vars,
        gather_facts,
        r#become,
        tags,
        pre_tasks,
        tasks,
        post_tasks,
        handlers,
        connection,
        check_mode,
    })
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

    let loop_items = map.remove("loop").or_else(|| map.remove("with_items"));
    let loop_var = map
        .remove("loop_control")
        .and_then(|v| {
            v.get("loop_var")
                .and_then(|lv| lv.as_str())
                .map(String::from)
        })
        .unwrap_or_else(|| "item".to_string());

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
            loop_var,
            register,
            changed_when,
            failed_when,
            notify,
            listen,
            tags,
            ignore_errors,
            vars,
            check_mode,
            r#become,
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
        loop_var,
        register,
        changed_when,
        failed_when,
        notify,
        listen,
        tags,
        ignore_errors,
        vars,
        check_mode,
        r#become,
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
            let mut obj = if matches!(module_name, "command" | "shell") {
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

/// Strip standard `ansible.builtin.` / `ansible.legacy.` FQCN prefix.
pub fn normalize_module_name(name: &str) -> String {
    name.strip_prefix("ansible.builtin.")
        .or_else(|| name.strip_prefix("ansible.legacy."))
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
