use crate::error::AnsibleError;
use crate::value::{is_jinja_truthy, merge_values, to_ansible_bool};
use base64::engine::general_purpose::STANDARD as BASE64_STD;
use base64::Engine;
use minijinja::value::{Kwargs, Rest};
use minijinja::{
    Environment, Error as MjError, ErrorKind as MjErrorKind, UndefinedBehavior, Value as MjValue,
};
use regex::RegexBuilder;
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::path::Path;

/// Jinja2 template & expression evaluator with Ansible-compatible filters and tests.
pub struct TemplateEngine {
    env: Environment<'static>,
}

impl Default for TemplateEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl TemplateEngine {
    pub fn new() -> Self {
        let mut env = Environment::new();
        env.set_undefined_behavior(UndefinedBehavior::Chainable);
        env.set_keep_trailing_newline(true);
        env.set_trim_blocks(true);

        // Ansible filters
        env.add_filter("default", filter_default);
        env.add_filter("d", filter_default);
        env.add_filter("to_json", filter_to_json);
        env.add_filter("to_nice_json", filter_to_nice_json);
        env.add_filter("to_yaml", filter_to_yaml);
        env.add_filter("b64encode", filter_b64encode);
        env.add_filter("b64decode", filter_b64decode);
        env.add_filter("regex_replace", filter_regex_replace);
        env.add_filter("combine", filter_combine);
        env.add_filter("bool", filter_bool);
        env.add_filter("lower", filter_lower);
        env.add_filter("upper", filter_upper);
        env.add_filter("join", filter_join);
        env.add_filter("split", filter_split);
        env.add_filter("basename", filter_basename);
        env.add_filter("dirname", filter_dirname);
        env.add_filter("regex_search", filter_regex_search);
        env.add_filter("regex_findall", filter_regex_findall);
        env.add_filter("dict2items", filter_dict2items);
        env.add_filter("items2dict", filter_items2dict);
        env.add_filter("unique", filter_unique);

        // Ansible tests
        env.add_test("changed", test_changed);
        env.add_test("failed", test_failed);
        env.add_test("skipped", test_skipped);
        env.add_test("succeeded", test_succeeded);
        env.add_test("success", test_succeeded);

        Self { env }
    }

    /// Render a Jinja2 template string against the provided variable map.
    pub fn render_str(
        &self,
        template: &str,
        vars: &BTreeMap<String, Value>,
    ) -> Result<String, AnsibleError> {
        if !template.contains("{{") && !template.contains("{%") && !template.contains("{#") {
            return Ok(template.to_string());
        }
        let ctx = MjValue::from_serialize(vars);
        self.env
            .render_str(template, ctx)
            .map_err(|e| AnsibleError::Template(format!("failed to render template: {e}")))
    }

    /// Evaluate a Jinja2 expression (without `{{ }}`) and return a typed `serde_json::Value`.
    pub fn eval_expr(
        &self,
        expr: &str,
        vars: &BTreeMap<String, Value>,
    ) -> Result<Value, AnsibleError> {
        let trimmed = strip_mustache_wrapper(expr.trim());
        let compiled = self.env.compile_expression(trimmed).map_err(|e| {
            AnsibleError::Template(format!("failed to compile expression '{trimmed}': {e}"))
        })?;
        let ctx = MjValue::from_serialize(vars);
        let result = compiled.eval(ctx).map_err(|e| {
            AnsibleError::Template(format!("failed to evaluate expression '{trimmed}': {e}"))
        })?;
        mj_to_json(&result)
    }

