use crate::error::AnsibleError;
use crate::modules::sha256_hex;
use crate::playbook::{parse_role_meta_yaml_with_keyring, RoleMeta};
use crate::value::yaml_to_json_with_keyring;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

/// A single role entry parsed from `requirements.yml`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RoleRequirement {
    pub name: String,
    pub src: Option<String>,
    pub version: Option<String>,
    pub scm: Option<String>,
}

/// A single collection entry parsed from `requirements.yml`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CollectionRequirement {
    pub name: String,
    pub version: Option<String>,
    pub source: Option<String>,
    pub kind: Option<String>,
}

/// Parsed `requirements.yml` specification (supports both legacy role-list and v2 `roles:`/`collections:` mapping).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct GalaxyRequirements {
    pub roles: Vec<RoleRequirement>,
    pub collections: Vec<CollectionRequirement>,
}

/// Metadata summary of a locally installed role discovered under `roles_paths`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct InstalledRoleInfo {
    pub name: String,
    pub path: String,
    pub allow_duplicates: bool,
    pub dependencies: Vec<String>,
    pub has_tasks: bool,
    pub has_handlers: bool,
    pub has_defaults: bool,
    pub has_vars: bool,
    pub has_meta: bool,
}

/// Structured report returned by `check_galaxy_requirements` (`ansible-rs galaxy check`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GalaxyCheckReport {
    pub passed: bool,
    pub roles_paths: Vec<String>,
    pub installed_roles: Vec<InstalledRoleInfo>,
    pub required_roles: Vec<RoleRequirement>,
    pub required_collections: Vec<CollectionRequirement>,
    pub missing_roles: Vec<String>,
    pub dependency_graph: BTreeMap<String, Vec<String>>,
    pub cycles: Vec<Vec<String>>,
    pub errors: Vec<String>,
}

/// Parse an Ansible Galaxy `requirements.yml` YAML string.
///
/// Supports both:
/// - Legacy YAML list of role mappings/strings (`- src: geerlingguy.nginx`, `- name: common`)
/// - Modern v2 mapping (`roles: [...]`, `collections: [...]`)
pub fn parse_requirements_yaml(yaml_str: &str) -> Result<GalaxyRequirements, AnsibleError> {
    let raw: serde_yaml::Value = serde_yaml::from_str(yaml_str)?;
    let json = yaml_to_json_with_keyring(raw, None)?;
    match json {
        Value::Null => Ok(GalaxyRequirements::default()),
        Value::Array(items) => {
            let roles = parse_role_req_list(items)?;
            Ok(GalaxyRequirements {
                roles,
                collections: Vec::new(),
            })
        }
        Value::Object(mut map) => {
            let roles = match map.remove("roles") {
                None | Some(Value::Null) => Vec::new(),
                Some(Value::Array(arr)) => parse_role_req_list(arr)?,
                Some(other) => {
                    return Err(AnsibleError::Playbook(format!(
                        "requirements.yml 'roles' must be a list, got {other}"
                    )));
                }
            };
            let collections = match map.remove("collections") {
                None | Some(Value::Null) => Vec::new(),
                Some(Value::Array(arr)) => parse_collection_req_list(arr)?,
                Some(other) => {
                    return Err(AnsibleError::Playbook(format!(
                        "requirements.yml 'collections' must be a list, got {other}"
                    )));
                }
            };
            Ok(GalaxyRequirements { roles, collections })
        }
        other => Err(AnsibleError::Playbook(format!(
            "requirements.yml must be a YAML list or mapping, got {other}"
        ))),
    }
}

/// Parse an Ansible Galaxy `requirements.yml` file from disk.
pub fn parse_requirements_file(path: &Path) -> Result<GalaxyRequirements, AnsibleError> {
    let content =
        fs::read_to_string(path).map_err(|e| AnsibleError::io(path.display().to_string(), e))?;
    parse_requirements_yaml(&content)
}

fn parse_role_req_list(items: Vec<Value>) -> Result<Vec<RoleRequirement>, AnsibleError> {
    let mut out = Vec::with_capacity(items.len());
    for (idx, item) in items.into_iter().enumerate() {
        match item {
            Value::String(s) => {
                let trimmed = s.trim();
                if trimmed.is_empty() {
                    return Err(AnsibleError::Playbook(format!(
                        "requirements.yml role[{idx}] cannot be empty"
                    )));
                }
                let name = derive_role_name_from_src(trimmed);
                out.push(RoleRequirement {
                    name,
                    src: Some(trimmed.to_string()),
                    version: None,
                    scm: None,
                });
            }
            Value::Object(mut m) => {
                let src = m
                    .remove("src")
                    .and_then(|v| v.as_str().map(|s| s.trim().to_string()))
                    .filter(|s| !s.is_empty());
                let explicit_name = m
                    .remove("name")
                    .and_then(|v| v.as_str().map(|s| s.trim().to_string()))
                    .filter(|s| !s.is_empty());
                let name = match (explicit_name, &src) {
                    (Some(n), _) => n,
                    (None, Some(s)) => derive_role_name_from_src(s),
                    (None, None) => {
                        return Err(AnsibleError::Playbook(format!(
                            "requirements.yml role[{idx}] must define 'name' or 'src'"
                        )));
                    }
                };
                let version = m
                    .remove("version")
                    .and_then(|v| match v {
                        Value::String(s) => Some(s),
                        Value::Number(n) => Some(n.to_string()),
                        _ => None,
                    })
                    .filter(|s| !s.is_empty());
                let scm = m
                    .remove("scm")
                    .and_then(|v| v.as_str().map(|s| s.trim().to_string()))
                    .filter(|s| !s.is_empty());
                out.push(RoleRequirement {
                    name,
                    src,
                    version,
                    scm,
                });
            }
            other => {
                return Err(AnsibleError::Playbook(format!(
                    "requirements.yml role[{idx}] must be string or mapping, got {other}"
                )));
            }
        }
    }
    Ok(out)
}

fn parse_collection_req_list(
    items: Vec<Value>,
) -> Result<Vec<CollectionRequirement>, AnsibleError> {
    let mut out = Vec::with_capacity(items.len());
    for (idx, item) in items.into_iter().enumerate() {
        match item {
            Value::String(s) => {
                let trimmed = s.trim();
                if trimmed.is_empty() {
                    return Err(AnsibleError::Playbook(format!(
                        "requirements.yml collection[{idx}] cannot be empty"
                    )));
                }
                out.push(CollectionRequirement {
                    name: trimmed.to_string(),
                    version: None,
                    source: None,
                    kind: None,
                });
            }
            Value::Object(mut m) => {
                let name = m
                    .remove("name")
                    .and_then(|v| v.as_str().map(|s| s.trim().to_string()))
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| {
                        AnsibleError::Playbook(format!(
                            "requirements.yml collection[{idx}] missing required 'name'"
                        ))
                    })?;
                let version = m
                    .remove("version")
                    .and_then(|v| match v {
                        Value::String(s) => Some(s),
                        Value::Number(n) => Some(n.to_string()),
                        _ => None,
                    })
                    .filter(|s| !s.is_empty());
                let source = m
                    .remove("source")
                    .and_then(|v| v.as_str().map(|s| s.trim().to_string()))
                    .filter(|s| !s.is_empty());
                let kind = m
                    .remove("type")
                    .and_then(|v| v.as_str().map(|s| s.trim().to_string()))
                    .filter(|s| !s.is_empty());
                out.push(CollectionRequirement {
                    name,
                    version,
                    source,
                    kind,
                });
            }
            other => {
                return Err(AnsibleError::Playbook(format!(
                    "requirements.yml collection[{idx}] must be string or mapping, got {other}"
                )));
            }
        }
    }
    Ok(out)
}

fn derive_role_name_from_src(src: &str) -> String {
    let trimmed = src.trim().trim_end_matches('/');
    let last = trimmed.rsplit('/').next().unwrap_or(trimmed);
    last.strip_suffix(".git").unwrap_or(last).to_string()
}

