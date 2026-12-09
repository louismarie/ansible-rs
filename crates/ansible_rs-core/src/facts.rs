use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::fs;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

/// Gather local system facts matching Ansible's `setup` / `gather_facts` schema.
///
/// Populates:
/// - `os_family`, `distribution`, `distribution_version`, `distribution_release`
/// - `architecture`, `system`
/// - `hostname`, `fqdn`, `nodename`
/// - `processor_vcpus`
/// - `env`
/// - `date_time` (`year`, `month`, `day`, `hour`, `minute`, `second`, `epoch`, `date`, `time`, `iso8601`)
pub fn gather_local_facts(inventory_host: &str) -> BTreeMap<String, Value> {
    let mut facts = BTreeMap::new();

    let system = match std::env::consts::OS {
        "linux" => "Linux",
        "macos" => "Darwin",
        "windows" => "Windows",
        "freebsd" => "FreeBSD",
        other => other,
    }
    .to_string();

    let architecture = match std::env::consts::ARCH {
        "x86_64" => "x86_64",
        "aarch64" => "aarch64",
        "x86" => "i386",
        other => other,
    }
    .to_string();

    let (distribution, dist_version, dist_release, os_family) = detect_distro(&system);

    let sys_hostname = detect_hostname().unwrap_or_else(|| inventory_host.to_string());
    let short_hostname = sys_hostname
        .split('.')
        .next()
        .unwrap_or(&sys_hostname)
        .to_string();

    let vcpus = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1);

    let mut env_map = Map::new();
    let sorted_env: BTreeMap<String, String> = std::env::vars().collect();
    for (k, v) in sorted_env {
        env_map.insert(k, Value::String(v));
    }

    let date_time = build_date_time();

    facts.insert("system".to_string(), Value::String(system));
    facts.insert("architecture".to_string(), Value::String(architecture));
    facts.insert("os_family".to_string(), Value::String(os_family));
    facts.insert("distribution".to_string(), Value::String(distribution));
    facts.insert(
        "distribution_version".to_string(),
        Value::String(dist_version),
    );
    facts.insert(
        "distribution_release".to_string(),
        Value::String(dist_release),
    );
    facts.insert("hostname".to_string(), Value::String(short_hostname));
    facts.insert("fqdn".to_string(), Value::String(sys_hostname.clone()));
    facts.insert("nodename".to_string(), Value::String(sys_hostname));
    facts.insert("processor_vcpus".to_string(), Value::Number(vcpus.into()));
    facts.insert("env".to_string(), Value::Object(env_map));
    facts.insert("date_time".to_string(), Value::Object(date_time));

    facts
}

/// Inject gathered facts into a host's variable map both under `ansible_facts`
/// and as top-level `ansible_<fact>` variables (matching Ansible's default `INJECT_FACTS_AS_VARS=True`).
pub fn inject_facts(gathered: BTreeMap<String, Value>, target: &mut BTreeMap<String, Value>) {
    let mut nested = Map::new();
    for (k, v) in gathered {
        target.insert(format!("ansible_{k}"), v.clone());
        nested.insert(k, v);
    }
    target.insert("ansible_facts".to_string(), Value::Object(nested));
}

fn detect_hostname() -> Option<String> {
    if let Ok(content) = fs::read_to_string("/etc/hostname") {
        let trimmed = content.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }
    if let Ok(out) = Command::new("hostname").output() {
        if out.status.success() {
            let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !s.is_empty() {
                return Some(s);
            }
        }
    }
    None
}

