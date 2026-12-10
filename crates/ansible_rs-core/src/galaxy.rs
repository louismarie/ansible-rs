use crate::error::AnsibleError;
use crate::playbook::{parse_role_meta_yaml_with_keyring, RoleMeta};
use crate::value::yaml_to_json_with_keyring;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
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
