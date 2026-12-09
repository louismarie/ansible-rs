use crate::error::AnsibleError;
use crate::vault::VaultKeyring;
use serde_json::{Map, Number, Value};
use std::collections::BTreeMap;

/// Convert a `serde_yaml::Value` into a deterministic `serde_json::Value`.
pub fn yaml_to_json(val: serde_yaml::Value) -> Result<Value, AnsibleError> {
    yaml_to_json_with_keyring(val, None)
}

/// Convert a `serde_yaml::Value` into a deterministic `serde_json::Value`,
/// decrypting any `!vault` tagged scalars when `vault_password` is provided.
pub fn yaml_to_json_with_vault(
    val: serde_yaml::Value,
    vault_password: Option<&str>,
) -> Result<Value, AnsibleError> {
    let kr = VaultKeyring::from_optional_password(vault_password);
    yaml_to_json_with_keyring(val, if kr.is_empty() { None } else { Some(&kr) })
}

/// Convert a `serde_yaml::Value` into a deterministic `serde_json::Value`,
/// decrypting any `!vault` tagged scalars using a multi-ID `VaultKeyring`.
pub fn yaml_to_json_with_keyring(
    val: serde_yaml::Value,
    keyring: Option<&VaultKeyring>,
) -> Result<Value, AnsibleError> {
    match val {
        serde_yaml::Value::Null => Ok(Value::Null),
        serde_yaml::Value::Bool(b) => Ok(Value::Bool(b)),
        serde_yaml::Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                Ok(Value::Number(Number::from(i)))
            } else if let Some(u) = n.as_u64() {
                Ok(Value::Number(Number::from(u)))
            } else if let Some(f) = n.as_f64() {
                Number::from_f64(f)
                    .map(Value::Number)
                    .ok_or_else(|| AnsibleError::Playbook(format!("non-finite YAML float: {f}")))
            } else {
                Ok(Value::String(n.to_string()))
            }
        }
        serde_yaml::Value::String(s) => Ok(Value::String(s)),
        serde_yaml::Value::Sequence(seq) => {
            let mut out = Vec::with_capacity(seq.len());
            for item in seq {
                out.push(yaml_to_json_with_keyring(item, keyring)?);
            }
            Ok(Value::Array(out))
        }
        serde_yaml::Value::Mapping(map) => {
            let mut sorted: BTreeMap<String, Value> = BTreeMap::new();
            for (k, v) in map {
                let key = yaml_key_to_string(&k);
                sorted.insert(key, yaml_to_json_with_keyring(v, keyring)?);
            }
            let mut obj = Map::new();
            for (k, v) in sorted {
                obj.insert(k, v);
            }
            Ok(Value::Object(obj))
        }
        serde_yaml::Value::Tagged(tagged) => {
            if tagged.tag == "!vault" {
                let serde_yaml::Value::String(ciphertext) = tagged.value else {
                    return Err(AnsibleError::Vault(
                        "!vault tagged value must be a string".to_string(),
                    ));
                };
                let Some(kr) = keyring.filter(|k| !k.is_empty()) else {
                    return Err(AnsibleError::Vault(
                        "encountered !vault encrypted variable but no vault password was provided"
                            .to_string(),
                    ));
                };
                let plaintext = kr.decrypt_string(&ciphertext)?;
                return Ok(Value::String(plaintext));
            }
            yaml_to_json_with_keyring(tagged.value, keyring)
        }
    }
}

fn yaml_key_to_string(k: &serde_yaml::Value) -> String {
    match k {
        serde_yaml::Value::String(s) => s.clone(),
        serde_yaml::Value::Bool(b) => b.to_string(),
        serde_yaml::Value::Number(n) => n.to_string(),
        serde_yaml::Value::Null => "null".to_string(),
        other => serde_yaml::to_string(other)
            .unwrap_or_default()
            .trim()
            .to_string(),
    }
}