fn detect_distro(system: &str) -> (String, String, String, String) {
    if system == "Darwin" {
        return (
            "MacOSX".to_string(),
            "unknown".to_string(),
            "unknown".to_string(),
            "Darwin".to_string(),
        );
    }
    if system == "Linux" {
        if let Ok(content) = fs::read_to_string("/etc/os-release") {
            let mut id = String::new();
            let mut id_like = String::new();
            let mut name = String::new();
            let mut version_id = String::new();
            let mut codename = String::new();
            for line in content.lines() {
                if let Some((k, v)) = line.split_once('=') {
                    let clean = v.trim().trim_matches('"').trim_matches('\'');
                    match k.trim() {
                        "ID" => id = clean.to_string(),
                        "ID_LIKE" => id_like = clean.to_string(),
                        "NAME" => name = clean.to_string(),
                        "VERSION_ID" => version_id = clean.to_string(),
                        "VERSION_CODENAME" => codename = clean.to_string(),
                        _ => {}
                    }
                }
            }
            let distro = match id.to_ascii_lowercase().as_str() {
                "ubuntu" => "Ubuntu".to_string(),
                "debian" => "Debian".to_string(),
                "fedora" => "Fedora".to_string(),
                "rhel" => "RedHat".to_string(),
                "centos" => "CentOS".to_string(),
                "rocky" => "Rocky".to_string(),
                "almalinux" => "AlmaLinux".to_string(),
                "alpine" => "Alpine".to_string(),
                "arch" => "Archlinux".to_string(),
                "opensuse-leap" | "opensuse-tumbleweed" | "sles" => "openSUSE".to_string(),
                _ => {
                    if !name.is_empty() {
                        name
                    } else {
                        "Linux".to_string()
                    }
                }
            };
            let os_family = classify_os_family(&id, &id_like, &distro);
            return (
                distro,
                if version_id.is_empty() {
                    "NA".to_string()
                } else {
                    version_id
                },
                if codename.is_empty() {
                    "NA".to_string()
                } else {
                    codename
                },
                os_family,
            );
        }
    }
    (
        system.to_string(),
        "NA".to_string(),
        "NA".to_string(),
        system.to_string(),
    )
}

fn classify_os_family(id: &str, id_like: &str, distro: &str) -> String {
    let lower_id = id.to_ascii_lowercase();
    let lower_like = id_like.to_ascii_lowercase();
    if matches!(
        lower_id.as_str(),
        "debian" | "ubuntu" | "linuxmint" | "pop" | "kali" | "raspbian"
    ) || lower_like.contains("debian")
        || lower_like.contains("ubuntu")
    {
        "Debian".to_string()
    } else if matches!(
        lower_id.as_str(),
        "rhel" | "centos" | "fedora" | "rocky" | "almalinux" | "ol" | "amzn"
    ) || lower_like.contains("rhel")
        || lower_like.contains("fedora")
    {
        "RedHat".to_string()
    } else if lower_id == "alpine" {
        "Alpine".to_string()
    } else if lower_id == "arch" || lower_like.contains("arch") {
        "Archlinux".to_string()
    } else if lower_id.contains("suse") || lower_like.contains("suse") {
        "Suse".to_string()
    } else {
        distro.to_string()
    }
}

fn build_date_time() -> Map<String, Value> {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let (year, month, day, hour, minute, second) = unix_secs_to_utc_ymd_hms(secs);
    let mut map = Map::new();
    map.insert("year".to_string(), Value::String(format!("{year:04}")));
    map.insert("month".to_string(), Value::String(format!("{month:02}")));
    map.insert("day".to_string(), Value::String(format!("{day:02}")));
    map.insert("hour".to_string(), Value::String(format!("{hour:02}")));
    map.insert("minute".to_string(), Value::String(format!("{minute:02}")));
    map.insert("second".to_string(), Value::String(format!("{second:02}")));
    map.insert("epoch".to_string(), Value::String(secs.to_string()));
    map.insert(
        "date".to_string(),
        Value::String(format!("{year:04}-{month:02}-{day:02}")),
    );
    map.insert(
        "time".to_string(),
        Value::String(format!("{hour:02}:{minute:02}:{second:02}")),
    );
    map.insert(
        "iso8601".to_string(),
        Value::String(format!(
            "{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z"
        )),
    );
    map
}

/// Howard Hinnant's civil-from-days algorithm: pure, overflow-safe UTC breakdown without external crates.
fn unix_secs_to_utc_ymd_hms(secs: u64) -> (i64, u32, u32, u32, u32, u32) {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let hour = (rem / 3_600) as u32;
    let minute = ((rem % 3_600) / 60) as u32;
    let second = (rem % 60) as u32;

    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    (year, m as u32, d as u32, hour, minute, second)
}