/// Discover all installed roles across `roles_paths` (sorted deterministically by role name).
pub fn discover_installed_roles(
    roles_paths: &[PathBuf],
) -> Result<Vec<InstalledRoleInfo>, AnsibleError> {
    let mut by_name: BTreeMap<String, InstalledRoleInfo> = BTreeMap::new();

    for dir in roles_paths {
        if !dir.is_dir() {
            continue;
        }
        let rd = fs::read_dir(dir).map_err(|e| AnsibleError::io(dir.display().to_string(), e))?;
        let mut child_dirs: Vec<(String, PathBuf)> = Vec::new();
        for ent in rd.flatten() {
            let p = ent.path();
            if p.is_dir() {
                let name = ent.file_name().to_string_lossy().into_owned();
                if !name.starts_with('.') {
                    child_dirs.push((name, p));
                }
            }
        }
        child_dirs.sort_by(|a, b| a.0.cmp(&b.0));

        for (role_name, role_dir) in child_dirs {
            if by_name.contains_key(&role_name) {
                continue;
            }
            let has_tasks = role_subdir_has_main(&role_dir, "tasks");
            let has_handlers = role_subdir_has_main(&role_dir, "handlers");
            let has_defaults = role_subdir_has_main(&role_dir, "defaults");
            let has_vars = role_subdir_has_main(&role_dir, "vars");
            let meta_path = find_role_subdir_main(&role_dir, "meta");
            let has_meta = meta_path.is_some();

            if !(has_tasks || has_handlers || has_defaults || has_vars || has_meta) {
                continue;
            }

            let meta: RoleMeta = match meta_path {
                Some(mp) => {
                    let text = fs::read_to_string(&mp)
                        .map_err(|e| AnsibleError::io(mp.display().to_string(), e))?;
                    parse_role_meta_yaml_with_keyring(&text, &role_name, None)?
                }
                None => RoleMeta::default(),
            };

            let dependencies: Vec<String> = meta.dependencies.into_iter().map(|d| d.name).collect();

            by_name.insert(
                role_name.clone(),
                InstalledRoleInfo {
                    name: role_name,
                    path: role_dir.display().to_string(),
                    allow_duplicates: meta.allow_duplicates,
                    dependencies,
                    has_tasks,
                    has_handlers,
                    has_defaults,
                    has_vars,
                    has_meta,
                },
            );
        }
    }

    Ok(by_name.into_values().collect())
}

fn find_role_subdir_main(role_dir: &Path, sub: &str) -> Option<PathBuf> {
    for ext in ["yml", "yaml"] {
        let p = role_dir.join(sub).join(format!("main.{ext}"));
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

fn role_subdir_has_main(role_dir: &Path, sub: &str) -> bool {
    find_role_subdir_main(role_dir, sub).is_some()
}

/// Detect all dependency cycles in a role dependency graph using deterministic DFS.
pub fn detect_role_cycles(graph: &BTreeMap<String, Vec<String>>) -> Vec<Vec<String>> {
    let mut cycles: Vec<Vec<String>> = Vec::new();
    let mut visited_globally: BTreeSet<String> = BTreeSet::new();
    let mut stack: Vec<String> = Vec::new();
    let mut on_stack: BTreeSet<String> = BTreeSet::new();

    for node in graph.keys() {
        if !visited_globally.contains(node) {
            dfs_cycles(
                node,
                graph,
                &mut visited_globally,
                &mut stack,
                &mut on_stack,
                &mut cycles,
            );
        }
    }
    cycles
}

fn dfs_cycles(
    node: &str,
    graph: &BTreeMap<String, Vec<String>>,
    visited: &mut BTreeSet<String>,
    stack: &mut Vec<String>,
    on_stack: &mut BTreeSet<String>,
    cycles: &mut Vec<Vec<String>>,
) {
    visited.insert(node.to_string());
    stack.push(node.to_string());
    on_stack.insert(node.to_string());

    if let Some(deps) = graph.get(node) {
        for dep in deps {
            if on_stack.contains(dep) {
                if let Some(pos) = stack.iter().position(|x| x == dep) {
                    let mut cycle = stack[pos..].to_vec();
                    cycle.push(dep.clone());
                    if !cycles.contains(&cycle) {
                        cycles.push(cycle);
                    }
                }
            } else if !visited.contains(dep) {
                dfs_cycles(dep, graph, visited, stack, on_stack, cycles);
            }
        }
    }

    stack.pop();
    on_stack.remove(node);
}

/// Validate installed roles, transitive `meta/main.yml` dependencies, acyclicity, and optional `requirements.yml`.
pub fn check_galaxy_requirements(
    requirements: Option<&GalaxyRequirements>,
    roles_paths: &[PathBuf],
) -> Result<GalaxyCheckReport, AnsibleError> {
    let installed_roles = discover_installed_roles(roles_paths)?;
    let installed_set: BTreeSet<String> = installed_roles.iter().map(|r| r.name.clone()).collect();

    let mut dependency_graph: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut missing_set: BTreeSet<String> = BTreeSet::new();
    let mut errors: Vec<String> = Vec::new();

    for role in &installed_roles {
        dependency_graph.insert(role.name.clone(), role.dependencies.clone());
        for dep in &role.dependencies {
            if !installed_set.contains(dep) {
                missing_set.insert(dep.clone());
                errors.push(format!(
                    "role '{}' depends on missing role '{}'",
                    role.name, dep
                ));
            }
        }
    }

    let (required_roles, required_collections) = match requirements {
        Some(req) => {
            for rr in &req.roles {
                if !installed_set.contains(&rr.name) {
                    missing_set.insert(rr.name.clone());
                    errors.push(format!(
                        "required role '{}' is not installed in roles_paths",
                        rr.name
                    ));
                }
            }
            (req.roles.clone(), req.collections.clone())
        }
        None => (Vec::new(), Vec::new()),
    };

    let cycles = detect_role_cycles(&dependency_graph);
    for cyc in &cycles {
        errors.push(format!("circular role dependency: {}", cyc.join(" -> ")));
    }

    let missing_roles: Vec<String> = missing_set.into_iter().collect();
    let passed = errors.is_empty();

    Ok(GalaxyCheckReport {
        passed,
        roles_paths: roles_paths
            .iter()
            .map(|p| p.display().to_string())
            .collect(),
        installed_roles,
        required_roles,
        required_collections,
        missing_roles,
        dependency_graph,
        cycles,
        errors,
    })
}

// =========================================================================
// SemVer 2.0.0 Parser, Constraint Evaluator, `galaxy.yml` Parser & Resolver
// =========================================================================

/// Semantic Version (SemVer 2.0.0) supporting optional `v` prefix, 1–3 numeric components,
/// prerelease identifiers, and build metadata.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SemVer {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pre: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build: Option<String>,
}

impl SemVer {
    /// Parse a SemVer string (e.g. `1.2.3`, `v2.4.0-rc.1+build.5`, `1.4`).
    pub fn parse(raw: &str) -> Result<Self, AnsibleError> {
        let (ver, _) = Self::parse_with_precision(raw)?;
        Ok(ver)
    }

    /// Parse a SemVer string and also return how many numeric segments were specified (`1`, `2`, or `3`).
    pub fn parse_with_precision(raw: &str) -> Result<(Self, usize), AnsibleError> {
        let trimmed = raw.trim();
        let body = trimmed
            .strip_prefix('v')
            .or_else(|| trimmed.strip_prefix('V'))
            .unwrap_or(trimmed);
        if body.is_empty() {
            return Err(AnsibleError::Playbook(format!(
                "invalid SemVer version '{raw}': empty version"
            )));
        }

        let (no_build, build) = match body.split_once('+') {
            Some((left, b)) => {
                if b.is_empty() {
                    return Err(AnsibleError::Playbook(format!(
                        "invalid SemVer version '{raw}': empty build metadata"
                    )));
                }
                (left, Some(b.to_string()))
            }
            None => (body, None),
        };

        let (core, pre) = match no_build.split_once('-') {
            Some((left, p)) => {
                if p.is_empty() {
                    return Err(AnsibleError::Playbook(format!(
                        "invalid SemVer version '{raw}': empty prerelease identifier"
                    )));
                }
                (left, Some(p.to_string()))
            }
            None => (no_build, None),
        };

        let parts: Vec<&str> = core.split('.').collect();
        if parts.is_empty() || parts.len() > 3 {
            return Err(AnsibleError::Playbook(format!(
                "invalid SemVer version '{raw}': expected 1 to 3 numeric components"
            )));
        }
        let mut nums = [0u64; 3];
        for (idx, part) in parts.iter().enumerate() {
            if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
                return Err(AnsibleError::Playbook(format!(
                    "invalid SemVer version '{raw}': non-numeric component '{part}'"
                )));
            }
            let val = part.parse::<u64>().map_err(|_| {
                AnsibleError::Playbook(format!(
                    "invalid SemVer version '{raw}': integer overflow in '{part}'"
                ))
            })?;
            if let Some(slot) = nums.get_mut(idx) {
                *slot = val;
            }
        }
        let major = nums.first().copied().unwrap_or(0);
        let minor = nums.get(1).copied().unwrap_or(0);
        let patch = nums.get(2).copied().unwrap_or(0);
        Ok((
            Self {
                major,
                minor,
                patch,
                pre,
                build,
            },
            parts.len(),
        ))
    }

    pub fn is_prerelease(&self) -> bool {
        self.pre.is_some()
    }
}