/// Parse an INI inventory value following Ansible's `ast.literal_eval`-like rules.
///
/// - Quoted strings (`'...'` or `"..."`) unquote to `Value::String`.
/// - `true`/`True`/`false`/`False` parse as booleans.
/// - `null`/`None` parse as `Value::Null`.
/// - Integers without leading zeros (other than `"0"`) parse as `i64`; leading-zero strings
///   such as `"0755"` stay strings (matching Python 3 / Ansible).
/// - JSON/YAML arrays `[...]` and objects `{...}` parse structurally when valid.
/// - Everything else stays a `Value::String`.
pub fn parse_ini_value(raw: &str) -> Value {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Value::String(String::new());
    }

    if trimmed.len() >= 2 && trimmed.starts_with('\'') && trimmed.ends_with('\'') {
        return Value::String(trimmed[1..trimmed.len() - 1].to_string());
    }
    if trimmed.len() >= 2 && trimmed.starts_with('"') && trimmed.ends_with('"') {
        if let Ok(Value::String(s)) = serde_json::from_str::<Value>(trimmed) {
            return Value::String(s);
        }
        return Value::String(trimmed[1..trimmed.len() - 1].to_string());
    }

    match trimmed {
        "true" | "True" => return Value::Bool(true),
        "false" | "False" => return Value::Bool(false),
        "null" | "None" => return Value::Null,
        _ => {}
    }

    // Preserve octal-looking strings like "0755" or "01" as strings, matching Python 3.
    let unsigned_part = trimmed.strip_prefix('-').unwrap_or(trimmed);
    let has_leading_zero = unsigned_part.len() > 1 && unsigned_part.starts_with('0');
    if !has_leading_zero {
        if let Ok(i) = trimmed.parse::<i64>() {
            return Value::Number(Number::from(i));
        }
    }

    if !has_leading_zero && trimmed.contains('.') {
        // Avoid parsing IP-like strings or version numbers as floats; parse::<f64> handles only single dot.
        if let Ok(f) = trimmed.parse::<f64>() {
            if f.is_finite() {
                if let Some(n) = Number::from_f64(f) {
                    return Value::Number(n);
                }
            }
        }
    }

    if (trimmed.starts_with('[') && trimmed.ends_with(']'))
        || (trimmed.starts_with('{') && trimmed.ends_with('}'))
    {
        if let Ok(v) = serde_json::from_str::<Value>(trimmed) {
            return v;
        }
        if let Ok(yv) = serde_yaml::from_str::<serde_yaml::Value>(trimmed) {
            if let Ok(jv) = yaml_to_json(yv) {
                return jv;
            }
        }
    }

    Value::String(trimmed.to_string())
}

/// Convert a JSON value into Ansible's boolean semantics (used by `| bool` filter).
pub fn to_ansible_bool(val: &Value) -> bool {
    match val {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                i == 1
            } else if let Some(u) = n.as_u64() {
                u == 1
            } else if let Some(f) = n.as_f64() {
                (f - 1.0).abs() < f64::EPSILON
            } else {
                false
            }
        }
        Value::String(s) => matches!(
            s.trim().to_ascii_lowercase().as_str(),
            "yes" | "on" | "1" | "true" | "y"
        ),
        Value::Array(a) => !a.is_empty(),
        Value::Object(m) => !m.is_empty(),
    }
}

/// Standard Jinja2/Python truthiness for conditional evaluation.
pub fn is_jinja_truthy(val: &Value) -> bool {
    match val {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(m) => !m.is_empty(),
    }
}

