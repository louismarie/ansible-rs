use crate::error::AnsibleError;
use crate::value::{
    parse_ini_value, split_tokens, strip_inline_comment, value_to_string, yaml_to_json_with_keyring,
};
use crate::vault::{self, VaultKeyring};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;
use std::process::Command;

#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;

const MAX_RANGE_EXPANSION: usize = 10_000;

/// Full parsed Ansible inventory with groups, hierarchy, group vars, and host vars.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct Inventory {
    /// Direct hosts per group (sorted, deduplicated).
    pub group_hosts: BTreeMap<String, BTreeSet<String>>,
    /// Direct child groups per group (sorted, deduplicated).
    pub group_children: BTreeMap<String, BTreeSet<String>>,
    /// Variables declared directly on each group.
    pub group_vars: BTreeMap<String, BTreeMap<String, Value>>,
    /// Variables declared directly on each host (inline or `host_vars`).
    pub host_vars: BTreeMap<String, BTreeMap<String, Value>>,
    /// All known hosts in the inventory.
    pub hosts: BTreeSet<String>,
}

/// Resolved view of an inventory (all hosts per group including children, plus merged host vars).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ResolvedInventory {
    pub groups: BTreeMap<String, Vec<String>>,
    pub host_vars: BTreeMap<String, BTreeMap<String, Value>>,
}

impl Inventory {
    /// Ensure implicit `all` and `ungrouped` groups exist and validate there are no group cycles.
    pub fn reconcile(&mut self) -> Result<(), AnsibleError> {
        self.group_hosts.entry("all".to_string()).or_default();
        self.group_children.entry("all".to_string()).or_default();
        self.group_hosts.entry("ungrouped".to_string()).or_default();
        self.group_children
            .entry("ungrouped".to_string())
            .or_default();

        // Register all referenced child groups as known groups.
        let referenced_children: Vec<String> = self
            .group_children
            .values()
            .flat_map(|s| s.iter().cloned())
            .collect();
        for child in referenced_children {
            self.group_hosts.entry(child.clone()).or_default();
            self.group_children.entry(child).or_default();
        }
        let var_groups: Vec<String> = self.group_vars.keys().cloned().collect();
        for g in var_groups {
            self.group_hosts.entry(g.clone()).or_default();
            self.group_children.entry(g).or_default();
        }

        // Detect cycles in group hierarchy before computing depths or memberships.
        self.detect_cycles()?;

        // Collect all hosts belonging to any named group other than `all` and `ungrouped`.
        let mut grouped_hosts: BTreeSet<String> = BTreeSet::new();
        for (group, members) in &self.group_hosts {
            if group != "all" && group != "ungrouped" {
                for h in members {
                    grouped_hosts.insert(h.clone());
                }
            }
        }

        // Hosts not in any named group belong to `ungrouped`; hosts that ARE in a named group
        // are removed from `ungrouped` (matching Ansible's reconcile_inventory).
        let ungrouped_entry = self.group_hosts.entry("ungrouped".to_string()).or_default();
        for h in &self.hosts {
            if grouped_hosts.contains(h) {
                ungrouped_entry.remove(h);
            } else {
                ungrouped_entry.insert(h.clone());
            }
        }

        // Collect groups that are already children of some non-`all` group.
        let mut has_non_all_parent: BTreeSet<String> = BTreeSet::new();
        for (parent, children) in &self.group_children {
            if parent != "all" {
                for child in children {
                    has_non_all_parent.insert(child.clone());
                }
            }
        }

        // Attach `ungrouped` and all top-level groups as direct children of `all`.
        let all_group_names: Vec<String> = self.group_hosts.keys().cloned().collect();
        let all_children = self.group_children.entry("all".to_string()).or_default();
        all_children.insert("ungrouped".to_string());
        for g in all_group_names {
            if g != "all" && g != "ungrouped" && !has_non_all_parent.contains(&g) {
                all_children.insert(g);
            }
        }

        // Ensure every host has an entry in `host_vars`.
        for h in &self.hosts {
            self.host_vars.entry(h.clone()).or_default();
        }

        Ok(())
    }

    fn detect_cycles(&self) -> Result<(), AnsibleError> {
        // 0 = unvisited, 1 = visiting, 2 = visited
        let mut state: BTreeMap<&str, u8> = BTreeMap::new();
        for group in self.group_children.keys() {
            if state.get(group.as_str()).copied().unwrap_or(0) == 0 {
                self.dfs_cycle(group.as_str(), &mut state)?;
            }
        }
        Ok(())
    }