impl fmt::Display for SemVer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)?;
        if let Some(ref pre) = self.pre {
            write!(f, "-{pre}")?;
        }
        if let Some(ref build) = self.build {
            write!(f, "+{build}")?;
        }
        Ok(())
    }
}

impl PartialEq for SemVer {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for SemVer {}

impl PartialOrd for SemVer {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for SemVer {
    fn cmp(&self, other: &Self) -> Ordering {
        self.major
            .cmp(&other.major)
            .then_with(|| self.minor.cmp(&other.minor))
            .then_with(|| self.patch.cmp(&other.patch))
            .then_with(|| match (&self.pre, &other.pre) {
                (None, None) => Ordering::Equal,
                (None, Some(_)) => Ordering::Greater,
                (Some(_), None) => Ordering::Less,
                (Some(a), Some(b)) => compare_prerelease(a, b),
            })
    }
}

fn compare_prerelease(a: &str, b: &str) -> Ordering {
    let mut ai = a.split('.');
    let mut bi = b.split('.');
    loop {
        match (ai.next(), bi.next()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(sa), Some(sb)) => {
                let na = sa.parse::<u64>().ok();
                let nb = sb.parse::<u64>().ok();
                let ord = match (na, nb) {
                    (Some(x), Some(y)) => x.cmp(&y),
                    (Some(_), None) => Ordering::Less,
                    (None, Some(_)) => Ordering::Greater,
                    (None, None) => sa.cmp(sb),
                };
                if ord != Ordering::Equal {
                    return ord;
                }
            }
        }
    }
}

/// Atomic comparator within a SemVer constraint range.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum VersionComparator {
    Any,
    Ge(SemVer),
    Le(SemVer),
    Gt(SemVer),
    Lt(SemVer),
    Eq(SemVer),
    Ne(SemVer),
    /// Compatible release `~=X.Y.Z` (`>=X.Y.Z, <X.(Y+1).0`) or `~=X.Y` (`>=X.Y.0, <(X+1).0.0`).
    Compatible {
        lower: SemVer,
        upper: SemVer,
    },
    /// Wildcard prefix match `==X.Y.*` / `X.Y.*` (`>=X.Y.0, <X.(Y+1).0`).
    WildcardRange {
        lower: SemVer,
        upper: SemVer,
        negated: bool,
    },
}

impl VersionComparator {
    pub fn matches(&self, v: &SemVer) -> bool {
        match self {
            Self::Any => true,
            Self::Ge(bound) => v >= bound,
            Self::Le(bound) => v <= bound,
            Self::Gt(bound) => v > bound,
            Self::Lt(bound) => v < bound,
            Self::Eq(bound) => v == bound,
            Self::Ne(bound) => v != bound,
            Self::Compatible { lower, upper } => v >= lower && v < upper,
            Self::WildcardRange {
                lower,
                upper,
                negated,
            } => {
                let in_range = v >= lower && v < upper;
                if *negated {
                    !in_range
                } else {
                    in_range
                }
            }
        }
    }
}

/// Parsed Ansible Galaxy / PEP 440 SemVer version requirement (AND of comma-separated clauses).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionReq {
    pub raw: String,
    pub comparators: Vec<VersionComparator>,
}

impl VersionReq {
    /// Parse a version constraint expression such as `>=1.2.0,<2.0.0,!=1.5.0`, `~=2.3.1`, `==1.4.*`, or `*`.
    pub fn parse(spec: &str) -> Result<Self, AnsibleError> {
        let trimmed = spec.trim();
        if trimmed.is_empty() || trimmed == "*" {
            return Ok(Self {
                raw: if trimmed.is_empty() {
                    "*".to_string()
                } else {
                    trimmed.to_string()
                },
                comparators: vec![VersionComparator::Any],
            });
        }

        let mut comparators = Vec::new();
        for part in trimmed.split(',') {
            let clause = part.trim();
            if clause.is_empty() {
                return Err(AnsibleError::Playbook(format!(
                    "invalid version constraint '{spec}': empty clause"
                )));
            }
            comparators.push(parse_single_comparator(clause, spec)?);
        }
        Ok(Self {
            raw: trimmed.to_string(),
            comparators,
        })
    }

    /// Return true iff `v` satisfies every comparator in this requirement.
    pub fn matches(&self, v: &SemVer) -> bool {
        self.comparators.iter().all(|c| c.matches(v))
    }
}

fn parse_single_comparator(
    clause: &str,
    full_spec: &str,
) -> Result<VersionComparator, AnsibleError> {
    if clause == "*" {
        return Ok(VersionComparator::Any);
    }
    if let Some(rest) = clause.strip_prefix(">=") {
        return Ok(VersionComparator::Ge(SemVer::parse(rest)?));
    }
    if let Some(rest) = clause.strip_prefix("<=") {
        return Ok(VersionComparator::Le(SemVer::parse(rest)?));
    }
    if let Some(rest) = clause.strip_prefix("!=") {
        let r = rest.trim();
        if r.ends_with(".*") {
            let (lower, upper) = parse_wildcard_bounds(r, full_spec)?;
            return Ok(VersionComparator::WildcardRange {
                lower,
                upper,
                negated: true,
            });
        }
        return Ok(VersionComparator::Ne(SemVer::parse(r)?));
    }
    if let Some(rest) = clause.strip_prefix("~=") {
        let (lower, precision) = SemVer::parse_with_precision(rest)?;
        let upper = match precision {
            3 => SemVer {
                major: lower.major,
                minor: lower.minor.saturating_add(1),
                patch: 0,
                pre: None,
                build: None,
            },
            2 => SemVer {
                major: lower.major.saturating_add(1),
                minor: 0,
                patch: 0,
                pre: None,
                build: None,
            },
            _ => {
                return Err(AnsibleError::Playbook(format!(
                    "invalid compatible release operator '~=' in '{full_spec}': requires at least MAJOR.MINOR"
                )));
            }
        };
        return Ok(VersionComparator::Compatible { lower, upper });
    }
    if let Some(rest) = clause.strip_prefix("==") {
        let r = rest.trim();
        if r == "*" {
            return Ok(VersionComparator::Any);
        }
        if r.ends_with(".*") {
            let (lower, upper) = parse_wildcard_bounds(r, full_spec)?;
            return Ok(VersionComparator::WildcardRange {
                lower,
                upper,
                negated: false,
            });
        }
        return Ok(VersionComparator::Eq(SemVer::parse(r)?));
    }
    if let Some(rest) = clause.strip_prefix('>') {
        return Ok(VersionComparator::Gt(SemVer::parse(rest)?));
    }
    if let Some(rest) = clause.strip_prefix('<') {
        return Ok(VersionComparator::Lt(SemVer::parse(rest)?));
    }
    if let Some(rest) = clause.strip_prefix('=') {
        let r = rest.trim();
        if r.ends_with(".*") {
            let (lower, upper) = parse_wildcard_bounds(r, full_spec)?;
            return Ok(VersionComparator::WildcardRange {
                lower,
                upper,
                negated: false,
            });
        }
        return Ok(VersionComparator::Eq(SemVer::parse(r)?));
    }
    if let Some(rest) = clause.strip_prefix('^') {
        let lower = SemVer::parse(rest)?;
        let upper = if lower.major > 0 {
            SemVer {
                major: lower.major.saturating_add(1),
                minor: 0,
                patch: 0,
                pre: None,
                build: None,
            }
        } else if lower.minor > 0 {
            SemVer {
                major: 0,
                minor: lower.minor.saturating_add(1),
                patch: 0,
                pre: None,
                build: None,
            }
        } else {
            SemVer {
                major: 0,
                minor: 0,
                patch: lower.patch.saturating_add(1),
                pre: None,
                build: None,
            }
        };
        return Ok(VersionComparator::Compatible { lower, upper });
    }
    if clause.ends_with(".*") {
        let (lower, upper) = parse_wildcard_bounds(clause, full_spec)?;
        return Ok(VersionComparator::WildcardRange {
            lower,
            upper,
            negated: false,
        });
    }
    Ok(VersionComparator::Eq(SemVer::parse(clause)?))
}

