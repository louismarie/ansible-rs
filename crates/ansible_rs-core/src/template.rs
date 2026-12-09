use crate::error::AnsibleError;
use crate::value::{is_jinja_truthy, merge_values, to_ansible_bool, value_to_string};
use base64::engine::general_purpose::STANDARD as BASE64_STD;
use base64::Engine;
use minijinja::value::{Kwargs, Rest};
use minijinja::{
    Environment, Error as MjError, ErrorKind as MjErrorKind, UndefinedBehavior, Value as MjValue,
};
use regex::RegexBuilder;
use serde_json::{Map, Value};
use sha2::{Digest, Sha256, Sha384, Sha512};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Ambient execution context for Jinja2 `lookup()` / `query()` plugins (thread-local per worker).
#[derive(Debug, Clone, Default)]
pub struct LookupContext {
    pub base_dir: Option<PathBuf>,
    pub role_name: Option<String>,
    pub inline_files: BTreeMap<String, String>,
    pub vars: BTreeMap<String, Value>,
    pub depth: usize,
}

thread_local! {
    static ACTIVE_LOOKUP_CTX: RefCell<Option<LookupContext>> = const { RefCell::new(None) };
}

/// RAII guard installing a `LookupContext` on the current thread and restoring the previous one on drop.
pub struct LookupGuard {
    prev: Option<LookupContext>,
}

impl LookupGuard {
    pub fn enter(ctx: LookupContext) -> Self {
        let prev = ACTIVE_LOOKUP_CTX.with(|cell| cell.borrow_mut().replace(ctx));
        Self { prev }
    }
}

impl Drop for LookupGuard {
    fn drop(&mut self) {
        let prev = self.prev.take();
        ACTIVE_LOOKUP_CTX.with(|cell| {
            *cell.borrow_mut() = prev;
        });
    }
}

/// Jinja2 template & expression evaluator with Ansible-compatible filters, tests, and `lookup()` plugins.
pub struct TemplateEngine {
    env: Environment<'static>,
    strict_env: Environment<'static>,
}

impl Default for TemplateEngine {
    fn default() -> Self {
        Self::new()
    }
}

fn configure_env(undefined: UndefinedBehavior) -> Environment<'static> {
    let mut env = Environment::new();
    env.set_undefined_behavior(undefined);
    env.set_keep_trailing_newline(true);
    env.set_trim_blocks(true);

    // Ansible filters
    env.add_filter("default", filter_default);
    env.add_filter("d", filter_default);
    env.add_filter("to_json", filter_to_json);
    env.add_filter("to_nice_json", filter_to_nice_json);
    env.add_filter("to_yaml", filter_to_yaml);
    env.add_filter("to_nice_yaml", filter_to_nice_yaml);
    env.add_filter("from_json", filter_from_json);
    env.add_filter("from_yaml", filter_from_yaml);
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
    env.add_filter("hash", filter_hash);
    env.add_filter("ternary", filter_ternary);
    env.add_filter("flatten", filter_flatten);

    // Ansible tests
    env.add_test("equalto", test_equalto);
    env.add_test("changed", test_changed);
    env.add_test("failed", test_failed);
    env.add_test("skipped", test_skipped);
    env.add_test("succeeded", test_succeeded);
    env.add_test("success", test_succeeded);
    env.add_test("search", test_search);
    env.add_test("match", test_match);
    env.add_test("truthy", test_truthy);
    env.add_test("falsy", test_falsy);

    // Ansible lookup / query / q functions
    env.add_function("lookup", fn_lookup);
    env.add_function("query", fn_query);
    env.add_function("q", fn_query);
    env
}

impl TemplateEngine {
    pub fn new() -> Self {
        Self {
            env: configure_env(UndefinedBehavior::Chainable),
            strict_env: configure_env(UndefinedBehavior::Strict),
        }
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
        let _guard = if may_call_lookup(template) {
            Some(ensure_vars_in_lookup_ctx(vars))
        } else {
            None
        };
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
        let _guard = if may_call_lookup(trimmed) {
            Some(ensure_vars_in_lookup_ctx(vars))
        } else {
            None
        };
        let ctx = MjValue::from_serialize(vars);
        let result = compiled.eval(ctx).map_err(|e| {
            AnsibleError::Template(format!("failed to evaluate expression '{trimmed}': {e}"))
        })?;
        mj_to_json(&result)
    }

