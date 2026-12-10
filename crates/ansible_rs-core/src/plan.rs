use crate::error::AnsibleError;
use crate::inventory::Inventory;
use crate::playbook::{
    compute_serial_batches, parse_playbook_with_keyring, parse_role_meta_yaml_with_keyring,
    parse_tasks_yaml_with_keyring, Play, Playbook, RoleMeta, RoleRef, TaskAction, TaskSpec,
};
use crate::runner::{should_run_tags, RunOptions};
use crate::template::{LookupContext, LookupGuard, TemplateEngine};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

/// A statically resolved task entry in an `ExecutionPlan`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PlannedTask {
    pub section: String,
    pub name: String,
    pub module: String,
    pub tags: Vec<String>,
    pub selected: bool,
    pub has_when: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub loop_kind: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notify: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delegate_to: Option<String>,
    pub run_once: bool,
    pub no_log: bool,
    pub dynamic: bool,
}

/// A statically resolved role (and its `meta/main.yml` dependency chain) in an `ExecutionPlan`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PlannedRole {
    pub name: String,
    pub dependencies: Vec<String>,
    pub allow_duplicates: bool,
    pub tags: Vec<String>,
    pub task_count: usize,
    pub handler_count: usize,
}

/// A statically resolved play in an `ExecutionPlan`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PlannedPlay {
    pub play_index: usize,
    pub name: String,
    pub hosts_pattern: String,
    pub matched_hosts: Vec<String>,
    pub host_count: usize,
    pub connection: String,
    pub gather_facts: bool,
    pub serial_batches: Vec<Vec<String>>,
    pub tags: Vec<String>,
    pub roles: Vec<PlannedRole>,
    pub tasks: Vec<PlannedTask>,
    pub handlers: Vec<PlannedTask>,
    pub task_count: usize,
    pub active_task_count: usize,
    pub skipped_by_tags_count: usize,
    pub handler_count: usize,
}

/// Complete static execution plan produced by `ansible-rs plan <playbook.yml> -i <inv> [--json]`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ExecutionPlan {
    pub total_plays: usize,
    pub total_unique_hosts: usize,
    pub unique_hosts: Vec<String>,
    pub total_roles: usize,
    pub total_tasks: usize,
    pub total_active_tasks: usize,
    pub total_host_task_executions: usize,
    pub total_handlers: usize,
    pub limit: Option<String>,
    pub tags_filter: Vec<String>,
    pub skip_tags_filter: Vec<String>,
    pub start_at_task: Option<String>,
    pub plays: Vec<PlannedPlay>,
}

