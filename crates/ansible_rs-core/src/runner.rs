use crate::error::AnsibleError;
use crate::facts;
use crate::inventory::Inventory;
use crate::modules::{execute_module, ModuleContext, ModuleOutput};
use crate::playbook::{
    compute_serial_batches, normalize_module_name, parse_free_form_kv, parse_playbook_with_keyring,
    parse_role_meta_yaml_with_keyring, parse_tasks_yaml_with_keyring, parse_vars_yaml_with_keyring,
    LoopControl, Play, Playbook, RoleRef, TaskAction, TaskSpec,
};
use crate::ssh::{MockSshTransport, SshConfig, SshTransport, Transport};
use crate::template::{LookupContext, LookupGuard, TemplateEngine};
use crate::value::{split_tokens, to_ansible_bool, value_to_string};
use crate::vault::VaultKeyring;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

static SSH_POOL_COUNTER: AtomicU64 = AtomicU64::new(1);

const NO_LOG_CENSORED_MSG: &str =
    "the output has been hidden due to the fact that 'no_log: true' was specified for this result";
const NO_LOG_ITEM_CENSORED: &str = "(censored due to no_log)";

/// Configuration options for running a playbook.
#[derive(Debug, Clone)]
pub struct RunOptions {
    pub check_mode: bool,
    pub diff_mode: bool,
    pub limit: Option<String>,
    pub tags: Vec<String>,
    pub skip_tags: Vec<String>,
    /// Start playbook execution at the first task whose name matches this exact name or glob pattern (`--start-at-task`).
    pub start_at_task: Option<String>,
    pub extra_vars: BTreeMap<String, Value>,
    pub target_root: Option<PathBuf>,
    pub base_dir: Option<PathBuf>,
    pub allow_commands: bool,
    /// Number of parallel worker threads per task batch (`--forks N`, default 5).
    pub forks: usize,
    /// Connection transport (`"local"` or `"ssh"`).
    pub connection: String,
    /// Optional vault password used to decrypt `!vault` or encrypted role/include/vars files.
    pub vault_password: Option<String>,
    /// Multi-ID vault keyring (`--vault-id label@file`), merged with `vault_password` if both set.
    pub vault_keyring: VaultKeyring,
    /// Global `--become` override.
    pub r#become: bool,
    /// Global `--become-user` override.
    pub become_user: Option<String>,
    /// Optional virtual source files (templates, copy `src`, role files, included tasks) keyed by path.
    pub inline_files: BTreeMap<String, String>,
    /// Optional mock SSH transport used when `connection == "ssh"` in offline/unit tests.
    pub mock_ssh: Option<Arc<MockSshTransport>>,
}

impl RunOptions {
    /// Build the effective `VaultKeyring` combining `vault_keyring` and legacy `vault_password`.
    pub fn effective_vault_keyring(&self) -> VaultKeyring {
        let mut kr = self.vault_keyring.clone();
        if let Some(pw) = &self.vault_password {
            if !pw.is_empty() {
                kr.add("default", pw.clone());
            }
        }
        kr
    }
}

impl Default for RunOptions {
    fn default() -> Self {
        Self {
            check_mode: false,
            diff_mode: false,
            limit: None,
            tags: Vec::new(),
            skip_tags: Vec::new(),
            start_at_task: None,
            extra_vars: BTreeMap::new(),
            target_root: None,
            base_dir: None,
            allow_commands: false,
            forks: 5,
            connection: "local".to_string(),
            vault_password: None,
            vault_keyring: VaultKeyring::new(),
            r#become: false,
            become_user: None,
            inline_files: BTreeMap::new(),
            mock_ssh: None,
        }
    }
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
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
    #[serde(default)]
    pub no_log: bool,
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

type SshHostKey = (String, u16, Option<String>);

/// Per-run SSH ControlMaster directory and active connection tracker (closes sockets on Drop).
struct SshControlPool {
    control_dir: PathBuf,
    created: AtomicBool,
    configs: Mutex<BTreeMap<SshHostKey, SshConfig>>,
}

impl SshControlPool {
    fn new() -> Self {
        let seq = SSH_POOL_COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("ars-{}-{seq}", std::process::id()));
        Self {
            control_dir: dir,
            created: AtomicBool::new(false),
            configs: Mutex::new(BTreeMap::new()),
        }
    }

    fn transport_for_host(
        &self,
        host: &str,
        vars: &BTreeMap<String, Value>,
    ) -> Result<SshTransport, AnsibleError> {
        if !self.created.swap(true, Ordering::SeqCst) {
            fs::create_dir_all(&self.control_dir)
                .map_err(|e| AnsibleError::io(self.control_dir.display().to_string(), e))?;
        }
        let cfg = SshConfig::from_host_vars(host, vars, &self.control_dir);
        let key = (cfg.host.clone(), cfg.port, cfg.user.clone());
        if let Ok(mut map) = self.configs.lock() {
            map.entry(key).or_insert_with(|| cfg.clone());
        }
        Ok(SshTransport::new(cfg))
    }
}

impl Drop for SshControlPool {
    fn drop(&mut self) {
        if let Ok(map) = self.configs.lock() {
            for cfg in map.values() {
                SshTransport::new(cfg.clone()).close_master();
            }
        }
        if self.created.load(Ordering::SeqCst) {
            let _ = fs::remove_dir_all(&self.control_dir);
        }
    }
}

/// A handler along with the optional role context it came from.
#[derive(Debug, Clone)]
struct PlayHandler {
    spec: TaskSpec,
    role_name: Option<String>,
    role_params: BTreeMap<String, Value>,
}

/// Outcome returned by executing a single task on a single host (thread-safe for `--forks N`).
struct SingleHostOutcome {
    host: String,
    facts_target_host: String,
    record: TaskRecord,
    new_facts: BTreeMap<String, Value>,
    is_gathered_facts: bool,
    no_log: bool,
    registered: Option<(String, Value)>,
    notify: Vec<String>,
    failed: bool,
}

/// Expand top-level `import_playbook` entries recursively (up to depth 16).
fn expand_imported_playbooks(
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
                role_name: None,
                inline_files: options.inline_files.clone(),
                vars: render_vars.clone(),
                depth: 0,
            });
            if !play.when.is_empty() && !engine.eval_when(&play.when, &render_vars)? {
                continue;
            }
            let import_path = engine.render_str(import_path_raw, &render_vars)?;
            let Some(yaml_str) = load_optional_file(&import_path, None, options)? else {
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
                expand_imported_playbooks(&child_pb.plays, options, engine, depth + 1)?;
            for mut child in child_expanded {
                for (k, v) in &play.vars {
                    child.vars.insert(k.clone(), v.clone());
                }
                if !play.tags.is_empty() {
                    let mut merged_tags = play.tags.clone();
                    merged_tags.extend(child.tags);
                    child.tags = merged_tags;
                }
                expanded.push(child);
            }
        } else {
            expanded.push(play.clone());
        }
    }
    Ok(expanded)
}