    /// Evaluate a list of `when` / `changed_when` / `failed_when` / `until` conditions
    /// (logical AND, matching Ansible 2.22+ strict conditional semantics).
    ///
    /// - Undefined variables raise a typed `AnsibleError::Template` error unless guarded by
    ///   `is defined` / `is not defined` / `default(...)`.
    /// - Non-boolean results (`""`, `0`, `[]`, `{}`, `"false"`, `"no"`, `null`) raise a typed
    ///   error by default (matching `ansible-core 2.22.1`), unless `ANSIBLE_ALLOW_BROKEN_CONDITIONALS`
    ///   is enabled in the environment (in which case Jinja2/Python truthiness is used).
    pub fn eval_when(
        &self,
        conditions: &[Value],
        vars: &BTreeMap<String, Value>,
    ) -> Result<bool, AnsibleError> {
        let allow_broken = allow_broken_conditionals();
        for cond in conditions {
            let truthy = match cond {
                Value::Bool(b) => *b,
                Value::String(expr) => {
                    let trimmed = strip_mustache_wrapper(expr.trim());
                    let use_chainable = expr_uses_undefined_guard(trimmed);
                    let target_env = if use_chainable {
                        &self.env
                    } else {
                        &self.strict_env
                    };
                    let compiled = target_env.compile_expression(trimmed).map_err(|e| {
                        AnsibleError::Template(format!(
                            "failed to compile expression '{trimmed}': {e}"
                        ))
                    })?;
                    let _guard = if may_call_lookup(trimmed) {
                        Some(ensure_vars_in_lookup_ctx(vars))
                    } else {
                        None
                    };
                    let ctx = MjValue::from_serialize(vars);
                    let mj_val = compiled.eval(ctx).map_err(|e| {
                        AnsibleError::Template(format!(
                            "error while evaluating conditional '{trimmed}': {e}"
                        ))
                    })?;
                    if mj_val.is_undefined() {
                        return Err(AnsibleError::Template(format!(
                            "error while evaluating conditional '{trimmed}': variable is undefined"
                        )));
                    }
                    let evaluated = mj_to_json(&mj_val)?;
                    eval_conditional_value(&evaluated, trimmed, allow_broken)?
                }
                other => eval_conditional_value(other, &value_to_string(other), allow_broken)?,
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

fn allow_broken_conditionals() -> bool {
    std::env::var("ANSIBLE_ALLOW_BROKEN_CONDITIONALS")
        .ok()
        .is_some_and(|v| to_ansible_bool(&Value::String(v)))
}

fn expr_uses_undefined_guard(expr: &str) -> bool {
    expr.contains("defined")
        || expr.contains("undefined")
        || expr.contains("default")
        || expr.contains("| d(")
        || expr.contains("|d(")
}

fn eval_conditional_value(
    val: &Value,
    expr: &str,
    allow_broken: bool,
) -> Result<bool, AnsibleError> {
    if let Value::Bool(b) = val {
        return Ok(*b);
    }
    if allow_broken {
        return Ok(is_jinja_truthy(val));
    }
    let type_name = match val {
        Value::Null => "NoneType",
        Value::Bool(_) => "bool",
        Value::Number(_) => "number",
        Value::String(_) => "str",
        Value::Array(_) => "list",
        Value::Object(_) => "dict",
    };
    Err(AnsibleError::Template(format!(
        "conditional '{expr}' must evaluate to a boolean result, got value of type '{type_name}'"
    )))
}

fn may_call_lookup(s: &str) -> bool {
    s.contains("lookup(") || s.contains("query(") || s.contains("q(")
}

/// Ensure the thread-local lookup context carries the latest `vars` (preserving `base_dir` / `role_name` / `inline_files`).
fn ensure_vars_in_lookup_ctx(vars: &BTreeMap<String, Value>) -> LookupGuard {
    let mut next = ACTIVE_LOOKUP_CTX
        .with(|cell| cell.borrow().clone())
        .unwrap_or_default();
    next.vars = vars.clone();
    LookupGuard::enter(next)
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

// ---------- Ansible Lookup Plugins (`lookup()` / `query()` / `q()`) ----------

fn fn_lookup(plugin: String, rest: Rest<MjValue>, kwargs: Kwargs) -> Result<MjValue, MjError> {
    let wantlist: bool = kwargs.get("wantlist").ok().unwrap_or(false);
    eval_lookup_plugin(&plugin, &rest.0, &kwargs, wantlist)
}

fn fn_query(plugin: String, rest: Rest<MjValue>, kwargs: Kwargs) -> Result<MjValue, MjError> {
    eval_lookup_plugin(&plugin, &rest.0, &kwargs, true)
}

fn eval_lookup_plugin(
    raw_plugin: &str,
    terms: &[MjValue],
    kwargs: &Kwargs,
    wantlist: bool,
) -> Result<MjValue, MjError> {
    let plugin = raw_plugin
        .strip_prefix("ansible.builtin.")
        .or_else(|| raw_plugin.strip_prefix("ansible.legacy."))
        .unwrap_or(raw_plugin);

    let ctx = ACTIVE_LOOKUP_CTX
        .with(|cell| cell.borrow().clone())
        .unwrap_or_default();

    let results: Vec<Value> = match plugin {
        "env" => lookup_env(terms, kwargs)?,
        "file" => lookup_file(terms, kwargs, &ctx)?,
        "template" => lookup_template(terms, &ctx)?,
        "lines" => lookup_lines(terms)?,
        "first_found" => lookup_first_found(terms, kwargs, &ctx)?,
        other => {
            return Err(mj_err(format!("unsupported lookup plugin '{other}'")));
        }
    };

    if wantlist {
        Ok(MjValue::from_serialize(&results))
    } else if results.is_empty() {
        Ok(MjValue::from(""))
    } else if results.len() == 1 {
        Ok(MjValue::from_serialize(&results[0]))
    } else {
        let joined: Vec<String> = results.iter().map(value_to_string).collect();
        Ok(MjValue::from(joined.join(",")))
    }
}

fn lookup_env(terms: &[MjValue], kwargs: &Kwargs) -> Result<Vec<Value>, MjError> {
    let default_val: Option<MjValue> = kwargs.get("default").ok().flatten();
    let default_json = match default_val {
        Some(v) => Some(mj_to_json(&v).map_err(|e| mj_err(e.to_string()))?),
        None => None,
    };
    let mut out = Vec::with_capacity(terms.len());
    for t in terms {
        let name = t.to_string();
        match std::env::var(&name) {
            Ok(val) => out.push(Value::String(val)),
            Err(_) => {
                if let Some(def) = &default_json {
                    out.push(def.clone());
                } else {
                    out.push(Value::String(String::new()));
                }
            }
        }
    }
    Ok(out)
}

fn lookup_file(
    terms: &[MjValue],
    kwargs: &Kwargs,
    ctx: &LookupContext,
) -> Result<Vec<Value>, MjError> {
    let rstrip: bool = kwargs.get("rstrip").ok().unwrap_or(true);
    let lstrip: bool = kwargs.get("lstrip").ok().unwrap_or(false);
    let mut out = Vec::with_capacity(terms.len());
    for t in terms {
        let spec = t.to_string();
        let Some(mut content) = resolve_lookup_file_content(&spec, "files", ctx)? else {
            return Err(mj_err(format!("lookup('file') could not find '{spec}'")));
        };
        if rstrip {
            content = content.trim_end().to_string();
        }
        if lstrip {
            content = content.trim_start().to_string();
        }
        out.push(Value::String(content));
    }
    Ok(out)
}

fn lookup_template(terms: &[MjValue], ctx: &LookupContext) -> Result<Vec<Value>, MjError> {
    if ctx.depth >= 16 {
        return Err(mj_err("lookup('template') recursion depth limit exceeded"));
    }
    let engine = TemplateEngine::new();
    let mut nested_ctx = ctx.clone();
    nested_ctx.depth += 1;
    let _guard = LookupGuard::enter(nested_ctx);

    let mut out = Vec::with_capacity(terms.len());
    for t in terms {
        let spec = t.to_string();
        let Some(src) = resolve_lookup_file_content(&spec, "templates", ctx)? else {
            return Err(mj_err(format!(
                "lookup('template') could not find '{spec}'"
            )));
        };
        let rendered = engine
            .render_str(&src, &ctx.vars)
            .map_err(|e| mj_err(format!("lookup('template') failed for '{spec}': {e}")))?;
        out.push(Value::String(rendered));
    }
    Ok(out)
}

fn lookup_lines(terms: &[MjValue]) -> Result<Vec<Value>, MjError> {
    let mut out = Vec::new();
    for t in terms {
        let cmd_str = t.to_string();
        let output = Command::new("sh")
            .arg("-c")
            .arg(&cmd_str)
            .output()
            .map_err(|e| mj_err(format!("lookup('lines') command failed: {e}")))?;
        if !output.status.success() {
            return Err(mj_err(format!(
                "lookup('lines') command '{}' returned rc={:?}",
                cmd_str,
                output.status.code()
            )));
        }
        let stdout = String::from_utf8_lossy(&output.stdout);
        for line in stdout.lines() {
            out.push(Value::String(line.to_string()));
        }
    }
    Ok(out)
}

fn lookup_first_found(
    terms: &[MjValue],
    kwargs: &Kwargs,
    ctx: &LookupContext,
) -> Result<Vec<Value>, MjError> {
    let mut skip: bool = kwargs.get("skip").ok().unwrap_or(false);
    let mut candidates: Vec<String> = Vec::new();
    let mut search_paths: Vec<String> = Vec::new();

    // Optional kwargs `files` / `paths`
    if let Ok(Some(fv)) = kwargs.get::<Option<MjValue>>("files") {
        let jv = mj_to_json(&fv).map_err(|e| mj_err(e.to_string()))?;
        collect_string_list(&jv, &mut candidates);
    }
    if let Ok(Some(pv)) = kwargs.get::<Option<MjValue>>("paths") {
        let jv = mj_to_json(&pv).map_err(|e| mj_err(e.to_string()))?;
        collect_string_list(&jv, &mut search_paths);
    }

    for t in terms {
        let jv = mj_to_json(t).map_err(|e| mj_err(e.to_string()))?;
        match jv {
            Value::String(s) => candidates.push(s),
            Value::Array(arr) => {
                for item in arr {
                    match item {
                        Value::String(s) => candidates.push(s),
                        Value::Object(map) => {
                            if let Some(sk) = map.get("skip").and_then(|v| v.as_bool()) {
                                skip = sk;
                            }
                            if let Some(f) = map.get("files") {
                                collect_string_list(f, &mut candidates);
                            }
                            if let Some(p) = map.get("paths") {
                                collect_string_list(p, &mut search_paths);
                            }
                        }
                        other => candidates.push(value_to_string(&other)),
                    }
                }
            }
            Value::Object(map) => {
                if let Some(sk) = map.get("skip").and_then(|v| v.as_bool()) {
                    skip = sk;
                }
                if let Some(f) = map.get("files") {
                    collect_string_list(f, &mut candidates);
                }
                if let Some(p) = map.get("paths") {
                    collect_string_list(p, &mut search_paths);
                }
            }
            other => candidates.push(value_to_string(&other)),
        }
    }

    // Expand Cartesian product of (paths x files) if `paths` was provided; otherwise search `candidates` directly.
    let mut expanded: Vec<String> = Vec::new();
    if search_paths.is_empty() {
        expanded = candidates;
    } else {
        for p in &search_paths {
            let trimmed_p = p.trim_end_matches('/');
            for f in &candidates {
                if trimmed_p.is_empty() {
                    expanded.push(f.clone());
                } else {
                    expanded.push(format!("{trimmed_p}/{f}"));
                }
            }
        }
    }

    for cand in expanded {
        if let Some(found) = find_lookup_file_path(&cand, ctx) {
            return Ok(vec![Value::String(found)]);
        }
    }

    if skip {
        Ok(Vec::new())
    } else {
        Err(mj_err(
            "lookup('first_found'): no file was found when using first_found",
        ))
    }
}

fn collect_string_list(val: &Value, out: &mut Vec<String>) {
    match val {
        Value::String(s) => out.push(s.clone()),
        Value::Array(arr) => {
            for item in arr {
                collect_string_list(item, out);
            }
        }
        Value::Null => {}
        other => out.push(value_to_string(other)),
    }
}

fn find_lookup_file_path(spec: &str, ctx: &LookupContext) -> Option<String> {
    if let Some(role) = &ctx.role_name {
        for sub in ["files", "templates", "vars"] {
            let key = format!("roles/{role}/{sub}/{spec}");
            if ctx.inline_files.contains_key(&key) {
                return Some(key);
            }
        }
    }
    if ctx.inline_files.contains_key(spec) {
        return Some(spec.to_string());
    }
    for sub in ["files", "templates"] {
        let key = format!("{sub}/{spec}");
        if ctx.inline_files.contains_key(&key) {
            return Some(key);
        }
    }
    let p = Path::new(spec);
    if p.is_absolute() && p.is_file() {
        return Some(p.display().to_string());
    }
    if let Some(base) = &ctx.base_dir {
        if let Some(role) = &ctx.role_name {
            for sub in ["files", "templates", "vars"] {
                let rp = base.join("roles").join(role).join(sub).join(p);
                if rp.is_file() {
                    return Some(rp.display().to_string());
                }
            }
        }
        let direct = base.join(p);
        if direct.is_file() {
            return Some(direct.display().to_string());
        }
        for sub in ["files", "templates"] {
            let sp = base.join(sub).join(p);
            if sp.is_file() {
                return Some(sp.display().to_string());
            }
        }
    }
    if p.is_file() {
        return Some(p.display().to_string());
    }
    None
}

fn resolve_lookup_file_content(
    spec: &str,
    preferred_subdir: &str,
    ctx: &LookupContext,
) -> Result<Option<String>, MjError> {
    let alt_subdir = if preferred_subdir == "templates" {
        "files"
    } else {
        "templates"
    };
    if let Some(role) = &ctx.role_name {
        for sub in [preferred_subdir, alt_subdir] {
            let key = format!("roles/{role}/{sub}/{spec}");
            if let Some(content) = ctx.inline_files.get(&key) {
                return Ok(Some(content.clone()));
            }
        }
    }
    if let Some(content) = ctx.inline_files.get(spec) {
        return Ok(Some(content.clone()));
    }
    for sub in [preferred_subdir, alt_subdir] {
        let key = format!("{sub}/{spec}");
        if let Some(content) = ctx.inline_files.get(&key) {
            return Ok(Some(content.clone()));
        }
    }
    let p = Path::new(spec);
    if p.is_absolute() {
        if p.is_file() {
            let text = fs::read_to_string(p)
                .map_err(|e| mj_err(format!("failed reading '{}': {e}", p.display())))?;
            return Ok(Some(text));
        }
        return Ok(None);
    }
    if let Some(base) = &ctx.base_dir {
        if let Some(role) = &ctx.role_name {
            for sub in [preferred_subdir, alt_subdir] {
                let rp = base.join("roles").join(role).join(sub).join(p);
                if rp.is_file() {
                    let text = fs::read_to_string(&rp)
                        .map_err(|e| mj_err(format!("failed reading '{}': {e}", rp.display())))?;
                    return Ok(Some(text));
                }
            }
        }
        for candidate in [
            base.join(p),
            base.join(preferred_subdir).join(p),
            base.join(alt_subdir).join(p),
        ] {
            if candidate.is_file() {
                let text = fs::read_to_string(&candidate).map_err(|e| {
                    mj_err(format!("failed reading '{}': {e}", candidate.display()))
                })?;
                return Ok(Some(text));
            }
        }
    }
    if p.is_file() {
        let text = fs::read_to_string(p)
            .map_err(|e| mj_err(format!("failed reading '{}': {e}", p.display())))?;
        return Ok(Some(text));
    }
    Ok(None)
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

fn filter_to_nice_yaml(
    value: MjValue,
    indent: Option<usize>,
    kwargs: Kwargs,
) -> Result<String, MjError> {
    let kw_indent: Option<usize> = kwargs.get("indent").ok().flatten();
    let spaces = indent.or(kw_indent).unwrap_or(4).max(1);
    let jv = mj_to_json(&value).map_err(|e| mj_err(e.to_string()))?;
    let mut out = String::new();
    write_nice_yaml(&jv, 0, spaces, &mut out);
    if !out.ends_with('\n') {
        out.push('\n');
    }
    Ok(out)
}

fn yaml_scalar_str(s: &str) -> String {
    if s.is_empty() {
        return "''".to_string();
    }
    let lower = s.to_ascii_lowercase();
    let reserved = matches!(
        lower.as_str(),
        "true" | "false" | "null" | "~" | "yes" | "no" | "on" | "off"
    );
    let looks_numeric = s.parse::<f64>().is_ok() || s.starts_with("0x") || s.starts_with("0o");
    let has_special = s.chars().any(|c| {
        matches!(
            c,
            ':' | '#'
                | '{'
                | '}'
                | '['
                | ']'
                | ','
                | '&'
                | '*'
                | '!'
                | '|'
                | '>'
                | '\''
                | '"'
                | '%'
                | '@'
                | '`'
                | '\n'
                | '\r'
                | '\t'
        )
    }) || s.starts_with(' ')
        || s.ends_with(' ')
        || s.starts_with('-')
        || s.starts_with('?');
    if reserved || looks_numeric || has_special {
        let escaped = s
            .replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('\n', "\\n")
            .replace('\r', "\\r")
            .replace('\t', "\\t");
        format!("\"{escaped}\"")
    } else {
        s.to_string()
    }
}

fn write_nice_yaml(val: &Value, depth: usize, indent: usize, out: &mut String) {
    let pad = " ".repeat(depth * indent);
    match val {
        Value::Null => out.push_str("null\n"),
        Value::Bool(b) => {
            out.push_str(if *b { "true\n" } else { "false\n" });
        }
        Value::Number(n) => {
            out.push_str(&n.to_string());
            out.push('\n');
        }
        Value::String(s) => {
            out.push_str(&yaml_scalar_str(s));
            out.push('\n');
        }
        Value::Array(arr) => {
            if arr.is_empty() {
                out.push_str("[]\n");
                return;
            }
            for item in arr {
                match item {
                    Value::Object(map) if !map.is_empty() => {
                        let mut first = true;
                        for (k, v) in map {
                            if first {
                                out.push_str(&format!("{pad}- {}: ", yaml_scalar_str(k)));
                                first = false;
                            } else {
                                out.push_str(&format!("{pad}  {}: ", yaml_scalar_str(k)));
                            }
                            match v {
                                Value::Object(m) if !m.is_empty() => {
                                    out.push('\n');
                                    write_nice_yaml(v, depth + 1, indent, out);
                                }
                                Value::Array(a) if !a.is_empty() => {
                                    out.push('\n');
                                    write_nice_yaml(v, depth + 1, indent, out);
                                }
                                _ => write_nice_yaml(v, 0, indent, out),
                            }
                        }
                    }
                    Value::Array(sub) if !sub.is_empty() => {
                        out.push_str(&format!("{pad}-\n"));
                        write_nice_yaml(item, depth + 1, indent, out);
                    }
                    _ => {
                        out.push_str(&format!("{pad}- "));
                        write_nice_yaml(item, 0, indent, out);
                    }
                }
            }
        }
        Value::Object(map) => {
            if map.is_empty() {
                out.push_str("{}\n");
                return;
            }
            for (k, v) in map {
                out.push_str(&format!("{pad}{}:", yaml_scalar_str(k)));
                match v {
                    Value::Object(m) if !m.is_empty() => {
                        out.push('\n');
                        write_nice_yaml(v, depth + 1, indent, out);
                    }
                    Value::Array(a) if !a.is_empty() => {
                        out.push('\n');
                        write_nice_yaml(v, depth + 1, indent, out);
                    }
                    _ => {
                        out.push(' ');
                        write_nice_yaml(v, 0, indent, out);
                    }
                }
            }
        }
    }
}

fn filter_from_json(value: String) -> Result<MjValue, MjError> {
    let parsed: Value =
        serde_json::from_str(&value).map_err(|e| mj_err(format!("from_json error: {e}")))?;
    Ok(MjValue::from_serialize(&parsed))
}

fn filter_from_yaml(value: String) -> Result<MjValue, MjError> {
    let parsed: Value =
        serde_yaml::from_str(&value).map_err(|e| mj_err(format!("from_yaml error: {e}")))?;
    Ok(MjValue::from_serialize(&parsed))
}

fn filter_b64encode(value: String) -> String {
    BASE64_STD.encode(value.as_bytes())
}

fn filter_b64decode(value: String) -> Result<String, MjError> {
    let compact: String = value.chars().filter(|c| !c.is_whitespace()).collect();
    let bytes = BASE64_STD
        .decode(compact.as_bytes())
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
    let rust_rep = convert_backreferences(&rep);
    Ok(re.replace_all(&value, rust_rep.as_str()).into_owned())
}

fn convert_backreferences(rep: &str) -> String {
    let mut out = String::with_capacity(rep.len());
    let chars: Vec<char> = rep.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let ch = chars.get(i).copied().unwrap_or_default();
        if ch == '\\' && i + 1 < chars.len() {
            let next = chars.get(i + 1).copied().unwrap_or_default();
            if next.is_ascii_digit() {
                out.push_str("${");
                i += 1;
                while let Some(&d) = chars.get(i) {
                    if d.is_ascii_digit() {
                        out.push(d);
                        i += 1;
                    } else {
                        break;
                    }
                }
                out.push('}');
                continue;
            }
            if next == 'g' && chars.get(i + 2) == Some(&'<') {
                if let Some(close_rel) = chars
                    .get(i + 3..)
                    .and_then(|s| s.iter().position(|&c| c == '>'))
                {
                    let group_name: String = chars
                        .get(i + 3..i + 3 + close_rel)
                        .unwrap_or(&[])
                        .iter()
                        .collect();
                    out.push_str("${");
                    out.push_str(&group_name);
                    out.push('}');
                    i += 3 + close_rel + 1;
                    continue;
                }
            }
        }
        out.push(ch);
        i += 1;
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

fn filter_regex_search(
    value: String,
    pattern: String,
    rest: Rest<MjValue>,
    kwargs: Kwargs,
) -> Result<MjValue, MjError> {
    let ignorecase: bool = kwargs.get("ignorecase").ok().unwrap_or(false);
    let multiline: bool = kwargs.get("multiline").ok().unwrap_or(false);
    let re = RegexBuilder::new(&pattern)
        .case_insensitive(ignorecase)
        .multi_line(multiline)
        .build()
        .map_err(|e| mj_err(format!("regex_search invalid regex '{pattern}': {e}")))?;
    let Some(caps) = re.captures(&value) else {
        return Ok(MjValue::from(()));
    };
    if rest.0.is_empty() {
        return Ok(match caps.get(0) {
            Some(m) => MjValue::from(m.as_str()),
            None => MjValue::from(()),
        });
    }
    let mut groups = Vec::with_capacity(rest.0.len());
    for sel in &rest.0 {
        let s = sel.to_string();
        if let Some(num_str) = s.strip_prefix('\\') {
            if let Some(named) = num_str.strip_prefix("g<").and_then(|r| r.strip_suffix('>')) {
                let val = caps
                    .name(named)
                    .map(|m| Value::String(m.as_str().to_string()))
                    .unwrap_or(Value::Null);
                groups.push(val);
            } else if let Ok(idx) = num_str.parse::<usize>() {
                let val = caps
                    .get(idx)
                    .map(|m| Value::String(m.as_str().to_string()))
                    .unwrap_or(Value::Null);
                groups.push(val);
            }
        }
    }
    Ok(MjValue::from_serialize(&groups))
}

fn filter_regex_findall(
    value: String,
    pattern: String,
    kwargs: Kwargs,
) -> Result<MjValue, MjError> {
    let ignorecase: bool = kwargs.get("ignorecase").ok().unwrap_or(false);
    let multiline: bool = kwargs.get("multiline").ok().unwrap_or(false);
    let re = RegexBuilder::new(&pattern)
        .case_insensitive(ignorecase)
        .multi_line(multiline)
        .build()
        .map_err(|e| mj_err(format!("regex_findall invalid regex '{pattern}': {e}")))?;
    let num_groups = re.captures_len().saturating_sub(1);
    if num_groups == 0 {
        let out: Vec<String> = re
            .find_iter(&value)
            .map(|m| m.as_str().to_string())
            .collect();
        Ok(MjValue::from_serialize(&out))
    } else if num_groups == 1 {
        let out: Vec<String> = re
            .captures_iter(&value)
            .map(|c| c.get(1).map(|m| m.as_str().to_string()).unwrap_or_default())
            .collect();
        Ok(MjValue::from_serialize(&out))
    } else {
        let out: Vec<Vec<String>> = re
            .captures_iter(&value)
            .map(|c| {
                (1..=num_groups)
                    .map(|i| c.get(i).map(|m| m.as_str().to_string()).unwrap_or_default())
                    .collect()
            })
            .collect();
        Ok(MjValue::from_serialize(&out))
    }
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

fn filter_unique(value: MjValue, kwargs: Kwargs) -> Result<MjValue, MjError> {
    let case_sensitive: bool = kwargs.get("case_sensitive").ok().unwrap_or(true);
    let jv = mj_to_json(&value).map_err(|e| mj_err(e.to_string()))?;
    let Value::Array(items) = jv else {
        return Err(mj_err("unique requires a list"));
    };
    let mut out: Vec<Value> = Vec::new();
    for item in items {
        let already = if case_sensitive {
            out.contains(&item)
        } else if let Value::String(ref s) = item {
            out.iter()
                .any(|existing| matches!(existing, Value::String(es) if es.eq_ignore_ascii_case(s)))
        } else {
            out.contains(&item)
        };
        if !already {
            out.push(item);
        }
    }
    Ok(MjValue::from_serialize(&out))
}

fn filter_hash(value: String, algo: Option<String>) -> Result<String, MjError> {
    let kind = algo.unwrap_or_else(|| "sha1".to_string());
    match kind.to_ascii_lowercase().as_str() {
        "sha256" => Ok(hex::encode(Sha256::digest(value.as_bytes()))),
        "sha384" => Ok(hex::encode(Sha384::digest(value.as_bytes()))),
        "sha512" => Ok(hex::encode(Sha512::digest(value.as_bytes()))),
        other => Err(mj_err(format!("unsupported hash algorithm '{other}'"))),
    }
}

fn filter_ternary(
    value: MjValue,
    true_val: MjValue,
    false_val: MjValue,
    none_val: Option<MjValue>,
) -> MjValue {
    if (value.is_none() || value.is_undefined()) && none_val.is_some() {
        return none_val.unwrap_or(false_val);
    }
    if value.is_true() {
        true_val
    } else {
        false_val
    }
}

fn flatten_recursive(
    items: &[Value],
    levels: Option<usize>,
    skip_nulls: bool,
    out: &mut Vec<Value>,
) {
    for item in items {
        if skip_nulls && item.is_null() {
            continue;
        }
        match item {
            Value::Array(sub) => match levels {
                Some(0) => out.push(item.clone()),
                Some(n) => flatten_recursive(sub, Some(n - 1), skip_nulls, out),
                None => flatten_recursive(sub, None, skip_nulls, out),
            },
            other => out.push(other.clone()),
        }
    }
}

fn filter_flatten(
    value: MjValue,
    levels: Option<usize>,
    kwargs: Kwargs,
) -> Result<MjValue, MjError> {
    let kw_levels: Option<usize> = kwargs.get("levels").ok().flatten();
    let effective_levels = levels.or(kw_levels);
    let skip_nulls: bool = kwargs.get("skip_nulls").ok().unwrap_or(true);
    let jv = mj_to_json(&value).map_err(|e| mj_err(e.to_string()))?;
    let Value::Array(items) = jv else {
        return Err(mj_err("flatten requires a list"));
    };
    let mut out = Vec::new();
    flatten_recursive(&items, effective_levels, skip_nulls, &mut out);
    Ok(MjValue::from_serialize(&out))
}

// ---------- Ansible Tests ----------

fn test_equalto(a: MjValue, b: MjValue) -> bool {
    a == b
}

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

fn test_search(value: String, pattern: String) -> Result<bool, MjError> {
    let re = RegexBuilder::new(&pattern)
        .build()
        .map_err(|e| mj_err(format!("search invalid regex '{pattern}': {e}")))?;
    Ok(re.is_match(&value))
}

fn test_match(value: String, pattern: String) -> Result<bool, MjError> {
    let anchored = format!("^(?:{pattern})");
    let re = RegexBuilder::new(&anchored)
        .build()
        .map_err(|e| mj_err(format!("match invalid regex '{pattern}': {e}")))?;
    Ok(re.is_match(&value))
}

fn test_truthy(value: MjValue, kwargs: Kwargs) -> bool {
    let convert_bool: bool = kwargs.get("convert_bool").ok().unwrap_or(false);
    mj_to_json(&value).is_ok_and(|j| {
        if convert_bool {
            to_ansible_bool(&j)
        } else {
            is_jinja_truthy(&j)
        }
    })
}

fn test_falsy(value: MjValue, kwargs: Kwargs) -> bool {
    !test_truthy(value, kwargs)
}