    fn dfs_cycle<'a>(
        &'a self,
        node: &'a str,
        state: &mut BTreeMap<&'a str, u8>,
    ) -> Result<(), AnsibleError> {
        state.insert(node, 1);
        if let Some(children) = self.group_children.get(node) {
            for child in children {
                match state.get(child.as_str()).copied().unwrap_or(0) {
                    1 => {
                        return Err(AnsibleError::Inventory(format!(
                            "cyclic group hierarchy detected involving '{node}' -> '{child}'"
                        )));
                    }
                    0 => self.dfs_cycle(child.as_str(), state)?,
                    _ => {}
                }
            }
        }
        state.insert(node, 2);
        Ok(())
    }

    /// Return all hosts belonging to `group` (including transitively via child groups).
    pub fn hosts_in_group(&self, group: &str) -> BTreeSet<String> {
        if group == "all" {
            return self.hosts.clone();
        }
        let mut out = BTreeSet::new();
        let mut stack = vec![group];
        let mut visited = BTreeSet::new();
        while let Some(g) = stack.pop() {
            if !visited.insert(g) {
                continue;
            }
            if let Some(direct) = self.group_hosts.get(g) {
                for h in direct {
                    out.insert(h.clone());
                }
            }
            if let Some(children) = self.group_children.get(g) {
                for c in children {
                    stack.push(c.as_str());
                }
            }
        }
        out
    }

    /// Compute the maximum depth of every group from `all` (depth 0).
    pub fn group_depths(&self) -> BTreeMap<String, usize> {
        let mut depths: BTreeMap<String, usize> = BTreeMap::new();
        depths.insert("all".to_string(), 0);

        // Relax edges up to |V| times (DAG guaranteed by reconcile).
        let n = self.group_children.len().max(1);
        for _ in 0..n {
            let mut changed = false;
            for (parent, children) in &self.group_children {
                if let Some(&p_depth) = depths.get(parent) {
                    for child in children {
                        let next_depth = p_depth + 1;
                        let cur = depths.get(child).copied().unwrap_or(0);
                        if !depths.contains_key(child) || next_depth > cur {
                            depths.insert(child.clone(), next_depth);
                            changed = true;
                        }
                    }
                }
            }
            if !changed {
                break;
            }
        }

        // Any group not reachable from `all` gets depth 1.
        for g in self.group_hosts.keys() {
            depths.entry(g.clone()).or_insert(1);
        }
        depths
    }

    /// Return all groups containing `host` (transitively), ordered by `(depth ASC, name ASC)`.
    pub fn groups_for_host(&self, host: &str) -> Vec<String> {
        let depths = self.group_depths();
        let mut matched: BTreeSet<&str> = BTreeSet::new();

        // 1. Find all direct groups containing `host` in O(G log N) with zero host cloning.
        if self.hosts.contains(host) {
            matched.insert("all");
        }
        for (group, members) in &self.group_hosts {
            if members.contains(host) {
                matched.insert(group.as_str());
            }
        }

        // 2. Walk ancestor groups upward via reverse child->parent edges.
        let mut parents: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for (parent, children) in &self.group_children {
            for child in children {
                parents
                    .entry(child.as_str())
                    .or_default()
                    .push(parent.as_str());
            }
        }
        let mut stack: Vec<&str> = matched.iter().copied().collect();
        while let Some(g) = stack.pop() {
            if let Some(plist) = parents.get(g) {
                for &p in plist {
                    if matched.insert(p) {
                        stack.push(p);
                    }
                }
            }
        }

        let mut matching: Vec<(usize, String)> = matched
            .into_iter()
            .map(|g| {
                let d = depths.get(g).copied().unwrap_or(1);
                (d, g.to_string())
            })
            .collect();
        matching.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        matching.into_iter().map(|(_, g)| g).collect()
    }

    /// Resolve inventory variables for a single host with accurate Ansible precedence:
    /// `all` group vars -> parent group vars (by depth, then name) -> child group vars -> host vars.
    pub fn inventory_vars_for_host(&self, host: &str) -> BTreeMap<String, Value> {
        let mut merged = BTreeMap::new();
        for group in self.groups_for_host(host) {
            if let Some(gvars) = self.group_vars.get(&group) {
                for (k, v) in gvars {
                    merged.insert(k.clone(), v.clone());
                }
            }
        }
        if let Some(hvars) = self.host_vars.get(host) {
            for (k, v) in hvars {
                merged.insert(k.clone(), v.clone());
            }
        }
        merged
    }

    /// Resolve full runtime variable context for a host with complete Ansible precedence:
    /// 1. Role defaults (`roles/<r>/defaults/main.yml`) — lowest
    /// 2. Inventory group vars (`all` -> parent -> child)
    /// 3. Inventory host vars
    /// 4. Play vars & `vars_files`
    /// 5. Role vars (`roles/<r>/vars/main.yml`)
    /// 6. Task/Block/Include vars
    /// 7. Host facts (`set_fact` / `register` / `include_vars`)
    /// 8. Extra vars (`-e`) — highest
    ///
    /// Plus magic variables (`inventory_hostname`, `inventory_hostname_short`, `group_names`, `groups`).
    #[allow(clippy::too_many_arguments)]
    pub fn resolve_vars_with_roles(
        &self,
        host: &str,
        role_defaults: &BTreeMap<String, Value>,
        play_vars: &BTreeMap<String, Value>,
        role_vars: &BTreeMap<String, Value>,
        host_facts: &BTreeMap<String, Value>,
        task_vars: &BTreeMap<String, Value>,
        extra_vars: &BTreeMap<String, Value>,
    ) -> BTreeMap<String, Value> {
        let mut vars = role_defaults.clone();

        for (k, v) in self.inventory_vars_for_host(host) {
            vars.insert(k, v);
        }
        for (k, v) in play_vars {
            vars.insert(k.clone(), v.clone());
        }
        for (k, v) in role_vars {
            vars.insert(k.clone(), v.clone());
        }
        for (k, v) in task_vars {
            vars.insert(k.clone(), v.clone());
        }
        for (k, v) in host_facts {
            vars.insert(k.clone(), v.clone());
        }
        for (k, v) in extra_vars {
            vars.insert(k.clone(), v.clone());
        }

        // Magic variables (unless explicitly overridden by extra_vars).
        vars.entry("inventory_hostname".to_string())
            .or_insert_with(|| Value::String(host.to_string()));
        let short_name = host.split('.').next().unwrap_or(host);
        vars.entry("inventory_hostname_short".to_string())
            .or_insert_with(|| Value::String(short_name.to_string()));

        let group_names: Vec<Value> = self
            .groups_for_host(host)
            .into_iter()
            .filter(|g| g != "all")
            .collect::<BTreeSet<_>>()
            .into_iter()
            .map(Value::String)
            .collect();
        vars.entry("group_names".to_string())
            .or_insert(Value::Array(group_names));

        let mut groups_map = Map::new();
        for g in self.group_hosts.keys() {
            let members: Vec<Value> = self
                .hosts_in_group(g)
                .into_iter()
                .map(Value::String)
                .collect();
            groups_map.insert(g.clone(), Value::Array(members));
        }
        vars.entry("groups".to_string())
            .or_insert(Value::Object(groups_map));

        vars
    }

    /// Resolve full runtime variable context for a host (backwards-compatible wrapper without role layers).
    pub fn resolve_vars(
        &self,
        host: &str,
        play_vars: &BTreeMap<String, Value>,
        host_facts: &BTreeMap<String, Value>,
        task_vars: &BTreeMap<String, Value>,
        extra_vars: &BTreeMap<String, Value>,
    ) -> BTreeMap<String, Value> {
        let empty = BTreeMap::new();
        self.resolve_vars_with_roles(
            host, &empty, play_vars, &empty, host_facts, task_vars, extra_vars,
        )
    }

    /// Build a `ResolvedInventory` view with transitive group memberships and merged host vars.
    pub fn to_resolved(&self) -> ResolvedInventory {
        let mut groups = BTreeMap::new();
        for g in self.group_hosts.keys() {
            let hosts: Vec<String> = self.hosts_in_group(g).into_iter().collect();
            groups.insert(g.clone(), hosts);
        }
        let mut host_vars = BTreeMap::new();
        for h in &self.hosts {
            host_vars.insert(h.clone(), self.inventory_vars_for_host(h));
        }
        ResolvedInventory { groups, host_vars }
    }

    /// Emit `ansible-inventory --list` compatible JSON output.
    pub fn to_ansible_inventory_json(&self) -> Value {
        let mut root = Map::new();

        // `_meta.hostvars` contains resolved inventory variables for every host that has vars
        // (upstream `ansible-inventory --list` omits hosts with empty hostvars).
        let mut meta_hostvars = Map::new();
        for host in &self.hosts {
            let resolved = self.inventory_vars_for_host(host);
            if resolved.is_empty() {
                continue;
            }
            let mut hv_obj = Map::new();
            for (k, v) in resolved {
                hv_obj.insert(k, v);
            }
            meta_hostvars.insert(host.clone(), Value::Object(hv_obj));
        }
        let mut meta = Map::new();
        meta.insert("hostvars".to_string(), Value::Object(meta_hostvars));
        root.insert("_meta".to_string(), Value::Object(meta));

        // Emit every group with direct `children` and direct `hosts` (omitting empty fields).
        for group in self.group_hosts.keys() {
            let mut gobj = Map::new();
            if let Some(children) = self.group_children.get(group) {
                if !children.is_empty() {
                    gobj.insert(
                        "children".to_string(),
                        Value::Array(children.iter().cloned().map(Value::String).collect()),
                    );
                }
            }
            if let Some(hosts) = self.group_hosts.get(group) {
                if !hosts.is_empty() {
                    gobj.insert(
                        "hosts".to_string(),
                        Value::Array(hosts.iter().cloned().map(Value::String).collect()),
                    );
                }
            }
            if !gobj.is_empty() || group == "all" {
                root.insert(group.clone(), Value::Object(gobj));
            }
        }

        Value::Object(root)
    }

    /// Return resolved inventory vars for `host`, returning an error if `host` is not in the inventory
    /// (matching `ansible-inventory --host <name>`).
    pub fn inventory_vars_for_host_checked(
        &self,
        host: &str,
    ) -> Result<BTreeMap<String, Value>, AnsibleError> {
        if !self.hosts.contains(host) {
            return Err(AnsibleError::Inventory(format!(
                "Could not match supplied host pattern, ignoring: {host}"
            )));
        }
        Ok(self.inventory_vars_for_host(host))
    }

    /// Render an `ansible-inventory --graph` compatible ASCII tree starting at `root_group` (usually `"all"`).
    pub fn to_ansible_inventory_graph(&self, root_group: &str, show_vars: bool) -> String {
        let mut out = String::new();
        self.format_graph_node(root_group, "", true, show_vars, &mut out);
        out
    }

    fn format_graph_node(
        &self,
        group: &str,
        prefix: &str,
        is_root: bool,
        show_vars: bool,
        out: &mut String,
    ) {
        if is_root {
            out.push_str(&format!("@{group}:\n"));
        } else {
            out.push_str(&format!("{prefix}|--@{group}:\n"));
        }
        let child_prefix = if is_root {
            "  ".to_string()
        } else {
            format!("{prefix}|  ")
        };

        if let Some(children) = self.group_children.get(group) {
            // Upstream `ansible-inventory --graph` places `ungrouped` first under `all`.
            let mut ordered: Vec<&String> = Vec::with_capacity(children.len());
            if group == "all" {
                if let Some(ug) = children.get("ungrouped") {
                    ordered.push(ug);
                }
            }
            for c in children {
                if group == "all" && c == "ungrouped" {
                    continue;
                }
                ordered.push(c);
            }
            for child in ordered {
                self.format_graph_node(child, &child_prefix, false, show_vars, out);
            }
        }
        if let Some(hosts) = self.group_hosts.get(group) {
            for host in hosts {
                out.push_str(&format!("{child_prefix}|--{host}\n"));
                if show_vars {
                    let hvars = self.inventory_vars_for_host(host);
                    for (k, v) in hvars {
                        out.push_str(&format!(
                            "{child_prefix}|  |--{{{k} = {}}}\n",
                            value_to_string(&v)
                        ));
                    }
                }
            }
        }
        if show_vars {
            if let Some(gvars) = self.group_vars.get(group) {
                for (k, v) in gvars {
                    out.push_str(&format!(
                        "{child_prefix}|--{{{k} = {}}}\n",
                        value_to_string(v)
                    ));
                }
            }
        }
    }

    /// Match hosts against an Ansible host pattern expression.
    ///
    /// Supports:
    /// - `all`, `*`
    /// - Group names (including transitive children) and hostnames
    /// - Union (`web:db` or `web,db`)
    /// - Intersection (`web:&prod`)
    /// - Exclusion (`web:!canary`)
    /// - Wildcards (`web*`, `app0?.prod`)
    /// - Regex (`~^web[0-9]+`)
    /// - Subscripts (`web[0]`, `web[-1]`, `web[0:2]`)
    pub fn match_hosts(&self, pattern: &str) -> Result<Vec<String>, AnsibleError> {
        let trimmed = pattern.trim();
        if trimmed.is_empty() {
            return Ok(Vec::new());
        }

        let terms = split_pattern_terms(trimmed);
        let mut selected: BTreeSet<String> = BTreeSet::new();

        for term in terms {
            let term = term.trim();
            if term.is_empty() {
                continue;
            }
            if let Some(sub) = term.strip_prefix('&') {
                let matched = self.match_single_term(sub.trim())?;
                selected = selected.intersection(&matched).cloned().collect();
            } else if let Some(sub) = term.strip_prefix('!') {
                let matched = self.match_single_term(sub.trim())?;
                selected = selected.difference(&matched).cloned().collect();
            } else {
                let matched = self.match_single_term(term)?;
                selected.extend(matched);
            }
        }

        Ok(selected.into_iter().collect())
    }

    /// Intersect a play host pattern with an optional `--limit` pattern.
    pub fn match_hosts_with_limit(
        &self,
        pattern: &str,
        limit: Option<&str>,
    ) -> Result<Vec<String>, AnsibleError> {
        let base = self.match_hosts(pattern)?;
        let Some(lim) = limit else {
            return Ok(base);
        };
        let lim_trimmed = lim.trim();
        if lim_trimmed.is_empty() {
            return Ok(base);
        }
        let allowed: BTreeSet<String> = self.match_hosts(lim_trimmed)?.into_iter().collect();
        Ok(base.into_iter().filter(|h| allowed.contains(h)).collect())
    }

    fn match_single_term(&self, term: &str) -> Result<BTreeSet<String>, AnsibleError> {
        if term.is_empty() {
            return Ok(BTreeSet::new());
        }

        // Regex term: `~pattern`
        if let Some(re_str) = term.strip_prefix('~') {
            let re = Regex::new(re_str)
                .map_err(|e| AnsibleError::Pattern(format!("invalid regex '{re_str}': {e}")))?;
            return Ok(self
                .hosts
                .iter()
                .filter(|h| re.is_match(h))
                .cloned()
                .collect());
        }

        // Check for optional trailing subscript `[idx]` or `[start:end]`.
        let (base_term, subscript) = split_subscript(term);

        let mut candidates: BTreeSet<String> = if base_term == "all" || base_term == "*" {
            self.hosts.clone()
        } else if base_term.contains('*') || base_term.contains('?') {
            let glob_re = glob_to_regex(base_term)?;
            let mut matched = BTreeSet::new();
            // Match against both hostnames and group names (matching Ansible).
            for h in &self.hosts {
                if glob_re.is_match(h) {
                    matched.insert(h.clone());
                }
            }
            for g in self.group_hosts.keys() {
                if glob_re.is_match(g) {
                    matched.extend(self.hosts_in_group(g));
                }
            }
            matched
        } else {
            let mut matched = BTreeSet::new();
            if self.group_hosts.contains_key(base_term) {
                matched.extend(self.hosts_in_group(base_term));
            }
            if self.hosts.contains(base_term) {
                matched.insert(base_term.to_string());
            }
            matched
        };

        if let Some(sub) = subscript {
            let ordered: Vec<String> = candidates.into_iter().collect();
            candidates = apply_subscript(&ordered, sub)?;
        }

        Ok(candidates)
    }
}