fn parse_wildcard_bounds(expr: &str, full_spec: &str) -> Result<(SemVer, SemVer), AnsibleError> {
    let prefix = expr.trim().trim_end_matches(".*");
    let (lower, precision) = SemVer::parse_with_precision(prefix)?;
    let upper = match precision {
        1 => SemVer {
            major: lower.major.saturating_add(1),
            minor: 0,
            patch: 0,
            pre: None,
            build: None,
        },
        2 => SemVer {
            major: lower.major,
            minor: lower.minor.saturating_add(1),
            patch: 0,
            pre: None,
            build: None,
        },
        _ => {
            return Err(AnsibleError::Playbook(format!(
                "invalid wildcard version constraint '{expr}' in '{full_spec}'"
            )));
        }
    };
    Ok((lower, upper))
}

/// Statically check whether a set of SemVer requirements has a non-empty intersection.
pub fn check_version_reqs_satisfiable(reqs: &[&VersionReq]) -> Result<(), String> {
    let mut lower: Option<(SemVer, bool)> = None;
    let mut upper: Option<(SemVer, bool)> = None;
    let mut excluded: Vec<SemVer> = Vec::new();
    let mut excluded_ranges: Vec<(SemVer, SemVer)> = Vec::new();

    let tighten_lower = |cur: &mut Option<(SemVer, bool)>, cand: SemVer, incl: bool| {
        let replace = match cur {
            None => true,
            Some((ev, ei)) => match cand.cmp(ev) {
                Ordering::Greater => true,
                Ordering::Equal => !incl && *ei,
                Ordering::Less => false,
            },
        };
        if replace {
            *cur = Some((cand, incl));
        }
    };

    let tighten_upper = |cur: &mut Option<(SemVer, bool)>, cand: SemVer, incl: bool| {
        let replace = match cur {
            None => true,
            Some((ev, ei)) => match cand.cmp(ev) {
                Ordering::Less => true,
                Ordering::Equal => !incl && *ei,
                Ordering::Greater => false,
            },
        };
        if replace {
            *cur = Some((cand, incl));
        }
    };

    for req in reqs {
        for cmp in &req.comparators {
            match cmp {
                VersionComparator::Any => {}
                VersionComparator::Ge(v) => tighten_lower(&mut lower, v.clone(), true),
                VersionComparator::Gt(v) => tighten_lower(&mut lower, v.clone(), false),
                VersionComparator::Le(v) => tighten_upper(&mut upper, v.clone(), true),
                VersionComparator::Lt(v) => tighten_upper(&mut upper, v.clone(), false),
                VersionComparator::Eq(v) => {
                    tighten_lower(&mut lower, v.clone(), true);
                    tighten_upper(&mut upper, v.clone(), true);
                }
                VersionComparator::Ne(v) => excluded.push(v.clone()),
                VersionComparator::Compatible { lower: l, upper: u } => {
                    tighten_lower(&mut lower, l.clone(), true);
                    tighten_upper(&mut upper, u.clone(), false);
                }
                VersionComparator::WildcardRange {
                    lower: l,
                    upper: u,
                    negated,
                } => {
                    if *negated {
                        excluded_ranges.push((l.clone(), u.clone()));
                    } else {
                        tighten_lower(&mut lower, l.clone(), true);
                        tighten_upper(&mut upper, u.clone(), false);
                    }
                }
            }
        }
    }

    if let (Some((lv, li)), Some((uv, ui))) = (&lower, &upper) {
        match lv.cmp(uv) {
            Ordering::Greater => {
                return Err(format!(
                    "empty version range: lower bound {} exceeds upper bound {}",
                    if *li {
                        format!(">={lv}")
                    } else {
                        format!(">{lv}")
                    },
                    if *ui {
                        format!("<={uv}")
                    } else {
                        format!("<{uv}")
                    }
                ));
            }
            Ordering::Equal => {
                if !(*li && *ui) {
                    return Err(format!(
                        "empty version range around {lv}: conflicting inclusive/exclusive bounds"
                    ));
                }
                if excluded.iter().any(|e| e == lv) {
                    return Err(format!(
                        "pinned version =={lv} is explicitly excluded by !={lv}"
                    ));
                }
                if excluded_ranges.iter().any(|(el, eu)| lv >= el && lv < eu) {
                    return Err(format!(
                        "pinned version =={lv} is excluded by a wildcard negation range"
                    ));
                }
            }
            Ordering::Less => {}
        }
    }
    Ok(())
}

/// Parsed Ansible collection manifest (`galaxy.yml` or installed `MANIFEST.json`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CollectionManifest {
    pub namespace: String,
    pub name: String,
    pub fqcn: String,
    pub version: String,
    #[serde(default)]
    pub dependencies: BTreeMap<String, String>,
    #[serde(default)]
    pub authors: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

/// Parse an Ansible collection `galaxy.yml` string.
pub fn parse_galaxy_manifest_yaml(yaml_str: &str) -> Result<CollectionManifest, AnsibleError> {
    let raw: serde_yaml::Value = serde_yaml::from_str(yaml_str)?;
    let json = yaml_to_json_with_keyring(raw, None)?;
    parse_galaxy_manifest_json_obj(&json, None)
}

/// Parse an Ansible collection `galaxy.yml` or `MANIFEST.json` file from disk.
pub fn parse_galaxy_manifest_file(path: &Path) -> Result<CollectionManifest, AnsibleError> {
    let content =
        fs::read_to_string(path).map_err(|e| AnsibleError::io(path.display().to_string(), e))?;
    let json = if path
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case("MANIFEST.json"))
    {
        let doc: Value = serde_json::from_str(&content)?;
        doc.get("collection_info").cloned().unwrap_or(doc)
    } else {
        let raw: serde_yaml::Value = serde_yaml::from_str(&content)?;
        yaml_to_json_with_keyring(raw, None)?
    };
    parse_galaxy_manifest_json_obj(&json, Some(path.display().to_string()))
}

