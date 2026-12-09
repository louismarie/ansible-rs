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

#[test]
fn cli_vault_encrypt_decrypt_view_and_playbook_inline_vault() {
    let tmp = TempDir::new().expect("tmp");
    let pw_file = tmp.path().join("vault.pass");
    let secret_file = tmp.path().join("secret.txt");
    fs::write(&pw_file, "cli-vault-secret\n").expect("pw");
    fs::write(&secret_file, "api_key=sk_test_12345\n").expect("secret");

    // Encrypt in-place
    let enc = Command::new(env!("CARGO_BIN_EXE_ansible-rs"))
        .args(["vault", "encrypt", "--vault-password-file"])
        .arg(&pw_file)
        .arg(&secret_file)
        .output()
        .expect("encrypt");
    assert!(
        enc.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&enc.stderr)
    );
    let enc_text = fs::read_to_string(&secret_file).expect("read enc");
    assert!(enc_text.starts_with("$ANSIBLE_VAULT;1.1;AES256\n"));

    // View without modifying file
    let view = Command::new(env!("CARGO_BIN_EXE_ansible-rs"))
        .args(["vault", "view", "--vault-password-file"])
        .arg(&pw_file)
        .arg(&secret_file)
        .output()
        .expect("view");
    assert!(view.status.success());
    assert_eq!(
        String::from_utf8_lossy(&view.stdout),
        "api_key=sk_test_12345\n"
    );

    // Cross-interop with real `ansible-vault` when present in oracle/.venv
    let oracle_vault = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../oracle/.venv/bin/ansible-vault");
    if oracle_vault.is_file() {
        // 1. ansible-rs encrypt -> ansible-vault decrypt
        let py_view = Command::new(&oracle_vault)
            .args(["view", "--vault-password-file"])
            .arg(&pw_file)
            .arg(&secret_file)
            .output()
            .expect("oracle vault view");
        assert!(
            py_view.status.success(),
            "oracle ansible-vault failed to decrypt ansible-rs output: {}",
            String::from_utf8_lossy(&py_view.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&py_view.stdout),
            "api_key=sk_test_12345\n"
        );

        // 2. ansible-vault encrypt -> ansible-rs decrypt
        let py_file = tmp.path().join("from_python.txt");
        let payload = "db_password=from_upstream_ansible_vault_2026!\n";
        fs::write(&py_file, payload).expect("write");
        let py_enc = Command::new(&oracle_vault)
            .args(["encrypt", "--vault-password-file"])
            .arg(&pw_file)
            .arg(&py_file)
            .output()
            .expect("oracle vault encrypt");
        assert!(py_enc.status.success());

        let rs_view = Command::new(env!("CARGO_BIN_EXE_ansible-rs"))
            .args(["vault", "view", "--vault-password-file"])
            .arg(&pw_file)
            .arg(&py_file)
            .output()
            .expect("rs view");
        assert!(rs_view.status.success());
        assert_eq!(String::from_utf8_lossy(&rs_view.stdout), payload);
    }

    // Decrypt in-place
    let dec = Command::new(env!("CARGO_BIN_EXE_ansible-rs"))
        .args(["vault", "decrypt", "--vault-password-file"])
        .arg(&pw_file)
        .arg(&secret_file)
        .output()
        .expect("decrypt");
    assert!(dec.status.success());
    assert_eq!(
        fs::read_to_string(&secret_file).expect("read dec"),
        "api_key=sk_test_12345\n"
    );
}