/// Split pattern into terms on `,` or `:` while respecting `~regex` and `[start:end]` subscripts.
fn split_pattern_terms(pattern: &str) -> Vec<String> {
    let mut terms = Vec::new();
    let mut current = String::new();
    let mut bracket_depth: usize = 0;

    for ch in pattern.chars() {
        match ch {
            '[' => {
                bracket_depth += 1;
                current.push(ch);
            }
            ']' => {
                bracket_depth = bracket_depth.saturating_sub(1);
                current.push(ch);
            }
            ',' | ':' if bracket_depth == 0 => {
                if !current.is_empty() {
                    terms.push(std::mem::take(&mut current));
                }
            }
            _ => current.push(ch),
        }
    }
    if !current.is_empty() {
        terms.push(current);
    }
    terms
}

fn split_subscript(term: &str) -> (&str, Option<&str>) {
    if let Some(open) = term.rfind('[') {
        if term.ends_with(']') && open > 0 {
            let inner = &term[open + 1..term.len() - 1];
            if is_subscript_expr(inner) {
                return (&term[..open], Some(inner));
            }
        }
    }
    (term, None)
}

fn is_subscript_expr(inner: &str) -> bool {
    if inner.is_empty() {
        return false;
    }
    if inner.parse::<isize>().is_ok() {
        return true;
    }
    if let Some((a, b)) = inner.split_once(':') {
        let a_ok = a.is_empty() || a.parse::<isize>().is_ok();
        let b_ok = b.is_empty() || b.parse::<isize>().is_ok();
        return a_ok && b_ok;
    }
    false
}