fn parse_galaxy_manifest_json_obj(
    json: &Value,
    path: Option<String>,
) -> Result<CollectionManifest, AnsibleError> {
    let Value::Object(map) = json else {
        return Err(AnsibleError::Playbook(
            "galaxy.yml must be a YAML mapping".to_string(),
        ));
    };
    let namespace = map
        .get("namespace")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| AnsibleError::Playbook("galaxy.yml missing required 'namespace'".into()))?
        .to_string();
    let name = map
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| AnsibleError::Playbook("galaxy.yml missing required 'name'".into()))?
        .to_string();
    let version = map
        .get("version")
        .and_then(|v| match v {
            Value::String(s) => Some(s.trim().to_string()),
            Value::Number(n) => Some(n.to_string()),
            _ => None,
        })
        .filter(|s| !s.is_empty())
        .ok_or_else(|| AnsibleError::Playbook("galaxy.yml missing required 'version'".into()))?;
    // Validate SemVer syntax on the collection manifest version.
    let _ = SemVer::parse(&version)?;

    let mut dependencies = BTreeMap::new();
    if let Some(dep_val) = map.get("dependencies") {
        match dep_val {
            Value::Null => {}
            Value::Object(dep_map) => {
                for (dep_name, dep_ver) in dep_map {
                    let constraint = match dep_ver {
                        Value::String(s) => s.trim().to_string(),
                        Value::Number(n) => n.to_string(),
                        Value::Null => "*".to_string(),
                        other => {
                            return Err(AnsibleError::Playbook(format!(
                                "galaxy.yml dependency '{dep_name}' version must be string, got {other}"
                            )));
                        }
                    };
                    let _ = VersionReq::parse(&constraint)?;
                    dependencies.insert(dep_name.trim().to_string(), constraint);
                }
            }
            other => {
                return Err(AnsibleError::Playbook(format!(
                    "galaxy.yml 'dependencies' must be a mapping, got {other}"
                )));
            }
        }
    }

    let authors = match map.get("authors") {
        Some(Value::Array(arr)) => arr
            .iter()
            .filter_map(Value::as_str)
            .map(String::from)
            .collect(),
        _ => Vec::new(),
    };
    let description = map
        .get("description")
        .and_then(Value::as_str)
        .map(String::from);

    let fqcn = format!("{namespace}.{name}");
    Ok(CollectionManifest {
        namespace,
        name,
        fqcn,
        version,
        dependencies,
        authors,
        description,
        path,
    })
}

/// Discover locally installed Ansible collections (`galaxy.yml` or `MANIFEST.json`) under `collections_paths`.
pub fn discover_installed_collections(
    collections_paths: &[PathBuf],
) -> Result<Vec<CollectionManifest>, AnsibleError> {
    let mut manifests: Vec<CollectionManifest> = Vec::new();
    let mut seen: BTreeSet<(String, String)> = BTreeSet::new();

    for base in collections_paths {
        if !base.is_dir() {
            continue;
        }
        let mut roots = vec![base.clone()];
        let nested = base.join("ansible_collections");
        if nested.is_dir() {
            roots.insert(0, nested);
        }
        for root in roots {
            collect_manifests_recursive(&root, 0, &mut seen, &mut manifests)?;
        }
    }

    manifests.sort_by(|a, b| {
        a.fqcn.cmp(&b.fqcn).then_with(|| {
            let va = SemVer::parse(&a.version).ok();
            let vb = SemVer::parse(&b.version).ok();
            vb.cmp(&va).then_with(|| a.version.cmp(&b.version))
        })
    });
    Ok(manifests)
}

fn collect_manifests_recursive(
    dir: &Path,
    depth: usize,
    seen: &mut BTreeSet<(String, String)>,
    out: &mut Vec<CollectionManifest>,
) -> Result<(), AnsibleError> {
    if depth > 3 || !dir.is_dir() {
        return Ok(());
    }
    for fname in ["galaxy.yml", "galaxy.yaml", "MANIFEST.json"] {
        let candidate = dir.join(fname);
        if candidate.is_file() {
            let m = parse_galaxy_manifest_file(&candidate)?;
            if seen.insert((m.fqcn.clone(), m.version.clone())) {
                out.push(m);
            }
            return Ok(());
        }
    }
    let rd = fs::read_dir(dir).map_err(|e| AnsibleError::io(dir.display().to_string(), e))?;
    let mut subdirs: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    subdirs.sort();
    for sd in subdirs {
        let name = sd.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        if !name.starts_with('.') {
            collect_manifests_recursive(&sd, depth + 1, seen, out)?;
        }
    }
    Ok(())
}

/// Metadata for a single available package version in a `GalaxyCatalog`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CatalogPackageVersion {
    pub version: String,
    #[serde(default)]
    pub dependencies: BTreeMap<String, String>,
    #[serde(default)]
    pub collections: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub src: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scm: Option<String>,
}

/// Available collection and role versions used by the offline deterministic SemVer resolver.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct GalaxyCatalog {
    #[serde(default)]
    pub collections: BTreeMap<String, Vec<CatalogPackageVersion>>,
    #[serde(default)]
    pub roles: BTreeMap<String, Vec<CatalogPackageVersion>>,
}

/// Parse a `GalaxyCatalog` from YAML or JSON.
pub fn parse_galaxy_catalog_yaml(yaml_str: &str) -> Result<GalaxyCatalog, AnsibleError> {
    let raw: serde_yaml::Value = serde_yaml::from_str(yaml_str)?;
    let json = yaml_to_json_with_keyring(raw, None)?;
    serde_json::from_value(json)
        .map_err(|e| AnsibleError::Playbook(format!("invalid galaxy catalog: {e}")))
}

/// Parse a `GalaxyCatalog` file from disk.
pub fn parse_galaxy_catalog_file(path: &Path) -> Result<GalaxyCatalog, AnsibleError> {
    let content =
        fs::read_to_string(path).map_err(|e| AnsibleError::io(path.display().to_string(), e))?;
    parse_galaxy_catalog_yaml(&content)
}

/// Provenance of a version constraint placed on a collection or role.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
pub struct ConstraintOrigin {
    pub requester: String,
    pub constraint: String,
}

/// Resolved & pinned collection entry in a deterministic Galaxy lock manifest.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LockedCollection {
    pub name: String,
    pub version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    pub constraints: Vec<ConstraintOrigin>,
    pub dependencies: BTreeMap<String, String>,
    pub sha256: String,
}

/// Resolved & pinned role entry in a deterministic Galaxy lock manifest.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LockedRole {
    pub name: String,
    pub version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub src: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scm: Option<String>,
    pub constraints: Vec<ConstraintOrigin>,
    pub dependencies: Vec<String>,
    pub sha256: String,
}

/// Structured conflict reported by `resolve_galaxy_dependencies`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GalaxyConflict {
    pub package: String,
    pub kind: String,
    pub constraints: Vec<ConstraintOrigin>,
    pub message: String,
}

/// Deterministic lock manifest produced by `resolve_galaxy_dependencies` (`ansible-rs galaxy resolve`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GalaxyLockManifest {
    pub lockfile_version: u32,
    pub passed: bool,
    pub resolved_collections: BTreeMap<String, LockedCollection>,
    pub resolved_roles: BTreeMap<String, LockedRole>,
    pub install_order: Vec<String>,
    pub collection_dependency_graph: BTreeMap<String, Vec<String>>,
    pub role_dependency_graph: BTreeMap<String, Vec<String>>,
    pub conflicts: Vec<GalaxyConflict>,
    pub cycles: Vec<Vec<String>>,
    pub errors: Vec<String>,
}

#[derive(Debug, Clone)]
struct RoleExtendedMeta {
    version: Option<String>,
    dependencies: Vec<(String, Option<String>)>,
    collections: Vec<String>,
}