#[test]
fn cli_vault_view_preserves_binary_bytes_and_no_log_redacts_stdout() {
    let tmp = TempDir::new().expect("tmp");
    let pw_file = tmp.path().join("vault.pass");
    let bin_file = tmp.path().join("raw.bin");
    fs::write(&pw_file, "bin-vault-pass\n").expect("pw");
    let raw_bytes: Vec<u8> = vec![0x00, 0x01, 0xfe, 0xff, 0x80, 0x89, 0x50, 0x4e, 0x47, 0x0a];
    fs::write(&bin_file, &raw_bytes).expect("write bin");

    let enc = Command::new(env!("CARGO_BIN_EXE_ansible-rs"))
        .args(["vault", "encrypt", "--vault-password-file"])
        .arg(&pw_file)
        .arg(&bin_file)
        .output()
        .expect("encrypt");
    assert!(enc.status.success());

    // `vault view` must emit the exact raw binary bytes without UTF-8 lossy replacement!
    let view = Command::new(env!("CARGO_BIN_EXE_ansible-rs"))
        .args(["vault", "view", "--vault-password-file"])
        .arg(&pw_file)
        .arg(&bin_file)
        .output()
        .expect("view");
    assert!(view.status.success());
    assert_eq!(view.stdout, raw_bytes);

    // `no_log: true` must prevent secrets from leaking into CLI text stdout, diff, or --json!
    let inv = tmp.path().join("hosts.ini");
    let pb = tmp.path().join("secret.yml");
    let sandbox = TempDir::new().expect("sandbox");
    let secret = "CLI_SUPER_SECRET_TOKEN_4242";
    fs::write(&inv, "localhost\n").expect("inv");
    fs::write(
        &pb,
        format!(
            r#"
- name: No log CLI test
  hosts: localhost
  gather_facts: false
  vars:
    tok: "{secret}"
  tasks:
    - name: Debug secret
      debug:
        msg: "val={{{{ tok }}}}"
      no_log: true
    - name: Copy secret
      copy:
        content: "SECRET={{{{ tok }}}}\n"
        dest: /out/s.env
        mode: "0600"
      no_log: true
"#
        ),
    )
    .expect("pb");

    let text_out = Command::new(env!("CARGO_BIN_EXE_ansible-rs"))
        .args(["playbook", "-i"])
        .arg(&inv)
        .arg(&pb)
        .args(["--diff", "--sandbox"])
        .arg(sandbox.path())
        .output()
        .expect("run text");
    assert!(text_out.status.success());
    assert!(!String::from_utf8_lossy(&text_out.stdout).contains(secret));
    assert!(!String::from_utf8_lossy(&text_out.stderr).contains(secret));

    let json_out = Command::new(env!("CARGO_BIN_EXE_ansible-rs"))
        .args(["playbook", "-i"])
        .arg(&inv)
        .arg(&pb)
        .args(["--diff", "--json", "--sandbox"])
        .arg(sandbox.path())
        .output()
        .expect("run json");
    assert!(json_out.status.success());
    assert!(!String::from_utf8_lossy(&json_out.stdout).contains(secret));
}

#[test]
fn cli_start_at_task_and_ansible_stdout_callback_json() {
    let tmp = TempDir::new().expect("tmp");
    let inv = tmp.path().join("hosts.ini");
    let pb = tmp.path().join("site.yml");
    fs::write(&inv, "[web]\nweb1\nweb2\n[db]\ndb1\n").expect("inv");
    fs::write(
        &pb,
        r#"
- name: CLI flags parity
  hosts: all
  gather_facts: false
  tasks:
    - name: Step 1 skip before start
      set_fact: { ran_1: true }
      tags: [deploy]
    - name: Step 2 start here
      set_fact: { ran_2: true }
      tags: [deploy]
    - name: Step 3 skip by tag
      set_fact: { ran_3: true }
      tags: [deploy, slow]
    - name: Step 4 final
      set_fact: { ran_4: true }
      tags: [deploy]
"#,
    )
    .expect("pb");

    let out = Command::new(env!("CARGO_BIN_EXE_ansible-rs"))
        .args(["playbook", "-i"])
        .arg(&inv)
        .arg(&pb)
        .args([
            "--limit",
            "web:!web2",
            "--tags",
            "deploy",
            "--skip-tags",
            "slow",
            "--start-at-task",
            "Step 2 start here",
        ])
        .env("ANSIBLE_STDOUT_CALLBACK", "json")
        .output()
        .expect("run");

    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let rep: Value = serde_json::from_slice(&out.stdout).expect("ANSIBLE_STDOUT_CALLBACK=json");
    assert_eq!(rep["recap"]["web1"]["ok"], 2);
    assert!(rep["recap"].get("web2").is_none());
    assert!(rep["recap"].get("db1").is_none());
    assert!(rep["host_facts"]["web1"].get("ran_1").is_none());
    assert_eq!(rep["host_facts"]["web1"]["ran_2"], true);
    assert!(rep["host_facts"]["web1"].get("ran_3").is_none());
    assert_eq!(rep["host_facts"]["web1"]["ran_4"], true);
}