fn apply_subscript(ordered: &[String], expr: &str) -> Result<BTreeSet<String>, AnsibleError> {
    if ordered.is_empty() {
        return Ok(BTreeSet::new());
    }
    let len = ordered.len() as isize;
    if let Some((start_s, end_s)) = expr.split_once(':') {
        let start = if start_s.is_empty() {
            0
        } else {
            let idx = start_s
                .parse::<isize>()
                .map_err(|e| AnsibleError::Pattern(format!("invalid slice '{expr}': {e}")))?;
            normalize_index(idx, len)
        };
        let end = if end_s.is_empty() {
            ordered.len()
        } else {
            let idx = end_s
                .parse::<isize>()
                .map_err(|e| AnsibleError::Pattern(format!("invalid slice '{expr}': {e}")))?;
            // In Ansible, `group[0:2]` is inclusive of end index (0, 1, 2) if positive,
            // Wait: Ansible slice `web[0:2]` actually returns elements 0, 1, 2 (inclusive) in older docs,
            // or Python slice? In Ansible `Pattern` (`_split_subscript`): `start..=end` when both present!
            // Actually in Ansible `InventoryManager._apply_subscript`: `hosts[start:end + 1]`.
            let norm = normalize_index(idx, len);
            (norm + 1).min(ordered.len())
        };
        if start >= end || start >= ordered.len() {
            return Ok(BTreeSet::new());
        }
        return Ok(ordered[start..end].iter().cloned().collect());
    }

    let idx = expr
        .parse::<isize>()
        .map_err(|e| AnsibleError::Pattern(format!("invalid index '{expr}': {e}")))?;
    let resolved = if idx < 0 { len + idx } else { idx };
    if resolved < 0 || resolved >= len {
        return Ok(BTreeSet::new());
    }
    let mut out = BTreeSet::new();
    if let Some(item) = ordered.get(resolved as usize) {
        out.insert(item.clone());
    }
    Ok(out)
}

fn normalize_index(idx: isize, len: isize) -> usize {
    let v = if idx < 0 { len + idx } else { idx };
    if v < 0 {
        0
    } else if v > len {
        len as usize
    } else {
        v as usize
    }
}

fn glob_to_regex(glob: &str) -> Result<Regex, AnsibleError> {
    let mut re_str = String::from("^");
    for ch in glob.chars() {
        match ch {
            '*' => re_str.push_str(".*"),
            '?' => re_str.push('.'),
            other => re_str.push_str(&regex::escape(&other.to_string())),
        }
    }
    re_str.push('$');
    Regex::new(&re_str)
        .map_err(|e| AnsibleError::Pattern(format!("invalid wildcard pattern '{glob}': {e}")))
}

/// Expand Ansible host range expressions such as:
/// - `web[01:05].example.com` -> `web01.example.com` .. `web05.example.com`
/// - `web[01:10:2].example.com` -> `web01`, `web03`, `web05`, `web07`, `web09`
/// - `db-[a:d].internal` -> `db-a.internal` .. `db-d.internal`
/// - Multiple ranges in one hostname (Cartesian product).
pub fn expand_host_range(spec: &str) -> Result<Vec<String>, AnsibleError> {
    let Some(open) = spec.find('[') else {
        return Ok(vec![spec.to_string()]);
    };
    let Some(rel_close) = spec[open + 1..].find(']') else {
        return Ok(vec![spec.to_string()]);
    };
    let close = open + 1 + rel_close;
    let prefix = &spec[..open];
    let inner = &spec[open + 1..close];
    let suffix = &spec[close + 1..];

    let Some(expanded_segment) = parse_range_segment(inner)? else {
        // Not a valid range (e.g., IPv6 `[::1]`): keep `[inner]` literal and expand suffix.
        let tail = expand_host_range(suffix)?;
        let mut out = Vec::with_capacity(tail.len());
        for t in tail {
            out.push(format!("{prefix}[{inner}]{t}"));
        }
        return Ok(out);
    };

    let tail = expand_host_range(suffix)?;
    let total = expanded_segment.len().saturating_mul(tail.len());
    if total > MAX_RANGE_EXPANSION {
        return Err(AnsibleError::Inventory(format!(
            "host range '{spec}' expands to {total} hosts, exceeding safety limit {MAX_RANGE_EXPANSION}"
        )));
    }

    let mut out = Vec::with_capacity(total);
    for seg in &expanded_segment {
        for t in &tail {
            out.push(format!("{prefix}{seg}{t}"));
        }
    }
    Ok(out)
}

