use crate::error::AnsibleError;
use crate::inventory::Inventory;
use crate::modules::{execute_module, ModuleContext, ModuleOutput};
use crate::playbook::{Play, Playbook, TaskAction, TaskSpec};
use crate::template::TemplateEngine;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

/// Configuration options for running a playbook.
#[derive(Debug, Clone, Default)]
pub struct RunOptions {
    pub check_mode: bool,
    pub diff_mode: bool,
    pub limit: Option<String>,
    pub tags: Vec<String>,
    pub skip_tags: Vec<String>,
    pub extra_vars: BTreeMap<String, Value>,
    pub target_root: Option<PathBuf>,
    pub base_dir: Option<PathBuf>,
    pub allow_commands: bool,
    /// Optional virtual source files (e.g., templates or copy `src`) keyed by path/name.
    pub inline_files: BTreeMap<String, String>,
}

/// Execution status of a task on a host.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum TaskStatus {
    Ok,
    Changed,
    Skipped,
    Failed,
    Ignored,
}

/// Result of a single loop item execution.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LoopItemRecord {
    pub item: Value,
    pub status: TaskStatus,
    pub changed: bool,
    pub failed: bool,
    pub skipped: bool,
    pub msg: Option<String>,
    pub diff: Option<String>,
    pub data: BTreeMap<String, Value>,
}

/// Recorded result of a single task (or handler) execution for a specific host.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TaskRecord {
    pub play: String,
    pub task: String,
    pub host: String,
    pub module: String,
    pub is_handler: bool,
    pub status: TaskStatus,
    pub changed: bool,
    pub failed: bool,
    pub skipped: bool,
    pub ignored: bool,
    pub msg: Option<String>,
    pub diff: Option<String>,
    pub data: BTreeMap<String, Value>,
    pub item_results: Vec<LoopItemRecord>,
}

/// Ansible PLAY RECAP statistics for a single host.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct HostRecap {
    pub ok: usize,
    pub changed: usize,
    pub unreachable: usize,
    pub failed: usize,
    pub skipped: usize,
    pub rescued: usize,
    pub ignored: usize,
}

/// Full deterministic report returned by `run_playbook`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PlaybookReport {
    pub check_mode: bool,
    pub diff_mode: bool,
    pub plays_run: Vec<String>,
    pub tasks: Vec<TaskRecord>,
    pub handlers_executed: Vec<TaskRecord>,
    pub recap: BTreeMap<String, HostRecap>,
    pub host_facts: BTreeMap<String, BTreeMap<String, Value>>,
}

impl PlaybookReport {
    /// Returns true if no host has any unrescued failures or unreachable counts.
    pub fn succeeded(&self) -> bool {
        self.recap
            .values()
            .all(|r| r.failed == 0 && r.unreachable == 0)
    }

    /// Total number of `changed` counts across all hosts in the recap.
    pub fn total_changed(&self) -> usize {
        self.recap.values().map(|r| r.changed).sum()
    }
}

/// Run an entire playbook against an inventory with the given options.
pub fn run_playbook(
    inventory: &Inventory,
    playbook: &Playbook,
    options: &RunOptions,
) -> Result<PlaybookReport, AnsibleError> {
    let engine = TemplateEngine::new();
    let mut host_facts: BTreeMap<String, BTreeMap<String, Value>> = BTreeMap::new();
    let mut recap: BTreeMap<String, HostRecap> = BTreeMap::new();
    let mut tasks_log: Vec<TaskRecord> = Vec::new();
    let mut handlers_log: Vec<TaskRecord> = Vec::new();
    let mut plays_run: Vec<String> = Vec::new();

    for play in &playbook.plays {
        let hosts = inventory.match_hosts_with_limit(&play.hosts, options.limit.as_deref())?;
        plays_run.push(play.name.clone());

        for h in &hosts {
            recap.entry(h.clone()).or_default();
            let facts = host_facts.entry(h.clone()).or_default();
            facts.insert(
                "ansible_check_mode".to_string(),
                Value::Bool(options.check_mode || play.check_mode.unwrap_or(false)),
            );
            if play.gather_facts {
                populate_basic_facts(h, facts);
            }
        }

        let mut active_hosts: BTreeSet<String> = hosts.iter().cloned().collect();
        let mut notified: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();

        let mut state = PlayState {
            inventory,
            play,
            options,
            engine: &engine,
            host_facts: &mut host_facts,
            recap: &mut recap,
            tasks_log: &mut tasks_log,
            handlers_log: &mut handlers_log,
            active_hosts: &mut active_hosts,
            notified: &mut notified,
        };

        // 1. pre_tasks -> flush handlers
        for task in &play.pre_tasks {
            state.run_task_spec(task, &play.tags, &BTreeMap::new(), &[], false)?;
        }
        state.flush_handlers()?;

        // 2. tasks -> flush handlers
        for task in &play.tasks {
            state.run_task_spec(task, &play.tags, &BTreeMap::new(), &[], false)?;
        }
        state.flush_handlers()?;

        // 3. post_tasks -> flush handlers
        for task in &play.post_tasks {
            state.run_task_spec(task, &play.tags, &BTreeMap::new(), &[], false)?;
        }
        state.flush_handlers()?;
    }

    Ok(PlaybookReport {
        check_mode: options.check_mode,
        diff_mode: options.diff_mode,
        plays_run,
        tasks: tasks_log,
        handlers_executed: handlers_log,
        recap,
        host_facts,
    })
}