/// Statically resolve plays, inventories, host patterns, serial batches, role `meta/main.yml`
/// dependencies, `import_playbook`/`import_tasks`, tags, and task counts WITHOUT touching targets.
pub fn plan_playbook(
    inventory: &Inventory,
    playbook: &Playbook,
    options: &RunOptions,
) -> Result<ExecutionPlan, AnsibleError> {
    let engine = TemplateEngine::new();
    let expanded_plays = expand_imported_plays(&playbook.plays, options, &engine, 0)?;

    let mut planned_plays = Vec::with_capacity(expanded_plays.len());
    let mut unique_hosts: BTreeSet<String> = BTreeSet::new();
    let mut total_roles = 0usize;
    let mut total_tasks = 0usize;
    let mut total_active_tasks = 0usize;
    let mut total_host_task_executions = 0usize;
    let mut total_handlers = 0usize;
    let mut start_reached = options
        .start_at_task
        .as_deref()
        .is_none_or(|s| s.trim().is_empty());

    for (idx, play) in expanded_plays.iter().enumerate() {
        let mut matched_hosts = inventory.match_hosts(&play.hosts)?;
        if let Some(lim) = &options.limit {
            if !lim.trim().is_empty() {
                let lim_set: BTreeSet<String> = inventory.match_hosts(lim)?.into_iter().collect();
                matched_hosts.retain(|h| lim_set.contains(h));
            }
        }
        for h in &matched_hosts {
            unique_hosts.insert(h.clone());
        }

        let serial_batches = compute_serial_batches(&matched_hosts, &play.serial);
        let connection = play
            .connection
            .clone()
            .unwrap_or_else(|| options.connection.clone());

        let mut planned_roles = Vec::new();
        let mut planned_tasks = Vec::new();
        let mut planned_handlers = Vec::new();

        // 1. pre_tasks
        collect_planned_tasks(
            &play.pre_tasks,
            "pre_tasks",
            &play.tags,
            None,
            options,
            &mut start_reached,
            &mut planned_tasks,
            0,
        )?;

        // 2. roles + recursive meta/main.yml dependencies
        let mut executed_roles: BTreeSet<String> = BTreeSet::new();
        let mut visiting: Vec<String> = Vec::new();
        for role_ref in &play.roles {
            resolve_role_plan(
                role_ref,
                &play.tags,
                options,
                &mut executed_roles,
                &mut visiting,
                &mut start_reached,
                &mut planned_roles,
                &mut planned_tasks,
                &mut planned_handlers,
            )?;
        }

        // 3. play tasks
        collect_planned_tasks(
            &play.tasks,
            "tasks",
            &play.tags,
            None,
            options,
            &mut start_reached,
            &mut planned_tasks,
            0,
        )?;

        // 4. post_tasks
        collect_planned_tasks(
            &play.post_tasks,
            "post_tasks",
            &play.tags,
            None,
            options,
            &mut start_reached,
            &mut planned_tasks,
            0,
        )?;

        // 5. play handlers
        collect_planned_handlers(
            &play.handlers,
            "handlers",
            &play.tags,
            &mut planned_handlers,
        );

        let task_count = planned_tasks.len();
        let active_task_count = planned_tasks.iter().filter(|t| t.selected).count();
        let skipped_by_tags_count = task_count.saturating_sub(active_task_count);
        let handler_count = planned_handlers.len();
        let host_count = matched_hosts.len();

        total_roles += planned_roles.len();
        total_tasks += task_count;
        total_active_tasks += active_task_count;
        total_handlers += handler_count;
        for t in &planned_tasks {
            if t.selected && host_count > 0 {
                total_host_task_executions += if t.run_once { 1 } else { host_count };
            }
        }

        planned_plays.push(PlannedPlay {
            play_index: idx + 1,
            name: play.name.clone(),
            hosts_pattern: play.hosts.clone(),
            matched_hosts,
            host_count,
            connection,
            gather_facts: play.gather_facts,
            serial_batches,
            tags: play.tags.clone(),
            roles: planned_roles,
            tasks: planned_tasks,
            handlers: planned_handlers,
            task_count,
            active_task_count,
            skipped_by_tags_count,
            handler_count,
        });
    }

    let unique_vec: Vec<String> = unique_hosts.into_iter().collect();

    Ok(ExecutionPlan {
        total_plays: planned_plays.len(),
        total_unique_hosts: unique_vec.len(),
        unique_hosts: unique_vec,
        total_roles,
        total_tasks,
        total_active_tasks,
        total_host_task_executions,
        total_handlers,
        limit: options.limit.clone(),
        tags_filter: options.tags.clone(),
        skip_tags_filter: options.skip_tags.clone(),
        start_at_task: options.start_at_task.clone(),
        plays: planned_plays,
    })
}

fn expand_imported_plays(
    plays: &[Play],
    options: &RunOptions,
    engine: &TemplateEngine,
    depth: usize,
) -> Result<Vec<Play>, AnsibleError> {
    if depth > 16 {
        return Err(AnsibleError::Playbook(
            "import_playbook recursion depth limit exceeded".to_string(),
        ));
    }
    let mut expanded = Vec::new();
    for play in plays {
        if let Some(import_path_raw) = &play.import_playbook {
            let mut render_vars = play.vars.clone();
            for (k, v) in &options.extra_vars {
                render_vars.insert(k.clone(), v.clone());
            }
            let _lg = LookupGuard::enter(LookupContext {
                base_dir: options.base_dir.clone(),
                roles_paths: options.roles_paths.clone(),
                role_name: None,
                inline_files: options.inline_files.clone(),
                vars: render_vars.clone(),
                depth: 0,
            });
            if !play.when.is_empty() && !engine.eval_when(&play.when, &render_vars)? {
                continue;
            }
            let import_path = engine.render_str(import_path_raw, &render_vars)?;
            let Some(yaml_str) = load_optional_text(&import_path, None, options)? else {
                return Err(AnsibleError::Playbook(format!(
                    "imported playbook '{import_path}' not found"
                )));
            };
            let kr = options.effective_vault_keyring();
            let child_pb = parse_playbook_with_keyring(
                &yaml_str,
                if kr.is_empty() { None } else { Some(&kr) },
            )?;
            let child_expanded =
                expand_imported_plays(&child_pb.plays, options, engine, depth + 1)?;
            for mut child in child_expanded {
                for (k, v) in &play.vars {
                    child.vars.insert(k.clone(), v.clone());
                }
                for t in &play.tags {
                    if !child.tags.contains(t) {
                        child.tags.push(t.clone());
                    }
                }
                expanded.push(child);
            }
        } else {
            expanded.push(play.clone());
        }
    }
    Ok(expanded)
}