fn parse_range_segment(inner: &str) -> Result<Option<Vec<String>>, AnsibleError> {
    let parts: Vec<&str> = inner.split(':').collect();
    if parts.len() != 2 && parts.len() != 3 {
        return Ok(None);
    }
    let start_s = parts[0];
    let end_s = parts[1];
    if start_s.is_empty() || end_s.is_empty() {
        return Ok(None);
    }

    let stride: usize = if parts.len() == 3 {
        let Ok(st) = parts[2].parse::<usize>() else {
            return Ok(None);
        };
        if st == 0 {
            return Err(AnsibleError::Inventory(format!(
                "host range stride cannot be 0 in '[{inner}]'"
            )));
        }
        st
    } else {
        1
    };

    // Numeric range (e.g., 01:05 or 1:10:2)
    if start_s.chars().all(|c| c.is_ascii_digit()) && end_s.chars().all(|c| c.is_ascii_digit()) {
        let Ok(start_n) = start_s.parse::<u64>() else {
            return Ok(None);
        };
        let Ok(end_n) = end_s.parse::<u64>() else {
            return Ok(None);
        };
        if start_n > end_n {
            return Err(AnsibleError::Inventory(format!(
                "host range start ({start_n}) > end ({end_n}) in '[{inner}]'"
            )));
        }
        let count = ((end_n - start_n) / (stride as u64)) + 1;
        if count > MAX_RANGE_EXPANSION as u64 {
            return Err(AnsibleError::Inventory(format!(
                "host range '[{inner}]' exceeds safety limit {MAX_RANGE_EXPANSION}"
            )));
        }
        let pad_width = if start_s.len() > 1 && start_s.starts_with('0') {
            start_s.len()
        } else {
            0
        };
        let mut out = Vec::with_capacity(count as usize);
        let mut cur = start_n;
        loop {
            if pad_width > 0 {
                out.push(format!("{cur:0width$}", width = pad_width));
            } else {
                out.push(cur.to_string());
            }
            match cur.checked_add(stride as u64) {
                Some(next) if next <= end_n => cur = next,
                _ => break,
            }
        }
        return Ok(Some(out));
    }

    // Alphabetic single-char range (e.g., a:e or A:F:2)
    if start_s.len() == 1 && end_s.len() == 1 {
        let mut sc = start_s.chars();
        let mut ec = end_s.chars();
        if let (Some(a), Some(b)) = (sc.next(), ec.next()) {
            let same_case_alpha = (a.is_ascii_lowercase() && b.is_ascii_lowercase())
                || (a.is_ascii_uppercase() && b.is_ascii_uppercase());
            if same_case_alpha {
                if a > b {
                    return Err(AnsibleError::Inventory(format!(
                        "alphabetic host range start ('{a}') > end ('{b}') in '[{inner}]'"
                    )));
                }
                let mut out = Vec::new();
                let mut cur = a as u8;
                let end_b = b as u8;
                while cur <= end_b {
                    out.push((cur as char).to_string());
                    match cur.checked_add(stride as u8) {
                        Some(next) if next <= end_b => cur = next,
                        _ => break,
                    }
                }
                return Ok(Some(out));
            }
        }
    }

    Ok(None)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum IniSectionKind {
    Hosts,
    Vars,
    Children,
}

/// Parse an Ansible INI inventory string into a full `Inventory`.
pub fn parse_ini_inventory_full(ini: &str) -> Result<Inventory, AnsibleError> {
    let mut inv = Inventory::default();
    let mut section = String::from("ungrouped");
    let mut section_kind = IniSectionKind::Hosts;

    for (line_idx, raw) in ini.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }

        if line.starts_with('[') && line.ends_with(']') {
            let inner = line[1..line.len() - 1].trim();
            if inner.is_empty() {
                return Err(AnsibleError::Inventory(format!(
                    "empty section header at line {}",
                    line_idx + 1
                )));
            }
            if let Some(g) = inner.strip_suffix(":vars") {
                section = g.trim().to_string();
                section_kind = IniSectionKind::Vars;
                inv.group_hosts.entry(section.clone()).or_default();
                inv.group_children.entry(section.clone()).or_default();
            } else if let Some(g) = inner.strip_suffix(":children") {
                section = g.trim().to_string();
                section_kind = IniSectionKind::Children;
                inv.group_hosts.entry(section.clone()).or_default();
                inv.group_children.entry(section.clone()).or_default();
            } else {
                section = inner.to_string();
                section_kind = IniSectionKind::Hosts;
                inv.group_hosts.entry(section.clone()).or_default();
                inv.group_children.entry(section.clone()).or_default();
            }
            continue;
        }

        match section_kind {
            IniSectionKind::Vars => {
                let cleaned = strip_inline_comment(line);
                if cleaned.is_empty() {
                    continue;
                }
                if let Some((k, v)) = cleaned.split_once('=') {
                    let key = k.trim();
                    if !key.is_empty() {
                        inv.group_vars
                            .entry(section.clone())
                            .or_default()
                            .insert(key.to_string(), parse_ini_value(v));
                    }
                }
            }
            IniSectionKind::Children => {
                let cleaned = strip_inline_comment(line).trim();
                if cleaned.is_empty() {
                    continue;
                }
                for child in cleaned.split_whitespace() {
                    inv.group_children
                        .entry(section.clone())
                        .or_default()
                        .insert(child.to_string());
                    inv.group_hosts.entry(child.to_string()).or_default();
                    inv.group_children.entry(child.to_string()).or_default();
                }
            }
            IniSectionKind::Hosts => {
                let tokens = split_tokens(line);
                let Some(host_spec) = tokens.first() else {
                    continue;
                };
                let expanded_hosts = expand_host_range(host_spec)?;
                let mut inline_vars: Vec<(String, Value)> = Vec::new();
                for kv in tokens.iter().skip(1) {
                    if let Some((k, v)) = kv.split_once('=') {
                        let key = k.trim();
                        if !key.is_empty() {
                            inline_vars.push((key.to_string(), parse_ini_value(v)));
                        }
                    }
                }
                for host in expanded_hosts {
                    inv.hosts.insert(host.clone());
                    inv.group_hosts
                        .entry(section.clone())
                        .or_default()
                        .insert(host.clone());
                    let entry = inv.host_vars.entry(host).or_default();
                    for (k, v) in &inline_vars {
                        entry.insert(k.clone(), v.clone());
                    }
                }
            }
        }
    }

    inv.reconcile()?;
    Ok(inv)
}

