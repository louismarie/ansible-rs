#![forbid(unsafe_code)]

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum AnsibleError {
    #[error("inventory parse error: {0}")]
    Inventory(String),
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ResolvedInventory {
    pub groups: BTreeMap<String, Vec<String>>,
    pub host_vars: BTreeMap<String, BTreeMap<String, String>>,
}

pub fn parse_ini_inventory(ini: &str) -> Result<ResolvedInventory, AnsibleError> {
    let mut groups: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut group_vars: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    let mut host_vars: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    let mut section = String::from("ungrouped");
    let mut is_vars_section = false;

    for raw in ini.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            let inner = &line[1..line.len() - 1];
            if let Some(g) = inner.strip_suffix(":vars") {
                section = g.to_string();
                is_vars_section = true;
            } else {
                section = inner.to_string();
                is_vars_section = false;
                groups.entry(section.clone()).or_default();
            }
            continue;
        }
        if is_vars_section {
            if let Some((k, v)) = line.split_once('=') {
                group_vars
                    .entry(section.clone())
                    .or_default()
                    .insert(k.trim().to_string(), v.trim().to_string());
            }
        } else {
            let mut parts = line.split_whitespace();
            if let Some(host) = parts.next() {
                groups
                    .entry(section.clone())
                    .or_default()
                    .push(host.to_string());
                let entry = host_vars.entry(host.to_string()).or_default();
                for kv in parts {
                    if let Some((k, v)) = kv.split_once('=') {
                        entry.insert(k.to_string(), v.to_string());
                    }
                }
            }
        }
    }

    // Merge group_vars with host_vars taking precedence
    for (group, hosts) in &groups {
        if let Some(gvars) = group_vars.get(group) {
            for host in hosts {
                let entry = host_vars.entry(host.clone()).or_default();
                for (k, v) in gvars {
                    entry.entry(k.clone()).or_insert_with(|| v.clone());
                }
            }
        }
    }

    Ok(ResolvedInventory { groups, host_vars })
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn host_vars_override_group_vars() {
        let inv =
            parse_ini_inventory("[web]\nw1 port=8080\nw2\n[web:vars]\nport=80\n").expect("ok");
        assert_eq!(inv.host_vars["w1"]["port"], "8080");
        assert_eq!(inv.host_vars["w2"]["port"], "80");
    }

    proptest! {
        #[test]
        fn never_panics_on_random_ini(s in ".*") {
            let _ = parse_ini_inventory(&s);
        }
    }
}
