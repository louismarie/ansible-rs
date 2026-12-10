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
    pub roles_paths: Vec<PathBuf>,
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
    env.add_filter("subelements", filter_subelements);
    env.add_filter("json_query", filter_json_query);
    env.add_filter("product", filter_product);
    env.add_filter("zip", filter_zip);
    env.add_filter("zip_longest", filter_zip_longest);
    env.add_filter("splitext", filter_splitext);
    env.add_filter("expanduser", filter_expanduser);
    env.add_filter("realpath", filter_realpath);
    env.add_filter("relpath", filter_relpath);
    env.add_filter("urlsplit", filter_urlsplit);
    env.add_filter("human_to_bytes", filter_human_to_bytes);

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
    env.add_test("version", test_version);
    env.add_test("version_compare", test_version);

    // Ansible lookup / query / q functions
    env.add_function("lookup", fn_lookup);
    env.add_function("query", fn_query);
    env.add_function("q", fn_query);

    // Common Python string methods used in Ansible Jinja2 expressions
    env.set_unknown_method_callback(|_state, value, method, args| {
        if let Some(s) = value.as_str() {
            match method {
                "startswith" => {
                    let prefix = args.first().map(|v| v.to_string()).unwrap_or_default();
                    return Ok(MjValue::from(s.starts_with(&prefix)));
                }
                "endswith" => {
                    let suffix = args.first().map(|v| v.to_string()).unwrap_or_default();
                    return Ok(MjValue::from(s.ends_with(&suffix)));
                }
                "strip" => {
                    let trimmed = match args.first() {
                        Some(v) => {
                            let chars = v.to_string();
                            s.trim_matches(|c| chars.contains(c))
                        }
                        None => s.trim(),
                    };
                    return Ok(MjValue::from(trimmed));
                }
                "lstrip" => {
                    let trimmed = match args.first() {
                        Some(v) => {
                            let chars = v.to_string();
                            s.trim_start_matches(|c| chars.contains(c))
                        }
                        None => s.trim_start(),
                    };
                    return Ok(MjValue::from(trimmed));
                }
                "rstrip" => {
                    let trimmed = match args.first() {
                        Some(v) => {
                            let chars = v.to_string();
                            s.trim_end_matches(|c| chars.contains(c))
                        }
                        None => s.trim_end(),
                    };
                    return Ok(MjValue::from(trimmed));
                }
                "lower" => return Ok(MjValue::from(s.to_lowercase())),
                "upper" => return Ok(MjValue::from(s.to_uppercase())),
                "split" => {
                    let parts: Vec<String> = match args.first() {
                        Some(v) if !v.is_none() => {
                            let sep = v.to_string();
                            s.split(&sep).map(String::from).collect()
                        }
                        _ => s.split_whitespace().map(String::from).collect(),
                    };
                    return Ok(MjValue::from_serialize(&parts));
                }
                "replace" => {
                    let old = args.first().map(|v| v.to_string()).unwrap_or_default();
                    let new = args.get(1).map(|v| v.to_string()).unwrap_or_default();
                    return Ok(MjValue::from(s.replace(&old, &new)));
                }
                "isdigit" => {
                    return Ok(MjValue::from(
                        !s.is_empty() && s.chars().all(|c| c.is_ascii_digit()),
                    ));
                }
                _ => {}
            }
        }
        Err(MjError::from(MjErrorKind::UnknownMethod))
    });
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
        let normalized_tpl = normalize_fqcn_in_template(template);
        let tpl = normalized_tpl.as_str();
        let _guard = if may_call_lookup(tpl) {
            Some(ensure_vars_in_lookup_ctx(vars))
        } else {
            None
        };
        let ctx = MjValue::from_serialize(vars);
        self.env
            .render_str(tpl, ctx)
            .map_err(|e| AnsibleError::Template(format!("failed to render template: {e}")))
    }

    /// Evaluate a Jinja2 expression (without `{{ }}`) and return a typed `serde_json::Value`.
    pub fn eval_expr(
        &self,
        expr: &str,
        vars: &BTreeMap<String, Value>,
    ) -> Result<Value, AnsibleError> {
        let trimmed_raw = strip_mustache_wrapper(expr.trim());
        let normalized = normalize_fqcn_in_expr(trimmed_raw);
        let trimmed = normalized.as_str();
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
                    let trimmed_raw = strip_mustache_wrapper(expr.trim());
                    let normalized = normalize_fqcn_in_expr(trimmed_raw);
                    let trimmed = normalized.as_str();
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

/// If `s` (ignoring horizontal surrounding whitespace, with NO newlines) is a single `{{ expr }}`
/// with no other template tags, returns `Some(expr)`.
/// Strings containing newlines (e.g. `"{{ var }}\n"`) must render as template strings so trailing
/// newlines are preserved identically to upstream Ansible/Jinja2.
fn extract_single_mustache(s: &str) -> Option<&str> {
    if s.contains('\n') || s.contains('\r') {
        return None;
    }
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
    if let Some(role) = &ctx.role_name {
        for rdir in &ctx.roles_paths {
            for sub in ["files", "templates", "vars"] {
                let rp = rdir.join(role).join(sub).join(p);
                if rp.is_file() {
                    return Some(rp.display().to_string());
                }
            }
        }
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
    if let Some(role) = &ctx.role_name {
        for rdir in &ctx.roles_paths {
            for sub in [preferred_subdir, alt_subdir] {
                let rp = rdir.join(role).join(sub).join(p);
                if rp.is_file() {
                    let text = fs::read_to_string(&rp)
                        .map_err(|e| mj_err(format!("failed reading '{}': {e}", rp.display())))?;
                    return Ok(Some(text));
                }
            }
        }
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

// ---------- FQCN Filter / Test Normalization ----------

const FQCN_PREFIXES: [&str; 4] = [
    "ansible.builtin.",
    "ansible.legacy.",
    "community.general.",
    "ansible.posix.",
];

/// Rewrite Ansible FQCN filter/test names (e.g. `| ansible.builtin.subelements(...)` or
/// `is ansible.builtin.version(...)`) outside string literals into their short names for MiniJinja.
fn normalize_fqcn_in_expr(expr: &str) -> String {
    if !FQCN_PREFIXES.iter().any(|p| expr.contains(p)) {
        return expr.to_string();
    }
    let bytes = expr.as_bytes();
    let mut out = String::with_capacity(expr.len());
    let mut i = 0;
    let mut in_single = false;
    let mut in_double = false;
    while i < bytes.len() {
        let b = bytes.get(i).copied().unwrap_or_default();
        if in_single {
            if b == b'\\' && i + 1 < bytes.len() {
                if let Some(s) = expr.get(i..i + 2) {
                    out.push_str(s);
                }
                i += 2;
                continue;
            }
            if b == b'\'' {
                in_single = false;
            }
            if let Some(ch) = expr.get(i..).and_then(|s| s.chars().next()) {
                out.push(ch);
                i += ch.len_utf8();
            } else {
                break;
            }
            continue;
        }
        if in_double {
            if b == b'\\' && i + 1 < bytes.len() {
                if let Some(s) = expr.get(i..i + 2) {
                    out.push_str(s);
                }
                i += 2;
                continue;
            }
            if b == b'"' {
                in_double = false;
            }
            if let Some(ch) = expr.get(i..).and_then(|s| s.chars().next()) {
                out.push(ch);
                i += ch.len_utf8();
            } else {
                break;
            }
            continue;
        }
        if b == b'\'' {
            in_single = true;
            out.push('\'');
            i += 1;
            continue;
        }
        if b == b'"' {
            in_double = true;
            out.push('"');
            i += 1;
            continue;
        }
        if let Some(rest) = expr.get(i..) {
            let mut stripped = false;
            for prefix in FQCN_PREFIXES {
                if rest.starts_with(prefix) {
                    // Only strip when preceded by boundary (pipe, whitespace, start)
                    let prev_ok = i == 0
                        || bytes
                            .get(i - 1)
                            .copied()
                            .is_some_and(|pb| pb.is_ascii_whitespace() || pb == b'|' || pb == b'(');
                    if prev_ok {
                        i += prefix.len();
                        stripped = true;
                        break;
                    }
                }
            }
            if stripped {
                continue;
            }
            if let Some(ch) = rest.chars().next() {
                out.push(ch);
                i += ch.len_utf8();
            } else {
                break;
            }
        } else {
            break;
        }
    }
    out
}

fn normalize_fqcn_in_template(template: &str) -> String {
    if !FQCN_PREFIXES.iter().any(|p| template.contains(p)) {
        return template.to_string();
    }
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while !rest.is_empty() {
        let next_expr = rest.find("{{");
        let next_stmt = rest.find("{%");
        let next_tag = match (next_expr, next_stmt) {
            (Some(a), Some(b)) => {
                if a <= b {
                    Some((a, "}}"))
                } else {
                    Some((b, "%}"))
                }
            }
            (Some(a), None) => Some((a, "}}")),
            (None, Some(b)) => Some((b, "%}")),
            (None, None) => None,
        };
        let Some((pos, close_delim)) = next_tag else {
            out.push_str(rest);
            break;
        };
        if let Some(before) = rest.get(..pos + 2) {
            out.push_str(before);
        }
        let after_open = rest.get(pos + 2..).unwrap_or("");
        if let Some(end_rel) = after_open.find(close_delim) {
            let inner = after_open.get(..end_rel).unwrap_or("");
            out.push_str(&normalize_fqcn_in_expr(inner));
            out.push_str(close_delim);
            rest = after_open.get(end_rel + 2..).unwrap_or("");
        } else {
            out.push_str(after_open);
            break;
        }
    }
    out
}

// ---------- Pass 8 Ansible Filters ----------

fn extract_nested_subelement(
    obj: &Map<String, Value>,
    key_path: &str,
    skip_missing: bool,
) -> Result<Vec<Value>, MjError> {
    let parts: Vec<&str> = key_path.split('.').collect();
    let mut current: Option<&Value> = None;
    for (idx, part) in parts.iter().enumerate() {
        let next = if idx == 0 {
            obj.get(*part)
        } else {
            current
                .and_then(|v| v.as_object())
                .and_then(|m| m.get(*part))
        };
        match next {
            Some(v) => current = Some(v),
            None => {
                if skip_missing {
                    return Ok(Vec::new());
                }
                return Err(mj_err(format!(
                    "subelements: could not find '{key_path}' key in iterated item"
                )));
            }
        }
    }
    match current {
        Some(Value::Array(items)) => Ok(items.clone()),
        Some(Value::Null) if skip_missing => Ok(Vec::new()),
        Some(other) => Err(mj_err(format!(
            "subelements: the key '{key_path}' should point to a list, got {other}"
        ))),
        None => Ok(Vec::new()),
    }
}

fn filter_subelements(
    value: MjValue,
    subelements_key: String,
    flags: Option<MjValue>,
    kwargs: Kwargs,
) -> Result<MjValue, MjError> {
    let mut skip_missing: bool = kwargs.get("skip_missing").ok().unwrap_or(false);
    if let Some(fval) = flags {
        let fj = mj_to_json(&fval).map_err(|e| mj_err(e.to_string()))?;
        if let Value::Object(map) = fj {
            if let Some(sm) = map.get("skip_missing") {
                skip_missing = to_ansible_bool(sm);
            }
        } else if let Value::Bool(b) = fj {
            skip_missing = b;
        }
    }
    let jv = mj_to_json(&value).map_err(|e| mj_err(e.to_string()))?;
    let parent_items: Vec<Value> = match jv {
        Value::Array(arr) => arr,
        Value::Object(map) => map.into_values().collect(),
        other => {
            return Err(mj_err(format!(
                "subelements requires a list or dict, got {other}"
            )));
        }
    };

    let mut result: Vec<Value> = Vec::new();
    for item in parent_items {
        let Value::Object(ref map) = item else {
            return Err(mj_err(
                "subelements requires a list of dictionaries or a dictionary of dictionaries",
            ));
        };
        let sub_items = extract_nested_subelement(map, &subelements_key, skip_missing)?;
        for sub in sub_items {
            result.push(Value::Array(vec![item.clone(), sub]));
        }
    }
    Ok(MjValue::from_serialize(&result))
}

fn filter_product(value: MjValue, rest: Rest<MjValue>) -> Result<MjValue, MjError> {
    let mut lists: Vec<Vec<Value>> = Vec::with_capacity(rest.0.len() + 1);
    let first = mj_value_to_vec(&value, "product")?;
    lists.push(first);
    for arg in &rest.0 {
        lists.push(mj_value_to_vec(arg, "product")?);
    }

    let mut acc: Vec<Vec<Value>> = vec![Vec::new()];
    for list in lists {
        let mut next = Vec::with_capacity(acc.len().saturating_mul(list.len()));
        for prefix in &acc {
            for elem in &list {
                let mut tuple = prefix.clone();
                tuple.push(elem.clone());
                next.push(tuple);
            }
        }
        acc = next;
    }
    Ok(MjValue::from_serialize(&acc))
}

fn filter_zip(value: MjValue, rest: Rest<MjValue>) -> Result<MjValue, MjError> {
    let mut lists: Vec<Vec<Value>> = Vec::with_capacity(rest.0.len() + 1);
    lists.push(mj_value_to_vec(&value, "zip")?);
    for arg in &rest.0 {
        lists.push(mj_value_to_vec(arg, "zip")?);
    }
    let min_len = lists.iter().map(Vec::len).min().unwrap_or(0);
    let mut out: Vec<Vec<Value>> = Vec::with_capacity(min_len);
    for i in 0..min_len {
        let mut tuple = Vec::with_capacity(lists.len());
        for list in &lists {
            if let Some(v) = list.get(i) {
                tuple.push(v.clone());
            }
        }
        out.push(tuple);
    }
    Ok(MjValue::from_serialize(&out))
}

fn filter_zip_longest(
    value: MjValue,
    rest: Rest<MjValue>,
    kwargs: Kwargs,
) -> Result<MjValue, MjError> {
    let fill_mj: Option<MjValue> = kwargs.get("fillvalue").ok().flatten();
    let fillvalue = match fill_mj {
        Some(v) => mj_to_json(&v).map_err(|e| mj_err(e.to_string()))?,
        None => Value::Null,
    };
    let mut lists: Vec<Vec<Value>> = Vec::with_capacity(rest.0.len() + 1);
    lists.push(mj_value_to_vec(&value, "zip_longest")?);
    for arg in &rest.0 {
        lists.push(mj_value_to_vec(arg, "zip_longest")?);
    }
    let max_len = lists.iter().map(Vec::len).max().unwrap_or(0);
    let mut out: Vec<Vec<Value>> = Vec::with_capacity(max_len);
    for i in 0..max_len {
        let mut tuple = Vec::with_capacity(lists.len());
        for list in &lists {
            tuple.push(list.get(i).cloned().unwrap_or_else(|| fillvalue.clone()));
        }
        out.push(tuple);
    }
    Ok(MjValue::from_serialize(&out))
}

fn mj_value_to_vec(v: &MjValue, filter_name: &str) -> Result<Vec<Value>, MjError> {
    let jv = mj_to_json(v).map_err(|e| mj_err(e.to_string()))?;
    match jv {
        Value::Array(arr) => Ok(arr),
        Value::String(s) => Ok(s.chars().map(|c| Value::String(c.to_string())).collect()),
        Value::Object(m) => Ok(m.into_iter().map(|(k, _)| Value::String(k)).collect()),
        other => Err(mj_err(format!(
            "{filter_name} requires an iterable, got {other}"
        ))),
    }
}

/// Exact Python `os.path.splitext` semantics (leading dots on dotfiles are not extensions).
fn filter_splitext(value: String) -> Vec<String> {
    let sep_idx = value.rfind('/');
    let base_start = sep_idx.map(|i| i + 1).unwrap_or(0);
    let filename = value.get(base_start..).unwrap_or("");
    if let Some(dot_rel) = filename.rfind('.') {
        // Leading dots (e.g. `.bashrc`, `..bashrc`) do NOT count as extensions
        let prefix = filename.get(..dot_rel).unwrap_or("");
        if !prefix.is_empty() && !prefix.chars().all(|c| c == '.') {
            let split_at = base_start + dot_rel;
            let root = value.get(..split_at).unwrap_or("").to_string();
            let ext = value.get(split_at..).unwrap_or("").to_string();
            return vec![root, ext];
        }
    }
    vec![value, String::new()]
}

fn filter_expanduser(value: String) -> String {
    if !value.starts_with('~') {
        return value;
    }
    let (user_part, rest) = match value.find('/') {
        Some(idx) => (&value[1..idx], &value[idx..]),
        None => (&value[1..], ""),
    };
    if user_part.is_empty() {
        if let Ok(home) = std::env::var("HOME") {
            let h = home.trim_end_matches('/');
            return format!("{h}{rest}");
        }
        return value;
    }
    if let Ok(passwd) = fs::read_to_string("/etc/passwd") {
        for line in passwd.lines() {
            let mut fields = line.split(':');
            if fields.next() == Some(user_part) {
                if let Some(home) = fields.nth(4) {
                    let h = home.trim_end_matches('/');
                    return format!("{h}{rest}");
                }
            }
        }
    }
    value
}

fn filter_realpath(value: String) -> Result<String, MjError> {
    let raw = PathBuf::from(&value);
    let abs = if raw.is_absolute() {
        raw
    } else {
        let cwd =
            std::env::current_dir().map_err(|e| mj_err(format!("realpath cwd error: {e}")))?;
        cwd.join(raw)
    };
    if let Ok(canon) = fs::canonicalize(&abs) {
        return Ok(canon.display().to_string());
    }
    // Canonicalize longest existing ancestor and append normalized remaining suffix (matches Python os.path.realpath)
    let normalized = crate::config::normalize_lexical_path(&abs);
    let mut cur = normalized.as_path();
    let mut tail: Vec<std::ffi::OsString> = Vec::new();
    while !cur.exists() {
        if let Some(name) = cur.file_name() {
            tail.push(name.to_os_string());
        } else {
            break;
        }
        match cur.parent() {
            Some(p) if !p.as_os_str().is_empty() => cur = p,
            _ => break,
        }
    }
    let mut resolved = fs::canonicalize(cur).unwrap_or_else(|_| cur.to_path_buf());
    for part in tail.into_iter().rev() {
        resolved.push(part);
    }
    Ok(resolved.display().to_string())
}

fn filter_relpath(value: String, start: Option<String>) -> Result<String, MjError> {
    let cwd = std::env::current_dir().map_err(|e| mj_err(format!("relpath cwd error: {e}")))?;
    let start_raw = start.unwrap_or_else(|| ".".to_string());

    let p_abs = {
        let p = PathBuf::from(&value);
        let joined = if p.is_absolute() { p } else { cwd.join(p) };
        crate::config::normalize_lexical_path(&joined)
    };
    let s_abs = {
        let s = PathBuf::from(&start_raw);
        let joined = if s.is_absolute() { s } else { cwd.join(s) };
        crate::config::normalize_lexical_path(&joined)
    };

    let p_comps: Vec<std::ffi::OsString> = p_abs
        .components()
        .map(|c| c.as_os_str().to_os_string())
        .collect();
    let s_comps: Vec<std::ffi::OsString> = s_abs
        .components()
        .map(|c| c.as_os_str().to_os_string())
        .collect();

    let mut common = 0;
    while common < p_comps.len()
        && common < s_comps.len()
        && p_comps.get(common) == s_comps.get(common)
    {
        common += 1;
    }
    let mut rel_parts: Vec<String> = Vec::new();
    for _ in common..s_comps.len() {
        rel_parts.push("..".to_string());
    }
    for comp in p_comps.iter().skip(common) {
        rel_parts.push(comp.to_string_lossy().into_owned());
    }
    if rel_parts.is_empty() {
        Ok(".".to_string())
    } else {
        Ok(rel_parts.join("/"))
    }
}

fn filter_urlsplit(value: String, query: Option<String>) -> Result<MjValue, MjError> {
    let mut rest = value.as_str();
    let mut scheme = String::new();
    if let Some(colon) = rest.find(':') {
        let cand = &rest[..colon];
        if !cand.is_empty()
            && cand.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
            && cand
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
        {
            scheme = cand.to_ascii_lowercase();
            rest = &rest[colon + 1..];
        }
    }

    // Fragment
    let fragment = if let Some(hash) = rest.find('#') {
        let f = rest[hash + 1..].to_string();
        rest = &rest[..hash];
        f
    } else {
        String::new()
    };

    // Query
    let query_str = if let Some(qmark) = rest.find('?') {
        let q = rest[qmark + 1..].to_string();
        rest = &rest[..qmark];
        q
    } else {
        String::new()
    };

    // Netloc + Path
    let (netloc, path) = if let Some(after_slashes) = rest.strip_prefix("//") {
        match after_slashes.find('/') {
            Some(slash) => (
                after_slashes[..slash].to_string(),
                after_slashes[slash..].to_string(),
            ),
            None => (after_slashes.to_string(), String::new()),
        }
    } else {
        (String::new(), rest.to_string())
    };

    // Parse username, password, hostname, port from netloc
    let (username, password, hostport) = if let Some(at) = netloc.rfind('@') {
        let userinfo = &netloc[..at];
        let hp = &netloc[at + 1..];
        match userinfo.split_once(':') {
            Some((u, p)) => (
                Value::String(u.to_string()),
                Value::String(p.to_string()),
                hp,
            ),
            None => (Value::String(userinfo.to_string()), Value::Null, hp),
        }
    } else {
        (Value::Null, Value::Null, netloc.as_str())
    };

    let (hostname, port) = if hostport.is_empty() {
        (Value::Null, Value::Null)
    } else if hostport.starts_with('[') {
        // IPv6 literal `[::1]:8080`
        if let Some(close) = hostport.find(']') {
            let h = hostport[1..close].to_ascii_lowercase();
            let after_bracket = &hostport[close + 1..];
            let p_val = after_bracket
                .strip_prefix(':')
                .filter(|s| !s.is_empty())
                .and_then(|s| s.parse::<u16>().ok())
                .map(|p| Value::Number(p.into()))
                .unwrap_or(Value::Null);
            (Value::String(h), p_val)
        } else {
            (Value::String(hostport.to_ascii_lowercase()), Value::Null)
        }
    } else if let Some((h, p_str)) = hostport.rsplit_once(':') {
        if p_str.is_empty() {
            (Value::String(h.to_ascii_lowercase()), Value::Null)
        } else if let Ok(p) = p_str.parse::<u16>() {
            (
                Value::String(h.to_ascii_lowercase()),
                Value::Number(p.into()),
            )
        } else {
            return Err(mj_err(format!("urlsplit: invalid port '{p_str}'")));
        }
    } else {
        (Value::String(hostport.to_ascii_lowercase()), Value::Null)
    };

    let mut map = Map::new();
    map.insert("fragment".to_string(), Value::String(fragment));
    map.insert("hostname".to_string(), hostname);
    map.insert("netloc".to_string(), Value::String(netloc));
    map.insert("password".to_string(), password);
    map.insert("path".to_string(), Value::String(path));
    map.insert("port".to_string(), port);
    map.insert("query".to_string(), Value::String(query_str));
    map.insert("scheme".to_string(), Value::String(scheme));
    map.insert("username".to_string(), username);

    if let Some(field) = query {
        match map.get(&field) {
            Some(v) => Ok(MjValue::from_serialize(v)),
            None => Err(mj_err(format!("urlsplit: unknown URL component '{field}'"))),
        }
    } else {
        Ok(MjValue::from_serialize(Value::Object(map)))
    }
}

fn filter_human_to_bytes(
    value: MjValue,
    default_unit: Option<String>,
    isbits: Option<bool>,
    kwargs: Kwargs,
) -> Result<i64, MjError> {
    let kw_default_unit: Option<String> = kwargs.get("default_unit").ok().flatten();
    let kw_isbits: Option<bool> = kwargs.get("isbits").ok().flatten();
    let eff_default_unit = default_unit.or(kw_default_unit);
    let eff_isbits = isbits.or(kw_isbits).unwrap_or(false);

    let raw_str = value.to_string();
    let s = raw_str.trim();
    if s.is_empty() {
        return Err(mj_err("human_to_bytes: empty value"));
    }

    // Split leading numeric portion (optional sign, digits, optional decimal) from trailing unit
    let mut num_end = 0;
    let bytes = s.as_bytes();
    while num_end < bytes.len() {
        let b = bytes.get(num_end).copied().unwrap_or_default();
        if b.is_ascii_digit() || b == b'.' || (num_end == 0 && (b == b'+' || b == b'-')) {
            num_end += 1;
        } else {
            break;
        }
    }
    let num_str = s.get(..num_end).unwrap_or("");
    let num: f64 = num_str
        .parse()
        .map_err(|_| mj_err(format!("human_to_bytes: cannot parse number from '{s}'")))?;
    let unit_raw = s.get(num_end..).unwrap_or("").trim();
    let unit_str = if unit_raw.is_empty() {
        eff_default_unit.as_deref().unwrap_or("")
    } else {
        unit_raw
    };

    if unit_str.is_empty() {
        return Ok(num.round() as i64);
    }

    // Strip optional 'i' infix (e.g. KiB -> KB, MiB -> MB)
    let normalized_unit: String = if unit_str.len() >= 2 {
        let first = unit_str.chars().next().unwrap_or_default();
        let rest = &unit_str[first.len_utf8()..];
        if let Some(after_i) = rest.strip_prefix('i').or_else(|| rest.strip_prefix('I')) {
            format!("{first}{after_i}")
        } else {
            unit_str.to_string()
        }
    } else {
        unit_str.to_string()
    };

    // Validate bit/byte suffix consistency when a trailing B/b is attached to a prefix unit
    let (prefix_char, suffix_char): (Option<char>, Option<char>) = match normalized_unit.len() {
        1 => {
            let c = normalized_unit.chars().next().unwrap_or_default();
            if c == 'B' || c == 'b' {
                (None, Some(c))
            } else {
                (Some(c.to_ascii_uppercase()), None)
            }
        }
        2 => {
            let mut chars = normalized_unit.chars();
            let c1 = chars.next().unwrap_or_default();
            let c2 = chars.next().unwrap_or_default();
            if c2 != 'B' && c2 != 'b' {
                return Err(mj_err(format!("human_to_bytes: invalid unit '{unit_str}'")));
            }
            (Some(c1.to_ascii_uppercase()), Some(c2))
        }
        _ => {
            return Err(mj_err(format!("human_to_bytes: invalid unit '{unit_str}'")));
        }
    };

    if eff_isbits {
        if suffix_char == Some('B') {
            return Err(mj_err(format!(
                "human_to_bytes: unit '{unit_str}' is bytes, expected bits (isbits=true)"
            )));
        }
    } else if suffix_char == Some('b') && prefix_char.is_some() {
        return Err(mj_err(format!(
            "human_to_bytes: unit '{unit_str}' is bits, expected bytes (isbits=false)"
        )));
    }

    let power: u32 = match prefix_char {
        None => 0,
        Some('K') => 1,
        Some('M') => 2,
        Some('G') => 3,
        Some('T') => 4,
        Some('P') => 5,
        Some('E') => 6,
        Some('Z') => 7,
        Some('Y') => 8,
        Some(_) => {
            return Err(mj_err(format!(
                "human_to_bytes: unknown unit prefix in '{unit_str}'"
            )));
        }
    };

    let multiplier = 1024f64.powi(i32::try_from(power).unwrap_or(0));
    let total = (num * multiplier).round();
    Ok(total as i64)
}

// ---------- JMESPath / Dotpath `json_query` Filter ----------

fn filter_json_query(value: MjValue, query: String) -> Result<MjValue, MjError> {
    let jv = mj_to_json(&value).map_err(|e| mj_err(e.to_string()))?;
    let res = eval_json_query(&jv, query.trim())?;
    Ok(MjValue::from_serialize(&res))
}

fn eval_json_query(root: &Value, query: &str) -> Result<Value, MjError> {
    if query.is_empty() || query == "@" {
        return Ok(root.clone());
    }
    // Split top-level pipe `|` outside brackets/quotes
    let pipe_stages = split_top_level(query, '|');
    let mut current = root.clone();
    for stage in pipe_stages {
        let st = stage.trim();
        if !st.is_empty() {
            current = eval_jmes_stage(&current, st)?;
        }
    }
    Ok(current)
}

fn eval_jmes_stage(val: &Value, expr: &str) -> Result<Value, MjError> {
    let tokens = split_jmes_tokens(expr);
    eval_jmes_tokens(val, &tokens)
}

fn eval_jmes_tokens(val: &Value, tokens: &[String]) -> Result<Value, MjError> {
    let Some((first, rest)) = tokens.split_first() else {
        return Ok(val.clone());
    };
    let tok = first.trim();
    if tok.is_empty() {
        return eval_jmes_tokens(val, rest);
    }

    // Object wildcard `*` (values of dict projected over remaining tokens)
    if tok == "*" {
        let Value::Object(map) = val else {
            return Ok(Value::Null);
        };
        let mut out = Vec::new();
        for v in map.values() {
            let sub = eval_jmes_tokens(v, rest)?;
            if !sub.is_null() {
                out.push(sub);
            }
        }
        return Ok(Value::Array(out));
    }

    // Multi-select hash `{k1: expr1, k2: expr2}`
    if tok.starts_with('{') && tok.ends_with('}') {
        if val.is_null() {
            return Ok(Value::Null);
        }
        let inner = &tok[1..tok.len() - 1];
        let mut obj = Map::new();
        for pair in split_top_level(inner, ',') {
            if let Some((k, e)) = pair.split_once(':') {
                let key = unquote_jmes_ident(k.trim());
                let v = eval_json_query(val, e.trim())?;
                obj.insert(key, v);
            }
        }
        return eval_jmes_tokens(&Value::Object(obj), rest);
    }

    // Bracket operation `[...]`: wildcard `[*]`, flatten `[]`, filter `[?...]`, index `[0]` / `[-1]`, or multi-select `[a, b]`
    if tok.starts_with('[') && tok.ends_with(']') {
        let inner = tok[1..tok.len() - 1].trim();
        if inner == "*" {
            let Value::Array(arr) = val else {
                return Ok(Value::Null);
            };
            let mut out = Vec::new();
            for item in arr {
                let sub = eval_jmes_tokens(item, rest)?;
                if !sub.is_null() {
                    out.push(sub);
                }
            }
            return Ok(Value::Array(out));
        }
        if inner.is_empty() {
            let Value::Array(arr) = val else {
                return Ok(Value::Null);
            };
            let mut flattened = Vec::new();
            for item in arr {
                match item {
                    Value::Array(sub) => flattened.extend(sub.iter().cloned()),
                    other => flattened.push(other.clone()),
                }
            }
            if rest.is_empty() {
                return Ok(Value::Array(flattened));
            }
            let mut out = Vec::new();
            for item in &flattened {
                let sub = eval_jmes_tokens(item, rest)?;
                if !sub.is_null() {
                    out.push(sub);
                }
            }
            return Ok(Value::Array(out));
        }
        if let Some(cond) = inner.strip_prefix('?') {
            let Value::Array(arr) = val else {
                return Ok(Value::Null);
            };
            let mut out = Vec::new();
            for item in arr {
                if eval_jmes_filter_cond(item, cond.trim())? {
                    let sub = eval_jmes_tokens(item, rest)?;
                    if !sub.is_null() {
                        out.push(sub);
                    }
                }
            }
            return Ok(Value::Array(out));
        }
        if let Ok(idx) = inner.parse::<isize>() {
            let Value::Array(arr) = val else {
                return Ok(Value::Null);
            };
            let resolved = if idx < 0 {
                arr.len().checked_sub(idx.unsigned_abs())
            } else {
                Some(idx.unsigned_abs())
            };
            let Some(item) = resolved.and_then(|i| arr.get(i)) else {
                return Ok(Value::Null);
            };
            return eval_jmes_tokens(item, rest);
        }
        // Multi-select list `[expr1, expr2]`
        if val.is_null() {
            return Ok(Value::Null);
        }
        let mut list = Vec::new();
        for part in split_top_level(inner, ',') {
            list.push(eval_json_query(val, part.trim())?);
        }
        return eval_jmes_tokens(&Value::Array(list), rest);
    }

    // Field lookup on object
    let key = unquote_jmes_ident(tok);
    match val {
        Value::Object(map) => match map.get(&key) {
            Some(next) => eval_jmes_tokens(next, rest),
            None => Ok(Value::Null),
        },
        _ => Ok(Value::Null),
    }
}

fn eval_jmes_filter_cond(item: &Value, cond: &str) -> Result<bool, MjError> {
    // Support logical `&&` and `||`
    if let Some((lhs, rhs)) = split_top_level_str(cond, "||") {
        return Ok(
            eval_jmes_filter_cond(item, lhs.trim())? || eval_jmes_filter_cond(item, rhs.trim())?
        );
    }
    if let Some((lhs, rhs)) = split_top_level_str(cond, "&&") {
        return Ok(
            eval_jmes_filter_cond(item, lhs.trim())? && eval_jmes_filter_cond(item, rhs.trim())?
        );
    }
    if let Some(neg) = cond.strip_prefix('!') {
        return Ok(!eval_jmes_filter_cond(item, neg.trim())?);
    }
    for op in ["==", "!=", "<=", ">=", "<", ">"] {
        if let Some((lhs, rhs)) = split_top_level_str(cond, op) {
            let lv = eval_jmes_operand(item, lhs.trim())?;
            let rv = eval_jmes_operand(item, rhs.trim())?;
            return Ok(compare_jmes_values(&lv, &rv, op));
        }
    }
    let v = eval_jmes_operand(item, cond)?;
    Ok(is_jinja_truthy(&v))
}

fn eval_jmes_operand(item: &Value, raw: &str) -> Result<Value, MjError> {
    if raw.len() >= 2 && raw.starts_with('\'') && raw.ends_with('\'') {
        return Ok(Value::String(raw[1..raw.len() - 1].to_string()));
    }
    if raw.len() >= 2 && raw.starts_with('`') && raw.ends_with('`') {
        let lit = raw[1..raw.len() - 1].trim();
        return serde_json::from_str(lit)
            .map_err(|e| mj_err(format!("json_query: invalid JSON literal `{lit}`: {e}")));
    }
    eval_json_query(item, raw)
}

fn compare_jmes_values(a: &Value, b: &Value, op: &str) -> bool {
    match op {
        "==" => a == b,
        "!=" => a != b,
        "<" | "<=" | ">" | ">=" => match (a.as_f64(), b.as_f64()) {
            (Some(x), Some(y)) => match op {
                "<" => x < y,
                "<=" => x <= y,
                ">" => x > y,
                ">=" => x >= y,
                _ => false,
            },
            _ => false,
        },
        _ => false,
    }
}

fn unquote_jmes_ident(s: &str) -> String {
    if s.len() >= 2 && s.starts_with('"') && s.ends_with('"') {
        s[1..s.len() - 1].to_string()
    } else {
        s.to_string()
    }
}

fn split_top_level(s: &str, delim: char) -> Vec<String> {
    let mut parts = Vec::new();
    let mut cur = String::new();
    let mut depth_sq = 0usize;
    let mut depth_br = 0usize;
    let mut in_single = false;
    let mut in_double = false;
    let mut in_tick = false;
    for ch in s.chars() {
        match ch {
            '\'' if !in_double && !in_tick => {
                in_single = !in_single;
                cur.push(ch);
            }
            '"' if !in_single && !in_tick => {
                in_double = !in_double;
                cur.push(ch);
            }
            '`' if !in_single && !in_double => {
                in_tick = !in_tick;
                cur.push(ch);
            }
            '[' if !in_single && !in_double && !in_tick => {
                depth_sq += 1;
                cur.push(ch);
            }
            ']' if !in_single && !in_double && !in_tick => {
                depth_sq = depth_sq.saturating_sub(1);
                cur.push(ch);
            }
            '{' if !in_single && !in_double && !in_tick => {
                depth_br += 1;
                cur.push(ch);
            }
            '}' if !in_single && !in_double && !in_tick => {
                depth_br = depth_br.saturating_sub(1);
                cur.push(ch);
            }
            c if c == delim
                && depth_sq == 0
                && depth_br == 0
                && !in_single
                && !in_double
                && !in_tick =>
            {
                parts.push(std::mem::take(&mut cur));
            }
            _ => cur.push(ch),
        }
    }
    parts.push(cur);
    parts
}

fn split_top_level_str<'a>(s: &'a str, needle: &str) -> Option<(&'a str, &'a str)> {
    let mut depth_sq = 0usize;
    let mut depth_br = 0usize;
    let mut in_single = false;
    let mut in_double = false;
    let mut in_tick = false;
    for (idx, ch) in s.char_indices() {
        match ch {
            '\'' if !in_double && !in_tick => in_single = !in_single,
            '"' if !in_single && !in_tick => in_double = !in_double,
            '`' if !in_single && !in_double => in_tick = !in_tick,
            '[' if !in_single && !in_double && !in_tick => depth_sq += 1,
            ']' if !in_single && !in_double && !in_tick => depth_sq = depth_sq.saturating_sub(1),
            '{' if !in_single && !in_double && !in_tick => depth_br += 1,
            '}' if !in_single && !in_double && !in_tick => depth_br = depth_br.saturating_sub(1),
            _ => {}
        }
        if depth_sq == 0
            && depth_br == 0
            && !in_single
            && !in_double
            && !in_tick
            && s.get(idx..).is_some_and(|rest| rest.starts_with(needle))
        {
            return Some((&s[..idx], &s[idx + needle.len()..]));
        }
    }
    None
}

fn split_jmes_tokens(expr: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut cur = String::new();
    let mut depth_sq = 0usize;
    let mut depth_br = 0usize;
    let mut in_single = false;
    let mut in_double = false;
    let mut in_tick = false;

    for ch in expr.chars() {
        let in_quote = in_single || in_double || in_tick;
        match ch {
            '\'' if !in_double && !in_tick => {
                in_single = !in_single;
                cur.push(ch);
            }
            '"' if !in_single && !in_tick => {
                in_double = !in_double;
                cur.push(ch);
            }
            '`' if !in_single && !in_double => {
                in_tick = !in_tick;
                cur.push(ch);
            }
            '.' if !in_quote && depth_sq == 0 && depth_br == 0 => {
                if !cur.is_empty() {
                    tokens.push(std::mem::take(&mut cur));
                }
            }
            '[' if !in_quote && depth_br == 0 => {
                if depth_sq == 0 && !cur.is_empty() {
                    tokens.push(std::mem::take(&mut cur));
                }
                depth_sq += 1;
                cur.push(ch);
            }
            ']' if !in_quote && depth_br == 0 => {
                depth_sq = depth_sq.saturating_sub(1);
                cur.push(ch);
                if depth_sq == 0 {
                    tokens.push(std::mem::take(&mut cur));
                }
            }
            '{' if !in_quote && depth_sq == 0 => {
                if depth_br == 0 && !cur.is_empty() {
                    tokens.push(std::mem::take(&mut cur));
                }
                depth_br += 1;
                cur.push(ch);
            }
            '}' if !in_quote && depth_sq == 0 => {
                depth_br = depth_br.saturating_sub(1);
                cur.push(ch);
                if depth_br == 0 {
                    tokens.push(std::mem::take(&mut cur));
                }
            }
            _ => cur.push(ch),
        }
    }
    if !cur.is_empty() {
        tokens.push(cur);
    }
    tokens
}

// ---------- Ansible `version` / `version_compare` Test ----------

#[derive(Debug, Clone, PartialEq, Eq)]
enum LoosePart {
    Num(u128),
    Text(String),
}

impl Ord for LoosePart {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        match (self, other) {
            (Self::Num(a), Self::Num(b)) => a.cmp(b),
            (Self::Text(a), Self::Text(b)) => a.cmp(b),
            (Self::Num(_), Self::Text(_)) => std::cmp::Ordering::Less,
            (Self::Text(_), Self::Num(_)) => std::cmp::Ordering::Greater,
        }
    }
}

impl PartialOrd for LoosePart {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

fn parse_loose_version(s: &str) -> Vec<LoosePart> {
    let mut parts = Vec::new();
    let chars: Vec<char> = s.trim().chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let ch = chars.get(i).copied().unwrap_or_default();
        if ch.is_ascii_digit() {
            let start = i;
            while chars.get(i).is_some_and(|c| c.is_ascii_digit()) {
                i += 1;
            }
            let num_s: String = chars.get(start..i).unwrap_or(&[]).iter().collect();
            if let Ok(n) = num_s.parse::<u128>() {
                parts.push(LoosePart::Num(n));
            } else {
                parts.push(LoosePart::Text(num_s));
            }
        } else if ch.is_ascii_alphabetic() {
            let start = i;
            while chars.get(i).is_some_and(|c| c.is_ascii_alphabetic()) {
                i += 1;
            }
            let txt: String = chars.get(start..i).unwrap_or(&[]).iter().collect();
            parts.push(LoosePart::Text(txt));
        } else {
            // Skip separators ('.', '-', '_', etc.) matching LooseVersion component regex `(\d+ | [a-z]+ | \.)`
            i += 1;
        }
    }
    parts
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct SemVer {
    major: u128,
    minor: u128,
    patch: u128,
    prerelease: Vec<LoosePart>,
}

fn parse_semver(raw: &str) -> Result<SemVer, MjError> {
    let trimmed = raw.trim().strip_prefix('v').unwrap_or(raw.trim());
    let no_build = trimmed.split('+').next().unwrap_or(trimmed);
    let (core, pre_opt) = match no_build.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (no_build, None),
    };
    let nums: Vec<&str> = core.split('.').collect();
    if nums.len() != 3 {
        return Err(mj_err(format!("invalid semver version '{raw}'")));
    }
    let major = nums
        .first()
        .and_then(|s| s.parse::<u128>().ok())
        .ok_or_else(|| mj_err(format!("invalid semver major in '{raw}'")))?;
    let minor = nums
        .get(1)
        .and_then(|s| s.parse::<u128>().ok())
        .ok_or_else(|| mj_err(format!("invalid semver minor in '{raw}'")))?;
    let patch = nums
        .get(2)
        .and_then(|s| s.parse::<u128>().ok())
        .ok_or_else(|| mj_err(format!("invalid semver patch in '{raw}'")))?;
    let mut prerelease = Vec::new();
    if let Some(pre) = pre_opt {
        for seg in pre.split('.') {
            if let Ok(n) = seg.parse::<u128>() {
                prerelease.push(LoosePart::Num(n));
            } else {
                prerelease.push(LoosePart::Text(seg.to_string()));
            }
        }
    }
    Ok(SemVer {
        major,
        minor,
        patch,
        prerelease,
    })
}

fn cmp_semver(a: &SemVer, b: &SemVer) -> std::cmp::Ordering {
    (a.major, a.minor, a.patch)
        .cmp(&(b.major, b.minor, b.patch))
        .then_with(
            || match (a.prerelease.is_empty(), b.prerelease.is_empty()) {
                (true, true) => std::cmp::Ordering::Equal,
                (true, false) => std::cmp::Ordering::Greater, // release > prerelease
                (false, true) => std::cmp::Ordering::Less,    // prerelease < release
                (false, false) => a.prerelease.cmp(&b.prerelease),
            },
        )
}

type StrictVersion = ((u128, u128, u128), Option<(u8, u128)>);
type Pep440Version = (u128, Vec<u128>, (u8, u128));

fn parse_strict_version(raw: &str) -> Result<StrictVersion, MjError> {
    let re = RegexBuilder::new(r"^(\d+)\.(\d+)(?:\.(\d+))?(?:(a|b|rc)(\d+))?$")
        .build()
        .map_err(|e| mj_err(format!("strict version regex error: {e}")))?;
    let Some(caps) = re.captures(raw.trim()) else {
        return Err(mj_err(format!("invalid strict version number '{raw}'")));
    };
    let major = caps
        .get(1)
        .and_then(|m| m.as_str().parse::<u128>().ok())
        .unwrap_or(0);
    let minor = caps
        .get(2)
        .and_then(|m| m.as_str().parse::<u128>().ok())
        .unwrap_or(0);
    let patch = caps
        .get(3)
        .and_then(|m| m.as_str().parse::<u128>().ok())
        .unwrap_or(0);
    let pre = match (caps.get(4), caps.get(5)) {
        (Some(tag), Some(num)) => {
            let rank = match tag.as_str() {
                "a" => 0u8,
                "b" => 1u8,
                _ => 2u8,
            };
            let n = num.as_str().parse::<u128>().unwrap_or(0);
            Some((rank, n))
        }
        _ => None,
    };
    Ok(((major, minor, patch), pre))
}

fn cmp_strict(a: &str, b: &str) -> Result<std::cmp::Ordering, MjError> {
    let (va, pa) = parse_strict_version(a)?;
    let (vb, pb) = parse_strict_version(b)?;
    Ok(va.cmp(&vb).then_with(|| match (pa, pb) {
        (None, None) => std::cmp::Ordering::Equal,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (Some(_), None) => std::cmp::Ordering::Less,
        (Some(x), Some(y)) => x.cmp(&y),
    }))
}

fn parse_pep440(raw: &str) -> Result<Pep440Version, MjError> {
    let re = RegexBuilder::new(
        r"^(?:(\d+)!)?(\d+(?:\.\d+)*)(?:(?:a|alpha)(\d+)|(?:b|beta)(\d+)|(?:rc|c)(\d+)|\.post(\d+)|\.dev(\d+))?$",
    )
    .case_insensitive(true)
    .build()
    .map_err(|e| mj_err(format!("pep440 regex error: {e}")))?;
    let trimmed = raw.trim().strip_prefix('v').unwrap_or(raw.trim());
    let Some(caps) = re.captures(trimmed) else {
        return Err(mj_err(format!("invalid PEP 440 version '{raw}'")));
    };
    let epoch = caps
        .get(1)
        .and_then(|m| m.as_str().parse::<u128>().ok())
        .unwrap_or(0);
    let mut release: Vec<u128> = caps
        .get(2)
        .map(|m| {
            m.as_str()
                .split('.')
                .filter_map(|p| p.parse::<u128>().ok())
                .collect()
        })
        .unwrap_or_default();
    while release.len() > 1 && release.last() == Some(&0) {
        release.pop();
    }
    let stage = if let Some(m) = caps.get(7) {
        (0u8, m.as_str().parse::<u128>().unwrap_or(0)) // .devN
    } else if let Some(m) = caps.get(3) {
        (1u8, m.as_str().parse::<u128>().unwrap_or(0)) // aN
    } else if let Some(m) = caps.get(4) {
        (2u8, m.as_str().parse::<u128>().unwrap_or(0)) // bN
    } else if let Some(m) = caps.get(5) {
        (3u8, m.as_str().parse::<u128>().unwrap_or(0)) // rcN
    } else if let Some(m) = caps.get(6) {
        (5u8, m.as_str().parse::<u128>().unwrap_or(0)) // .postN
    } else {
        (4u8, 0u128) // final
    };
    Ok((epoch, release, stage))
}

fn test_version(
    value: MjValue,
    version: MjValue,
    operator: Option<String>,
    strict: Option<bool>,
    kwargs: Kwargs,
) -> Result<bool, MjError> {
    let kw_op: Option<String> = kwargs.get("operator").ok().flatten();
    let kw_strict: Option<bool> = kwargs.get("strict").ok().flatten();
    let kw_vtype: Option<String> = kwargs.get("version_type").ok().flatten();

    let op = operator
        .or(kw_op)
        .unwrap_or_else(|| "==".to_string())
        .trim()
        .to_ascii_lowercase();
    let eff_strict = strict.or(kw_strict).unwrap_or(false);
    let vtype = match kw_vtype {
        Some(vt) => vt.trim().to_ascii_lowercase(),
        None if eff_strict => "strict".to_string(),
        None => "loose".to_string(),
    };

    let lhs = value.to_string();
    let rhs = version.to_string();

    let ord = match vtype.as_str() {
        "loose" => parse_loose_version(&lhs).cmp(&parse_loose_version(&rhs)),
        "strict" => cmp_strict(&lhs, &rhs)?,
        "semver" | "semantic" => cmp_semver(&parse_semver(&lhs)?, &parse_semver(&rhs)?),
        "pep440" => parse_pep440(&lhs)?.cmp(&parse_pep440(&rhs)?),
        other => {
            return Err(mj_err(format!(
                "version: invalid version_type '{other}' (expected loose, strict, semver, or pep440)"
            )));
        }
    };

    match op.as_str() {
        "==" | "=" | "eq" => Ok(ord == std::cmp::Ordering::Equal),
        "!=" | "<>" | "ne" => Ok(ord != std::cmp::Ordering::Equal),
        "<" | "lt" => Ok(ord == std::cmp::Ordering::Less),
        "<=" | "le" => Ok(ord != std::cmp::Ordering::Greater),
        ">" | "gt" => Ok(ord == std::cmp::Ordering::Greater),
        ">=" | "ge" => Ok(ord != std::cmp::Ordering::Less),
        other => Err(mj_err(format!("version: invalid operator '{other}'"))),
    }
}