/// Parse an Ansible INI inventory string into a `ResolvedInventory`.
pub fn parse_ini_inventory(ini: &str) -> Result<ResolvedInventory, AnsibleError> {
    let inv = parse_ini_inventory_full(ini)?;
    Ok(inv.to_resolved())
}

/// Parse an Ansible YAML inventory string into a full `Inventory`.
pub fn parse_yaml_inventory(yaml_str: &str) -> Result<Inventory, AnsibleError> {
    parse_yaml_inventory_with_keyring(yaml_str, None)
}

/// Parse an Ansible YAML inventory string into a full `Inventory`, optionally decrypting
/// full-file or inline `!vault` secrets using `vault_password`.
pub fn parse_yaml_inventory_with_vault(
    yaml_str: &str,
    vault_password: Option<&str>,
) -> Result<Inventory, AnsibleError> {
    let kr = VaultKeyring::from_optional_password(vault_password);
    parse_yaml_inventory_with_keyring(yaml_str, if kr.is_empty() { None } else { Some(&kr) })
}

/// Parse an Ansible YAML inventory string into a full `Inventory` with a multi-ID `VaultKeyring`.
pub fn parse_yaml_inventory_with_keyring(
    yaml_str: &str,
    keyring: Option<&VaultKeyring>,
) -> Result<Inventory, AnsibleError> {
    let decrypted_owned;
    let source = if vault::is_vault_encrypted(yaml_str) {
        let Some(kr) = keyring.filter(|k| !k.is_empty()) else {
            return Err(AnsibleError::Vault(
                "inventory file is vault-encrypted but no vault password was provided".to_string(),
            ));
        };
        decrypted_owned = kr.decrypt_string(yaml_str)?;
        decrypted_owned.as_str()
    } else {
        yaml_str
    };
    let raw: serde_yaml::Value = serde_yaml::from_str(source)?;
    let mut inv = Inventory::default();

    let serde_yaml::Value::Mapping(root) = raw else {
        if raw.is_null() {
            inv.reconcile()?;
            return Ok(inv);
        }
        return Err(AnsibleError::Inventory(
            "YAML inventory root must be a mapping".to_string(),
        ));
    };

    for (k, v) in root {
        let group_name = match k {
            serde_yaml::Value::String(s) => s,
            other => serde_yaml::to_string(&other)?.trim().to_string(),
        };
        parse_yaml_group(&mut inv, &group_name, v, keyring)?;
    }

    inv.reconcile()?;
    Ok(inv)
}

fn parse_yaml_group(
    inv: &mut Inventory,
    group_name: &str,
    node: serde_yaml::Value,
    keyring: Option<&VaultKeyring>,
) -> Result<(), AnsibleError> {
    inv.group_hosts.entry(group_name.to_string()).or_default();
    inv.group_children
        .entry(group_name.to_string())
        .or_default();

    if node.is_null() {
        return Ok(());
    }

    let serde_yaml::Value::Mapping(map) = node else {
        return Err(AnsibleError::Inventory(format!(
            "YAML group '{group_name}' must be a mapping or null"
        )));
    };

    for (k, v) in map {
        let key = match k {
            serde_yaml::Value::String(s) => s,
            other => serde_yaml::to_string(&other)?.trim().to_string(),
        };
        match key.as_str() {
            "hosts" => {
                if v.is_null() {
                    continue;
                }
                let serde_yaml::Value::Mapping(hosts_map) = v else {
                    return Err(AnsibleError::Inventory(format!(
                        "'hosts' under group '{group_name}' must be a mapping"
                    )));
                };
                for (hk, hv) in hosts_map {
                    let host_spec = match hk {
                        serde_yaml::Value::String(s) => s,
                        other => serde_yaml::to_string(&other)?.trim().to_string(),
                    };
                    let expanded = expand_host_range(&host_spec)?;
                    let hvars = parse_yaml_vars_map(hv, keyring)?;
                    for host in expanded {
                        inv.hosts.insert(host.clone());
                        inv.group_hosts
                            .entry(group_name.to_string())
                            .or_default()
                            .insert(host.clone());
                        let entry = inv.host_vars.entry(host).or_default();
                        for (vk, vv) in &hvars {
                            entry.insert(vk.clone(), vv.clone());
                        }
                    }
                }
            }
            "vars" => {
                let gvars = parse_yaml_vars_map(v, keyring)?;
                let entry = inv.group_vars.entry(group_name.to_string()).or_default();
                for (vk, vv) in gvars {
                    entry.insert(vk, vv);
                }
            }
            "children" => {
                if v.is_null() {
                    continue;
                }
                let serde_yaml::Value::Mapping(children_map) = v else {
                    return Err(AnsibleError::Inventory(format!(
                        "'children' under group '{group_name}' must be a mapping"
                    )));
                };
                for (ck, cv) in children_map {
                    let child_name = match ck {
                        serde_yaml::Value::String(s) => s,
                        other => serde_yaml::to_string(&other)?.trim().to_string(),
                    };
                    inv.group_children
                        .entry(group_name.to_string())
                        .or_default()
                        .insert(child_name.clone());
                    parse_yaml_group(inv, &child_name, cv, keyring)?;
                }
            }
            other => {
                return Err(AnsibleError::Inventory(format!(
                    "unexpected key '{other}' in YAML inventory group '{group_name}'"
                )));
            }
        }
    }

    Ok(())
}

fn parse_yaml_vars_map(
    v: serde_yaml::Value,
    keyring: Option<&VaultKeyring>,
) -> Result<BTreeMap<String, Value>, AnsibleError> {
    if v.is_null() {
        return Ok(BTreeMap::new());
    }
    let json = yaml_to_json_with_keyring(v, keyring)?;
    let Value::Object(map) = json else {
        return Err(AnsibleError::Inventory(
            "vars section must be a mapping".to_string(),
        ));
    };
    Ok(map.into_iter().collect())
}