fn read_role_extended_meta(role_dir: &Path) -> Result<RoleExtendedMeta, AnsibleError> {
    let Some(meta_path) = find_role_subdir_main(role_dir, "meta") else {
        return Ok(RoleExtendedMeta {
            version: None,
            dependencies: Vec::new(),
            collections: Vec::new(),
        });
    };
    let text = fs::read_to_string(&meta_path)
        .map_err(|e| AnsibleError::io(meta_path.display().to_string(), e))?;
    let raw: serde_yaml::Value = serde_yaml::from_str(&text)?;
    let json = yaml_to_json_with_keyring(raw, None)?;
    let Value::Object(map) = json else {
        return Ok(RoleExtendedMeta {
            version: None,
            dependencies: Vec::new(),
            collections: Vec::new(),
        });
    };
    let version = map
        .get("galaxy_info")
        .and_then(Value::as_object)
        .and_then(|gi| gi.get("version"))
        .and_then(|v| match v {
            Value::String(s) => Some(s.trim().to_string()),
            Value::Number(n) => Some(n.to_string()),
            _ => None,
        })
        .filter(|s| !s.is_empty());

    let mut dependencies = Vec::new();
    if let Some(Value::Array(arr)) = map.get("dependencies") {
        for item in arr {
            match item {
                Value::String(s) => {
                    let n = s.trim();
                    if !n.is_empty() {
                        dependencies.push((n.to_string(), None));
                    }
                }
                Value::Object(dm) => {
                    let dep_name = dm
                        .get("role")
                        .or_else(|| dm.get("name"))
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty());
                    if let Some(n) = dep_name {
                        let dep_ver = dm
                            .get("version")
                            .and_then(|v| match v {
                                Value::String(s) => Some(s.trim().to_string()),
                                Value::Number(num) => Some(num.to_string()),
                                _ => None,
                            })
                            .filter(|s| !s.is_empty());
                        dependencies.push((n.to_string(), dep_ver));
                    }
                }
                _ => {}
            }
        }
    }

    let mut collections = Vec::new();
    if let Some(Value::Array(arr)) = map.get("collections") {
        for item in arr {
            if let Some(s) = item.as_str() {
                let trimmed = s.trim();
                if !trimmed.is_empty() {
                    collections.push(trimmed.to_string());
                }
            }
        }
    }

    Ok(RoleExtendedMeta {
        version,
        dependencies,
        collections,
    })
}

fn compute_lock_sha256(kind: &str, name: &str, version: &str, deps: &[(String, String)]) -> String {
    let mut canonical = format!("{kind}:{name}@{version}");
    for (dk, dv) in deps {
        canonical.push('|');
        canonical.push_str(dk);
        canonical.push('=');
        canonical.push_str(dv);
    }
    sha256_hex(canonical.as_bytes())
}

fn topological_sort_deterministic(graph: &BTreeMap<String, Vec<String>>) -> Vec<String> {
    // Nodes with 0 dependencies come FIRST (install order: dependencies before dependents).
    let mut all_nodes: BTreeSet<String> = BTreeSet::new();
    let mut remaining_deps: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut reverse_edges: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();

    for (node, deps) in graph {
        all_nodes.insert(node.clone());
        remaining_deps.entry(node.clone()).or_default();
        for dep in deps {
            all_nodes.insert(dep.clone());
            remaining_deps.entry(dep.clone()).or_default();
            if dep != node {
                remaining_deps
                    .entry(node.clone())
                    .or_default()
                    .insert(dep.clone());
                reverse_edges
                    .entry(dep.clone())
                    .or_default()
                    .insert(node.clone());
            }
        }
    }

    let mut ready: BTreeSet<String> = BTreeSet::new();
    for node in &all_nodes {
        if remaining_deps.get(node).is_none_or(|deps| deps.is_empty()) {
            ready.insert(node.clone());
        }
    }

    let mut order = Vec::with_capacity(all_nodes.len());
    while let Some(next) = ready.pop_first() {
        order.push(next.clone());
        if let Some(dependents) = reverse_edges.get(&next) {
            for dep_node in dependents {
                if let Some(set) = remaining_deps.get_mut(dep_node) {
                    set.remove(&next);
                    if set.is_empty() {
                        ready.insert(dep_node.clone());
                    }
                }
            }
        }
    }
    order
}