/// Run an entire playbook against an inventory with the given options.
pub fn run_playbook(
    inventory: &Inventory,
    playbook: &Playbook,
    options: &RunOptions,
) -> Result<PlaybookReport, AnsibleError> {
    let engine = TemplateEngine::new();
    let ssh_pool = SshControlPool::new();
    let expanded_plays = expand_imported_playbooks(&playbook.plays, options, &engine, 0)?;

    let mut gathered_facts: BTreeMap<String, BTreeMap<String, Value>> = BTreeMap::new();
    let mut host_facts: BTreeMap<String, BTreeMap<String, Value>> = BTreeMap::new();
    let mut no_log_fact_keys: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut recap: BTreeMap<String, HostRecap> = BTreeMap::new();
    let mut tasks_log: Vec<TaskRecord> = Vec::new();
    let mut handlers_log: Vec<TaskRecord> = Vec::new();
    let mut plays_run: Vec<String> = Vec::new();
    // Populate `hostvars` magic variable for modest inventories (<= 64 hosts) to stay O(1) on 500/1000-host scale fleets.
    let expose_hostvars = inventory.hosts.len() <= 64;
    let mut start_at_reached = options.start_at_task.is_none();

    for play in &expanded_plays {
        let all_play_hosts =
            inventory.match_hosts_with_limit(&play.hosts, options.limit.as_deref())?;
        plays_run.push(play.name.clone());

        // Merge play vars with any `vars_files` declared on the play (supporting templating, fallback lists, and vault).
        let mut effective_play_vars = play.vars.clone();
        let mut vf_render_vars = effective_play_vars.clone();
        for (k, v) in &options.extra_vars {
            vf_render_vars.insert(k.clone(), v.clone());
        }
        let file_groups: Vec<Vec<String>> = if !play.vars_file_groups.is_empty() {
            play.vars_file_groups.clone()
        } else {
            play.vars_files.iter().map(|s| vec![s.clone()]).collect()
        };
        for group in &file_groups {
            let mut loaded_any = false;
            let mut tried = Vec::new();
            for raw_vf in group {
                let vf = engine.render_str(raw_vf, &vf_render_vars)?;
                tried.push(vf.clone());
                if let Some(yaml_str) = load_optional_file(&vf, None, options)? {
                    let kr = options.effective_vault_keyring();
                    let parsed = parse_vars_yaml_with_keyring(
                        &yaml_str,
                        &vf,
                        if kr.is_empty() { None } else { Some(&kr) },
                    )?;
                    for (k, v) in parsed {
                        vf_render_vars.insert(k.clone(), v.clone());
                        effective_play_vars.insert(k, v);
                    }
                    loaded_any = true;
                    break;
                }
            }
            if !loaded_any {
                return Err(AnsibleError::Playbook(format!(
                    "vars_file not found (tried: {})",
                    tried.join(", ")
                )));
            }
        }

        // Precompute immutable per-play inventory magic `groups`.
        // On huge fleets (> 64 hosts), skip injecting the O(N) `groups`/`ansible_play_hosts` arrays
        // unless the play actually references them (avoids O(N^2 * T) Jinja2 context serialization).
        let play_debug_hint = if inventory.hosts.len() > 64 {
            serde_json::to_string(&play.tasks).unwrap_or_default()
        } else {
            String::new()
        };
        let expose_play_groups = inventory.hosts.len() <= 64
            || play_debug_hint.contains("groups[")
            || play_debug_hint.contains("groups.")
            || play_debug_hint.contains("ansible_play_");

        let cached_groups_val = if expose_play_groups {
            let mut groups_map = Map::new();
            for g in inventory.group_hosts.keys() {
                let members: Vec<Value> = inventory
                    .hosts_in_group(g)
                    .into_iter()
                    .map(Value::String)
                    .collect();
                groups_map.insert(g.clone(), Value::Array(members));
            }
            Some(Value::Object(groups_map))
        } else {
            None
        };
        let all_play_hosts_val = if expose_play_groups {
            Some(Value::Array(
                all_play_hosts.iter().cloned().map(Value::String).collect(),
            ))
        } else {
            None
        };

        let batches = compute_serial_batches(&all_play_hosts, &play.serial);
        let mut abort_remaining_batches = false;

        for batch_hosts in &batches {
            if abort_remaining_batches {
                break;
            }

            let batch_hosts_val = if expose_play_groups {
                Some(Value::Array(
                    batch_hosts.iter().cloned().map(Value::String).collect(),
                ))
            } else {
                None
            };

            let run_gather_facts = play.gather_facts
                && (start_at_reached
                    || options
                        .start_at_task
                        .as_deref()
                        .is_some_and(|p| matches_start_at_pattern("Gathering Facts", p)));
            if run_gather_facts {
                start_at_reached = true;
            }

            for h in batch_hosts {
                recap.entry(h.clone()).or_default();
                let gathered_map = gathered_facts.entry(h.clone()).or_default();
                gathered_map.insert(
                    "ansible_check_mode".to_string(),
                    Value::Bool(options.check_mode || play.check_mode.unwrap_or(false)),
                );
                if run_gather_facts {
                    let mut conn_vars = inventory.inventory_vars_for_host(h);
                    for (k, v) in &options.extra_vars {
                        conn_vars.insert(k.clone(), v.clone());
                    }
                    let effective_conn = conn_vars
                        .get("ansible_connection")
                        .and_then(|v| v.as_str())
                        .or(play.connection.as_deref())
                        .unwrap_or(options.connection.as_str());
                    let use_become = conn_vars
                        .get("ansible_become")
                        .map(to_ansible_bool)
                        .unwrap_or(play.r#become || options.r#become);
                    let become_user = conn_vars
                        .get("ansible_become_user")
                        .and_then(|v| v.as_str())
                        .or(play.become_user.as_deref())
                        .or(options.become_user.as_deref());

                    let gathered = if effective_conn == "ssh" {
                        if let Some(mock) = &options.mock_ssh {
                            facts::gather_remote_facts(
                                mock.as_ref(),
                                h,
                                play.fact_path.as_deref(),
                                use_become,
                                become_user,
                            )?
                        } else {
                            let ssh_t = ssh_pool.transport_for_host(h, &conn_vars)?;
                            facts::gather_remote_facts(
                                &ssh_t,
                                h,
                                play.fact_path.as_deref(),
                                use_become,
                                become_user,
                            )?
                        }
                    } else {
                        let resolved_fp = match (&play.fact_path, &options.target_root) {
                            (Some(fp), Some(root)) => root.join(fp.trim_start_matches('/')),
                            (Some(fp), None) => PathBuf::from(fp),
                            (None, Some(root)) => {
                                root.join(facts::DEFAULT_FACT_PATH.trim_start_matches('/'))
                            }
                            (None, None) => PathBuf::from(facts::DEFAULT_FACT_PATH),
                        };
                        facts::gather_local_facts_with_options(
                            h,
                            Some(&resolved_fp),
                            options.allow_commands,
                        )
                    };
                    facts::inject_facts(gathered, gathered_map);
                    if let Some(rec) = recap.get_mut(h) {
                        rec.ok += 1;
                    }
                    tasks_log.push(TaskRecord {
                        play: play.name.clone(),
                        task: "Gathering Facts".to_string(),
                        host: h.clone(),
                        module: "gather_facts".to_string(),
                        is_handler: false,
                        status: TaskStatus::Ok,
                        changed: false,
                        failed: false,
                        skipped: false,
                        ignored: false,
                        no_log: false,
                        msg: None,
                        diff: None,
                        data: BTreeMap::new(),
                        item_results: Vec::new(),
                    });
                }
            }

            let mut active_hosts: BTreeSet<String> = batch_hosts.iter().cloned().collect();
            let mut batch_failed_hosts: BTreeSet<String> = BTreeSet::new();
            let batch_total_hosts = batch_hosts.len();
            let mut notified: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
            let mut play_handlers: Vec<PlayHandler> = play
                .handlers
                .iter()
                .cloned()
                .map(|spec| PlayHandler {
                    spec,
                    role_name: None,
                    role_params: BTreeMap::new(),
                })
                .collect();
            let mut role_defaults: BTreeMap<String, Value> = BTreeMap::new();
            let mut role_vars: BTreeMap<String, Value> = BTreeMap::new();
            let mut executed_roles: BTreeSet<(String, String)> = BTreeSet::new();
            let mut active_role_stack: Vec<String> = Vec::new();
            let mut play_ended = false;

            let mut cached_host_base_vars: BTreeMap<String, BTreeMap<String, Value>> =
                BTreeMap::new();
            for h in batch_hosts {
                let mut base = inventory.inventory_vars_for_host(h);
                base.entry("inventory_hostname".to_string())
                    .or_insert_with(|| Value::String(h.clone()));
                let short_name = h.split('.').next().unwrap_or(h);
                base.entry("inventory_hostname_short".to_string())
                    .or_insert_with(|| Value::String(short_name.to_string()));
                let group_names: Vec<Value> = inventory
                    .groups_for_host(h)
                    .into_iter()
                    .filter(|g| g != "all")
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .map(Value::String)
                    .collect();
                base.entry("group_names".to_string())
                    .or_insert(Value::Array(group_names));
                if let Some(gv) = &cached_groups_val {
                    base.entry("groups".to_string())
                        .or_insert_with(|| gv.clone());
                }
                if let Some(aphv) = &all_play_hosts_val {
                    base.entry("ansible_play_hosts_all".to_string())
                        .or_insert_with(|| aphv.clone());
                }
                if let Some(bhv) = &batch_hosts_val {
                    base.entry("ansible_play_hosts".to_string())
                        .or_insert_with(|| bhv.clone());
                    base.entry("ansible_play_batch".to_string())
                        .or_insert_with(|| bhv.clone());
                }
                cached_host_base_vars.insert(h.clone(), base);
            }

            let play_any_errors_fatal = play.any_errors_fatal.unwrap_or(false);
            let play_no_log = play.no_log.clone();

            let mut state = PlayState {
                inventory,
                play,
                effective_play_vars: &effective_play_vars,
                cached_host_base_vars: &cached_host_base_vars,
                role_defaults: &mut role_defaults,
                role_vars: &mut role_vars,
                executed_roles: &mut executed_roles,
                active_role_stack: &mut active_role_stack,
                play_handlers: &mut play_handlers,
                options,
                engine: &engine,
                ssh_pool: &ssh_pool,
                expose_hostvars,
                gathered_facts: &mut gathered_facts,
                host_facts: &mut host_facts,
                no_log_fact_keys: &mut no_log_fact_keys,
                recap: &mut recap,
                tasks_log: &mut tasks_log,
                handlers_log: &mut handlers_log,
                active_hosts: &mut active_hosts,
                batch_total_hosts,
                batch_failed_hosts: &mut batch_failed_hosts,
                notified: &mut notified,
                current_role: None,
                play_ended: &mut play_ended,
                abort_remaining_batches: &mut abort_remaining_batches,
                start_at_reached: &mut start_at_reached,
            };

            // 1. pre_tasks -> flush handlers
            for task in &play.pre_tasks {
                if *state.play_ended {
                    break;
                }
                state.run_task_spec(
                    task,
                    &play.tags,
                    &BTreeMap::new(),
                    &BTreeMap::new(),
                    &[],
                    play_no_log.as_ref(),
                    play_any_errors_fatal,
                    false,
                )?;
            }
            if !*state.play_ended {
                state.flush_handlers()?;
            }

            // 2. roles -> executed before play `tasks`, with role defaults/vars/handlers/meta dependencies loaded
            for role_ref in &play.roles {
                if *state.play_ended {
                    break;
                }
                state.run_role(
                    role_ref,
                    &play.tags,
                    &BTreeMap::new(),
                    &BTreeMap::new(),
                    &[],
                    play_no_log.as_ref(),
                    play_any_errors_fatal,
                    0,
                )?;
            }

            // 3. tasks -> flush handlers
            for task in &play.tasks {
                if *state.play_ended {
                    break;
                }
                state.run_task_spec(
                    task,
                    &play.tags,
                    &BTreeMap::new(),
                    &BTreeMap::new(),
                    &[],
                    play_no_log.as_ref(),
                    play_any_errors_fatal,
                    false,
                )?;
            }
            if !*state.play_ended {
                state.flush_handlers()?;
            }

            // 4. post_tasks -> flush handlers
            for task in &play.post_tasks {
                if *state.play_ended {
                    break;
                }
                state.run_task_spec(
                    task,
                    &play.tags,
                    &BTreeMap::new(),
                    &BTreeMap::new(),
                    &[],
                    play_no_log.as_ref(),
                    play_any_errors_fatal,
                    false,
                )?;
            }
            if !*state.play_ended {
                state.flush_handlers()?;
            }
        }
    }

    // Merge gathered_facts + host_facts for the returned report, redacting any `no_log` keys so
    // secrets produced under `no_log: true` never leak into serialized reports or logs.
    let mut report_host_facts: BTreeMap<String, BTreeMap<String, Value>> = BTreeMap::new();
    for (h, gmap) in gathered_facts {
        let entry = report_host_facts.entry(h).or_default();
        for (k, v) in gmap {
            entry.insert(k, v);
        }
    }
    for (h, fmap) in host_facts {
        let entry = report_host_facts.entry(h).or_default();
        for (k, v) in fmap {
            entry.insert(k, v);
        }
    }
    for (h, secret_keys) in &no_log_fact_keys {
        if let Some(entry) = report_host_facts.get_mut(h) {
            for k in secret_keys {
                if entry.contains_key(k) {
                    entry.insert(k.clone(), Value::String(NO_LOG_ITEM_CENSORED.to_string()));
                }
            }
        }
    }

    Ok(PlaybookReport {
        check_mode: options.check_mode,
        diff_mode: options.diff_mode,
        plays_run,
        tasks: tasks_log,
        handlers_executed: handlers_log,
        recap,
        host_facts: report_host_facts,
    })
}

struct PlayState<'a> {
    inventory: &'a Inventory,
    play: &'a Play,
    effective_play_vars: &'a BTreeMap<String, Value>,
    cached_host_base_vars: &'a BTreeMap<String, BTreeMap<String, Value>>,
    role_defaults: &'a mut BTreeMap<String, Value>,
    role_vars: &'a mut BTreeMap<String, Value>,
    executed_roles: &'a mut BTreeSet<(String, String)>,
    active_role_stack: &'a mut Vec<String>,
    play_handlers: &'a mut Vec<PlayHandler>,
    options: &'a RunOptions,
    engine: &'a TemplateEngine,
    ssh_pool: &'a SshControlPool,
    expose_hostvars: bool,
    gathered_facts: &'a mut BTreeMap<String, BTreeMap<String, Value>>,
    host_facts: &'a mut BTreeMap<String, BTreeMap<String, Value>>,
    no_log_fact_keys: &'a mut BTreeMap<String, BTreeSet<String>>,
    recap: &'a mut BTreeMap<String, HostRecap>,
    tasks_log: &'a mut Vec<TaskRecord>,
    handlers_log: &'a mut Vec<TaskRecord>,
    active_hosts: &'a mut BTreeSet<String>,
    batch_total_hosts: usize,
    batch_failed_hosts: &'a mut BTreeSet<String>,
    notified: &'a mut BTreeMap<String, BTreeSet<String>>,
    current_role: Option<String>,
    play_ended: &'a mut bool,
    abort_remaining_batches: &'a mut bool,
    start_at_reached: &'a mut bool,
}

fn matches_start_at_pattern(task_name: &str, pattern: &str) -> bool {
    if task_name == pattern {
        return true;
    }
    // Support simple glob `*` and `?` matching (matching Ansible's fnmatch `--start-at-task`).
    let t: Vec<char> = task_name.chars().collect();
    let p: Vec<char> = pattern.chars().collect();
    let (mut ti, mut pi) = (0usize, 0usize);
    let (mut star_idx, mut match_idx) = (None::<usize>, 0usize);
    while ti < t.len() {
        if pi < p.len() && (p.get(pi) == Some(&'?') || p.get(pi) == t.get(ti)) {
            ti += 1;
            pi += 1;
        } else if pi < p.len() && p.get(pi) == Some(&'*') {
            star_idx = Some(pi);
            match_idx = ti;
            pi += 1;
        } else if let Some(si) = star_idx {
            pi = si + 1;
            match_idx += 1;
            ti = match_idx;
        } else {
            return false;
        }
    }
    while pi < p.len() && p.get(pi) == Some(&'*') {
        pi += 1;
    }
    pi == p.len()
}