#[test]
fn cli_inventory_graph_host_and_dynamic_executable_script() {
    let tmp = TempDir::new().expect("tmp");
    let script = tmp.path().join("dyn_inv.py");
    fs::write(
        &script,
        r#"#!/usr/bin/env python3
import json, sys
if "--list" in sys.argv:
    print(json.dumps({
        "_meta": {
            "hostvars": {
                "api01": {"port": 9000, "role": "api"},
                "db01": {"port": 5432, "role": "db"}
            }
        },
        "api": {"hosts": ["api01"], "vars": {"tier": "app"}},
        "db": {"hosts": ["db01"]},
        "prod": {"children": ["api", "db"], "vars": {"env": "prod"}}
    }))
"#,
    )
    .expect("write dyn script");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).expect("chmod");
    }

    // --list
    let list_out = Command::new(env!("CARGO_BIN_EXE_ansible-rs"))
        .args(["inventory", "-i"])
        .arg(&script)
        .arg("--list")
        .output()
        .expect("list");
    assert!(
        list_out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&list_out.stderr)
    );
    let list_json: Value = serde_json::from_slice(&list_out.stdout).expect("json");
    assert_eq!(list_json["_meta"]["hostvars"]["api01"]["env"], "prod");
    assert_eq!(list_json["_meta"]["hostvars"]["api01"]["tier"], "app");
    assert_eq!(list_json["_meta"]["hostvars"]["api01"]["port"], 9000);

    // --graph
    let graph_out = Command::new(env!("CARGO_BIN_EXE_ansible-rs"))
        .args(["inventory", "-i"])
        .arg(&script)
        .arg("--graph")
        .output()
        .expect("graph");
    assert!(graph_out.status.success());
    let graph_str = String::from_utf8_lossy(&graph_out.stdout);
    assert!(graph_str.starts_with("@all:\n  |--@ungrouped:\n  |--@prod:\n"));
    assert!(graph_str.contains("|--api01"));
    assert!(graph_str.contains("|--db01"));

    // --host api01
    let host_out = Command::new(env!("CARGO_BIN_EXE_ansible-rs"))
        .args(["inventory", "-i"])
        .arg(&script)
        .args(["--host", "api01"])
        .output()
        .expect("host");
    assert!(host_out.status.success());
    let host_json: Value = serde_json::from_slice(&host_out.stdout).expect("host json");
    assert_eq!(host_json["role"], "api");
    assert_eq!(host_json["env"], "prod");

    // --host missing must fail with non-zero exit code (matching upstream ansible-inventory)
    let miss_out = Command::new(env!("CARGO_BIN_EXE_ansible-rs"))
        .args(["inventory", "-i"])
        .arg(&script)
        .args(["--host", "does_not_exist"])
        .output()
        .expect("missing host");
    assert!(!miss_out.status.success());
}

