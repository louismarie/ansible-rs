use serde_json::Value;
use std::fs;
use std::process::Command;
use tempfile::TempDir;

#[test]
fn cli_inventory_list_outputs_ansible_json() {
    let tmp = TempDir::new().expect("tmp");
    let inv = tmp.path().join("hosts.ini");
    fs::write(
        &inv,
        "[web]\nweb[01:02] http_port=8080\n\n[web:vars]\nenv=prod\n",
    )
    .expect("write");

    let out = Command::new(env!("CARGO_BIN_EXE_ansible-rs"))
        .args(["inventory", "-i"])
        .arg(&inv)
        .arg("--list")
        .output()
        .expect("run");

    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let json: Value = serde_json::from_slice(&out.stdout).expect("valid json");
    assert_eq!(json["_meta"]["hostvars"]["web01"]["http_port"], 8080);
    assert_eq!(json["_meta"]["hostvars"]["web02"]["env"], "prod");
    assert_eq!(json["web"]["hosts"], serde_json::json!(["web01", "web02"]));
}

#[test]
fn cli_playbook_check_diff_and_idempotent_apply() {
    let tmp = TempDir::new().expect("tmp");
    let sandbox = TempDir::new().expect("sandbox");
    let inv = tmp.path().join("hosts.ini");
    let pb = tmp.path().join("site.yml");
    let tmpl = tmp.path().join("app.conf.j2");

    fs::write(&inv, "[web]\nlocalhost port=8080\n").expect("inv");
    fs::write(&tmpl, "env={{ env }}\nport={{ port }}\n").expect("tmpl");
    fs::write(
        &pb,
        r#"
- name: Deploy app
  hosts: web
  tasks:
    - name: Render config
      template:
        src: app.conf.j2
        dest: /etc/app.conf
      tags: [config]
      notify: restart app
    - name: Skipped tag
      debug:
        msg: ignored
      tags: [other]
  handlers:
    - name: restart app
      debug:
        msg: restarted
"#,
    )
    .expect("pb");

    // 1. Check + diff run: predicts change, writes nothing
    let check_out = Command::new(env!("CARGO_BIN_EXE_ansible-rs"))
        .args(["playbook", "-i"])
        .arg(&inv)
        .arg(&pb)
        .args([
            "--check",
            "--diff",
            "--limit",
            "web",
            "--tags",
            "config",
            "-e",
            "env=staging",
            "--connection",
            "local",
            "--sandbox",
        ])
        .arg(sandbox.path())
        .output()
        .expect("check run");

    assert!(check_out.status.success());
    let stdout = String::from_utf8_lossy(&check_out.stdout);
    assert!(stdout.contains("+env=staging"));
    assert!(stdout.contains("PLAY RECAP"));
    assert!(!sandbox.path().join("etc/app.conf").exists());

    // 2. Real apply run
    let apply1 = Command::new(env!("CARGO_BIN_EXE_ansible-rs"))
        .args(["playbook", "-i"])
        .arg(&inv)
        .arg(&pb)
        .args(["--tags", "config", "-e", "env=staging", "--sandbox"])
        .arg(sandbox.path())
        .output()
        .expect("apply 1");
    assert!(apply1.status.success());
    assert_eq!(
        fs::read_to_string(sandbox.path().join("etc/app.conf")).expect("read"),
        "env=staging\nport=8080\n"
    );

    // 3. Second apply run: JSON report confirms changed == 0
    let apply2 = Command::new(env!("CARGO_BIN_EXE_ansible-rs"))
        .args(["playbook", "-i"])
        .arg(&inv)
        .arg(&pb)
        .args(["--tags", "config", "-e", "env=staging", "--sandbox"])
        .arg(sandbox.path())
        .arg("--json")
        .output()
        .expect("apply 2");
    assert!(apply2.status.success());
    let rep: Value = serde_json::from_slice(&apply2.stdout).expect("json");
    assert_eq!(rep["recap"]["localhost"]["changed"], 0);
    assert_eq!(rep["handlers_executed"].as_array().map(Vec::len), Some(0));
}