/// Resolve `requirements.yml` roles & collections with full SemVer backtracking, conflict detection,
/// cycle detection, and deterministic lock manifest generation.
pub fn resolve_galaxy_dependencies(
    requirements: &GalaxyRequirements,
    collections_paths: &[PathBuf],
    roles_paths: &[PathBuf],
    catalog: Option<&GalaxyCatalog>,
) -> Result<GalaxyLockManifest, AnsibleError> {
    let mut conflicts: Vec<GalaxyConflict> = Vec::new();
    let mut errors: Vec<String> = Vec::new();

    // 1. Build unified collection candidate pool: catalog + discovered local `galaxy.yml` / `MANIFEST.json`.
    let mut col_candidates: BTreeMap<String, Vec<(SemVer, CatalogPackageVersion)>> =
        BTreeMap::new();
    let mut push_col_cand =
        |fqcn: String, pkg: CatalogPackageVersion| -> Result<(), AnsibleError> {
            let sv = SemVer::parse(&pkg.version)?;
            let list = col_candidates.entry(fqcn).or_default();
            if !list.iter().any(|(existing, _)| existing == &sv) {
                list.push((sv, pkg));
            }
            Ok(())
        };

    if let Some(cat) = catalog {
        for (fqcn, versions) in &cat.collections {
            for pkg in versions {
                push_col_cand(fqcn.clone(), pkg.clone())?;
            }
        }
    }
    for local_col in discover_installed_collections(collections_paths)? {
        push_col_cand(
            local_col.fqcn.clone(),
            CatalogPackageVersion {
                version: local_col.version,
                dependencies: local_col.dependencies,
                collections: Vec::new(),
                source: local_col.path,
                src: None,
                scm: None,
            },
        )?;
    }
    for list in col_candidates.values_mut() {
        // Highest SemVer first for deterministic greedy-with-backtracking preference.
        list.sort_by(|a, b| b.0.cmp(&a.0));
    }

    // 2. Build unified role candidate pool: catalog + discovered local roles (`meta/main.yml`).
    let mut role_candidates: BTreeMap<String, Vec<(Option<SemVer>, CatalogPackageVersion)>> =
        BTreeMap::new();
    if let Some(cat) = catalog {
        for (rname, versions) in &cat.roles {
            let list = role_candidates.entry(rname.clone()).or_default();
            for pkg in versions {
                let sv = SemVer::parse(&pkg.version).ok();
                if !list
                    .iter()
                    .any(|(_, existing)| existing.version == pkg.version)
                {
                    list.push((sv, pkg.clone()));
                }
            }
        }
    }
    let installed_roles = discover_installed_roles(roles_paths)?;
    for ir in &installed_roles {
        let ext = read_role_extended_meta(Path::new(&ir.path))?;
        let mut deps_map = BTreeMap::new();
        for (dn, dv) in ext.dependencies {
            deps_map.insert(dn, dv.unwrap_or_else(|| "*".to_string()));
        }
        let ver_str = ext.version.unwrap_or_else(|| "0.0.0".to_string());
        let sv = SemVer::parse(&ver_str).ok();
        let list = role_candidates.entry(ir.name.clone()).or_default();
        if !list.iter().any(|(_, existing)| existing.version == ver_str) {
            list.push((
                sv,
                CatalogPackageVersion {
                    version: ver_str,
                    dependencies: deps_map,
                    collections: ext.collections,
                    source: Some(ir.path.clone()),
                    src: None,
                    scm: None,
                },
            ));
        }
    }
    for list in role_candidates.values_mut() {
        list.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.version.cmp(&a.1.version)));
    }

    // 3. Collect root collection constraints from `requirements.yml`.
    let mut root_col_constraints: BTreeMap<String, Vec<(ConstraintOrigin, VersionReq)>> =
        BTreeMap::new();
    let mut root_col_sources: BTreeMap<String, String> = BTreeMap::new();
    for cr in &requirements.collections {
        let raw_ver = cr.version.as_deref().unwrap_or("*");
        let parsed_req = VersionReq::parse(raw_ver)?;
        if let Some(ref src) = cr.source {
            root_col_sources.insert(cr.name.clone(), src.clone());
        }
        root_col_constraints
            .entry(cr.name.clone())
            .or_default()
            .push((
                ConstraintOrigin {
                    requester: "requirements.yml".to_string(),
                    constraint: raw_ver.to_string(),
                },
                parsed_req,
            ));
    }

    // 4. Resolve roles & transitive `meta/main.yml` dependencies (collecting any role-declared collections).
    let mut resolved_roles: BTreeMap<String, LockedRole> = BTreeMap::new();
    let mut role_graph: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut role_constraints: BTreeMap<String, Vec<ConstraintOrigin>> = BTreeMap::new();
    let mut role_meta_by_req: BTreeMap<String, (Option<String>, Option<String>)> = BTreeMap::new();

    for rr in &requirements.roles {
        role_meta_by_req.insert(rr.name.clone(), (rr.src.clone(), rr.scm.clone()));
        role_constraints
            .entry(rr.name.clone())
            .or_default()
            .push(ConstraintOrigin {
                requester: "requirements.yml".to_string(),
                constraint: rr.version.clone().unwrap_or_else(|| "*".to_string()),
            });
    }

    // Expand transitive role dependencies iteratively.
    let mut visited_roles: BTreeSet<String> = BTreeSet::new();
    loop {
        let next_role = role_constraints
            .keys()
            .find(|r| !visited_roles.contains(*r))
            .cloned();
        let Some(rname) = next_role else {
            break;
        };
        visited_roles.insert(rname.clone());

        let origins = role_constraints.get(&rname).cloned().unwrap_or_default();
        let mut semver_reqs: Vec<VersionReq> = Vec::new();
        let mut non_semver_pins: BTreeSet<String> = BTreeSet::new();
        for o in &origins {
            if o.constraint == "*" || o.constraint.is_empty() {
                continue;
            }
            match VersionReq::parse(&o.constraint) {
                Ok(vr) => semver_reqs.push(vr),
                Err(_) => {
                    non_semver_pins.insert(o.constraint.clone());
                }
            }
        }

        if non_semver_pins.len() > 1 {
            let msg = format!(
                "role '{rname}' has conflicting non-SemVer refs: {:?}",
                non_semver_pins.into_iter().collect::<Vec<_>>()
            );
            errors.push(msg.clone());
            conflicts.push(GalaxyConflict {
                package: rname.clone(),
                kind: "role".to_string(),
                constraints: origins,
                message: msg,
            });
            continue;
        }
        let req_refs: Vec<&VersionReq> = semver_reqs.iter().collect();
        if let Err(range_err) = check_version_reqs_satisfiable(&req_refs) {
            let msg = format!("role '{rname}' has conflicting version constraints: {range_err}");
            errors.push(msg.clone());
            conflicts.push(GalaxyConflict {
                package: rname.clone(),
                kind: "role".to_string(),
                constraints: origins,
                message: msg,
            });
            continue;
        }

        let Some(cands) = role_candidates.get(&rname) else {
            let msg = format!("role '{rname}' not found in roles_paths or catalog");
            errors.push(msg.clone());
            conflicts.push(GalaxyConflict {
                package: rname.clone(),
                kind: "role".to_string(),
                constraints: origins,
                message: msg,
            });
            continue;
        };

        let chosen = cands.iter().find(|(sv_opt, pkg)| {
            if let Some(pin) = non_semver_pins.iter().next() {
                if pkg.version != *pin {
                    return false;
                }
            }
            if !semver_reqs.is_empty() {
                let Some(sv) = sv_opt else {
                    return false;
                };
                if !semver_reqs.iter().all(|r| r.matches(sv)) {
                    return false;
                }
            }
            true
        });

        let Some((_, chosen_pkg)) = chosen else {
            let avail: Vec<String> = cands.iter().map(|(_, p)| p.version.clone()).collect();
            let msg = format!(
                "no available version of role '{rname}' satisfies constraints (available: [{}])",
                avail.join(", ")
            );
            errors.push(msg.clone());
            conflicts.push(GalaxyConflict {
                package: rname.clone(),
                kind: "role".to_string(),
                constraints: origins,
                message: msg,
            });
            continue;
        };

        // Add transitive role dependencies & collection declarations.
        let mut dep_names: Vec<String> = Vec::new();
        let mut dep_pairs: Vec<(String, String)> = Vec::new();
        for (dep_name, dep_ver) in &chosen_pkg.dependencies {
            dep_names.push(dep_name.clone());
            dep_pairs.push((dep_name.clone(), dep_ver.clone()));
            role_constraints
                .entry(dep_name.clone())
                .or_default()
                .push(ConstraintOrigin {
                    requester: format!("role:{rname}@{}", chosen_pkg.version),
                    constraint: dep_ver.clone(),
                });
        }
        for col_name in &chosen_pkg.collections {
            let parsed = VersionReq::parse("*")?;
            root_col_constraints
                .entry(col_name.clone())
                .or_default()
                .push((
                    ConstraintOrigin {
                        requester: format!("role:{rname}@{}", chosen_pkg.version),
                        constraint: "*".to_string(),
                    },
                    parsed,
                ));
        }
        role_graph.insert(rname.clone(), dep_names.clone());

        let (req_src, req_scm) = role_meta_by_req
            .get(&rname)
            .cloned()
            .unwrap_or((None, None));
        let sha256 = compute_lock_sha256("role", &rname, &chosen_pkg.version, &dep_pairs);
        let mut sorted_origins = origins;
        sorted_origins.sort();
        sorted_origins.dedup();

        resolved_roles.insert(
            rname.clone(),
            LockedRole {
                name: rname,
                version: chosen_pkg.version.clone(),
                src: req_src
                    .or_else(|| chosen_pkg.src.clone())
                    .or_else(|| chosen_pkg.source.clone()),
                scm: req_scm.or_else(|| chosen_pkg.scm.clone()),
                constraints: sorted_origins,
                dependencies: dep_names,
                sha256,
            },
        );
    }

    // Re-check resolved roles against any constraints added later by other roles.
    for (rname, locked) in &mut resolved_roles {
        if let Some(all_origins) = role_constraints.get(rname) {
            let mut sorted = all_origins.clone();
            sorted.sort();
            sorted.dedup();
            locked.constraints = sorted.clone();
            if let Ok(sv) = SemVer::parse(&locked.version) {
                for o in &sorted {
                    if let Ok(vr) = VersionReq::parse(&o.constraint) {
                        if !vr.matches(&sv) {
                            let msg = format!(
                                "role '{rname}' resolved to {} which violates {} from {}",
                                locked.version, o.constraint, o.requester
                            );
                            errors.push(msg.clone());
                            conflicts.push(GalaxyConflict {
                                package: rname.clone(),
                                kind: "role".to_string(),
                                constraints: sorted.clone(),
                                message: msg,
                            });
                        }
                    }
                }
            }
        }
    }

    // 5. Validate root collection constraint satisfiability statically first.
    let mut root_col_valid = true;
    for (fqcn, list) in &root_col_constraints {
        let req_refs: Vec<&VersionReq> = list.iter().map(|(_, vr)| vr).collect();
        if let Err(range_err) = check_version_reqs_satisfiable(&req_refs) {
            root_col_valid = false;
            let origins: Vec<ConstraintOrigin> = list.iter().map(|(o, _)| o.clone()).collect();
            let msg = format!("collection '{fqcn}' has conflicting constraints: {range_err}");
            errors.push(msg.clone());
            conflicts.push(GalaxyConflict {
                package: fqcn.clone(),
                kind: "collection".to_string(),
                constraints: origins,
                message: msg,
            });
        }
    }

    // 6. Backtracking SemVer solver for collections.
    let mut resolved_collections: BTreeMap<String, LockedCollection> = BTreeMap::new();
    let mut col_graph: BTreeMap<String, Vec<String>> = BTreeMap::new();

    if root_col_valid && !root_col_constraints.is_empty() {
        let mut solver = CollectionBacktracker {
            candidates: &col_candidates,
            steps: 0,
            max_steps: 10_000,
            last_conflict: None,
        };
        let mut chosen: BTreeMap<String, (SemVer, CatalogPackageVersion)> = BTreeMap::new();
        let solved = solver.solve(&root_col_constraints, &mut chosen)?;

        if solved {
            // Recompute complete constraint origins from root + all selected packages.
            let mut final_origins: BTreeMap<String, Vec<ConstraintOrigin>> = BTreeMap::new();
            for (fqcn, list) in &root_col_constraints {
                let entry = final_origins.entry(fqcn.clone()).or_default();
                for (o, _) in list {
                    entry.push(o.clone());
                }
            }
            for (fqcn, (_, pkg)) in &chosen {
                for (dep_name, dep_ver) in &pkg.dependencies {
                    final_origins
                        .entry(dep_name.clone())
                        .or_default()
                        .push(ConstraintOrigin {
                            requester: format!("collection:{fqcn}@{}", pkg.version),
                            constraint: dep_ver.clone(),
                        });
                }
            }

            for (fqcn, (_, pkg)) in chosen {
                let dep_list: Vec<String> = pkg.dependencies.keys().cloned().collect();
                let dep_pairs: Vec<(String, String)> = pkg
                    .dependencies
                    .iter()
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect();
                let sha256 = compute_lock_sha256("collection", &fqcn, &pkg.version, &dep_pairs);
                let mut origins = final_origins.remove(&fqcn).unwrap_or_default();
                origins.sort();
                origins.dedup();

                col_graph.insert(fqcn.clone(), dep_list);
                resolved_collections.insert(
                    fqcn.clone(),
                    LockedCollection {
                        name: fqcn.clone(),
                        version: pkg.version,
                        source: root_col_sources.get(&fqcn).cloned().or(pkg.source),
                        constraints: origins,
                        dependencies: pkg.dependencies,
                        sha256,
                    },
                );
            }
        } else if let Some(conf) = solver.last_conflict {
            errors.push(conf.message.clone());
            conflicts.push(conf);
        } else {
            let msg = "failed to resolve collection version constraints".to_string();
            errors.push(msg.clone());
            conflicts.push(GalaxyConflict {
                package: "*".to_string(),
                kind: "collection".to_string(),
                constraints: Vec::new(),
                message: msg,
            });
        }
    }

    // 7. Detect cycles across both collection and role dependency graphs.
    let mut cycles = Vec::new();
    for cyc in detect_role_cycles(&col_graph) {
        errors.push(format!(
            "circular collection dependency: {}",
            cyc.join(" -> ")
        ));
        cycles.push(cyc);
    }
    for cyc in detect_role_cycles(&role_graph) {
        errors.push(format!("circular role dependency: {}", cyc.join(" -> ")));
        cycles.push(cyc);
    }

    // 8. Build unified deterministic topological install order (collections first, then roles).
    let mut install_order: Vec<String> = Vec::new();
    if cycles.is_empty() {
        for c in topological_sort_deterministic(&col_graph) {
            if resolved_collections.contains_key(&c) {
                install_order.push(format!("collection:{c}"));
            }
        }
        for r in topological_sort_deterministic(&role_graph) {
            if resolved_roles.contains_key(&r) {
                install_order.push(format!("role:{r}"));
            }
        }
    }

    let passed = errors.is_empty() && conflicts.is_empty() && cycles.is_empty();
    Ok(GalaxyLockManifest {
        lockfile_version: 1,
        passed,
        resolved_collections,
        resolved_roles,
        install_order,
        collection_dependency_graph: col_graph,
        role_dependency_graph: role_graph,
        conflicts,
        cycles,
        errors,
    })
}