#[allow(clippy::too_many_arguments)]
fn resolve_role_plan(
    role_ref: &RoleRef,
    parent_tags: &[String],
    options: &RunOptions,
    executed_roles: &mut BTreeSet<String>,
    visiting: &mut Vec<String>,
    start_reached: &mut bool,
    planned_roles: &mut Vec<PlannedRole>,
    planned_tasks: &mut Vec<PlannedTask>,
    planned_handlers: &mut Vec<PlannedTask>,
) -> Result<(), AnsibleError> {
    if visiting.contains(&role_ref.name) {
        let mut chain = visiting.clone();
        chain.push(role_ref.name.clone());
        return Err(AnsibleError::Playbook(format!(
            "circular role dependency detected: {}",
            chain.join(" -> ")
        )));
    }

    let kr = options.effective_vault_keyring();
    let kr_opt = if kr.is_empty() { None } else { Some(&kr) };

    let meta = if let Some(meta_yaml) = load_optional_text(
        &format!("roles/{}/meta/main.yml", role_ref.name),
        None,
        options,
    )?
    .or_else(|| {
        load_optional_text(
            &format!("roles/{}/meta/main.yaml", role_ref.name),
            None,
            options,
        )
        .ok()
        .flatten()
    }) {
        parse_role_meta_yaml_with_keyring(&meta_yaml, &role_ref.name, kr_opt)?
    } else {
        RoleMeta::default()
    };

    let dedup_key = role_dedup_key(role_ref);
    if !meta.allow_duplicates && executed_roles.contains(&dedup_key) {
        return Ok(());
    }

    let mut effective_tags = parent_tags.to_vec();
    for t in &role_ref.tags {
        if !effective_tags.contains(t) {
            effective_tags.push(t.clone());
        }
    }

    visiting.push(role_ref.name.clone());
    for dep in &meta.dependencies {
        resolve_role_plan(
            dep,
            &effective_tags,
            options,
            executed_roles,
            visiting,
            start_reached,
            planned_roles,
            planned_tasks,
            planned_handlers,
        )?;
    }
    visiting.pop();

    executed_roles.insert(dedup_key);

    let role_tasks = if let Some(yaml) = load_optional_text(
        &format!("roles/{}/tasks/main.yml", role_ref.name),
        None,
        options,
    )?
    .or_else(|| {
        load_optional_text(
            &format!("roles/{}/tasks/main.yaml", role_ref.name),
            None,
            options,
        )
        .ok()
        .flatten()
    }) {
        parse_tasks_yaml_with_keyring(&yaml, &format!("role:{}", role_ref.name), kr_opt)?
    } else {
        Vec::new()
    };

    let role_handlers = if let Some(yaml) = load_optional_text(
        &format!("roles/{}/handlers/main.yml", role_ref.name),
        None,
        options,
    )?
    .or_else(|| {
        load_optional_text(
            &format!("roles/{}/handlers/main.yaml", role_ref.name),
            None,
            options,
        )
        .ok()
        .flatten()
    }) {
        parse_tasks_yaml_with_keyring(&yaml, &format!("role:{}:handlers", role_ref.name), kr_opt)?
    } else {
        Vec::new()
    };

    let tasks_before = planned_tasks.len();
    let section = format!("role:{}", role_ref.name);
    collect_planned_tasks(
        &role_tasks,
        &section,
        &effective_tags,
        Some(role_ref.name.as_str()),
        options,
        start_reached,
        planned_tasks,
        0,
    )?;
    let added_tasks = planned_tasks.len().saturating_sub(tasks_before);

    let handlers_before = planned_handlers.len();
    collect_planned_handlers(
        &role_handlers,
        &format!("role:{}:handlers", role_ref.name),
        &effective_tags,
        planned_handlers,
    );
    let added_handlers = planned_handlers.len().saturating_sub(handlers_before);

    planned_roles.push(PlannedRole {
        name: role_ref.name.clone(),
        dependencies: meta.dependencies.iter().map(|d| d.name.clone()).collect(),
        allow_duplicates: meta.allow_duplicates,
        tags: effective_tags,
        task_count: added_tasks,
        handler_count: added_handlers,
    });

    Ok(())
}