fn populate_basic_facts(host: &str, facts: &mut BTreeMap<String, Value>) {
    facts
        .entry("ansible_hostname".to_string())
        .or_insert_with(|| Value::String(host.split('.').next().unwrap_or(host).to_string()));
    facts
        .entry("ansible_fqdn".to_string())
        .or_insert_with(|| Value::String(host.to_string()));
    facts
        .entry("ansible_system".to_string())
        .or_insert_with(|| Value::String(std::env::consts::OS.to_string()));
    facts
        .entry("ansible_architecture".to_string())
        .or_insert_with(|| Value::String(std::env::consts::ARCH.to_string()));
}

struct PlayState<'a> {
    inventory: &'a Inventory,
    play: &'a Play,
    options: &'a RunOptions,
    engine: &'a TemplateEngine,
    host_facts: &'a mut BTreeMap<String, BTreeMap<String, Value>>,
    recap: &'a mut BTreeMap<String, HostRecap>,
    tasks_log: &'a mut Vec<TaskRecord>,
    handlers_log: &'a mut Vec<TaskRecord>,
    active_hosts: &'a mut BTreeSet<String>,
    notified: &'a mut BTreeMap<String, BTreeSet<String>>,
}

impl PlayState<'_> {
    fn run_task_spec(
        &mut self,
        task: &TaskSpec,
        inherited_tags: &[String],
        inherited_vars: &BTreeMap<String, Value>,
        inherited_when: &[Value],
        is_handler: bool,
    ) -> Result<(), AnsibleError> {
        let mut effective_tags: Vec<String> = inherited_tags.to_vec();
        effective_tags.extend(task.tags.iter().cloned());

        let mut merged_vars = inherited_vars.clone();
        for (k, v) in &task.vars {
            merged_vars.insert(k.clone(), v.clone());
        }

        let mut effective_when: Vec<Value> = inherited_when.to_vec();
        effective_when.extend(task.when.iter().cloned());

        // Handle `meta: flush_handlers`
        if let TaskAction::Module { name, args } = &task.action {
            if name == "meta" {
                let meta_action = args.as_str().unwrap_or("");
                if meta_action.trim() == "flush_handlers" {
                    self.flush_handlers()?;
                }
                return Ok(());
            }
        }

        // Tag filtering applies to regular tasks (not blocks before descending, wait: blocks carry tags to children,
        // and non-block tasks are filtered directly; handlers run when notified regardless of tags).
        if !is_handler {
            match &task.action {
                TaskAction::Module { .. } => {
                    if !should_run_tags(
                        &effective_tags,
                        &self.options.tags,
                        &self.options.skip_tags,
                    ) {
                        return Ok(());
                    }
                }
                TaskAction::Block {
                    block,
                    rescue,
                    always,
                } => {
                    return self.run_block(
                        block,
                        rescue,
                        always,
                        &effective_tags,
                        &merged_vars,
                        &effective_when,
                    );
                }
            }
        } else if let TaskAction::Block {
            block,
            rescue,
            always,
        } = &task.action
        {
            return self.run_block(
                block,
                rescue,
                always,
                &effective_tags,
                &merged_vars,
                &effective_when,
            );
        }

        let hosts_snapshot: Vec<String> = self.active_hosts.iter().cloned().collect();
        for host in hosts_snapshot {
            let failed = self.run_single_module_task_on_host(
                &host,
                task,
                &merged_vars,
                &effective_when,
                is_handler,
            )?;
            if failed {
                self.active_hosts.remove(&host);
            }
        }
        Ok(())
    }

    fn run_block(
        &mut self,
        block: &[TaskSpec],
        rescue: &[TaskSpec],
        always: &[TaskSpec],
        inherited_tags: &[String],
        inherited_vars: &BTreeMap<String, Value>,
        inherited_when: &[Value],
    ) -> Result<(), AnsibleError> {
        let hosts_snapshot: Vec<String> = self.active_hosts.iter().cloned().collect();
        for host in hosts_snapshot {
            let mut block_failed = false;

            // Run block tasks sequentially on this host.
            for btask in block {
                let f = self.run_task_on_specific_host(
                    &host,
                    btask,
                    inherited_tags,
                    inherited_vars,
                    inherited_when,
                )?;
                if f {
                    block_failed = true;
                    break;
                }
            }

            // If block failed, run rescue tasks (if any).
            let mut host_rescued = false;
            let mut rescue_failed = false;
            if block_failed && !rescue.is_empty() {
                for rtask in rescue {
                    let f = self.run_task_on_specific_host(
                        &host,
                        rtask,
                        inherited_tags,
                        inherited_vars,
                        &[],
                    )?;
                    if f {
                        rescue_failed = true;
                        break;
                    }
                }
                if !rescue_failed {
                    host_rescued = true;
                    if let Some(rec) = self.recap.get_mut(&host) {
                        // Undo the failure count caused by the rescued block failure, matching Ansible.
                        rec.failed = rec.failed.saturating_sub(1);
                        rec.rescued += 1;
                    }
                }
            }

            // Always run `always` tasks regardless of block/rescue outcome.
            let mut always_failed = false;
            for atask in always {
                let f = self.run_task_on_specific_host(
                    &host,
                    atask,
                    inherited_tags,
                    inherited_vars,
                    &[],
                )?;
                if f {
                    always_failed = true;
                    break;
                }
            }

            if (block_failed && !host_rescued) || rescue_failed || always_failed {
                self.active_hosts.remove(&host);
            }
        }
        Ok(())
    }

    fn run_task_on_specific_host(
        &mut self,
        host: &str,
        task: &TaskSpec,
        inherited_tags: &[String],
        inherited_vars: &BTreeMap<String, Value>,
        inherited_when: &[Value],
    ) -> Result<bool, AnsibleError> {
        let mut effective_tags: Vec<String> = inherited_tags.to_vec();
        effective_tags.extend(task.tags.iter().cloned());

        let mut merged_vars = inherited_vars.clone();
        for (k, v) in &task.vars {
            merged_vars.insert(k.clone(), v.clone());
        }

        let mut effective_when: Vec<Value> = inherited_when.to_vec();
        effective_when.extend(task.when.iter().cloned());

        match &task.action {
            TaskAction::Module { name, args } => {
                if name == "meta" {
                    if args.as_str().unwrap_or("").trim() == "flush_handlers" {
                        self.flush_handlers()?;
                    }
                    return Ok(false);
                }
                if !should_run_tags(&effective_tags, &self.options.tags, &self.options.skip_tags) {
                    return Ok(false);
                }
                self.run_single_module_task_on_host(
                    host,
                    task,
                    &merged_vars,
                    &effective_when,
                    false,
                )
            }
            TaskAction::Block {
                block,
                rescue,
                always,
            } => {
                let prev_active = self.active_hosts.clone();
                self.active_hosts.clear();
                self.active_hosts.insert(host.to_string());
                self.run_block(
                    block,
                    rescue,
                    always,
                    &effective_tags,
                    &merged_vars,
                    &effective_when,
                )?;
                let failed = !self.active_hosts.contains(host);
                *self.active_hosts = prev_active;
                Ok(failed)
            }
        }
    }

    /// Execute a module task on a single host. Returns `true` if the host failed (unignored).
    fn run_single_module_task_on_host(
        &mut self,
        host: &str,
        task: &TaskSpec,
        task_vars: &BTreeMap<String, Value>,
        effective_when: &[Value],
        is_handler: bool,
    ) -> Result<bool, AnsibleError> {
        let TaskAction::Module {
            name: module_name,
            args: raw_args,
        } = &task.action
        else {
            return Ok(false);
        };

        let check_mode = task
            .check_mode
            .or(self.play.check_mode)
            .unwrap_or(self.options.check_mode);

        let base_vars = self.resolve_host_vars(host, task_vars);
        let rendered_task_name = self
            .engine
            .render_str(&task.name, &base_vars)
            .unwrap_or_else(|_| task.name.clone());

        // Handle loop / with_items
        if let Some(loop_spec) = &task.loop_items {
            let evaluated_loop = self.engine.render_value(loop_spec, &base_vars)?;
            let items: Vec<Value> = match evaluated_loop {
                Value::Array(arr) => arr,
                Value::Null => Vec::new(),
                other => vec![other],
            };

            let total_items = items.len();
            let mut item_records = Vec::with_capacity(total_items);
            let mut registered_results = Vec::with_capacity(total_items);
            let mut any_changed = false;
            let mut any_failed = false;
            let mut all_skipped = true;

            for (idx, item) in items.into_iter().enumerate() {
                let mut iter_task_vars = task_vars.clone();
                iter_task_vars.insert(task.loop_var.clone(), item.clone());

                let mut loop_meta = Map::new();
                loop_meta.insert("index".to_string(), Value::Number((idx + 1).into()));
                loop_meta.insert("index0".to_string(), Value::Number(idx.into()));
                loop_meta.insert(
                    "revindex".to_string(),
                    Value::Number((total_items - idx).into()),
                );
                loop_meta.insert(
                    "revindex0".to_string(),
                    Value::Number((total_items - idx - 1).into()),
                );
                loop_meta.insert("first".to_string(), Value::Bool(idx == 0));
                loop_meta.insert("last".to_string(), Value::Bool(idx + 1 == total_items));
                loop_meta.insert("length".to_string(), Value::Number(total_items.into()));
                iter_task_vars.insert("ansible_loop".to_string(), Value::Object(loop_meta));

                let mut iter_vars = self.resolve_host_vars(host, &iter_task_vars);
                let out = self.execute_once(
                    host,
                    module_name,
                    raw_args,
                    effective_when,
                    task,
                    check_mode,
                    &mut iter_vars,
                )?;

                if !out.skipped {
                    all_skipped = false;
                }
                if out.changed {
                    any_changed = true;
                }
                if out.failed {
                    any_failed = true;
                }

                let mut reg_item = out.to_registered_value();
                if let Value::Object(ref mut m) = reg_item {
                    m.insert(task.loop_var.clone(), item.clone());
                }
                registered_results.push(reg_item);

                let item_status = classify_status(&out, task.ignore_errors);
                item_records.push(LoopItemRecord {
                    item,
                    status: item_status,
                    changed: out.changed,
                    failed: out.failed,
                    skipped: out.skipped,
                    msg: out.msg,
                    diff: out.diff,
                    data: out.data,
                });
            }

            if let Some(reg_name) = &task.register {
                let mut reg_map = Map::new();
                reg_map.insert("changed".to_string(), Value::Bool(any_changed));
                reg_map.insert("failed".to_string(), Value::Bool(any_failed));
                reg_map.insert("skipped".to_string(), Value::Bool(all_skipped));
                reg_map.insert("results".to_string(), Value::Array(registered_results));
                self.host_facts
                    .entry(host.to_string())
                    .or_default()
                    .insert(reg_name.clone(), Value::Object(reg_map));
            }

            let ignored = any_failed && task.ignore_errors;
            let status = if any_failed {
                if ignored {
                    TaskStatus::Ignored
                } else {
                    TaskStatus::Failed
                }
            } else if all_skipped {
                TaskStatus::Skipped
            } else if any_changed {
                TaskStatus::Changed
            } else {
                TaskStatus::Ok
            };

            self.update_recap(host, status);
            if any_changed && (!any_failed || ignored) {
                self.record_notifications(host, &task.notify);
            }

            let record = TaskRecord {
                play: self.play.name.clone(),
                task: rendered_task_name,
                host: host.to_string(),
                module: module_name.clone(),
                is_handler,
                status,
                changed: any_changed,
                failed: any_failed,
                skipped: all_skipped,
                ignored,
                msg: None,
                diff: None,
                data: BTreeMap::new(),
                item_results: item_records,
            };
            if is_handler {
                self.handlers_log.push(record);
            } else {
                self.tasks_log.push(record);
            }

            return Ok(any_failed && !ignored);
        }

        // Single (non-looped) task execution
        let mut vars = base_vars;
        let out = self.execute_once(
            host,
            module_name,
            raw_args,
            effective_when,
            task,
            check_mode,
            &mut vars,
        )?;

        if let Some(reg_name) = &task.register {
            self.host_facts
                .entry(host.to_string())
                .or_default()
                .insert(reg_name.clone(), out.to_registered_value());
        }

        let ignored = out.failed && task.ignore_errors;
        let status = classify_status(&out, task.ignore_errors);
        self.update_recap(host, status);

        if out.changed && (!out.failed || ignored) {
            self.record_notifications(host, &task.notify);
        }

        let record = TaskRecord {
            play: self.play.name.clone(),
            task: rendered_task_name,
            host: host.to_string(),
            module: module_name.clone(),
            is_handler,
            status,
            changed: out.changed,
            failed: out.failed,
            skipped: out.skipped,
            ignored,
            msg: out.msg,
            diff: out.diff,
            data: out.data,
            item_results: Vec::new(),
        };
        if is_handler {
            self.handlers_log.push(record);
        } else {
            self.tasks_log.push(record);
        }

        Ok(out.failed && !ignored)
    }

    #[allow(clippy::too_many_arguments)]
    fn execute_once(
        &mut self,
        host: &str,
        module_name: &str,
        raw_args: &Value,
        effective_when: &[Value],
        task: &TaskSpec,
        check_mode: bool,
        vars: &mut BTreeMap<String, Value>,
    ) -> Result<ModuleOutput, AnsibleError> {
        if !effective_when.is_empty() && !self.engine.eval_when(effective_when, vars)? {
            return Ok(ModuleOutput::skipped("Conditional result was False"));
        }

        // Render module args using host vars (for `assert`, preserve `that` expressions verbatim
        // so `mod_assert` evaluates them as Jinja2 expressions).
        let rendered_args = if module_name == "assert" {
            render_assert_args(raw_args, self.engine, vars)?
        } else {
            self.engine.render_value(raw_args, vars)?
        };

        let ctx = ModuleContext {
            check_mode,
            diff_mode: self.options.diff_mode,
            allow_commands: self.options.allow_commands,
            target_root: self.options.target_root.as_deref(),
            base_dir: self.options.base_dir.as_deref(),
            inline_files: &self.options.inline_files,
            template_engine: self.engine,
            host_vars: vars,
        };

        let mut out = execute_module(module_name, &rendered_args, &ctx)?;

        // Persist any facts emitted by `set_fact` immediately.
        if !out.facts.is_empty() {
            let entry = self.host_facts.entry(host.to_string()).or_default();
            for (k, v) in &out.facts {
                entry.insert(k.clone(), v.clone());
                vars.insert(k.clone(), v.clone());
            }
        }

        // Evaluate `changed_when` and `failed_when` if the task was not skipped.
        if !out.skipped && (task.changed_when.is_some() || task.failed_when.is_some()) {
            let mut eval_vars = vars.clone();
            let reg_val = out.to_registered_value();
            if let Some(reg_name) = &task.register {
                eval_vars.insert(reg_name.clone(), reg_val.clone());
            }
            if let Value::Object(map) = reg_val {
                for (k, v) in map {
                    eval_vars.entry(k).or_insert(v);
                }
            }

            if let Some(cw) = &task.changed_when {
                out.changed = self.engine.eval_when(cw, &eval_vars)?;
            }
            if let Some(fw) = &task.failed_when {
                out.failed = self.engine.eval_when(fw, &eval_vars)?;
            }
        }

        Ok(out)
    }

    fn resolve_host_vars(
        &self,
        host: &str,
        task_vars: &BTreeMap<String, Value>,
    ) -> BTreeMap<String, Value> {
        let empty = BTreeMap::new();
        let facts = self.host_facts.get(host).unwrap_or(&empty);
        let mut vars = self.inventory.resolve_vars(
            host,
            &self.play.vars,
            facts,
            task_vars,
            &self.options.extra_vars,
        );
        // Ensure play vars containing Jinja2 expressions can reference inventory vars cleanly.
        let mut resolved_play_overrides = BTreeMap::new();
        for (k, v) in &self.play.vars {
            if !self.options.extra_vars.contains_key(k)
                && !task_vars.contains_key(k)
                && !facts.contains_key(k)
            {
                if let Ok(rv) = self.engine.render_value(v, &vars) {
                    if &rv != v {
                        resolved_play_overrides.insert(k.clone(), rv);
                    }
                }
            }
        }
        for (k, v) in resolved_play_overrides {
            vars.insert(k, v);
        }
        vars
    }

    fn record_notifications(&mut self, host: &str, notify: &[String]) {
        if notify.is_empty() {
            return;
        }
        let entry = self.notified.entry(host.to_string()).or_default();
        for n in notify {
            entry.insert(n.clone());
        }
    }

    /// Flush notified handlers in handler definition order, deduplicated per host.
    fn flush_handlers(&mut self) -> Result<(), AnsibleError> {
        // Loop up to a bounded depth in case a handler notifies another handler.
        for _ in 0..16 {
            let pending = std::mem::take(self.notified);
            let has_any = pending.values().any(|s| !s.is_empty());
            if !has_any {
                break;
            }

            // Execute handlers in exact definition order inside `play.handlers`.
            for handler in &self.play.handlers {
                let mut matched_hosts: Vec<String> = Vec::new();
                for host in self.active_hosts.iter() {
                    if let Some(host_notifs) = pending.get(host) {
                        let matches_name = host_notifs.contains(&handler.name);
                        let matches_listen = handler.listen.iter().any(|l| host_notifs.contains(l));
                        if matches_name || matches_listen {
                            matched_hosts.push(host.clone());
                        }
                    }
                }

                for host in matched_hosts {
                    let failed = self.run_single_module_task_on_host(
                        &host,
                        handler,
                        &handler.vars,
                        &handler.when,
                        true,
                    )?;
                    if failed {
                        self.active_hosts.remove(&host);
                    }
                }
            }
        }
        Ok(())
    }

    fn update_recap(&mut self, host: &str, status: TaskStatus) {
        let rec = self.recap.entry(host.to_string()).or_default();
        match status {
            TaskStatus::Ok => rec.ok += 1,
            TaskStatus::Changed => {
                rec.ok += 1;
                rec.changed += 1;
            }
            TaskStatus::Skipped => rec.skipped += 1,
            TaskStatus::Failed => rec.failed += 1,
            TaskStatus::Ignored => {
                rec.ok += 1;
                rec.ignored += 1;
            }
        }
    }
}