    /// Evaluate a list of `when` conditions (logical AND, Ansible semantics).
    pub fn eval_when(
        &self,
        conditions: &[Value],
        vars: &BTreeMap<String, Value>,
    ) -> Result<bool, AnsibleError> {
        for cond in conditions {
            let truthy = match cond {
                Value::Bool(b) => *b,
                Value::String(expr) => {
                    let evaluated = self.eval_expr(expr, vars)?;
                    is_jinja_truthy(&evaluated)
                }
                other => is_jinja_truthy(other),
            };
            if !truthy {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Recursively render strings inside a `serde_json::Value`.
    /// If a string is a single standalone `{{ expr }}`, preserves native types (bool, number, array, object).
    pub fn render_value(
        &self,
        val: &Value,
        vars: &BTreeMap<String, Value>,
    ) -> Result<Value, AnsibleError> {
        match val {
            Value::String(s) => {
                if let Some(expr) = extract_single_mustache(s) {
                    self.eval_expr(expr, vars)
                } else {
                    Ok(Value::String(self.render_str(s, vars)?))
                }
            }
            Value::Array(items) => {
                let mut out = Vec::with_capacity(items.len());
                for item in items {
                    out.push(self.render_value(item, vars)?);
                }
                Ok(Value::Array(out))
            }
            Value::Object(map) => {
                let mut out = Map::new();
                for (k, v) in map {
                    let rk = self.render_str(k, vars)?;
                    let rv = self.render_value(v, vars)?;
                    out.insert(rk, rv);
                }
                Ok(Value::Object(out))
            }
            other => Ok(other.clone()),
        }
    }
}

fn strip_mustache_wrapper(s: &str) -> &str {
    if let Some(inner) = extract_single_mustache(s) {
        inner
    } else {
        s
    }
}

/// If `s` (ignoring surrounding whitespace) is a single `{{ expr }}` with no other template tags,
/// returns `Some(expr)`.
fn extract_single_mustache(s: &str) -> Option<&str> {
    let trimmed = s.trim();
    if !(trimmed.starts_with("{{") && trimmed.ends_with("}}")) {
        return None;
    }
    let inner = &trimmed[2..trimmed.len() - 2];
    if inner.contains("{{") || inner.contains("}}") || inner.contains("{%") {
        return None;
    }
    Some(inner.trim())
}

fn mj_to_json(v: &MjValue) -> Result<Value, AnsibleError> {
    if v.is_undefined() || v.is_none() {
        return Ok(Value::Null);
    }
    serde_json::to_value(v)
        .map_err(|e| AnsibleError::Template(format!("failed to convert template value: {e}")))
}

fn mj_err(msg: impl Into<String>) -> MjError {
    MjError::new(MjErrorKind::InvalidOperation, msg.into())
}

// ---------- Ansible Filters ----------

fn filter_default(value: MjValue, default_val: Option<MjValue>, boolean: Option<bool>) -> MjValue {
    let fallback = default_val.unwrap_or_else(|| MjValue::from(""));
    let treat_falsey = boolean.unwrap_or(false);
    if value.is_undefined() || (treat_falsey && !value.is_true()) {
        fallback
    } else {
        value
    }
}

fn filter_to_json(value: MjValue) -> Result<String, MjError> {
    let jv = mj_to_json(&value).map_err(|e| mj_err(e.to_string()))?;
    serde_json::to_string(&jv).map_err(|e| mj_err(format!("to_json error: {e}")))
}

fn filter_to_nice_json(
    value: MjValue,
    indent: Option<usize>,
    kwargs: Kwargs,
) -> Result<String, MjError> {
    let kw_indent: Option<usize> = kwargs.get("indent").ok().flatten();
    let spaces = indent.or(kw_indent).unwrap_or(4);
    let jv = mj_to_json(&value).map_err(|e| mj_err(e.to_string()))?;

    let indent_bytes = " ".repeat(spaces);
    let formatter = serde_json::ser::PrettyFormatter::with_indent(indent_bytes.as_bytes());
    let mut buf = Vec::new();
    let mut ser = serde_json::Serializer::with_formatter(&mut buf, formatter);
    serde::Serialize::serialize(&jv, &mut ser)
        .map_err(|e| mj_err(format!("to_nice_json error: {e}")))?;
    String::from_utf8(buf).map_err(|e| mj_err(format!("to_nice_json utf8 error: {e}")))
}

fn filter_to_yaml(value: MjValue) -> Result<String, MjError> {
    let jv = mj_to_json(&value).map_err(|e| mj_err(e.to_string()))?;
    serde_yaml::to_string(&jv).map_err(|e| mj_err(format!("to_yaml error: {e}")))
}

fn filter_b64encode(value: String) -> String {
    BASE64_STD.encode(value.as_bytes())
}

fn filter_b64decode(value: String) -> Result<String, MjError> {
    let bytes = BASE64_STD
        .decode(value.trim().as_bytes())
        .map_err(|e| mj_err(format!("b64decode error: {e}")))?;
    String::from_utf8(bytes).map_err(|e| mj_err(format!("b64decode utf8 error: {e}")))
}

fn filter_regex_replace(
    value: String,
    pattern: String,
    replacement: Option<String>,
    kwargs: Kwargs,
) -> Result<String, MjError> {
    let rep = replacement.unwrap_or_default();
    let ignorecase: bool = kwargs.get("ignorecase").ok().unwrap_or(false);
    let multiline: bool = kwargs.get("multiline").ok().unwrap_or(false);
    let re = RegexBuilder::new(&pattern)
        .case_insensitive(ignorecase)
        .multi_line(multiline)
        .build()
        .map_err(|e| mj_err(format!("regex_replace invalid regex '{pattern}': {e}")))?;
    // Convert Python/Ansible backreferences `\1`, `\2` -> Rust regex `$1`, `$2`
    let rust_rep = convert_backreferences(&rep);
    Ok(re.replace_all(&value, rust_rep.as_str()).into_owned())
}

fn convert_backreferences(rep: &str) -> String {
    let mut out = String::with_capacity(rep.len());
    let chars: Vec<char> = rep.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '\\' && i + 1 < chars.len() && chars[i + 1].is_ascii_digit() {
            out.push('$');
            i += 1;
            while i < chars.len() && chars[i].is_ascii_digit() {
                out.push(chars[i]);
                i += 1;
            }
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

fn filter_combine(value: MjValue, rest: Rest<MjValue>, kwargs: Kwargs) -> Result<MjValue, MjError> {
    let recursive: bool = kwargs.get("recursive").ok().unwrap_or(false);
    let mut acc = mj_to_json(&value).map_err(|e| mj_err(e.to_string()))?;
    for arg in rest.0 {
        let jv = mj_to_json(&arg).map_err(|e| mj_err(e.to_string()))?;
        match jv {
            Value::Array(list) => {
                for item in list {
                    acc =
                        merge_values(&acc, &item, recursive).map_err(|e| mj_err(e.to_string()))?;
                }
            }
            other => {
                acc = merge_values(&acc, &other, recursive).map_err(|e| mj_err(e.to_string()))?;
            }
        }
    }
    Ok(MjValue::from_serialize(&acc))
}

fn filter_bool(value: MjValue) -> Result<bool, MjError> {
    let jv = mj_to_json(&value).map_err(|e| mj_err(e.to_string()))?;
    Ok(to_ansible_bool(&jv))
}

fn filter_lower(value: String) -> String {
    value.to_lowercase()
}

fn filter_upper(value: String) -> String {
    value.to_uppercase()
}

fn filter_join(value: MjValue, sep: Option<String>) -> Result<String, MjError> {
    let delimiter = sep.unwrap_or_default();
    let iter = value
        .try_iter()
        .map_err(|e| mj_err(format!("join expects an iterable: {e}")))?;
    let parts: Vec<String> = iter.map(|v| v.to_string()).collect();
    Ok(parts.join(&delimiter))
}

fn filter_split(value: String, sep: Option<String>) -> Vec<String> {
    match sep {
        Some(s) if !s.is_empty() => value.split(&s).map(String::from).collect(),
        _ => value.split_whitespace().map(String::from).collect(),
    }
}

fn filter_basename(value: String) -> String {
    let trimmed = value.trim_end_matches('/');
    if trimmed.is_empty() {
        return String::new();
    }
    Path::new(trimmed)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_string()
}

fn filter_dirname(value: String) -> String {
    let trimmed = value.trim_end_matches('/');
    if trimmed.is_empty() {
        return if value.starts_with('/') {
            "/".to_string()
        } else {
            String::new()
        };
    }
    Path::new(trimmed)
        .parent()
        .and_then(|p| p.to_str())
        .unwrap_or("")
        .to_string()
}

fn filter_regex_search(value: String, pattern: String, kwargs: Kwargs) -> Result<MjValue, MjError> {
    let ignorecase: bool = kwargs.get("ignorecase").ok().unwrap_or(false);
    let re = RegexBuilder::new(&pattern)
        .case_insensitive(ignorecase)
        .build()
        .map_err(|e| mj_err(format!("regex_search invalid regex '{pattern}': {e}")))?;
    Ok(match re.find(&value) {
        Some(m) => MjValue::from(m.as_str()),
        None => MjValue::from(()),
    })
}

fn filter_regex_findall(
    value: String,
    pattern: String,
    kwargs: Kwargs,
) -> Result<Vec<String>, MjError> {
    let ignorecase: bool = kwargs.get("ignorecase").ok().unwrap_or(false);
    let re = RegexBuilder::new(&pattern)
        .case_insensitive(ignorecase)
        .build()
        .map_err(|e| mj_err(format!("regex_findall invalid regex '{pattern}': {e}")))?;
    Ok(re
        .find_iter(&value)
        .map(|m| m.as_str().to_string())
        .collect())
}

fn filter_dict2items(value: MjValue, kwargs: Kwargs) -> Result<MjValue, MjError> {
    let key_name: String = kwargs
        .get("key_name")
        .ok()
        .unwrap_or_else(|| "key".to_string());
    let value_name: String = kwargs
        .get("value_name")
        .ok()
        .unwrap_or_else(|| "value".to_string());
    let jv = mj_to_json(&value).map_err(|e| mj_err(e.to_string()))?;
    let Value::Object(map) = jv else {
        return Err(mj_err("dict2items requires a dictionary"));
    };
    let mut out = Vec::with_capacity(map.len());
    for (k, v) in map {
        let mut item = Map::new();
        item.insert(key_name.clone(), Value::String(k));
        item.insert(value_name.clone(), v);
        out.push(Value::Object(item));
    }
    Ok(MjValue::from_serialize(&out))
}

fn filter_items2dict(value: MjValue, kwargs: Kwargs) -> Result<MjValue, MjError> {
    let key_name: String = kwargs
        .get("key_name")
        .ok()
        .unwrap_or_else(|| "key".to_string());
    let value_name: String = kwargs
        .get("value_name")
        .ok()
        .unwrap_or_else(|| "value".to_string());
    let jv = mj_to_json(&value).map_err(|e| mj_err(e.to_string()))?;
    let Value::Array(items) = jv else {
        return Err(mj_err("items2dict requires a list"));
    };
    let mut out = Map::new();
    for item in items {
        if let Value::Object(obj) = item {
            if let (Some(Value::String(k)), Some(v)) = (obj.get(&key_name), obj.get(&value_name)) {
                out.insert(k.clone(), v.clone());
            }
        }
    }
    Ok(MjValue::from_serialize(Value::Object(out)))
}

fn filter_unique(value: MjValue) -> Result<MjValue, MjError> {
    let jv = mj_to_json(&value).map_err(|e| mj_err(e.to_string()))?;
    let Value::Array(items) = jv else {
        return Err(mj_err("unique requires a list"));
    };
    let mut out = Vec::new();
    for item in items {
        if !out.contains(&item) {
            out.push(item);
        }
    }
    Ok(MjValue::from_serialize(&out))
}

// ---------- Ansible Tests ----------

fn test_changed(value: MjValue) -> bool {
    value.get_attr("changed").ok().is_some_and(|v| v.is_true())
}

fn test_failed(value: MjValue) -> bool {
    value.get_attr("failed").ok().is_some_and(|v| v.is_true())
}

fn test_skipped(value: MjValue) -> bool {
    value.get_attr("skipped").ok().is_some_and(|v| v.is_true())
}

fn test_succeeded(value: MjValue) -> bool {
    !test_failed(value)
}