fn role_dedup_key(role_ref: &RoleRef) -> String {
    if role_ref.vars.is_empty() {
        role_ref.name.clone()
    } else {
        let ser = serde_json::to_string(&role_ref.vars).unwrap_or_default();
        format!("{}|{ser}", role_ref.name)
    }
}

#[allow(clippy::too_many_arguments)]
fn collect_planned_tasks(
    tasks: &[TaskSpec],
    section: &str,
    inherited_tags: &[String],
    role_name: Option<&str>,
    options: &RunOptions,
    start_reached: &mut bool,
    out: &mut Vec<PlannedTask>,
    depth: usize,
) -> Result<(), AnsibleError> {
    if depth > 16 {
        return Err(AnsibleError::Playbook(
            "import_tasks recursion depth limit exceeded during plan".to_string(),
        ));
    }
    let kr = options.effective_vault_keyring();
    let kr_opt = if kr.is_empty() { None } else { Some(&kr) };

    for task in tasks {
        let mut eff_tags = inherited_tags.to_vec();
        for t in &task.tags {
            if !eff_tags.contains(t) {
                eff_tags.push(t.clone());
            }
        }

        match &task.action {
            TaskAction::Block {
                block,
                rescue,
                always,
            } => {
                collect_planned_tasks(
                    block,
                    section,
                    &eff_tags,
                    role_name,
                    options,
                    start_reached,
                    out,
                    depth + 1,
                )?;
                collect_planned_tasks(
                    rescue,
                    &format!("{section}:rescue"),
                    &eff_tags,
                    role_name,
                    options,
                    start_reached,
                    out,
                    depth + 1,
                )?;
                collect_planned_tasks(
                    always,
                    &format!("{section}:always"),
                    &eff_tags,
                    role_name,
                    options,
                    start_reached,
                    out,
                    depth + 1,
                )?;
            }
            TaskAction::Module { name, args } => {
                if name == "import_tasks" {
                    if let Some(file_spec) = extract_static_file_arg(args) {
                        if let Some(yaml) = load_optional_text(&file_spec, role_name, options)? {
                            let imported =
                                parse_tasks_yaml_with_keyring(&yaml, &file_spec, kr_opt)?;
                            collect_planned_tasks(
                                &imported,
                                section,
                                &eff_tags,
                                role_name,
                                options,
                                start_reached,
                                out,
                                depth + 1,
                            )?;
                            continue;
                        }
                    }
                }

                if !*start_reached {
                    if let Some(pat) = options.start_at_task.as_deref() {
                        if task_name_matches_pattern(&task.name, pat) {
                            *start_reached = true;
                        }
                    }
                }

                let selected =
                    *start_reached && should_run_tags(&eff_tags, &options.tags, &options.skip_tags);

                out.push(PlannedTask {
                    section: section.to_string(),
                    name: task.name.clone(),
                    module: name.clone(),
                    tags: eff_tags,
                    selected,
                    has_when: !task.when.is_empty(),
                    loop_kind: task
                        .loop_items
                        .as_ref()
                        .map(|_| task.loop_kind.as_str().to_string()),
                    notify: task.notify.clone(),
                    delegate_to: task.delegate_to.clone(),
                    run_once: task.run_once,
                    no_log: task.no_log.is_some(),
                    dynamic: name == "include_tasks" || name == "include_role",
                });
            }
        }
    }
    Ok(())
}