/// Parse an Ansible dynamic inventory JSON payload (as emitted by executable `--list` scripts).
///
/// Supports:
/// - `_meta.hostvars`: per-host variable maps
/// - Group entries as JSON arrays of hostnames (`["h1", "h2"]`)
/// - Group entries as JSON objects (`{"hosts": [...], "vars": {...}, "children": [...]}`)
/// - Optional fallback to `<script_path> --host <hostname>` when `_meta` is omitted.
pub fn parse_dynamic_inventory_json(
    json_str: &str,
    script_path: Option<&Path>,
) -> Result<Inventory, AnsibleError> {
    let raw: Value = serde_json::from_str(json_str)
        .map_err(|e| AnsibleError::Inventory(format!("invalid dynamic inventory JSON: {e}")))?;
    let Value::Object(root) = raw else {
        return Err(AnsibleError::Inventory(
            "dynamic inventory JSON root must be an object".to_string(),
        ));
    };

    let mut inv = Inventory::default();
    let has_meta = root.contains_key("_meta");

    for (key, val) in &root {
        if key == "_meta" {
            if let Some(Value::Object(hostvars)) = val.get("hostvars") {
                for (host, hv) in hostvars {
                    inv.hosts.insert(host.clone());
                    if let Value::Object(hmap) = hv {
                        let entry = inv.host_vars.entry(host.clone()).or_default();
                        for (vk, vv) in hmap {
                            entry.insert(vk.clone(), vv.clone());
                        }
                    }
                }
            }
            continue;
        }

        inv.group_hosts.entry(key.clone()).or_default();
        inv.group_children.entry(key.clone()).or_default();

        match val {
            Value::Array(hosts_arr) => {
                for hval in hosts_arr {
                    if let Some(h) = hval.as_str() {
                        inv.hosts.insert(h.to_string());
                        inv.group_hosts
                            .entry(key.clone())
                            .or_default()
                            .insert(h.to_string());
                    }
                }
            }
            Value::Object(gmap) => {
                if let Some(Value::Array(hosts_arr)) = gmap.get("hosts") {
                    for hval in hosts_arr {
                        if let Some(h) = hval.as_str() {
                            inv.hosts.insert(h.to_string());
                            inv.group_hosts
                                .entry(key.clone())
                                .or_default()
                                .insert(h.to_string());
                        }
                    }
                }
                if let Some(Value::Object(vars_obj)) = gmap.get("vars") {
                    let entry = inv.group_vars.entry(key.clone()).or_default();
                    for (vk, vv) in vars_obj {
                        entry.insert(vk.clone(), vv.clone());
                    }
                }
                if let Some(Value::Array(children_arr)) = gmap.get("children") {
                    for cval in children_arr {
                        if let Some(c) = cval.as_str() {
                            inv.group_children
                                .entry(key.clone())
                                .or_default()
                                .insert(c.to_string());
                            inv.group_hosts.entry(c.to_string()).or_default();
                            inv.group_children.entry(c.to_string()).or_default();
                        }
                    }
                }
            }
            Value::Null => {}
            _ => {
                return Err(AnsibleError::Inventory(format!(
                    "dynamic inventory group '{key}' must be an array or object"
                )));
            }
        }
    }

    // Legacy script fallback: when `_meta` is missing, invoke `<script> --host <h>` per host.
    if !has_meta {
        if let Some(script) = script_path {
            let all_hosts: Vec<String> = inv.hosts.iter().cloned().collect();
            for host in all_hosts {
                let out = Command::new(script)
                    .args(["--host", &host])
                    .output()
                    .map_err(|e| {
                        AnsibleError::Inventory(format!(
                            "failed to execute dynamic inventory script '{}' --host '{}': {e}",
                            script.display(),
                            host
                        ))
                    })?;
                if !out.status.success() {
                    return Err(AnsibleError::Inventory(format!(
                        "dynamic inventory script '{}' --host '{}' failed (rc={:?}): {}",
                        script.display(),
                        host,
                        out.status.code(),
                        String::from_utf8_lossy(&out.stderr).trim()
                    )));
                }
                let txt = String::from_utf8(out.stdout).map_err(|e| {
                    AnsibleError::Inventory(format!(
                        "dynamic inventory script '{}' produced non-UTF-8 output: {e}",
                        script.display()
                    ))
                })?;
                let trimmed = txt.trim();
                if !trimmed.is_empty() {
                    let parsed: Value = serde_json::from_str(trimmed).map_err(|e| {
                        AnsibleError::Inventory(format!(
                            "invalid JSON from dynamic inventory --host '{host}': {e}"
                        ))
                    })?;
                    if let Value::Object(map) = parsed {
                        let entry = inv.host_vars.entry(host).or_default();
                        for (vk, vv) in map {
                            entry.insert(vk, vv);
                        }
                    }
                }
            }
        }
    }

    inv.reconcile()?;
    Ok(inv)
}

fn is_executable_inventory_script(path: &Path) -> bool {
    #[cfg(unix)]
    {
        let Ok(meta) = fs::metadata(path) else {
            return false;
        };
        if !meta.is_file() || (meta.permissions().mode() & 0o111 == 0) {
            return false;
        }
        // Static data files shouldn't be accidentally executed if someone ran `chmod +x` on them
        // unless they explicitly start with a `#!` shebang or ELF header.
        if let Ok(bytes) = fs::read(path) {
            if bytes.starts_with(b"#!") || bytes.starts_with(b"\x7fELF") {
                return true;
            }
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase);
        !matches!(
            ext.as_deref(),
            Some("ini" | "yml" | "yaml" | "json" | "txt")
        )
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        false
    }
}

fn execute_dynamic_inventory_script(path: &Path) -> Result<Inventory, AnsibleError> {
    let exec_path = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let out = Command::new(&exec_path)
        .arg("--list")
        .output()
        .map_err(|e| {
            AnsibleError::Inventory(format!(
                "failed to execute dynamic inventory script '{}': {e}",
                path.display()
            ))
        })?;
    if !out.status.success() {
        return Err(AnsibleError::Inventory(format!(
            "dynamic inventory script '{}' --list failed (rc={:?}): {}",
            path.display(),
            out.status.code(),
            String::from_utf8_lossy(&out.stderr).trim()
        )));
    }
    let stdout = String::from_utf8(out.stdout).map_err(|e| {
        AnsibleError::Inventory(format!(
            "dynamic inventory script '{}' produced non-UTF-8 output: {e}",
            path.display()
        ))
    })?;
    parse_dynamic_inventory_json(&stdout, Some(&exec_path))
}

/// Auto-detect INI vs YAML inventory format and parse into a full `Inventory`.
pub fn parse_inventory(input: &str) -> Result<Inventory, AnsibleError> {
    parse_inventory_with_keyring(input, None)
}