fn classify_status(out: &ModuleOutput, ignore_errors: bool) -> TaskStatus {
    if out.failed {
        if ignore_errors {
            TaskStatus::Ignored
        } else {
            TaskStatus::Failed
        }
    } else if out.skipped {
        TaskStatus::Skipped
    } else if out.changed {
        TaskStatus::Changed
    } else {
        TaskStatus::Ok
    }
}

fn render_assert_args(
    raw_args: &Value,
    engine: &TemplateEngine,
    vars: &BTreeMap<String, Value>,
) -> Result<Value, AnsibleError> {
    let Value::Object(map) = raw_args else {
        return engine.render_value(raw_args, vars);
    };
    let mut out = Map::new();
    for (k, v) in map {
        if k == "that" {
            out.insert(k.clone(), v.clone());
        } else {
            out.insert(k.clone(), engine.render_value(v, vars)?);
        }
    }
    Ok(Value::Object(out))
}

/// Exact Ansible tag matching logic (`--tags` and `--skip-tags`, including `always`, `never`, `all`, `tagged`, `untagged`).
pub fn should_run_tags(
    effective_tags: &[String],
    include_tags: &[String],
    skip_tags: &[String],
) -> bool {
    let task_tags: BTreeSet<&str> = effective_tags.iter().map(String::as_str).collect();
    let inc: BTreeSet<&str> = include_tags.iter().map(String::as_str).collect();
    let skip: BTreeSet<&str> = skip_tags.iter().map(String::as_str).collect();

    let is_always = task_tags.contains("always");
    let is_never = task_tags.contains("never");
    let is_untagged = task_tags.is_empty();

    // `never` tag: skipped unless explicitly requested via `never` or another of the task's tags.
    if is_never {
        let explicitly_requested = task_tags.iter().any(|t| inc.contains(t));
        if !explicitly_requested {
            return false;
        }
    }

    // Apply `--skip-tags`.
    if !skip.is_empty() {
        if skip.contains("always") && is_always {
            return false;
        }
        if skip.contains("all") && !is_always {
            return false;
        }
        if skip.contains("untagged") && is_untagged {
            return false;
        }
        if skip.contains("tagged") && !is_untagged && !is_always {
            return false;
        }
        if task_tags.iter().any(|t| skip.contains(t)) {
            return false;
        }
    }

    // Apply `--tags`.
    if inc.is_empty() || inc.contains("all") {
        return true;
    }
    if is_always {
        return true;
    }
    if inc.contains("untagged") && is_untagged {
        return true;
    }
    if inc.contains("tagged") && !is_untagged {
        return true;
    }

    task_tags.iter().any(|t| inc.contains(t))
}