fn collect_planned_handlers(
    handlers: &[TaskSpec],
    section: &str,
    inherited_tags: &[String],
    out: &mut Vec<PlannedTask>,
) {
    for h in handlers {
        let mut eff_tags = inherited_tags.to_vec();
        for t in &h.tags {
            if !eff_tags.contains(t) {
                eff_tags.push(t.clone());
            }
        }
        let module = match &h.action {
            TaskAction::Module { name, .. } => name.clone(),
            TaskAction::Block { .. } => "block".to_string(),
        };
        out.push(PlannedTask {
            section: section.to_string(),
            name: h.name.clone(),
            module,
            tags: eff_tags,
            selected: true,
            has_when: !h.when.is_empty(),
            loop_kind: h
                .loop_items
                .as_ref()
                .map(|_| h.loop_kind.as_str().to_string()),
            notify: h.notify.clone(),
            delegate_to: h.delegate_to.clone(),
            run_once: h.run_once,
            no_log: h.no_log.is_some(),
            dynamic: false,
        });
    }
}

fn extract_static_file_arg(args: &Value) -> Option<String> {
    let raw = match args {
        Value::String(s) => s.trim().to_string(),
        Value::Object(m) => m
            .get("file")
            .or_else(|| m.get("_raw_params"))
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())?,
        _ => return None,
    };
    if raw.is_empty() || raw.contains("{{") {
        None
    } else {
        Some(raw)
    }
}

fn task_name_matches_pattern(name: &str, pattern: &str) -> bool {
    if name == pattern {
        return true;
    }
    if pattern.contains('*') || pattern.contains('?') {
        let p: Vec<char> = pattern.chars().collect();
        let t: Vec<char> = name.chars().collect();
        let mut pi = 0usize;
        let mut ti = 0usize;
        let mut star_pi: Option<usize> = None;
        let mut star_ti = 0usize;
        while let Some(&tc) = t.get(ti) {
            if let Some(&pc) = p.get(pi) {
                if pc == '*' {
                    star_pi = Some(pi);
                    star_ti = ti;
                    pi += 1;
                    continue;
                }
                if pc == '?' || pc == tc {
                    pi += 1;
                    ti += 1;
                    continue;
                }
            }
            if let Some(sp) = star_pi {
                star_ti += 1;
                ti = star_ti;
                pi = sp + 1;
            } else {
                return false;
            }
        }
        while p.get(pi) == Some(&'*') {
            pi += 1;
        }
        return pi == p.len();
    }
    false
}

fn load_optional_text(
    rel_path: &str,
    role_name: Option<&str>,
    options: &RunOptions,
) -> Result<Option<String>, AnsibleError> {
    if let Some(role) = role_name {
        let rk = format!("roles/{role}/tasks/{rel_path}");
        if let Some(inline) = options.inline_files.get(&rk) {
            return Ok(Some(inline.clone()));
        }
        let rk2 = format!("roles/{role}/{rel_path}");
        if let Some(inline) = options.inline_files.get(&rk2) {
            return Ok(Some(inline.clone()));
        }
    }
    if let Some(inline) = options.inline_files.get(rel_path) {
        return Ok(Some(inline.clone()));
    }
    let p = Path::new(rel_path);
    if p.is_absolute() && p.exists() {
        return Ok(Some(
            fs::read_to_string(p).map_err(|e| AnsibleError::io(p.display().to_string(), e))?,
        ));
    }
    if let Some(role) = role_name {
        for rp in &options.roles_paths {
            for cand in [rp.join(role).join("tasks").join(p), rp.join(role).join(p)] {
                if cand.exists() {
                    return Ok(Some(
                        fs::read_to_string(&cand)
                            .map_err(|e| AnsibleError::io(cand.display().to_string(), e))?,
                    ));
                }
            }
        }
    }
    if let Some(base) = &options.base_dir {
        if let Some(role) = role_name {
            for cand in [
                base.join("roles").join(role).join("tasks").join(p),
                base.join("roles").join(role).join(p),
            ] {
                if cand.exists() {
                    return Ok(Some(
                        fs::read_to_string(&cand)
                            .map_err(|e| AnsibleError::io(cand.display().to_string(), e))?,
                    ));
                }
            }
        }
        let direct = base.join(p);
        if direct.exists() {
            return Ok(Some(
                fs::read_to_string(&direct)
                    .map_err(|e| AnsibleError::io(direct.display().to_string(), e))?,
            ));
        }
    }
    if let Some(stripped) = rel_path.strip_prefix("roles/") {
        for rp in &options.roles_paths {
            let cand = rp.join(stripped);
            if cand.exists() {
                return Ok(Some(
                    fs::read_to_string(&cand)
                        .map_err(|e| AnsibleError::io(cand.display().to_string(), e))?,
                ));
            }
        }
    }
    Ok(None)
}