/// Render a JSON value as a concise string (strings unquoted, scalars formatted cleanly).
pub fn value_to_string(val: &Value) -> String {
    match val {
        Value::Null => String::new(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => s.clone(),
        other => serde_json::to_string(other).unwrap_or_default(),
    }
}

/// Merge two JSON objects (used by Ansible's `combine` filter).
pub fn merge_values(base: &Value, overlay: &Value, recursive: bool) -> Result<Value, AnsibleError> {
    let (Value::Object(base_map), Value::Object(over_map)) = (base, overlay) else {
        return Err(AnsibleError::Template(
            "combine filter requires mapping arguments".to_string(),
        ));
    };
    let mut out = base_map.clone();
    for (k, v) in over_map {
        if recursive {
            if let Some(existing) = out.get(k) {
                if existing.is_object() && v.is_object() {
                    let merged = merge_values(existing, v, true)?;
                    out.insert(k.clone(), merged);
                    continue;
                }
            }
        }
        out.insert(k.clone(), v.clone());
    }
    Ok(Value::Object(out))
}

/// Split an INI or free-form Ansible argument line into whitespace-delimited tokens,
/// preserving quoted substrings (including `key="val with spaces"`) and stripping
/// unquoted inline `#` comments (when preceded by whitespace or at start of line).
pub fn split_tokens(line: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut in_single = false;
    let mut in_double = false;
    let mut escaped = false;
    let mut prev_was_ws = true;

    for ch in line.chars() {
        if escaped {
            current.push(ch);
            escaped = false;
            prev_was_ws = false;
            continue;
        }
        if ch == '\\' && in_double {
            current.push(ch);
            escaped = true;
            prev_was_ws = false;
            continue;
        }
        if ch == '\'' && !in_double {
            in_single = !in_single;
            current.push(ch);
            prev_was_ws = false;
            continue;
        }
        if ch == '"' && !in_single {
            in_double = !in_double;
            current.push(ch);
            prev_was_ws = false;
            continue;
        }
        if !in_single && !in_double && ch == '#' && prev_was_ws {
            break;
        }
        if !in_single && !in_double && ch.is_whitespace() {
            if !current.is_empty() {
                tokens.push(std::mem::take(&mut current));
            }
            prev_was_ws = true;
        } else {
            current.push(ch);
            prev_was_ws = false;
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

/// Strip unquoted inline `#` comments from an INI var line.
pub fn strip_inline_comment(line: &str) -> &str {
    let mut in_single = false;
    let mut in_double = false;
    let mut escaped = false;
    let mut prev_was_ws = true;

    for (idx, ch) in line.char_indices() {
        if escaped {
            escaped = false;
            prev_was_ws = false;
            continue;
        }
        if ch == '\\' && in_double {
            escaped = true;
            prev_was_ws = false;
            continue;
        }
        if ch == '\'' && !in_double {
            in_single = !in_single;
            prev_was_ws = false;
            continue;
        }
        if ch == '"' && !in_single {
            in_double = !in_double;
            prev_was_ws = false;
            continue;
        }
        if !in_single && !in_double && (ch == '#' || ch == ';') && prev_was_ws {
            return line[..idx].trim_end();
        }
        prev_was_ws = ch.is_whitespace();
    }
    line.trim_end()
}

/// Parse key=value extra vars (supports either `k=v` or a JSON/YAML mapping string).
pub fn parse_extra_var(spec: &str) -> Result<BTreeMap<String, Value>, AnsibleError> {
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return Ok(BTreeMap::new());
    }
    if trimmed.starts_with('{') {
        let val: Value = serde_json::from_str(trimmed)?;
        let Value::Object(map) = val else {
            return Err(AnsibleError::Playbook(
                "extra-vars JSON must be an object".to_string(),
            ));
        };
        return Ok(map.into_iter().collect());
    }
    let mut out = BTreeMap::new();
    for tok in split_tokens(trimmed) {
        if let Some((k, v)) = tok.split_once('=') {
            out.insert(k.trim().to_string(), parse_ini_value(v));
        } else {
            return Err(AnsibleError::Playbook(format!(
                "invalid extra var '{tok}': expected key=value or JSON object"
            )));
        }
    }
    Ok(out)
}