impl PlayState<'_> {
    fn check_max_fail_percentage(&mut self) {
        if let Some(max_pct) = self.play.max_fail_percentage {
            if self.batch_total_hosts > 0 && !self.batch_failed_hosts.is_empty() {
                let fail_pct =
                    (self.batch_failed_hosts.len() as f64 / self.batch_total_hosts as f64) * 100.0;
                if fail_pct > max_pct {
                    *self.play_ended = true;
                    *self.abort_remaining_batches = true;
                }
            }
        }
    }
    #[allow(clippy::too_many_arguments)]
    fn run_role(
        &mut self,
        role_ref: &RoleRef,
        inherited_tags: &[String],
        inherited_vars: &BTreeMap<String, Value>,
        inherited_overrides: &BTreeMap<String, Value>,
        inherited_when: &[Value],
        inherited_no_log: Option<&Value>,
        inherited_any_errors_fatal: bool,
        depth: usize,
    ) -> Result<(), AnsibleError> {
        if depth > 16 {
            return Err(AnsibleError::Playbook(format!(
                "role dependency cycle or depth limit exceeded at role '{}'",
                role_ref.name
            )));
        }

        let role_name = &role_ref.name;
        if let Some(pos) = self.active_role_stack.iter().position(|r| r == role_name) {
            let mut chain: Vec<String> = self.active_role_stack[pos..].to_vec();
            chain.push(role_name.clone());
            return Err(AnsibleError::Playbook(format!(
                "circular role dependency detected: {}",
                chain.join(" -> ")
            )));
        }
        let kr = self.options.effective_vault_keyring();
        let kr_opt = if kr.is_empty() { None } else { Some(&kr) };

        // Load roles/<role>/meta/main.{yml,yaml} (dependencies + allow_duplicates).
        let role_meta = if let Some(meta_yaml) = load_role_yaml(role_name, "meta", self.options)? {
            parse_role_meta_yaml_with_keyring(&meta_yaml, role_name, kr_opt)?
        } else {
            Default::default()
        };

        let mut merged_overrides = inherited_overrides.clone();
        for (k, v) in &role_ref.vars {
            merged_overrides.insert(k.clone(), v.clone());
        }

        let params_key = serde_json::to_string(&role_ref.vars).unwrap_or_default();
        let role_sig = (role_name.clone(), params_key);
        if !role_meta.allow_duplicates && self.executed_roles.contains(&role_sig) {
            return Ok(());
        }

        self.active_role_stack.push(role_name.clone());
        let run_res = (|| -> Result<(), AnsibleError> {
            let mut effective_tags = inherited_tags.to_vec();
            effective_tags.extend(role_ref.tags.iter().cloned());

            let mut effective_when = inherited_when.to_vec();
            effective_when.extend(role_ref.when.iter().cloned());

            // Execute declared role dependencies BEFORE this role's own tasks (depth-first, matching Ansible).
            for dep in &role_meta.dependencies {
                if *self.play_ended {
                    break;
                }
                self.run_role(
                    dep,
                    &effective_tags,
                    inherited_vars,
                    &merged_overrides,
                    &effective_when,
                    inherited_no_log,
                    inherited_any_errors_fatal,
                    depth + 1,
                )?;
            }

            // Load roles/<role>/defaults/main.{yml,yaml} (lowest precedence).
            if let Some(defaults_yaml) = load_role_yaml(role_name, "defaults", self.options)? {
                let parsed = parse_vars_yaml_with_keyring(
                    &defaults_yaml,
                    &format!("roles/{role_name}/defaults/main.yml"),
                    kr_opt,
                )?;
                for (k, v) in parsed {
                    self.role_defaults.insert(k, v);
                }
            }

            // Load roles/<role>/vars/main.{yml,yaml} (high precedence, overrides inventory & play vars).
            if let Some(vars_yaml) = load_role_yaml(role_name, "vars", self.options)? {
                let parsed = parse_vars_yaml_with_keyring(
                    &vars_yaml,
                    &format!("roles/{role_name}/vars/main.yml"),
                    kr_opt,
                )?;
                for (k, v) in parsed {
                    self.role_vars.insert(k, v);
                }
            }

            // Load roles/<role>/handlers/main.{yml,yaml} and register into play handlers.
            if let Some(handlers_yaml) = load_role_yaml(role_name, "handlers", self.options)? {
                let parsed = parse_tasks_yaml_with_keyring(
                    &handlers_yaml,
                    &format!("roles/{role_name}/handlers/main.yml"),
                    kr_opt,
                )?;
                for h in parsed {
                    self.play_handlers.push(PlayHandler {
                        spec: h,
                        role_name: Some(role_name.clone()),
                        role_params: merged_overrides.clone(),
                    });
                }
            }

            // Load roles/<role>/tasks/main.{yml,yaml}.
            let role_tasks =
                if let Some(tasks_yaml) = load_role_yaml(role_name, "tasks", self.options)? {
                    parse_tasks_yaml_with_keyring(
                        &tasks_yaml,
                        &format!("roles/{role_name}/tasks/main.yml"),
                        kr_opt,
                    )?
                } else {
                    Vec::new()
                };

            let prev_role = self.current_role.replace(role_name.clone());
            let mut task_res = Ok(());
            for task in &role_tasks {
                if *self.play_ended {
                    break;
                }
                if let Err(e) = self.run_task_spec(
                    task,
                    &effective_tags,
                    inherited_vars,
                    &merged_overrides,
                    &effective_when,
                    inherited_no_log,
                    inherited_any_errors_fatal,
                    false,
                ) {
                    task_res = Err(e);
                    break;
                }
            }
            self.current_role = prev_role;
            task_res
        })();
        self.active_role_stack.pop();
        run_res?;
        self.executed_roles.insert(role_sig);
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn run_task_spec(
        &mut self,
        task: &TaskSpec,
        inherited_tags: &[String],
        inherited_vars: &BTreeMap<String, Value>,
        inherited_overrides: &BTreeMap<String, Value>,
        inherited_when: &[Value],
        inherited_no_log: Option<&Value>,
        inherited_any_errors_fatal: bool,
        is_handler: bool,
    ) -> Result<(), AnsibleError> {
        if *self.play_ended {
            return Ok(());
        }

        let mut effective_tags: Vec<String> = inherited_tags.to_vec();
        effective_tags.extend(task.tags.iter().cloned());

        let mut merged_vars = inherited_vars.clone();
        for (k, v) in &task.vars {
            merged_vars.insert(k.clone(), v.clone());
        }

        let mut effective_when: Vec<Value> = inherited_when.to_vec();
        effective_when.extend(task.when.iter().cloned());

        let effective_no_log = task.no_log.as_ref().or(inherited_no_log);
        let effective_any_errors_fatal =
            task.any_errors_fatal.unwrap_or(inherited_any_errors_fatal);

        // Handle control-flow pseudo-modules (`meta`, `import_tasks`, `include_tasks`, `import_role`, `include_role`, `include_vars`).
        if let TaskAction::Module { name, args } = &task.action {
            match name.as_str() {
                "meta" => {
                    let meta_action = extract_meta_action(args);
                    match meta_action.as_str() {
                        "flush_handlers" => self.flush_handlers()?,
                        "end_play" => {
                            let should_end = if effective_when.is_empty() {
                                true
                            } else {
                                let hosts_snapshot: Vec<String> =
                                    self.active_hosts.iter().cloned().collect();
                                let mut any_true = false;
                                for h in hosts_snapshot {
                                    let vars = self.resolve_host_vars(
                                        &h,
                                        &merged_vars,
                                        inherited_overrides,
                                    );
                                    let _lg = self.enter_lookup_guard(&vars);
                                    if self.engine.eval_when(&effective_when, &vars)? {
                                        any_true = true;
                                        break;
                                    }
                                }
                                any_true
                            };
                            if should_end {
                                *self.play_ended = true;
                            }
                        }
                        "end_host" => {
                            let hosts_snapshot: Vec<String> =
                                self.active_hosts.iter().cloned().collect();
                            for h in hosts_snapshot {
                                let vars =
                                    self.resolve_host_vars(&h, &merged_vars, inherited_overrides);
                                let _lg = self.enter_lookup_guard(&vars);
                                if effective_when.is_empty()
                                    || self.engine.eval_when(&effective_when, &vars)?
                                {
                                    self.active_hosts.remove(&h);
                                    self.notified.remove(&h);
                                }
                            }
                        }
                        "noop" | "" => {}
                        other => {
                            return Err(AnsibleError::module(
                                "meta",
                                format!("unsupported meta action '{other}'"),
                            ));
                        }
                    }
                    return Ok(());
                }
                "import_tasks" => {
                    let file_spec = extract_file_arg(args, "import_tasks")?;
                    let loaded = self.load_tasks_file(&file_spec)?;
                    for sub in &loaded {
                        if *self.play_ended {
                            break;
                        }
                        self.run_task_spec(
                            sub,
                            &effective_tags,
                            &merged_vars,
                            inherited_overrides,
                            &effective_when,
                            effective_no_log,
                            effective_any_errors_fatal,
                            is_handler,
                        )?;
                    }
                    return Ok(());
                }
                "include_tasks" => {
                    if !is_handler
                        && !should_run_tags(
                            &effective_tags,
                            &self.options.tags,
                            &self.options.skip_tags,
                        )
                    {
                        return Ok(());
                    }
                    return self.run_include_tasks(
                        task,
                        args,
                        &effective_tags,
                        &merged_vars,
                        inherited_overrides,
                        &effective_when,
                        effective_no_log,
                        effective_any_errors_fatal,
                    );
                }
                "import_role" | "include_role" => {
                    if !is_handler
                        && !should_run_tags(
                            &effective_tags,
                            &self.options.tags,
                            &self.options.skip_tags,
                        )
                    {
                        return Ok(());
                    }
                    let role_name = extract_role_name_arg(args, name)?;
                    let rref = RoleRef {
                        name: role_name,
                        vars: BTreeMap::new(),
                        when: Vec::new(),
                        tags: Vec::new(),
                    };
                    return self.run_role(
                        &rref,
                        &effective_tags,
                        &merged_vars,
                        inherited_overrides,
                        &effective_when,
                        effective_no_log,
                        effective_any_errors_fatal,
                        0,
                    );
                }
                "include_vars" => {
                    if !is_handler
                        && !should_run_tags(
                            &effective_tags,
                            &self.options.tags,
                            &self.options.skip_tags,
                        )
                    {
                        return Ok(());
                    }
                    return self.run_include_vars(
                        task,
                        args,
                        &merged_vars,
                        inherited_overrides,
                        &effective_when,
                        effective_no_log,
                        effective_any_errors_fatal,
                    );
                }
                _ => {}
            }
        }

        // Tag filtering and `--start-at-task` gating for regular tasks and block descent.
        if !is_handler {
            match &task.action {
                TaskAction::Module { .. } => {
                    if !*self.start_at_reached {
                        if let Some(pat) = self.options.start_at_task.as_deref() {
                            if matches_start_at_pattern(&task.name, pat) {
                                *self.start_at_reached = true;
                            } else {
                                return Ok(());
                            }
                        }
                    }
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
                        inherited_overrides,
                        &effective_when,
                        effective_no_log,
                        effective_any_errors_fatal,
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
                inherited_overrides,
                &effective_when,
                effective_no_log,
                effective_any_errors_fatal,
            );
        }

        let hosts_snapshot: Vec<String> = self.active_hosts.iter().cloned().collect();
        if hosts_snapshot.is_empty() {
            return Ok(());
        }

        // Handle `run_once: true` — execute once on first active host and propagate facts/register/notify to all active hosts.
        if task.run_once {
            if let Some(first_host) = hosts_snapshot.first() {
                let outcome = self.execute_task_for_host_isolated(
                    first_host,
                    task,
                    &merged_vars,
                    inherited_overrides,
                    &effective_when,
                    effective_no_log,
                    is_handler,
                )?;
                let prop_facts = outcome.new_facts.clone();
                let prop_is_gathered = outcome.is_gathered_facts;
                let prop_no_log = outcome.no_log;
                let prop_reg = outcome.registered.clone();
                let prop_notify = outcome.notify.clone();
                let prop_failed = outcome.failed;
                let delegate_facts_target = if task.delegate_facts == Some(true) {
                    Some(outcome.facts_target_host.clone())
                } else {
                    None
                };

                self.apply_host_outcome(outcome, is_handler, true);

                // Propagate registered variable, facts (unless delegate_facts), and handler notifications to all other active hosts.
                for other_host in hosts_snapshot.iter().skip(1) {
                    if delegate_facts_target.is_none() && !prop_facts.is_empty() {
                        let target_map = if prop_is_gathered {
                            self.gathered_facts.entry(other_host.clone()).or_default()
                        } else {
                            self.host_facts.entry(other_host.clone()).or_default()
                        };
                        for (k, v) in &prop_facts {
                            target_map.insert(k.clone(), v.clone());
                            if prop_no_log {
                                self.no_log_fact_keys
                                    .entry(other_host.clone())
                                    .or_default()
                                    .insert(k.clone());
                            }
                        }
                    }
                    if let Some((reg_name, reg_val)) = &prop_reg {
                        self.host_facts
                            .entry(other_host.clone())
                            .or_default()
                            .insert(reg_name.clone(), reg_val.clone());
                        if prop_no_log {
                            self.no_log_fact_keys
                                .entry(other_host.clone())
                                .or_default()
                                .insert(reg_name.clone());
                        }
                    }
                    if !prop_notify.is_empty() {
                        self.record_notifications(other_host, &prop_notify);
                    }
                    if prop_failed {
                        self.active_hosts.remove(other_host);
                    }
                }
                if prop_failed && effective_any_errors_fatal {
                    *self.play_ended = true;
                    *self.abort_remaining_batches = true;
                }
                if prop_failed {
                    self.check_max_fail_percentage();
                }
            }
            return Ok(());
        }

        let effective_forks = self.options.forks.max(1);
        let mut any_failed = false;

        // Parallel execution across hosts when `--forks > 1` and multiple active hosts exist.
        if effective_forks > 1 && hosts_snapshot.len() > 1 {
            for batch in hosts_snapshot.chunks(effective_forks) {
                let outcomes = self.execute_batch_parallel(
                    batch,
                    task,
                    &merged_vars,
                    inherited_overrides,
                    &effective_when,
                    effective_no_log,
                    is_handler,
                )?;
                for outcome in outcomes {
                    if outcome.failed {
                        any_failed = true;
                    }
                    self.apply_host_outcome(outcome, is_handler, true);
                }
            }
        } else {
            for host in hosts_snapshot {
                let outcome = self.execute_task_for_host_isolated(
                    &host,
                    task,
                    &merged_vars,
                    inherited_overrides,
                    &effective_when,
                    effective_no_log,
                    is_handler,
                )?;
                if outcome.failed {
                    any_failed = true;
                }
                self.apply_host_outcome(outcome, is_handler, true);
            }
        }

        if any_failed && effective_any_errors_fatal {
            *self.play_ended = true;
            *self.abort_remaining_batches = true;
        }
        if any_failed {
            self.check_max_fail_percentage();
        }

        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn execute_batch_parallel(
        &self,
        hosts: &[String],
        task: &TaskSpec,
        task_vars: &BTreeMap<String, Value>,
        override_vars: &BTreeMap<String, Value>,
        effective_when: &[Value],
        effective_no_log: Option<&Value>,
        is_handler: bool,
    ) -> Result<Vec<SingleHostOutcome>, AnsibleError> {
        let mut results: Vec<Result<SingleHostOutcome, AnsibleError>> =
            Vec::with_capacity(hosts.len());
        std::thread::scope(|scope| {
            let mut handles = Vec::with_capacity(hosts.len());
            for host in hosts {
                handles.push(scope.spawn(move || {
                    self.execute_task_for_host_isolated(
                        host,
                        task,
                        task_vars,
                        override_vars,
                        effective_when,
                        effective_no_log,
                        is_handler,
                    )
                }));
            }
            for handle in handles {
                match handle.join() {
                    Ok(res) => results.push(res),
                    Err(_) => results.push(Err(AnsibleError::Playbook(
                        "parallel worker thread failed unexpectedly".to_string(),
                    ))),
                }
            }
        });
        let mut out = Vec::with_capacity(results.len());
        for r in results {
            out.push(r?);
        }
        Ok(out)
    }

    fn apply_host_outcome(
        &mut self,
        outcome: SingleHostOutcome,
        is_handler: bool,
        remove_on_fail: bool,
    ) {
        if !outcome.new_facts.is_empty() {
            let entry = if outcome.is_gathered_facts {
                self.gathered_facts
                    .entry(outcome.facts_target_host.clone())
                    .or_default()
            } else {
                self.host_facts
                    .entry(outcome.facts_target_host.clone())
                    .or_default()
            };
            for (k, v) in outcome.new_facts {
                if outcome.no_log {
                    self.no_log_fact_keys
                        .entry(outcome.facts_target_host.clone())
                        .or_default()
                        .insert(k.clone());
                }
                if k == "ansible_facts" {
                    if let (Some(Value::Object(existing)), Value::Object(incoming)) =
                        (entry.get_mut("ansible_facts"), &v)
                    {
                        for (fk, fv) in incoming {
                            existing.insert(fk.clone(), fv.clone());
                        }
                        continue;
                    }
                }
                entry.insert(k, v);
            }
        }
        if let Some((reg_name, reg_val)) = outcome.registered {
            if outcome.no_log {
                self.no_log_fact_keys
                    .entry(outcome.host.clone())
                    .or_default()
                    .insert(reg_name.clone());
            }
            self.host_facts
                .entry(outcome.host.clone())
                .or_default()
                .insert(reg_name, reg_val);
        }
        self.update_recap(&outcome.host, outcome.record.status);
        if !outcome.notify.is_empty() {
            self.record_notifications(&outcome.host, &outcome.notify);
        }
        if is_handler {
            self.handlers_log.push(outcome.record);
        } else {
            self.tasks_log.push(outcome.record);
        }
        if remove_on_fail && outcome.failed {
            self.active_hosts.remove(&outcome.host);
            self.batch_failed_hosts.insert(outcome.host);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn run_include_tasks(
        &mut self,
        task: &TaskSpec,
        args: &Value,
        effective_tags: &[String],
        merged_vars: &BTreeMap<String, Value>,
        inherited_overrides: &BTreeMap<String, Value>,
        effective_when: &[Value],
        effective_no_log: Option<&Value>,
        effective_any_errors_fatal: bool,
    ) -> Result<(), AnsibleError> {
        let hosts_snapshot: Vec<String> = self.active_hosts.iter().cloned().collect();
        let mut any_failed = false;
        for host in hosts_snapshot {
            if *self.play_ended {
                break;
            }
            let base_vars = self.resolve_host_vars(&host, merged_vars, inherited_overrides);

            if let Some(loop_spec) = &task.loop_items {
                let evaluated_loop = {
                    let _lg = self.enter_lookup_guard(&base_vars);
                    self.engine.render_value(loop_spec, &base_vars)?
                };
                let items: Vec<Value> = match evaluated_loop {
                    Value::Array(arr) => arr,
                    Value::Null => Vec::new(),
                    other => vec![other],
                };
                for (idx, item) in items.iter().enumerate() {
                    let mut iter_overrides = inherited_overrides.clone();
                    iter_overrides.insert(task.loop_control.loop_var.clone(), item.clone());
                    if let Some(idx_var) = &task.loop_control.index_var {
                        iter_overrides.insert(idx_var.clone(), Value::Number(idx.into()));
                    }
                    let eval_ctx = self.resolve_host_vars(&host, merged_vars, &iter_overrides);
                    let (cond_ok, rendered_args) = {
                        let _lg = self.enter_lookup_guard(&eval_ctx);
                        let ok = effective_when.is_empty()
                            || self.engine.eval_when(effective_when, &eval_ctx)?;
                        let ra = if ok {
                            Some(self.engine.render_value(args, &eval_ctx)?)
                        } else {
                            None
                        };
                        (ok, ra)
                    };
                    if !cond_ok {
                        continue;
                    }
                    let Some(rendered_args) = rendered_args else {
                        continue;
                    };
                    let file_spec = extract_file_arg(&rendered_args, "include_tasks")?;
                    let loaded = self.load_tasks_file(&file_spec)?;
                    for sub in &loaded {
                        if *self.play_ended {
                            break;
                        }
                        let failed = self.run_task_on_specific_host(
                            &host,
                            sub,
                            effective_tags,
                            merged_vars,
                            &iter_overrides,
                            &[],
                            effective_no_log,
                            effective_any_errors_fatal,
                        )?;
                        if failed {
                            any_failed = true;
                            self.active_hosts.remove(&host);
                            self.batch_failed_hosts.insert(host.clone());
                            break;
                        }
                    }
                    if !self.active_hosts.contains(&host) || *self.play_ended {
                        break;
                    }
                }
            } else {
                let (cond_ok, rendered_args) = {
                    let _lg = self.enter_lookup_guard(&base_vars);
                    let ok = effective_when.is_empty()
                        || self.engine.eval_when(effective_when, &base_vars)?;
                    let ra = if ok {
                        Some(self.engine.render_value(args, &base_vars)?)
                    } else {
                        None
                    };
                    (ok, ra)
                };
                if !cond_ok {
                    continue;
                }
                let Some(rendered_args) = rendered_args else {
                    continue;
                };
                let file_spec = extract_file_arg(&rendered_args, "include_tasks")?;
                let loaded = self.load_tasks_file(&file_spec)?;
                for sub in &loaded {
                    if *self.play_ended {
                        break;
                    }
                    let failed = self.run_task_on_specific_host(
                        &host,
                        sub,
                        effective_tags,
                        merged_vars,
                        inherited_overrides,
                        &[],
                        effective_no_log,
                        effective_any_errors_fatal,
                    )?;
                    if failed {
                        any_failed = true;
                        self.active_hosts.remove(&host);
                        self.batch_failed_hosts.insert(host.clone());
                        break;
                    }
                }
            }
        }
        if any_failed && effective_any_errors_fatal {
            *self.play_ended = true;
            *self.abort_remaining_batches = true;
        }
        if any_failed {
            self.check_max_fail_percentage();
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn run_include_vars(
        &mut self,
        task: &TaskSpec,
        args: &Value,
        merged_vars: &BTreeMap<String, Value>,
        inherited_overrides: &BTreeMap<String, Value>,
        effective_when: &[Value],
        effective_no_log: Option<&Value>,
        effective_any_errors_fatal: bool,
    ) -> Result<(), AnsibleError> {
        let hosts_snapshot: Vec<String> = self.active_hosts.iter().cloned().collect();
        let mut any_failed = false;
        for host in hosts_snapshot {
            let failed = self.run_include_vars_on_host(
                &host,
                task,
                args,
                merged_vars,
                inherited_overrides,
                effective_when,
                effective_no_log,
            )?;
            if failed {
                any_failed = true;
                self.active_hosts.remove(&host);
                self.batch_failed_hosts.insert(host);
            }
        }
        if any_failed && effective_any_errors_fatal {
            *self.play_ended = true;
            *self.abort_remaining_batches = true;
        }
        if any_failed {
            self.check_max_fail_percentage();
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn run_include_vars_on_host(
        &mut self,
        host: &str,
        task: &TaskSpec,
        args: &Value,
        merged_vars: &BTreeMap<String, Value>,
        inherited_overrides: &BTreeMap<String, Value>,
        effective_when: &[Value],
        effective_no_log: Option<&Value>,
    ) -> Result<bool, AnsibleError> {
        let base_vars = self.resolve_host_vars(host, merged_vars, inherited_overrides);
        let no_log = self.eval_no_log(effective_no_log, &base_vars);
        let (rendered_name, cond_res, rendered_args) = {
            let _lg = self.enter_lookup_guard(&base_vars);
            let rn = self
                .engine
                .render_str(&task.name, &base_vars)
                .unwrap_or_else(|_| task.name.clone());
            let ok = if effective_when.is_empty() {
                Ok(true)
            } else {
                self.engine.eval_when(effective_when, &base_vars)
            };
            let ra = match &ok {
                Ok(true) => Some(self.engine.render_value(args, &base_vars)?),
                _ => None,
            };
            (rn, ok, ra)
        };
        let cond_ok = match cond_res {
            Ok(b) => b,
            Err(e) => {
                let status = if task.ignore_errors {
                    TaskStatus::Ignored
                } else {
                    TaskStatus::Failed
                };
                self.update_recap(host, status);
                let mut rec = TaskRecord {
                    play: self.play.name.clone(),
                    task: rendered_name,
                    host: host.to_string(),
                    module: "include_vars".to_string(),
                    is_handler: false,
                    status,
                    changed: false,
                    failed: true,
                    skipped: false,
                    ignored: task.ignore_errors,
                    no_log,
                    msg: Some(e.to_string()),
                    diff: None,
                    data: BTreeMap::new(),
                    item_results: Vec::new(),
                };
                if no_log {
                    redact_task_record(&mut rec);
                }
                self.tasks_log.push(rec);
                return Ok(!task.ignore_errors);
            }
        };
        if !cond_ok {
            self.update_recap(host, TaskStatus::Skipped);
            let mut rec = TaskRecord {
                play: self.play.name.clone(),
                task: rendered_name,
                host: host.to_string(),
                module: "include_vars".to_string(),
                is_handler: false,
                status: TaskStatus::Skipped,
                changed: false,
                failed: false,
                skipped: true,
                ignored: false,
                no_log,
                msg: Some("Conditional result was False".to_string()),
                diff: None,
                data: BTreeMap::new(),
                item_results: Vec::new(),
            };
            if no_log {
                redact_task_record(&mut rec);
            }
            self.tasks_log.push(rec);
            return Ok(false);
        }
        let Some(rendered_args) = rendered_args else {
            return Ok(false);
        };
        let file_spec = extract_file_arg(&rendered_args, "include_vars")?;
        let Some(yaml_str) =
            load_optional_file(&file_spec, self.current_role.as_deref(), self.options)?
        else {
            return Err(AnsibleError::Playbook(format!(
                "include_vars file '{file_spec}' not found"
            )));
        };
        let kr = self.options.effective_vault_keyring();
        let parsed = parse_vars_yaml_with_keyring(
            &yaml_str,
            &file_spec,
            if kr.is_empty() { None } else { Some(&kr) },
        )?;
        let entry = self.host_facts.entry(host.to_string()).or_default();
        for (k, v) in &parsed {
            entry.insert(k.clone(), v.clone());
            if no_log {
                self.no_log_fact_keys
                    .entry(host.to_string())
                    .or_default()
                    .insert(k.clone());
            }
        }
        self.update_recap(host, TaskStatus::Ok);
        let mut rec = TaskRecord {
            play: self.play.name.clone(),
            task: rendered_name,
            host: host.to_string(),
            module: "include_vars".to_string(),
            is_handler: false,
            status: TaskStatus::Ok,
            changed: false,
            failed: false,
            skipped: false,
            ignored: false,
            no_log,
            msg: None,
            diff: None,
            data: BTreeMap::new(),
            item_results: Vec::new(),
        };
        if no_log {
            redact_task_record(&mut rec);
        }
        self.tasks_log.push(rec);
        Ok(false)
    }

    fn load_tasks_file(&self, file_spec: &str) -> Result<Vec<TaskSpec>, AnsibleError> {
        let content =
            load_task_file_content(file_spec, self.current_role.as_deref(), self.options)?
                .ok_or_else(|| {
                    AnsibleError::Playbook(format!("included task file '{file_spec}' not found"))
                })?;
        let kr = self.options.effective_vault_keyring();
        parse_tasks_yaml_with_keyring(
            &content,
            file_spec,
            if kr.is_empty() { None } else { Some(&kr) },
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn run_block(
        &mut self,
        block: &[TaskSpec],
        rescue: &[TaskSpec],
        always: &[TaskSpec],
        inherited_tags: &[String],
        inherited_vars: &BTreeMap<String, Value>,
        inherited_overrides: &BTreeMap<String, Value>,
        inherited_when: &[Value],
        inherited_no_log: Option<&Value>,
        inherited_any_errors_fatal: bool,
    ) -> Result<(), AnsibleError> {
        let hosts_snapshot: Vec<String> = self.active_hosts.iter().cloned().collect();
        let mut any_unrescued_failure = false;
        for host in hosts_snapshot {
            if *self.play_ended {
                break;
            }
            let mut block_failed = false;

            // Run block tasks sequentially on this host.
            for btask in block {
                if *self.play_ended || !self.active_hosts.contains(&host) {
                    break;
                }
                let f = self.run_task_on_specific_host(
                    &host,
                    btask,
                    inherited_tags,
                    inherited_vars,
                    inherited_overrides,
                    inherited_when,
                    inherited_no_log,
                    false,
                )?;
                if f {
                    block_failed = true;
                    // Populate `ansible_failed_task` and `ansible_failed_result` (including module data) for rescue tasks.
                    if let Some(last_rec) = self.tasks_log.iter().rev().find(|r| r.host == host) {
                        let mut failed_task = Map::new();
                        failed_task
                            .insert("name".to_string(), Value::String(last_rec.task.clone()));
                        failed_task
                            .insert("action".to_string(), Value::String(last_rec.module.clone()));
                        let mut failed_res = Map::new();
                        for (dk, dv) in &last_rec.data {
                            failed_res.insert(dk.clone(), dv.clone());
                        }
                        failed_res.insert("failed".to_string(), Value::Bool(last_rec.failed));
                        failed_res.insert("changed".to_string(), Value::Bool(last_rec.changed));
                        if let Some(m) = &last_rec.msg {
                            failed_res.insert("msg".to_string(), Value::String(m.clone()));
                        }
                        let entry = self.host_facts.entry(host.clone()).or_default();
                        entry.insert(
                            "ansible_failed_task".to_string(),
                            Value::Object(failed_task),
                        );
                        entry.insert(
                            "ansible_failed_result".to_string(),
                            Value::Object(failed_res),
                        );
                    }
                    break;
                }
            }

            // If block failed, run rescue tasks (if any).
            // Entering a non-empty rescue section converts the block's failure into `rescued += 1`
            // (so if a rescue task itself subsequently fails, recap matches upstream `failed=1, rescued=1`).
            let mut host_rescued = false;
            let mut rescue_failed = false;
            if block_failed && !rescue.is_empty() {
                if let Some(rec) = self.recap.get_mut(&host) {
                    rec.failed = rec.failed.saturating_sub(1);
                    rec.rescued += 1;
                }
                for rtask in rescue {
                    if *self.play_ended {
                        break;
                    }
                    let f = self.run_task_on_specific_host(
                        &host,
                        rtask,
                        inherited_tags,
                        inherited_vars,
                        inherited_overrides,
                        inherited_when,
                        inherited_no_log,
                        false,
                    )?;
                    if f {
                        rescue_failed = true;
                        break;
                    }
                }
                if !rescue_failed {
                    host_rescued = true;
                }
            }

            // Always run `always` tasks regardless of block/rescue outcome (still honoring block `when`).
            let mut always_failed = false;
            for atask in always {
                if *self.play_ended {
                    break;
                }
                let f = self.run_task_on_specific_host(
                    &host,
                    atask,
                    inherited_tags,
                    inherited_vars,
                    inherited_overrides,
                    inherited_when,
                    inherited_no_log,
                    false,
                )?;
                if f {
                    always_failed = true;
                    break;
                }
            }

            if (block_failed && !host_rescued) || rescue_failed || always_failed {
                any_unrescued_failure = true;
                self.active_hosts.remove(&host);
                self.batch_failed_hosts.insert(host);
            }
        }
        if any_unrescued_failure && inherited_any_errors_fatal {
            *self.play_ended = true;
            *self.abort_remaining_batches = true;
        }
        if any_unrescued_failure {
            self.check_max_fail_percentage();
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn run_task_on_specific_host(
        &mut self,
        host: &str,
        task: &TaskSpec,
        inherited_tags: &[String],
        inherited_vars: &BTreeMap<String, Value>,
        inherited_overrides: &BTreeMap<String, Value>,
        inherited_when: &[Value],
        inherited_no_log: Option<&Value>,
        inherited_any_errors_fatal: bool,
    ) -> Result<bool, AnsibleError> {
        let mut effective_tags: Vec<String> = inherited_tags.to_vec();
        effective_tags.extend(task.tags.iter().cloned());

        let mut merged_vars = inherited_vars.clone();
        for (k, v) in &task.vars {
            merged_vars.insert(k.clone(), v.clone());
        }

        let mut effective_when: Vec<Value> = inherited_when.to_vec();
        effective_when.extend(task.when.iter().cloned());

        let effective_no_log = task.no_log.as_ref().or(inherited_no_log);
        let effective_any_errors_fatal =
            task.any_errors_fatal.unwrap_or(inherited_any_errors_fatal);

        match &task.action {
            TaskAction::Module { name, args } => {
                match name.as_str() {
                    "meta" => {
                        let meta_action = extract_meta_action(args);
                        match meta_action.as_str() {
                            "flush_handlers" => self.flush_handlers()?,
                            "end_play" => {
                                let vars =
                                    self.resolve_host_vars(host, &merged_vars, inherited_overrides);
                                let _lg = self.enter_lookup_guard(&vars);
                                if effective_when.is_empty()
                                    || self.engine.eval_when(&effective_when, &vars)?
                                {
                                    *self.play_ended = true;
                                }
                            }
                            "end_host" => {
                                let vars =
                                    self.resolve_host_vars(host, &merged_vars, inherited_overrides);
                                let _lg = self.enter_lookup_guard(&vars);
                                if effective_when.is_empty()
                                    || self.engine.eval_when(&effective_when, &vars)?
                                {
                                    self.active_hosts.remove(host);
                                    self.notified.remove(host);
                                }
                            }
                            "noop" | "" => {}
                            other => {
                                return Err(AnsibleError::module(
                                    "meta",
                                    format!("unsupported meta action '{other}'"),
                                ));
                            }
                        }
                        return Ok(false);
                    }
                    "import_tasks" => {
                        let file_spec = extract_file_arg(args, "import_tasks")?;
                        let loaded = self.load_tasks_file(&file_spec)?;
                        for sub in &loaded {
                            if *self.play_ended {
                                break;
                            }
                            let failed = self.run_task_on_specific_host(
                                host,
                                sub,
                                &effective_tags,
                                &merged_vars,
                                inherited_overrides,
                                &effective_when,
                                effective_no_log,
                                effective_any_errors_fatal,
                            )?;
                            if failed {
                                return Ok(true);
                            }
                        }
                        return Ok(false);
                    }
                    "include_tasks" => {
                        if !should_run_tags(
                            &effective_tags,
                            &self.options.tags,
                            &self.options.skip_tags,
                        ) {
                            return Ok(false);
                        }
                        let base_vars =
                            self.resolve_host_vars(host, &merged_vars, inherited_overrides);
                        if let Some(loop_spec) = &task.loop_items {
                            let evaluated_loop = {
                                let _lg = self.enter_lookup_guard(&base_vars);
                                self.engine.render_value(loop_spec, &base_vars)?
                            };
                            let items: Vec<Value> = match evaluated_loop {
                                Value::Array(arr) => arr,
                                Value::Null => Vec::new(),
                                other => vec![other],
                            };
                            for (idx, item) in items.iter().enumerate() {
                                let mut iter_overrides = inherited_overrides.clone();
                                iter_overrides
                                    .insert(task.loop_control.loop_var.clone(), item.clone());
                                if let Some(idx_var) = &task.loop_control.index_var {
                                    iter_overrides
                                        .insert(idx_var.clone(), Value::Number(idx.into()));
                                }
                                let eval_ctx =
                                    self.resolve_host_vars(host, &merged_vars, &iter_overrides);
                                let (cond_ok, rendered_args) = {
                                    let _lg = self.enter_lookup_guard(&eval_ctx);
                                    let ok = effective_when.is_empty()
                                        || self.engine.eval_when(&effective_when, &eval_ctx)?;
                                    let ra = if ok {
                                        Some(self.engine.render_value(args, &eval_ctx)?)
                                    } else {
                                        None
                                    };
                                    (ok, ra)
                                };
                                if !cond_ok {
                                    continue;
                                }
                                let Some(rendered_args) = rendered_args else {
                                    continue;
                                };
                                let file_spec = extract_file_arg(&rendered_args, "include_tasks")?;
                                let loaded = self.load_tasks_file(&file_spec)?;
                                for sub in &loaded {
                                    if *self.play_ended {
                                        break;
                                    }
                                    let failed = self.run_task_on_specific_host(
                                        host,
                                        sub,
                                        &effective_tags,
                                        &merged_vars,
                                        &iter_overrides,
                                        &[],
                                        effective_no_log,
                                        effective_any_errors_fatal,
                                    )?;
                                    if failed {
                                        return Ok(true);
                                    }
                                }
                            }
                            return Ok(false);
                        }
                        let (cond_ok, rendered_args) = {
                            let _lg = self.enter_lookup_guard(&base_vars);
                            let ok = effective_when.is_empty()
                                || self.engine.eval_when(&effective_when, &base_vars)?;
                            let ra = if ok {
                                Some(self.engine.render_value(args, &base_vars)?)
                            } else {
                                None
                            };
                            (ok, ra)
                        };
                        if !cond_ok {
                            return Ok(false);
                        }
                        let Some(rendered_args) = rendered_args else {
                            return Ok(false);
                        };
                        let file_spec = extract_file_arg(&rendered_args, "include_tasks")?;
                        let loaded = self.load_tasks_file(&file_spec)?;
                        for sub in &loaded {
                            if *self.play_ended {
                                break;
                            }
                            let failed = self.run_task_on_specific_host(
                                host,
                                sub,
                                &effective_tags,
                                &merged_vars,
                                inherited_overrides,
                                &[],
                                effective_no_log,
                                effective_any_errors_fatal,
                            )?;
                            if failed {
                                return Ok(true);
                            }
                        }
                        return Ok(false);
                    }
                    "include_vars" => {
                        if !should_run_tags(
                            &effective_tags,
                            &self.options.tags,
                            &self.options.skip_tags,
                        ) {
                            return Ok(false);
                        }
                        return self.run_include_vars_on_host(
                            host,
                            task,
                            args,
                            &merged_vars,
                            inherited_overrides,
                            &effective_when,
                            effective_no_log,
                        );
                    }
                    "import_role" | "include_role" => {
                        if !should_run_tags(
                            &effective_tags,
                            &self.options.tags,
                            &self.options.skip_tags,
                        ) {
                            return Ok(false);
                        }
                        let role_name = extract_role_name_arg(args, name)?;
                        let rref = RoleRef {
                            name: role_name,
                            vars: BTreeMap::new(),
                            when: Vec::new(),
                            tags: Vec::new(),
                        };
                        let prev_active = self.active_hosts.clone();
                        self.active_hosts.clear();
                        self.active_hosts.insert(host.to_string());
                        self.run_role(
                            &rref,
                            &effective_tags,
                            &merged_vars,
                            inherited_overrides,
                            &effective_when,
                            effective_no_log,
                            effective_any_errors_fatal,
                            0,
                        )?;
                        let failed = !self.active_hosts.contains(host);
                        *self.active_hosts = prev_active;
                        return Ok(failed);
                    }
                    _ => {}
                }

                if !*self.start_at_reached {
                    if let Some(pat) = self.options.start_at_task.as_deref() {
                        if matches_start_at_pattern(&task.name, pat) {
                            *self.start_at_reached = true;
                        } else {
                            return Ok(false);
                        }
                    }
                }
                if !should_run_tags(&effective_tags, &self.options.tags, &self.options.skip_tags) {
                    return Ok(false);
                }
                let outcome = self.execute_task_for_host_isolated(
                    host,
                    task,
                    &merged_vars,
                    inherited_overrides,
                    &effective_when,
                    effective_no_log,
                    false,
                )?;
                let failed = outcome.failed;
                self.apply_host_outcome(outcome, false, false);
                Ok(failed)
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
                    inherited_overrides,
                    &effective_when,
                    effective_no_log,
                    effective_any_errors_fatal,
                )?;
                let failed = !self.active_hosts.contains(host);
                *self.active_hosts = prev_active;
                if failed {
                    self.active_hosts.remove(host);
                }
                Ok(failed)
            }
        }
    }

    fn enter_lookup_guard(&self, vars: &BTreeMap<String, Value>) -> LookupGuard {
        LookupGuard::enter(LookupContext {
            base_dir: self.options.base_dir.clone(),
            role_name: self.current_role.clone(),
            inline_files: self.options.inline_files.clone(),
            vars: vars.clone(),
            depth: 0,
        })
    }

    /// Evaluate `no_log` expression (supporting bool, string, or Jinja2 template) safely.
    fn eval_no_log(&self, no_log_opt: Option<&Value>, vars: &BTreeMap<String, Value>) -> bool {
        let Some(raw) = no_log_opt else {
            return false;
        };
        match self.engine.render_value(raw, vars) {
            Ok(rendered) => to_ansible_bool(&rendered),
            Err(_) => to_ansible_bool(raw),
        }
    }

    /// Execute a single module task on a single host without mutating `PlayState`
    /// (safe to invoke concurrently from `std::thread::scope` across `--forks N`).
    #[allow(clippy::too_many_arguments)]
    fn execute_task_for_host_isolated(
        &self,
        host: &str,
        task: &TaskSpec,
        task_vars: &BTreeMap<String, Value>,
        override_vars: &BTreeMap<String, Value>,
        effective_when: &[Value],
        effective_no_log: Option<&Value>,
        is_handler: bool,
    ) -> Result<SingleHostOutcome, AnsibleError> {
        let TaskAction::Module {
            name: module_name,
            args: raw_args,
        } = &task.action
        else {
            return Ok(SingleHostOutcome {
                host: host.to_string(),
                facts_target_host: host.to_string(),
                record: TaskRecord {
                    play: self.play.name.clone(),
                    task: task.name.clone(),
                    host: host.to_string(),
                    module: "block".to_string(),
                    is_handler,
                    status: TaskStatus::Ok,
                    changed: false,
                    failed: false,
                    skipped: false,
                    ignored: false,
                    no_log: false,
                    msg: None,
                    diff: None,
                    data: BTreeMap::new(),
                    item_results: Vec::new(),
                },
                new_facts: BTreeMap::new(),
                is_gathered_facts: false,
                no_log: false,
                registered: None,
                notify: Vec::new(),
                failed: false,
            });
        };

        let is_gathered_facts = matches!(module_name.as_str(), "setup" | "gather_facts");

        let check_mode = task
            .check_mode
            .or(self.play.check_mode)
            .unwrap_or(self.options.check_mode);

        let base_vars = self.resolve_host_vars(host, task_vars, override_vars);
        let _outer_lg = self.enter_lookup_guard(&base_vars);
        let no_log = self.eval_no_log(effective_no_log, &base_vars);
        let rendered_task_name = self
            .engine
            .render_str(&task.name, &base_vars)
            .unwrap_or_else(|_| task.name.clone());

        // Resolve optional `delegate_to`
        let delegated_host: Option<String> = match &task.delegate_to {
            Some(raw_del) => Some(self.engine.render_str(raw_del, &base_vars)?),
            None => None,
        };
        let exec_host = delegated_host.as_deref().unwrap_or(host);
        let facts_target_host = if task.delegate_facts == Some(true) {
            exec_host.to_string()
        } else {
            host.to_string()
        };

        let exec_conn_vars = if delegated_host.is_some() {
            let mut dv = self.inventory.inventory_vars_for_host(exec_host);
            for (k, v) in &self.options.extra_vars {
                dv.insert(k.clone(), v.clone());
            }
            dv
        } else {
            base_vars.clone()
        };

        let use_become = task
            .r#become
            .or_else(|| exec_conn_vars.get("ansible_become").map(to_ansible_bool))
            .unwrap_or(self.play.r#become || self.options.r#become);
        let raw_become_user: Option<String> = task
            .become_user
            .clone()
            .or_else(|| {
                exec_conn_vars
                    .get("ansible_become_user")
                    .and_then(|v| v.as_str())
                    .map(String::from)
            })
            .or_else(|| self.play.become_user.clone())
            .or_else(|| self.options.become_user.clone());
        let become_user: Option<String> = match raw_become_user {
            Some(raw_bu) => Some(self.engine.render_str(&raw_bu, &base_vars)?),
            None => None,
        };

        let effective_conn = if delegated_host
            .as_deref()
            .is_some_and(|dh| dh == "localhost" || dh == "127.0.0.1" || dh == "::1")
        {
            "local"
        } else {
            exec_conn_vars
                .get("ansible_connection")
                .and_then(|v| v.as_str())
                .or(self.play.connection.as_deref())
                .unwrap_or(self.options.connection.as_str())
        };

        let ssh_transport = if effective_conn == "ssh" && self.options.mock_ssh.is_none() {
            Some(
                self.ssh_pool
                    .transport_for_host(exec_host, &exec_conn_vars)?,
            )
        } else {
            None
        };
        let transport_ref: Option<&dyn Transport> = if effective_conn == "ssh" {
            if let Some(mock) = &self.options.mock_ssh {
                Some(mock.as_ref() as &dyn Transport)
            } else {
                ssh_transport.as_ref().map(|t| t as &dyn Transport)
            }
        } else {
            None
        };

        let mut collected_facts: BTreeMap<String, Value> = BTreeMap::new();

        // Handle loop / with_items
        if let Some(loop_spec) = &task.loop_items {
            let evaluated_loop = self.engine.render_value(loop_spec, &base_vars)?;
            let items: Vec<Value> = match evaluated_loop {
                Value::Array(arr) => arr,
                Value::Null => Vec::new(),
                other => vec![other],
            };

            let all_items_val = Value::Array(items.clone());
            let total_items = items.len();
            let mut item_records = Vec::with_capacity(total_items);
            let mut registered_results = Vec::with_capacity(total_items);
            let mut any_changed = false;
            let mut any_failed = false;
            let mut all_skipped = true;

            for (idx, item) in items.iter().enumerate() {
                let mut iter_overrides = override_vars.clone();
                iter_overrides.insert(task.loop_control.loop_var.clone(), item.clone());
                if let Some(idx_var) = &task.loop_control.index_var {
                    iter_overrides.insert(idx_var.clone(), Value::Number(idx.into()));
                }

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
                loop_meta.insert("allitems".to_string(), all_items_val.clone());
                if idx > 0 {
                    if let Some(prev) = items.get(idx - 1) {
                        loop_meta.insert("previtem".to_string(), prev.clone());
                    }
                }
                if let Some(next) = items.get(idx + 1) {
                    loop_meta.insert("nextitem".to_string(), next.clone());
                }
                iter_overrides.insert("ansible_loop".to_string(), Value::Object(loop_meta));

                let mut iter_vars = self.resolve_host_vars(host, task_vars, &iter_overrides);
                // Overlay facts collected in earlier loop iterations, while preserving loop vars and extra_vars precedence.
                for (fk, fv) in &collected_facts {
                    if !iter_overrides.contains_key(fk) && !self.options.extra_vars.contains_key(fk)
                    {
                        iter_vars.insert(fk.clone(), fv.clone());
                    }
                }

                let iter_no_log = no_log || self.eval_no_log(effective_no_log, &iter_vars);

                let rendered_label = match &task.loop_control.label {
                    Some(lbl_expr) => {
                        let _lg = self.enter_lookup_guard(&iter_vars);
                        self.engine
                            .render_value(lbl_expr, &iter_vars)
                            .ok()
                            .map(|v| value_to_string(&v))
                    }
                    None => None,
                };

                let out = self.execute_once_with_retries(
                    host,
                    module_name,
                    raw_args,
                    effective_when,
                    task,
                    check_mode,
                    use_become,
                    become_user.as_deref(),
                    transport_ref,
                    &mut iter_vars,
                    &mut collected_facts,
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
                    m.insert(task.loop_control.loop_var.clone(), item.clone());
                    if let Some(lbl) = &rendered_label {
                        m.insert(
                            "ansible_loop_var".to_string(),
                            Value::String(task.loop_control.loop_var.clone()),
                        );
                        m.insert("ansible_item_label".to_string(), Value::String(lbl.clone()));
                    }
                }
                registered_results.push(reg_item);

                let item_status = classify_status(&out, task.ignore_errors);
                let mut item_rec = LoopItemRecord {
                    item: item.clone(),
                    label: rendered_label,
                    status: item_status,
                    changed: out.changed,
                    failed: out.failed,
                    skipped: out.skipped,
                    msg: out.msg,
                    diff: out.diff,
                    data: out.data,
                };
                if iter_no_log {
                    redact_loop_item(&mut item_rec);
                }
                item_records.push(item_rec);

                if let Some(pause_secs) = task.loop_control.pause {
                    if pause_secs > 0.0 && idx + 1 < total_items {
                        std::thread::sleep(Duration::from_secs_f64(pause_secs));
                    }
                }
            }

            let registered = task.register.as_ref().map(|reg_name| {
                let mut reg_map = Map::new();
                reg_map.insert("changed".to_string(), Value::Bool(any_changed));
                reg_map.insert("failed".to_string(), Value::Bool(any_failed));
                reg_map.insert("skipped".to_string(), Value::Bool(all_skipped));
                reg_map.insert("results".to_string(), Value::Array(registered_results));
                (reg_name.clone(), Value::Object(reg_map))
            });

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

            let notify = if any_changed && (!any_failed || ignored) {
                task.notify.clone()
            } else {
                Vec::new()
            };

            let mut rec = TaskRecord {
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
                no_log,
                msg: None,
                diff: None,
                data: BTreeMap::new(),
                item_results: item_records,
            };
            if no_log {
                redact_task_record(&mut rec);
            }

            return Ok(SingleHostOutcome {
                host: host.to_string(),
                facts_target_host,
                record: rec,
                new_facts: collected_facts,
                is_gathered_facts,
                no_log,
                registered,
                notify,
                failed: any_failed && !ignored,
            });
        }

        // Single (non-looped) task execution
        let mut vars = base_vars;
        let out = self.execute_once_with_retries(
            host,
            module_name,
            raw_args,
            effective_when,
            task,
            check_mode,
            use_become,
            become_user.as_deref(),
            transport_ref,
            &mut vars,
            &mut collected_facts,
        )?;

        let registered = task
            .register
            .as_ref()
            .map(|reg_name| (reg_name.clone(), out.to_registered_value()));

        let ignored = out.failed && task.ignore_errors;
        let status = classify_status(&out, task.ignore_errors);
        let notify = if out.changed && (!out.failed || ignored) {
            task.notify.clone()
        } else {
            Vec::new()
        };

        let mut rec = TaskRecord {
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
            no_log,
            msg: out.msg,
            diff: out.diff,
            data: out.data,
            item_results: Vec::new(),
        };
        if no_log {
            redact_task_record(&mut rec);
        }

        Ok(SingleHostOutcome {
            host: host.to_string(),
            facts_target_host,
            record: rec,
            new_facts: collected_facts,
            is_gathered_facts,
            no_log,
            registered,
            notify,
            failed: out.failed && !ignored,
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn execute_once_with_retries(
        &self,
        host: &str,
        module_name: &str,
        raw_args: &Value,
        effective_when: &[Value],
        task: &TaskSpec,
        check_mode: bool,
        use_become: bool,
        become_user: Option<&str>,
        transport: Option<&dyn Transport>,
        vars: &mut BTreeMap<String, Value>,
        collected_facts: &mut BTreeMap<String, Value>,
    ) -> Result<ModuleOutput, AnsibleError> {
        let Some(until_conds) = &task.until else {
            return self.execute_once_isolated(
                host,
                module_name,
                raw_args,
                effective_when,
                task,
                check_mode,
                use_become,
                become_user,
                transport,
                vars,
                collected_facts,
            );
        };

        let max_attempts = task.retries.unwrap_or(3).max(1);
        let delay_secs = task.delay.unwrap_or(5.0).max(0.0);
        let mut last_out = ModuleOutput::failed("until loop executed 0 attempts");

        for attempt in 1..=max_attempts {
            let mut out = self.execute_once_isolated(
                host,
                module_name,
                raw_args,
                effective_when,
                task,
                check_mode,
                use_become,
                become_user,
                transport,
                vars,
                collected_facts,
            )?;

            if out.skipped {
                return Ok(out);
            }

            out.data
                .insert("attempts".to_string(), Value::Number(attempt.into()));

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

            let _lg = self.enter_lookup_guard(&eval_vars);
            let satisfied = match self.engine.eval_when(until_conds, &eval_vars) {
                Ok(b) => b,
                Err(e) => return Ok(ModuleOutput::failed(e.to_string())),
            };
            if satisfied {
                return Ok(out);
            }

            last_out = out;
            if attempt < max_attempts && delay_secs > 0.0 {
                std::thread::sleep(Duration::from_secs_f64(delay_secs));
            }
        }

        last_out.failed = true;
        if last_out.msg.is_none() {
            last_out.msg = Some(format!(
                "until condition not met after {max_attempts} attempt(s)"
            ));
        }
        Ok(last_out)
    }

    #[allow(clippy::too_many_arguments)]
    fn execute_once_isolated(
        &self,
        host: &str,
        module_name: &str,
        raw_args: &Value,
        effective_when: &[Value],
        task: &TaskSpec,
        check_mode: bool,
        use_become: bool,
        become_user: Option<&str>,
        transport: Option<&dyn Transport>,
        vars: &mut BTreeMap<String, Value>,
        collected_facts: &mut BTreeMap<String, Value>,
    ) -> Result<ModuleOutput, AnsibleError> {
        let _lg = self.enter_lookup_guard(vars);

        if !effective_when.is_empty() {
            match self.engine.eval_when(effective_when, vars) {
                Ok(true) => {}
                Ok(false) => return Ok(ModuleOutput::skipped("Conditional result was False")),
                Err(e) => return Ok(ModuleOutput::failed(e.to_string())),
            }
        }

        let rendered_args = if module_name == "assert" {
            render_assert_args(raw_args, self.engine, vars)?
        } else {
            self.engine.render_value(raw_args, vars)?
        };

        let effective_kr = self.options.effective_vault_keyring();
        let ctx = ModuleContext {
            check_mode,
            diff_mode: self.options.diff_mode,
            allow_commands: self.options.allow_commands,
            target_root: self.options.target_root.as_deref(),
            base_dir: self.options.base_dir.as_deref(),
            role_name: self.current_role.as_deref(),
            inventory_host: host,
            use_become,
            become_user,
            transport,
            inline_files: &self.options.inline_files,
            template_engine: self.engine,
            host_vars: vars,
            vault_keyring: if effective_kr.is_empty() {
                None
            } else {
                Some(&effective_kr)
            },
        };

        let mut out = execute_module(module_name, &rendered_args, &ctx)?;

        if !out.facts.is_empty() {
            for (k, v) in &out.facts {
                collected_facts.insert(k.clone(), v.clone());
                if !self.options.extra_vars.contains_key(k) {
                    vars.insert(k.clone(), v.clone());
                }
            }
        }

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

            let _lg2 = self.enter_lookup_guard(&eval_vars);
            if let Some(cw) = &task.changed_when {
                match self.engine.eval_when(cw, &eval_vars) {
                    Ok(b) => out.changed = b,
                    Err(e) => return Ok(ModuleOutput::failed(e.to_string())),
                }
            }
            if let Some(fw) = &task.failed_when {
                match self.engine.eval_when(fw, &eval_vars) {
                    Ok(b) => out.failed = b,
                    Err(e) => return Ok(ModuleOutput::failed(e.to_string())),
                }
            }
        }

        Ok(out)
    }

    fn resolve_host_vars(
        &self,
        host: &str,
        task_vars: &BTreeMap<String, Value>,
        override_vars: &BTreeMap<String, Value>,
    ) -> BTreeMap<String, Value> {
        let empty = BTreeMap::new();
        let gathered = self.gathered_facts.get(host).unwrap_or(&empty);
        let facts = self.host_facts.get(host).unwrap_or(&empty);
        let mut vars = if let Some(cached_base) = self.cached_host_base_vars.get(host) {
            // Exact Ansible precedence:
            // role/defaults < inventory (group_vars < host_vars) < gathered_facts
            // < play vars & vars_files < role/vars < block/task vars
            // < include_vars / set_fact / register < role_params & loop_vars < extra_vars (-e)
            let mut merged = self.role_defaults.clone();
            for (k, v) in cached_base {
                merged.insert(k.clone(), v.clone());
            }
            for (k, v) in gathered {
                merged.insert(k.clone(), v.clone());
            }
            for (k, v) in self.effective_play_vars {
                merged.insert(k.clone(), v.clone());
            }
            for (k, v) in self.role_vars.iter() {
                merged.insert(k.clone(), v.clone());
            }
            for (k, v) in task_vars {
                merged.insert(k.clone(), v.clone());
            }
            for (k, v) in facts {
                merged.insert(k.clone(), v.clone());
            }
            for (k, v) in override_vars {
                merged.insert(k.clone(), v.clone());
            }
            for (k, v) in &self.options.extra_vars {
                merged.insert(k.clone(), v.clone());
            }
            merged
        } else {
            let mut merged = self.inventory.resolve_vars_with_roles(
                host,
                self.role_defaults,
                self.effective_play_vars,
                self.role_vars,
                facts,
                task_vars,
                &self.options.extra_vars,
            );
            for (k, v) in override_vars {
                if !self.options.extra_vars.contains_key(k) {
                    merged.insert(k.clone(), v.clone());
                }
            }
            merged
        };

        if self.expose_hostvars {
            let mut hv_map = Map::new();
            for h in &self.inventory.hosts {
                let mut h_obj = Map::new();
                if let Some(base) = self.cached_host_base_vars.get(h) {
                    for (k, v) in base {
                        h_obj.insert(k.clone(), v.clone());
                    }
                } else {
                    for (k, v) in self.inventory.inventory_vars_for_host(h) {
                        h_obj.insert(k, v);
                    }
                }
                if let Some(gf) = self.gathered_facts.get(h) {
                    for (k, v) in gf {
                        h_obj.insert(k.clone(), v.clone());
                    }
                }
                if let Some(hf) = self.host_facts.get(h) {
                    for (k, v) in hf {
                        h_obj.insert(k.clone(), v.clone());
                    }
                }
                hv_map.insert(h.clone(), Value::Object(h_obj));
            }
            // Include any delegated host facts that might not be explicitly listed in inventory (e.g. `localhost`).
            for (h, hf) in self.host_facts.iter() {
                if !hv_map.contains_key(h) {
                    let h_obj: Map<String, Value> =
                        hf.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
                    hv_map.insert(h.clone(), Value::Object(h_obj));
                }
            }
            vars.entry("hostvars".to_string())
                .or_insert(Value::Object(hv_map));
        }

        // Lazily render Jinja2 expressions inside play/role/default variables (multi-pass fixed-point, matching Ansible).
        for _ in 0..4 {
            let has_templated_var = vars
                .iter()
                .any(|(k, v)| k != "hostvars" && matches!(v, Value::String(s) if s.contains("{{")));
            if !has_templated_var {
                break;
            }
            let _lg = self.enter_lookup_guard(&vars);
            let mut overrides = BTreeMap::new();
            for (k, v) in &vars {
                if k == "hostvars" {
                    continue;
                }
                if matches!(v, Value::String(s) if s.contains("{{")) {
                    if let Ok(rv) = self.engine.render_value(v, &vars) {
                        if &rv != v {
                            overrides.insert(k.clone(), rv);
                        }
                    }
                }
            }
            if overrides.is_empty() {
                break;
            }
            for (k, v) in overrides {
                vars.insert(k, v);
            }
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
        for _ in 0..16 {
            let pending = std::mem::take(self.notified);
            let has_any = pending.values().any(|s| !s.is_empty());
            if !has_any {
                break;
            }

            let handlers_snapshot = self.play_handlers.clone();
            for ph in &handlers_snapshot {
                let handler = &ph.spec;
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

                if matched_hosts.is_empty() {
                    continue;
                }

                let prev_role = self.current_role.clone();
                if ph.role_name.is_some() {
                    self.current_role = ph.role_name.clone();
                }

                let h_no_log = handler.no_log.as_ref().or(self.play.no_log.as_ref());
                for host in matched_hosts {
                    let outcome = self.execute_task_for_host_isolated(
                        &host,
                        handler,
                        &handler.vars,
                        &ph.role_params,
                        &handler.when,
                        h_no_log,
                        true,
                    )?;
                    self.apply_host_outcome(outcome, true, true);
                }

                self.current_role = prev_role;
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

fn redact_loop_item(item: &mut LoopItemRecord) {
    item.item = Value::String(NO_LOG_ITEM_CENSORED.to_string());
    item.label = Some(NO_LOG_ITEM_CENSORED.to_string());
    item.msg = None;
    item.diff = None;
    item.data.clear();
    item.data.insert(
        "censored".to_string(),
        Value::String(NO_LOG_CENSORED_MSG.to_string()),
    );
}

fn redact_task_record(rec: &mut TaskRecord) {
    rec.no_log = true;
    rec.diff = None;
    rec.msg = if rec.failed {
        Some(NO_LOG_CENSORED_MSG.to_string())
    } else {
        None
    };
    rec.data.clear();
    rec.data.insert(
        "censored".to_string(),
        Value::String(NO_LOG_CENSORED_MSG.to_string()),
    );
    for item in &mut rec.item_results {
        redact_loop_item(item);
    }
}

fn load_role_yaml(
    role_name: &str,
    section: &str,
    options: &RunOptions,
) -> Result<Option<String>, AnsibleError> {
    for ext in ["yml", "yaml"] {
        let rel = format!("roles/{role_name}/{section}/main.{ext}");
        if let Some(inline) = options.inline_files.get(&rel) {
            return Ok(Some(inline.clone()));
        }
        if let Some(base) = &options.base_dir {
            let candidate = base.join(&rel);
            if candidate.is_file() {
                let text = fs::read_to_string(&candidate)
                    .map_err(|e| AnsibleError::io(candidate.display().to_string(), e))?;
                return Ok(Some(text));
            }
        }
    }
    Ok(None)
}

fn load_task_file_content(
    file_spec: &str,
    current_role: Option<&str>,
    options: &RunOptions,
) -> Result<Option<String>, AnsibleError> {
    if let Some(role) = current_role {
        let role_key = format!("roles/{role}/tasks/{file_spec}");
        if let Some(inline) = options.inline_files.get(&role_key) {
            return Ok(Some(inline.clone()));
        }
        if let Some(base) = &options.base_dir {
            let p = base.join(&role_key);
            if p.is_file() {
                let text = fs::read_to_string(&p)
                    .map_err(|e| AnsibleError::io(p.display().to_string(), e))?;
                return Ok(Some(text));
            }
        }
    }
    load_optional_file(file_spec, current_role, options)
}

fn load_optional_file(
    file_spec: &str,
    current_role: Option<&str>,
    options: &RunOptions,
) -> Result<Option<String>, AnsibleError> {
    if let Some(role) = current_role {
        for sub in ["vars", "tasks", "files", "defaults"] {
            let key = format!("roles/{role}/{sub}/{file_spec}");
            if let Some(inline) = options.inline_files.get(&key) {
                return Ok(Some(inline.clone()));
            }
        }
    }
    if let Some(inline) = options.inline_files.get(file_spec) {
        return Ok(Some(inline.clone()));
    }
    let p = Path::new(file_spec);
    if p.is_absolute() && p.is_file() {
        let text =
            fs::read_to_string(p).map_err(|e| AnsibleError::io(p.display().to_string(), e))?;
        return Ok(Some(text));
    }
    if let Some(base) = &options.base_dir {
        if let Some(role) = current_role {
            for sub in ["vars", "tasks", "files", "defaults"] {
                let rp = base.join("roles").join(role).join(sub).join(p);
                if rp.is_file() {
                    let text = fs::read_to_string(&rp)
                        .map_err(|e| AnsibleError::io(rp.display().to_string(), e))?;
                    return Ok(Some(text));
                }
            }
        }
        let direct = base.join(p);
        if direct.is_file() {
            let text = fs::read_to_string(&direct)
                .map_err(|e| AnsibleError::io(direct.display().to_string(), e))?;
            return Ok(Some(text));
        }
    }
    Ok(None)
}

fn extract_file_arg(args: &Value, module_name: &str) -> Result<String, AnsibleError> {
    match args {
        Value::String(s) if !s.trim().is_empty() => Ok(s.trim().to_string()),
        Value::Object(map) => {
            if let Some(f) = map
                .get("file")
                .or_else(|| map.get("_raw_params"))
                .and_then(|v| v.as_str())
            {
                if !f.trim().is_empty() {
                    return Ok(f.trim().to_string());
                }
            }
            Err(AnsibleError::Playbook(format!(
                "{module_name} requires a 'file' path"
            )))
        }
        _ => Err(AnsibleError::Playbook(format!(
            "{module_name} requires a file path string or mapping with 'file'"
        ))),
    }
}

fn extract_role_name_arg(args: &Value, module_name: &str) -> Result<String, AnsibleError> {
    match args {
        Value::String(s) if !s.trim().is_empty() => Ok(s.trim().to_string()),
        Value::Object(map) => {
            if let Some(n) = map
                .get("name")
                .or_else(|| map.get("role"))
                .and_then(|v| v.as_str())
            {
                if !n.trim().is_empty() {
                    return Ok(n.trim().to_string());
                }
            }
            Err(AnsibleError::Playbook(format!(
                "{module_name} requires a 'name' argument"
            )))
        }
        _ => Err(AnsibleError::Playbook(format!(
            "{module_name} requires a role name"
        ))),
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

    if is_never {
        let explicitly_requested = task_tags.iter().any(|t| inc.contains(t));
        if !explicitly_requested {
            return false;
        }
    }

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

fn extract_meta_action(args: &Value) -> String {
    match args {
        Value::String(s) => s.trim().to_string(),
        Value::Object(map) => map
            .get("_raw_params")
            .or_else(|| map.get("free_form"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string(),
        _ => String::new(),
    }
}

/// Per-host execution result for an `ansible-rs adhoc` invocation.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AdhocHostResult {
    pub host: String,
    pub status: TaskStatus,
    pub changed: bool,
    pub failed: bool,
    pub skipped: bool,
    pub msg: Option<String>,
    pub diff: Option<String>,
    pub data: BTreeMap<String, Value>,
}

/// Complete structured report for an `ansible-rs adhoc` command.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AdhocReport {
    pub pattern: String,
    pub module: String,
    pub matched_hosts: Vec<String>,
    pub check_mode: bool,
    pub diff_mode: bool,
    pub hosts: BTreeMap<String, AdhocHostResult>,
    pub recap: BTreeMap<String, HostRecap>,
    pub succeeded: bool,
}

/// Parse an ad-hoc `-a "<args>"` string for a normalized Ansible module name.
///
/// Supports:
/// - JSON object args (`{"path": "/tmp/x", "state": "touch"}`)
/// - Raw command strings for `command`, `shell`, and `raw` (extracting optional `chdir=`/`creates=`/`removes=`/`executable=` keys on `command`/`shell`)
/// - Ansible `key=value` shorthand for all other modules (`ping`, `copy`, `file`, `setup`, `stat`, `ini_file`, `patch`, etc.)
pub fn parse_adhoc_args(module: &str, raw_args: Option<&str>) -> Result<Value, AnsibleError> {
    let norm = normalize_module_name(module);
    let Some(s) = raw_args.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(Value::Object(Map::new()));
    };

    if s.starts_with('{') && s.ends_with('}') {
        if let Ok(Value::Object(obj)) = serde_json::from_str::<Value>(s) {
            return Ok(Value::Object(obj));
        }
    }

    if norm == "raw" {
        return Ok(Value::String(s.to_string()));
    }

    if matches!(norm.as_str(), "command" | "shell") {
        let tokens = split_tokens(s);
        let mut opts = Map::new();
        let mut cmd_parts = Vec::new();
        let mut saw_cmd = false;
        for tok in tokens {
            if !saw_cmd {
                if let Some((k, v)) = tok.split_once('=') {
                    if matches!(k, "chdir" | "creates" | "removes" | "executable") {
                        let clean_v = v
                            .strip_prefix('"')
                            .and_then(|x| x.strip_suffix('"'))
                            .or_else(|| v.strip_prefix('\'').and_then(|x| x.strip_suffix('\'')))
                            .unwrap_or(v);
                        opts.insert(k.to_string(), Value::String(clean_v.to_string()));
                        continue;
                    }
                }
            }
            saw_cmd = true;
            cmd_parts.push(tok);
        }
        if opts.is_empty() {
            return Ok(Value::String(s.to_string()));
        }
        opts.insert("cmd".to_string(), Value::String(cmd_parts.join(" ")));
        return Ok(Value::Object(opts));
    }

    Ok(Value::Object(parse_free_form_kv(s)))
}

/// Execute an Ansible ad-hoc command across hosts matching `pattern` (`ansible <pattern> -m <module> -a "<args>"`).
pub fn run_adhoc(
    inventory: &Inventory,
    pattern: &str,
    module: &str,
    raw_args: Option<&str>,
    options: &RunOptions,
) -> Result<AdhocReport, AnsibleError> {
    let norm_module = normalize_module_name(module);
    let parsed_args = parse_adhoc_args(&norm_module, raw_args)?;

    let matched = inventory.match_hosts(pattern)?;
    let matched_hosts: Vec<String> = match &options.limit {
        Some(lim) if !lim.trim().is_empty() => {
            let lim_set: BTreeSet<String> = inventory.match_hosts(lim)?.into_iter().collect();
            matched
                .into_iter()
                .filter(|h| lim_set.contains(h))
                .collect()
        }
        _ => matched,
    };

    if matched_hosts.is_empty() {
        return Ok(AdhocReport {
            pattern: pattern.to_string(),
            module: norm_module,
            matched_hosts,
            check_mode: options.check_mode,
            diff_mode: options.diff_mode,
            hosts: BTreeMap::new(),
            recap: BTreeMap::new(),
            succeeded: true,
        });
    }

    let task = TaskSpec {
        name: norm_module.clone(),
        action: TaskAction::Module {
            name: norm_module.clone(),
            args: parsed_args,
        },
        when: Vec::new(),
        loop_items: None,
        loop_var: "item".to_string(),
        loop_control: LoopControl::default(),
        register: None,
        changed_when: None,
        failed_when: None,
        until: None,
        retries: None,
        delay: None,
        delegate_to: None,
        delegate_facts: None,
        run_once: false,
        notify: Vec::new(),
        listen: Vec::new(),
        tags: Vec::new(),
        ignore_errors: false,
        vars: BTreeMap::new(),
        check_mode: None,
        r#become: None,
        become_user: None,
        no_log: None,
        any_errors_fatal: None,
    };

    let play = Play {
        name: format!("Ansible Ad-Hoc ({pattern})"),
        hosts: pattern.to_string(),
        import_playbook: None,
        when: Vec::new(),
        vars: BTreeMap::new(),
        vars_files: Vec::new(),
        vars_file_groups: Vec::new(),
        gather_facts: false,
        fact_path: None,
        r#become: options.r#become,
        become_user: options.become_user.clone(),
        tags: Vec::new(),
        roles: Vec::new(),
        pre_tasks: Vec::new(),
        tasks: vec![task],
        post_tasks: Vec::new(),
        handlers: Vec::new(),
        connection: None,
        check_mode: None,
        any_errors_fatal: None,
        no_log: None,
        serial: Vec::new(),
        max_fail_percentage: None,
    };

    let pb = Playbook { plays: vec![play] };
    let report = run_playbook(inventory, &pb, options)?;
    let succeeded = report.succeeded();

    let mut hosts = BTreeMap::new();
    for rec in report.tasks {
        hosts.insert(
            rec.host.clone(),
            AdhocHostResult {
                host: rec.host,
                status: rec.status,
                changed: rec.changed,
                failed: rec.failed,
                skipped: rec.skipped,
                msg: rec.msg,
                diff: rec.diff,
                data: rec.data,
            },
        );
    }

    Ok(AdhocReport {
        pattern: pattern.to_string(),
        module: norm_module,
        matched_hosts,
        check_mode: options.check_mode,
        diff_mode: options.diff_mode,
        hosts,
        recap: report.recap,
        succeeded,
    })
}