#[test]
fn cli_vault_multi_id_rekey_and_inline_group_host_vars_playbook() {
    let tmp = TempDir::new().expect("tmp");
    let pw_dev = tmp.path().join("dev.pass");
    let pw_prod = tmp.path().join("prod.pass");
    let pw_rot = tmp.path().join("rot.pass");
    fs::write(&pw_dev, "dev-secret-pw\n").expect("pw1");
    fs::write(&pw_prod, "prod-secret-pw\n").expect("pw2");
    fs::write(&pw_rot, "rotated-secret-pw\n").expect("pw3");

    // 1. Encrypt with --vault-id dev@pw_dev -> 1.2 header
    let sec_file = tmp.path().join("secret.txt");
    fs::write(&sec_file, "TOKEN_ALPHA_777\n").expect("sec");
    let enc = Command::new(env!("CARGO_BIN_EXE_ansible-rs"))
        .args(["vault", "encrypt", "--vault-id"])
        .arg(format!("dev@{}", pw_dev.display()))
        .arg("--encrypt-vault-id")
        .arg("dev")
        .arg(&sec_file)
        .output()
        .expect("enc");
    assert!(
        enc.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&enc.stderr)
    );
    let enc_txt = fs::read_to_string(&sec_file).expect("read");
    assert!(enc_txt.starts_with("$ANSIBLE_VAULT;1.2;AES256;dev\n"));

    // 2. Rekey from dev -> prod using `vault rekey`
    let rekey = Command::new(env!("CARGO_BIN_EXE_ansible-rs"))
        .args(["vault", "rekey", "--vault-id"])
        .arg(format!("dev@{}", pw_dev.display()))
        .arg("--new-vault-id")
        .arg(format!("rot@{}", pw_rot.display()))
        .arg(&sec_file)
        .output()
        .expect("rekey");
    assert!(
        rekey.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&rekey.stderr)
    );
    let rekeyed_txt = fs::read_to_string(&sec_file).expect("read rekeyed");
    assert!(rekeyed_txt.starts_with("$ANSIBLE_VAULT;1.2;AES256;rot\n"));

    let view = Command::new(env!("CARGO_BIN_EXE_ansible-rs"))
        .args(["vault", "view", "--vault-id"])
        .arg(format!("rot@{}", pw_rot.display()))
        .arg(&sec_file)
        .output()
        .expect("view");
    assert!(view.status.success());
    assert_eq!(String::from_utf8_lossy(&view.stdout), "TOKEN_ALPHA_777\n");

    // 3. Playbook with inline `!vault |` across group_vars & host_vars using TWO `--vault-id`s!
    let mut kr = ansible_rs_core::VaultKeyring::new();
    kr.add("dev", "dev-secret-pw");
    kr.add("prod", "prod-secret-pw");
    let enc_group = kr
        .encrypt_bytes(b"GROUP_SECRET_9001", Some("dev"))
        .expect("enc g");
    let enc_host = kr
        .encrypt_bytes(b"HOST_SECRET_9002", Some("prod"))
        .expect("enc h");
    let indent = |s: &str| {
        s.lines()
            .map(|l| format!("  {l}"))
            .collect::<Vec<_>>()
            .join("\n")
    };

    fs::create_dir_all(tmp.path().join("group_vars")).expect("gv");
    fs::create_dir_all(tmp.path().join("host_vars")).expect("hv");
    fs::write(tmp.path().join("hosts.ini"), "[app]\nlocalhost\n").expect("inv");
    fs::write(
        tmp.path().join("group_vars/app.yml"),
        format!("group_tok: !vault |\n{}\n", indent(&enc_group)),
    )
    .expect("gv file");
    fs::write(
        tmp.path().join("host_vars/localhost.yml"),
        format!("host_tok: !vault |\n{}\n", indent(&enc_host)),
    )
    .expect("hv file");
    let pb = tmp.path().join("site.yml");
    fs::write(
        &pb,
        r#"---
- name: Multi vault id test
  hosts: app
  gather_facts: false
  tasks:
    - name: Write combined secret
      copy:
        content: "{{ group_tok }}:{{ host_tok }}\n"
        dest: /out/secrets.txt
        mode: '0600'
      no_log: true
"#,
    )
    .expect("pb");

    let sandbox = TempDir::new().expect("sandbox");
    let run = Command::new(env!("CARGO_BIN_EXE_ansible-rs"))
        .args(["playbook", "-i"])
        .arg(tmp.path().join("hosts.ini"))
        .arg(&pb)
        .args(["--vault-id", &format!("dev@{}", pw_dev.display())])
        .args(["--vault-id", &format!("prod@{}", pw_prod.display())])
        .args(["--diff", "--json", "--sandbox"])
        .arg(sandbox.path())
        .output()
        .expect("run");
    assert!(
        run.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&run.stderr)
    );
    let out_str = String::from_utf8_lossy(&run.stdout);
    assert!(!out_str.contains("GROUP_SECRET_9001"));
    assert!(!out_str.contains("HOST_SECRET_9002"));
    assert_eq!(
        fs::read_to_string(sandbox.path().join("out/secrets.txt")).expect("read"),
        "GROUP_SECRET_9001:HOST_SECRET_9002\n"
    );
}

#[test]
fn cli_lint_returns_structured_json_and_deterministic_exit_codes() {
    let tmp = TempDir::new().expect("tmp");
    let bad_pb = tmp.path().join("bad.yml");
    fs::write(
        &bad_pb,
        r#"---
- name: Bad play
  hosts: all
  vars:
    api_key: "hardcoded-live-key"
  tasks:
    - name: Bad shell and truthy when
      shell: ls /tmp
      when: true
    - name: Missing mode
      copy:
        content: "x"
        dest: /tmp/x
"#,
    )
    .expect("write bad");

    let bad_out = Command::new(env!("CARGO_BIN_EXE_ansible-rs"))
        .args(["lint"])
        .arg(&bad_pb)
        .output()
        .expect("lint bad");
    assert_eq!(bad_out.status.code(), Some(2));
    let json: Value = serde_json::from_slice(&bad_out.stdout).expect("valid lint json");
    assert_eq!(json["passed"], false);
    assert!(json["error_count"].as_u64().unwrap_or(0) >= 1);
    assert!(json["warning_count"].as_u64().unwrap_or(0) >= 3);

    let good_pb = tmp.path().join("good.yml");
    fs::write(
        &good_pb,
        r#"---
- name: Clean play
  hosts: all
  gather_facts: false
  tasks:
    - name: Safe copy with mode
      ansible.builtin.copy:
        content: "ok\n"
        dest: /tmp/ok
        mode: '0644'
      when: run_deploy | default(true) | bool
"#,
    )
    .expect("write good");

    let good_out = Command::new(env!("CARGO_BIN_EXE_ansible-rs"))
        .args(["lint"])
        .arg(&good_pb)
        .output()
        .expect("lint good");
    assert_eq!(good_out.status.code(), Some(0));
    let good_json: Value = serde_json::from_slice(&good_out.stdout).expect("valid json");
    assert_eq!(good_json["passed"], true);
    assert_eq!(good_json["error_count"], 0);
    assert_eq!(good_json["warning_count"], 0);
}