/// Auto-detect INI vs YAML inventory format and parse with optional vault decryption.
pub fn parse_inventory_with_vault(
    input: &str,
    vault_password: Option<&str>,
) -> Result<Inventory, AnsibleError> {
    let kr = VaultKeyring::from_optional_password(vault_password);
    parse_inventory_with_keyring(input, if kr.is_empty() { None } else { Some(&kr) })
}

/// Auto-detect INI vs YAML vs dynamic-JSON inventory format and parse with a multi-ID `VaultKeyring`.
pub fn parse_inventory_with_keyring(
    input: &str,
    keyring: Option<&VaultKeyring>,
) -> Result<Inventory, AnsibleError> {
    let decrypted_owned;
    let source = if vault::is_vault_encrypted(input) {
        let Some(kr) = keyring.filter(|k| !k.is_empty()) else {
            return Err(AnsibleError::Vault(
                "inventory is vault-encrypted but no vault password was provided".to_string(),
            ));
        };
        decrypted_owned = kr.decrypt_string(input)?;
        decrypted_owned.as_str()
    } else {
        input
    };
    let trimmed = source.trim_start();
    if trimmed.starts_with('{') {
        if let Ok(Value::Object(ref obj)) = serde_json::from_str::<Value>(trimmed) {
            if obj.contains_key("_meta") {
                return parse_dynamic_inventory_json(trimmed, None);
            }
        }
    }
    if looks_like_yaml_inventory(source) {
        parse_yaml_inventory_with_keyring(source, keyring)
    } else {
        parse_ini_inventory_full(source)
    }
}

fn looks_like_yaml_inventory(input: &str) -> bool {
    for raw in input.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if line == "---" {
            return true;
        }
        if line.starts_with('[') && line.ends_with(']') {
            return false;
        }
        // A top-level YAML key like `all:` or `web:`
        if line.ends_with(':') && !line.contains('=') {
            return true;
        }
        return false;
    }
    false
}

/// Load an inventory file from disk (auto-detecting dynamic script, YAML, JSON, or INI),
/// and merge adjacent `group_vars/` and `host_vars/` files if present.
pub fn parse_inventory_file(path: &Path) -> Result<Inventory, AnsibleError> {
    parse_inventory_file_with_keyring(path, None)
}

/// Load an inventory file from disk with optional vault password for encrypted files & `!vault` values.
pub fn parse_inventory_file_with_vault(
    path: &Path,
    vault_password: Option<&str>,
) -> Result<Inventory, AnsibleError> {
    let kr = VaultKeyring::from_optional_password(vault_password);
    parse_inventory_file_with_keyring(path, if kr.is_empty() { None } else { Some(&kr) })
}

/// Load an inventory file from disk (or execute a dynamic inventory script) with a multi-ID `VaultKeyring`.
pub fn parse_inventory_file_with_keyring(
    path: &Path,
    keyring: Option<&VaultKeyring>,
) -> Result<Inventory, AnsibleError> {
    let mut inv = if is_executable_inventory_script(path) {
        execute_dynamic_inventory_script(path)?
    } else {
        let content = fs::read_to_string(path)
            .map_err(|e| AnsibleError::io(path.display().to_string(), e))?;

        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase);
        match ext.as_deref() {
            Some("yml" | "yaml") => parse_yaml_inventory_with_keyring(&content, keyring)?,
            Some("json") => {
                if let Ok(Value::Object(ref obj)) = serde_json::from_str::<Value>(content.trim()) {
                    if obj.contains_key("_meta") {
                        parse_dynamic_inventory_json(&content, None)?
                    } else {
                        parse_yaml_inventory_with_keyring(&content, keyring)?
                    }
                } else {
                    parse_yaml_inventory_with_keyring(&content, keyring)?
                }
            }
            _ => parse_inventory_with_keyring(&content, keyring)?,
        }
    };

    if let Some(parent) = path.parent() {
        load_vars_dir(&parent.join("group_vars"), &mut inv.group_vars, keyring)?;
        load_vars_dir(&parent.join("host_vars"), &mut inv.host_vars, keyring)?;
        inv.reconcile()?;
    }

    Ok(inv)
}

fn load_vars_dir(
    dir: &Path,
    target: &mut BTreeMap<String, BTreeMap<String, Value>>,
    keyring: Option<&VaultKeyring>,
) -> Result<(), AnsibleError> {
    if !dir.is_dir() {
        return Ok(());
    }
    let mut entries: Vec<_> = fs::read_dir(dir)
        .map_err(|e| AnsibleError::io(dir.display().to_string(), e))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| AnsibleError::io(dir.display().to_string(), e))?;
    entries.sort_by_key(|e| e.file_name());

    for entry in entries {
        let p = entry.path();
        if p.is_dir() {
            // Support Ansible directory-style `group_vars/<group>/*.yml` & `host_vars/<host>/*.yml`.
            let Some(entity_name) = p.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            if entity_name.starts_with('.') {
                continue;
            }
            let mut sub_entries: Vec<_> = fs::read_dir(&p)
                .map_err(|e| AnsibleError::io(p.display().to_string(), e))?
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| AnsibleError::io(p.display().to_string(), e))?;
            sub_entries.sort_by_key(|e| e.file_name());
            for sub in sub_entries {
                let sp = sub.path();
                if sp.is_file() {
                    load_single_vars_file(&sp, entity_name, target, keyring)?;
                }
            }
            continue;
        }
        if !p.is_file() {
            continue;
        }
        let Some(stem) = p.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if stem.starts_with('.') {
            continue;
        }
        load_single_vars_file(&p, stem, target, keyring)?;
    }
    Ok(())
}

fn load_single_vars_file(
    p: &Path,
    entity_name: &str,
    target: &mut BTreeMap<String, BTreeMap<String, Value>>,
    keyring: Option<&VaultKeyring>,
) -> Result<(), AnsibleError> {
    let raw = fs::read_to_string(p).map_err(|e| AnsibleError::io(p.display().to_string(), e))?;
    let decrypted_owned;
    let yaml_src = if vault::is_vault_encrypted(&raw) {
        let Some(kr) = keyring.filter(|k| !k.is_empty()) else {
            return Err(AnsibleError::Vault(format!(
                "vars file '{}' is vault-encrypted but no vault password was provided",
                p.display()
            )));
        };
        decrypted_owned = kr.decrypt_string(&raw)?;
        decrypted_owned.as_str()
    } else {
        raw.as_str()
    };
    let yv: serde_yaml::Value = serde_yaml::from_str(yaml_src)?;
    let vars = parse_yaml_vars_map(yv, keyring)?;
    let dst = target.entry(entity_name.to_string()).or_default();
    for (k, v) in vars {
        dst.insert(k, v);
    }
    Ok(())
}