struct CollectionBacktracker<'a> {
    candidates: &'a BTreeMap<String, Vec<(SemVer, CatalogPackageVersion)>>,
    steps: usize,
    max_steps: usize,
    last_conflict: Option<GalaxyConflict>,
}

impl CollectionBacktracker<'_> {
    fn solve(
        &mut self,
        constraints: &BTreeMap<String, Vec<(ConstraintOrigin, VersionReq)>>,
        chosen: &mut BTreeMap<String, (SemVer, CatalogPackageVersion)>,
    ) -> Result<bool, AnsibleError> {
        self.steps += 1;
        if self.steps > self.max_steps {
            self.last_conflict = Some(GalaxyConflict {
                package: "*".to_string(),
                kind: "collection".to_string(),
                constraints: Vec::new(),
                message: format!(
                    "dependency resolution exceeded backtracking limit ({} steps)",
                    self.max_steps
                ),
            });
            return Ok(false);
        }

        // First verify every already-chosen package still satisfies all accumulated constraints.
        for (pkg_name, (sv, _)) in chosen.iter() {
            if let Some(reqs) = constraints.get(pkg_name) {
                if let Some((origin, _)) = reqs.iter().find(|(_, vr)| !vr.matches(sv)) {
                    let all_origins: Vec<ConstraintOrigin> =
                        reqs.iter().map(|(o, _)| o.clone()).collect();
                    self.last_conflict = Some(GalaxyConflict {
                        package: pkg_name.clone(),
                        kind: "collection".to_string(),
                        constraints: all_origins,
                        message: format!(
                            "version conflict for collection '{pkg_name}': selected {sv} violates '{}' required by {}",
                            origin.constraint, origin.requester
                        ),
                    });
                    return Ok(false);
                }
            }
        }

        // Pick next unresolved package deterministically (lexicographically smallest FQN).
        let next_pkg = constraints
            .keys()
            .find(|k| !chosen.contains_key(*k))
            .cloned();
        let Some(pkg_name) = next_pkg else {
            return Ok(true);
        };

        let reqs = constraints.get(&pkg_name).cloned().unwrap_or_default();
        let req_refs: Vec<&VersionReq> = reqs.iter().map(|(_, vr)| vr).collect();
        let all_origins: Vec<ConstraintOrigin> = reqs.iter().map(|(o, _)| o.clone()).collect();

        if let Err(range_err) = check_version_reqs_satisfiable(&req_refs) {
            self.last_conflict = Some(GalaxyConflict {
                package: pkg_name.clone(),
                kind: "collection".to_string(),
                constraints: all_origins,
                message: format!(
                    "conflicting version ranges for collection '{pkg_name}': {range_err}"
                ),
            });
            return Ok(false);
        }

        let Some(cands) = self.candidates.get(&pkg_name) else {
            self.last_conflict = Some(GalaxyConflict {
                package: pkg_name.clone(),
                kind: "collection".to_string(),
                constraints: all_origins,
                message: format!(
                    "collection '{pkg_name}' not found in collections_paths or catalog"
                ),
            });
            return Ok(false);
        };

        let matching: Vec<&(SemVer, CatalogPackageVersion)> = cands
            .iter()
            .filter(|(sv, _)| reqs.iter().all(|(_, vr)| vr.matches(sv)))
            .collect();

        if matching.is_empty() {
            let avail: Vec<String> = cands.iter().map(|(sv, _)| sv.to_string()).collect();
            let req_list: Vec<String> = all_origins
                .iter()
                .map(|o| format!("{} ({})", o.constraint, o.requester))
                .collect();
            self.last_conflict = Some(GalaxyConflict {
                package: pkg_name.clone(),
                kind: "collection".to_string(),
                constraints: all_origins,
                message: format!(
                    "no version of collection '{pkg_name}' satisfies [{}] (available: [{}])",
                    req_list.join(", "),
                    avail.join(", ")
                ),
            });
            return Ok(false);
        }

        for (sv, pkg) in matching {
            let mut next_constraints = constraints.clone();
            for (dep_name, dep_ver) in &pkg.dependencies {
                let parsed = VersionReq::parse(dep_ver)?;
                next_constraints.entry(dep_name.clone()).or_default().push((
                    ConstraintOrigin {
                        requester: format!("collection:{pkg_name}@{sv}"),
                        constraint: dep_ver.clone(),
                    },
                    parsed,
                ));
            }
            chosen.insert(pkg_name.clone(), (sv.clone(), pkg.clone()));
            if self.solve(&next_constraints, chosen)? {
                return Ok(true);
            }
            chosen.remove(&pkg_name);
        }

        Ok(false)
    }
}
