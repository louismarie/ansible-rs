use ansible_rs_core::{
    compute_serial_batches, expand_host_range, parse_extra_var, parse_ini_inventory,
    parse_ini_inventory_full, parse_inventory, parse_inventory_file, parse_playbook,
    parse_yaml_inventory, run_playbook, should_run_tags, validate_archive_entry_path,
    MockSshTransport, RunOptions, SerialSpec, TaskStatus, TemplateEngine, Transport,
};
use proptest::prelude::*;
use serde_json::json;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use tempfile::TempDir;

// =========================================================================
// 1. Inventory & Host Range Unit Tests
// =========================================================================

#[test]
fn ini_host_vars_override_group_vars() {
    let inv = parse_ini_inventory("[web]\nw1 port=8080\nw2\n[web:vars]\nport=80\n").expect("parse");
    assert_eq!(inv.host_vars["w1"]["port"], json!(8080));
    assert_eq!(inv.host_vars["w2"]["port"], json!(80));
}

#[test]
fn ini_implicit_all_and_ungrouped() {
    let inv = parse_ini_inventory_full(
        "bastion ansible_host=10.0.0.1\n\n[web]\nweb1\nweb2\n\n[all:vars]\nregion=eu-west\n",
    )
    .expect("parse");
    assert!(inv.hosts_in_group("ungrouped").contains("bastion"));
    assert!(!inv.hosts_in_group("ungrouped").contains("web1"));
    assert_eq!(inv.hosts_in_group("all").len(), 3);
    assert_eq!(
        inv.inventory_vars_for_host("bastion")["region"],
        json!("eu-west")
    );
    assert_eq!(
        inv.inventory_vars_for_host("web1")["region"],
        json!("eu-west")
    );
}

#[test]
fn host_range_expansions_numeric_stride_alpha_and_cartesian() {
    assert_eq!(
        expand_host_range("web[01:05].example.com").expect("range"),
        vec![
            "web01.example.com",
            "web02.example.com",
            "web03.example.com",
            "web04.example.com",
            "web05.example.com",
        ]
    );
    assert_eq!(
        expand_host_range("app[1:7:2]").expect("stride"),
        vec!["app1", "app3", "app5", "app7"]
    );
    assert_eq!(
        expand_host_range("db-[a:d].int").expect("alpha"),
        vec!["db-a.int", "db-b.int", "db-c.int", "db-d.int"]
    );
    assert_eq!(
        expand_host_range("n[01:02]-[a:b]").expect("cartesian"),
        vec!["n01-a", "n01-b", "n02-a", "n02-b"]
    );
    // IPv6 literal passthrough
    assert_eq!(expand_host_range("[::1]").expect("ipv6"), vec!["[::1]"]);
    // Invalid ranges return typed errors
    assert!(expand_host_range("x[5:1]").is_err());
    assert!(expand_host_range("x[1:5:0]").is_err());
    assert!(expand_host_range("x[0:999999]").is_err());
}

#[test]
fn ini_children_hierarchy_and_cycle_detection() {
    let inv = parse_ini_inventory_full(
        r#"
[all:vars]
tier=global
port=80

[prod:children]
web
db

[prod:vars]
tier=prod
port=443

[web]
web[01:02]

[web:vars]
port=8080

[db]
db01 port=5432
"#,
    )
    .expect("parse");

    assert_eq!(inv.hosts_in_group("prod").len(), 3);
    assert_eq!(inv.inventory_vars_for_host("web01")["tier"], json!("prod"));
    assert_eq!(inv.inventory_vars_for_host("web01")["port"], json!(8080));
    assert_eq!(inv.inventory_vars_for_host("db01")["port"], json!(5432));

    let cyclic = parse_ini_inventory_full("[a:children]\nb\n[b:children]\na\n");
    assert!(cyclic.is_err());
}

#[test]
fn yaml_inventory_parsing_and_auto_detect() {
    let yaml = r#"
all:
  vars:
    env: staging
    timeout: 30
  hosts:
    jump.internal:
      role: bastion
  children:
    web:
      vars:
        http_port: 8080
      hosts:
        web[01:03].internal:
          worker_procs: 4
      children:
        canary:
          vars:
            http_port: 9090
          hosts:
            web03.internal:
              canary: true
"#;
    let inv = parse_inventory(yaml).expect("auto-detect yaml");
    assert_eq!(inv.hosts.len(), 4);
    assert!(inv.hosts_in_group("ungrouped").contains("jump.internal"));
    assert_eq!(
        inv.inventory_vars_for_host("web01.internal")["http_port"],
        json!(8080)
    );
    assert_eq!(
        inv.inventory_vars_for_host("web03.internal")["http_port"],
        json!(9090)
    );
    assert_eq!(
        inv.inventory_vars_for_host("web03.internal")["canary"],
        json!(true)
    );
}

#[test]
fn host_pattern_algebra_and_limit() {
    let inv = parse_ini_inventory_full(
        r#"
[web]
web01
web02
web03

[db]
db01
db02

[prod]
web01
web02
db01

[canary]
web02
"#,
    )
    .expect("parse");

    assert_eq!(
        inv.match_hosts("all").expect("all"),
        vec!["db01", "db02", "web01", "web02", "web03"]
    );
    assert_eq!(
        inv.match_hosts("web:db").expect("union"),
        vec!["db01", "db02", "web01", "web02", "web03"]
    );
    assert_eq!(
        inv.match_hosts("web:&prod").expect("intersect"),
        vec!["web01", "web02"]
    );
    assert_eq!(
        inv.match_hosts("web:&prod:!canary").expect("exclude"),
        vec!["web01"]
    );
    assert_eq!(
        inv.match_hosts("web*").expect("wildcard"),
        vec!["web01", "web02", "web03"]
    );
    assert_eq!(
        inv.match_hosts("~^db0[12]$").expect("regex"),
        vec!["db01", "db02"]
    );
    assert_eq!(inv.match_hosts("web[0]").expect("index"), vec!["web01"]);
    assert_eq!(
        inv.match_hosts("web[-1]").expect("neg index"),
        vec!["web03"]
    );
    assert_eq!(
        inv.match_hosts_with_limit("all", Some("web:!canary"))
            .expect("limit"),
        vec!["web01", "web03"]
    );
}

#[test]
fn ansible_inventory_json_structure() {
    let inv = parse_ini_inventory_full(
        "solo\n[web]\nw1 port=8080\n[prod:children]\nweb\n[prod:vars]\nenv=prod\n",
    )
    .expect("parse");
    let json_val = inv.to_ansible_inventory_json();
    assert_eq!(json_val["_meta"]["hostvars"]["w1"]["port"], json!(8080));
    assert_eq!(json_val["_meta"]["hostvars"]["w1"]["env"], json!("prod"));
    assert_eq!(json_val["web"]["hosts"], json!(["w1"]));
    assert_eq!(json_val["prod"]["children"], json!(["web"]));
    assert_eq!(json_val["ungrouped"]["hosts"], json!(["solo"]));
    assert_eq!(json_val["all"]["children"], json!(["prod", "ungrouped"]));
}

#[test]
fn inventory_file_loads_adjacent_group_and_host_vars() {
    let tmp = TempDir::new().expect("tmp");
    let inv_path = tmp.path().join("hosts.ini");
    fs::write(&inv_path, "[web]\nweb1\n").expect("write inv");
    fs::create_dir_all(tmp.path().join("group_vars")).expect("mkdir");
    fs::create_dir_all(tmp.path().join("host_vars")).expect("mkdir");
    fs::write(
        tmp.path().join("group_vars/web.yml"),
        "app_port: 8080\nenv: prod\n",
    )
    .expect("write gv");
    fs::write(tmp.path().join("host_vars/web1.yml"), "app_port: 9000\n").expect("write hv");

    let inv = parse_inventory_file(&inv_path).expect("load");
    let vars = inv.inventory_vars_for_host("web1");
    assert_eq!(vars["env"], json!("prod"));
    assert_eq!(vars["app_port"], json!(9000));
}

#[test]
fn full_variable_precedence_chain() {
    let inv = parse_ini_inventory_full(
        r#"
[all:vars]
v_all=from_all
v_parent=from_all
v_child=from_all
v_host=from_all
v_play=from_all
v_task=from_all
v_extra=from_all

[parent:children]
child

[parent:vars]
v_parent=from_parent
v_child=from_parent
v_host=from_parent
v_play=from_parent
v_task=from_parent
v_extra=from_parent

[child]
h1 v_host=from_host v_play=from_host v_task=from_host v_extra=from_host

[child:vars]
v_child=from_child
v_host=from_child
v_play=from_child
v_task=from_child
v_extra=from_child
"#,
    )
    .expect("parse");

    let mut play_vars = BTreeMap::new();
    play_vars.insert("v_play".into(), json!("from_play"));
    play_vars.insert("v_task".into(), json!("from_play"));
    play_vars.insert("v_extra".into(), json!("from_play"));

    let mut task_vars = BTreeMap::new();
    task_vars.insert("v_task".into(), json!("from_task"));
    task_vars.insert("v_extra".into(), json!("from_task"));

    let mut extra_vars = BTreeMap::new();
    extra_vars.insert("v_extra".into(), json!("from_extra"));

    let resolved = inv.resolve_vars("h1", &play_vars, &BTreeMap::new(), &task_vars, &extra_vars);
    assert_eq!(resolved["v_all"], json!("from_all"));
    assert_eq!(resolved["v_parent"], json!("from_parent"));
    assert_eq!(resolved["v_child"], json!("from_child"));
    assert_eq!(resolved["v_host"], json!("from_host"));
    assert_eq!(resolved["v_play"], json!("from_play"));
    assert_eq!(resolved["v_task"], json!("from_task"));
    assert_eq!(resolved["v_extra"], json!("from_extra"));
}

// =========================================================================
// 2. Jinja2 Template Engine & Ansible Filters Unit Tests
// =========================================================================

#[test]
fn jinja2_default_bool_case_join_split_path_filters() {
    let eng = TemplateEngine::new();
    let mut vars = BTreeMap::new();
    vars.insert("empty".into(), json!(""));
    vars.insert("flag_str".into(), json!("yes"));
    vars.insert("false_str".into(), json!("off"));
    vars.insert("name".into(), json!("Hello World"));
    vars.insert("items".into(), json!(["a", "b", "c"]));
    vars.insert("path".into(), json!("/etc/nginx/conf.d/site.conf"));

    assert_eq!(
        eng.render_str("{{ missing | default('fb') }}", &vars)
            .expect("default"),
        "fb"
    );
    assert_eq!(
        eng.render_str("{{ empty | default('fb', true) }}", &vars)
            .expect("default bool"),
        "fb"
    );
    assert_eq!(
        eng.eval_expr("flag_str | bool", &vars).expect("bool true"),
        json!(true)
    );
    assert_eq!(
        eng.eval_expr("false_str | bool", &vars)
            .expect("bool false"),
        json!(false)
    );
    assert_eq!(
        eng.render_str("{{ name | lower }}|{{ name | upper }}", &vars)
            .expect("case"),
        "hello world|HELLO WORLD"
    );
    assert_eq!(
        eng.render_str("{{ items | join(',') }}", &vars)
            .expect("join"),
        "a,b,c"
    );
    assert_eq!(
        eng.eval_expr("'a:b:c' | split(':')", &vars).expect("split"),
        json!(["a", "b", "c"])
    );
    assert_eq!(
        eng.render_str("{{ path | basename }}", &vars)
            .expect("basename"),
        "site.conf"
    );
    assert_eq!(
        eng.render_str("{{ path | dirname }}", &vars)
            .expect("dirname"),
        "/etc/nginx/conf.d"
    );
}

#[test]
fn jinja2_json_yaml_base64_regex_and_combine_filters() {
    let eng = TemplateEngine::new();
    let mut vars = BTreeMap::new();
    vars.insert("d1".into(), json!({"a": 1, "nested": {"x": 1, "y": 2}}));
    vars.insert("d2".into(), json!({"b": 2, "nested": {"y": 99, "z": 3}}));
    vars.insert("raw".into(), json!("secret-token"));
    vars.insert("host".into(), json!("web-01.prod.example.com"));

    assert_eq!(
        eng.render_str("{{ raw | b64encode | b64decode }}", &vars)
            .expect("b64"),
        "secret-token"
    );
    assert_eq!(
        eng.render_str("{{ raw | b64encode }}", &vars)
            .expect("b64enc"),
        "c2VjcmV0LXRva2Vu"
    );
    assert_eq!(
        eng.render_str(
            r#"{{ host | regex_replace('^web-([0-9]+)\..*$', 'node-\\1') }}"#,
            &vars
        )
        .expect("regex_replace"),
        "node-01"
    );

    let shallow = eng.eval_expr("d1 | combine(d2)", &vars).expect("combine");
    assert_eq!(shallow["a"], json!(1));
    assert_eq!(shallow["b"], json!(2));
    assert_eq!(shallow["nested"], json!({"y": 99, "z": 3}));

    let deep = eng
        .eval_expr("d1 | combine(d2, recursive=true)", &vars)
        .expect("combine recursive");
    assert_eq!(deep["nested"], json!({"x": 1, "y": 99, "z": 3}));

    let compact = eng
        .render_str("{{ {'k': 1} | to_json }}", &vars)
        .expect("to_json");
    assert_eq!(compact, r#"{"k":1}"#);

    let nice = eng
        .render_str("{{ {'k': 1} | to_nice_json(indent=2) }}", &vars)
        .expect("to_nice_json");
    assert!(nice.contains("  \"k\": 1"));

    let yaml = eng
        .render_str("{{ {'k': 1} | to_yaml }}", &vars)
        .expect("to_yaml");
    assert!(yaml.contains("k: 1"));
}

#[test]
fn parse_extra_vars_kv_and_json() {
    let kv = parse_extra_var("env=prod port=9090 debug=true").expect("kv");
    assert_eq!(kv["env"], json!("prod"));
    assert_eq!(kv["port"], json!(9090));
    assert_eq!(kv["debug"], json!(true));

    let js = parse_extra_var(r#"{"tags":["a","b"],"replicas":3}"#).expect("json");
    assert_eq!(js["replicas"], json!(3));
    assert_eq!(js["tags"], json!(["a", "b"]));
}

// =========================================================================
// 3. Playbook Planner, Control Flow, Tags, Handlers, Blocks
// =========================================================================

#[test]
fn playbook_when_loop_register_set_fact_assert() {
    let inv =
        parse_ini_inventory_full("[app]\napp1 role=primary\napp2 role=replica\n").expect("inv");
    let pb = parse_playbook(
        r#"
- name: Control flow test
  hosts: app
  vars:
    items_list:
      - alpha
      - beta
  tasks:
    - name: Set derived fact
      set_fact:
        greeting: "hi-{{ inventory_hostname }}-{{ role }}"
    - name: Only primary
      debug:
        msg: "{{ greeting }}"
      when: role == 'primary'
      register: dbg_out
    - name: Loop over items
      debug:
        msg: "{{ item }}-{{ ansible_loop.index }}"
      loop: "{{ items_list }}"
      register: loop_res
    - name: Assert registered loop results
      assert:
        that:
          - loop_res.results | length == 2
          - not (dbg_out is skipped)
      when: role == 'primary'
"#,
    )
    .expect("pb");

    let report = run_playbook(&inv, &pb, &RunOptions::default()).expect("run");
    assert!(report.succeeded());
    assert_eq!(report.recap["app1"].ok, 4);
    assert_eq!(report.recap["app1"].skipped, 0);
    assert_eq!(report.recap["app2"].ok, 2);
    assert_eq!(report.recap["app2"].skipped, 2);
    assert_eq!(
        report.host_facts["app1"]["greeting"],
        json!("hi-app1-primary")
    );
}

#[test]
fn playbook_tags_and_skip_tags_rules() {
    assert!(should_run_tags(&["web".into()], &["web".into()], &[]));
    assert!(!should_run_tags(&["db".into()], &["web".into()], &[]));
    assert!(should_run_tags(&["always".into()], &["web".into()], &[]));
    assert!(!should_run_tags(
        &["always".into()],
        &[],
        &["always".into()]
    ));
    assert!(!should_run_tags(&["never".into()], &[], &[]));
    assert!(should_run_tags(
        &["never".into(), "debug".into()],
        &["debug".into()],
        &[]
    ));
    assert!(!should_run_tags(&[], &[], &["untagged".into()]));

    let inv = parse_ini_inventory_full("[local]\nlocalhost\n").expect("inv");
    let pb = parse_playbook(
        r#"
- name: Tag filtering
  hosts: localhost
  tasks:
    - name: Always runs
      debug:
        msg: always
      tags: [always]
    - name: Web task
      debug:
        msg: web
      tags: [web]
    - name: DB task
      debug:
        msg: db
      tags: [db]
    - name: Never task
      debug:
        msg: never
      tags: [never, danger]
"#,
    )
    .expect("pb");

    let opts = RunOptions {
        tags: vec!["web".to_string()],
        ..Default::default()
    };
    let report = run_playbook(&inv, &pb, &opts).expect("run");
    let names: Vec<&str> = report.tasks.iter().map(|t| t.task.as_str()).collect();
    assert_eq!(names, vec!["Always runs", "Web task"]);
}

#[test]
fn playbook_block_rescue_always() {
    let inv = parse_ini_inventory_full("[local]\nlocalhost\n").expect("inv");
    let pb = parse_playbook(
        r#"
- name: Block rescue always
  hosts: localhost
  tasks:
    - name: Risky block
      block:
        - name: Will fail
          assert:
            that:
              - "1 == 2"
            fail_msg: "boom"
        - name: Never reached
          debug:
            msg: skipped-after-fail
      rescue:
        - name: Handle error
          set_fact:
            recovered: true
      always:
        - name: Cleanup always
          set_fact:
            cleaned: true
    - name: Post block task still runs because rescued
      debug:
        msg: "recovered={{ recovered }} cleaned={{ cleaned }}"
"#,
    )
    .expect("pb");

    let report = run_playbook(&inv, &pb, &RunOptions::default()).expect("run");
    assert!(report.succeeded());
    assert_eq!(report.recap["localhost"].rescued, 1);
    assert_eq!(report.recap["localhost"].failed, 0);
    assert_eq!(report.host_facts["localhost"]["recovered"], json!(true));
    assert_eq!(report.host_facts["localhost"]["cleaned"], json!(true));
    assert!(!report.tasks.iter().any(|t| t.task == "Never reached"));
    assert!(report
        .tasks
        .iter()
        .any(|t| t.task == "Post block task still runs because rescued"));
}

#[test]
fn playbook_ignore_errors_and_changed_failed_when() {
    let inv = parse_ini_inventory_full("[local]\nlocalhost\n").expect("inv");
    let pb = parse_playbook(
        r#"
- name: Overrides
  hosts: localhost
  tasks:
    - name: Ignored failure
      assert:
        that:
          - "false"
      ignore_errors: true
    - name: Force changed via changed_when
      debug:
        msg: hello
      changed_when: true
    - name: Custom failed_when
      debug:
        msg: "ERROR: bad state"
      register: res
      failed_when: "'ERROR' in res.msg"
      ignore_errors: true
"#,
    )
    .expect("pb");

    let report = run_playbook(&inv, &pb, &RunOptions::default()).expect("run");
    assert!(report.succeeded());
    assert_eq!(report.recap["localhost"].ignored, 2);
    assert_eq!(report.recap["localhost"].changed, 1);
}

#[test]
fn handler_deduplication_definition_order_and_change_gating() {
    let tmp = TempDir::new().expect("tmp");
    let inv = parse_ini_inventory_full("[web]\nlocalhost\n").expect("inv");
    let pb = parse_playbook(
        r#"
- name: Handler semantics
  hosts: localhost
  tasks:
    - name: First config
      copy:
        content: "a=1\n"
        dest: /etc/a.conf
      notify:
        - reload second
        - restart first
    - name: Second config notifies same handler again
      copy:
        content: "b=2\n"
        dest: /etc/b.conf
      notify:
        - restart first
  handlers:
    - name: restart first
      debug:
        msg: first
    - name: reload second
      debug:
        msg: second
"#,
    )
    .expect("pb");

    let opts = RunOptions {
        target_root: Some(tmp.path().to_path_buf()),
        ..Default::default()
    };

    // Run 1: both files change, handlers execute ONCE each in definition order!
    let r1 = run_playbook(&inv, &pb, &opts).expect("run 1");
    assert!(r1.succeeded());
    let h1: Vec<&str> = r1
        .handlers_executed
        .iter()
        .map(|h| h.task.as_str())
        .collect();
    assert_eq!(h1, vec!["restart first", "reload second"]);

    // Run 2: converged -> 0 changed -> 0 handlers executed!
    let r2 = run_playbook(&inv, &pb, &opts).expect("run 2");
    assert!(r2.succeeded());
    assert_eq!(r2.total_changed(), 0);
    assert!(r2.handlers_executed.is_empty());
}

#[test]
fn pre_tasks_tasks_post_tasks_and_meta_flush_handlers() {
    let inv = parse_ini_inventory_full("[local]\nlocalhost\n").expect("inv");
    let pb = parse_playbook(
        r#"
- name: Play phases
  hosts: localhost
  pre_tasks:
    - name: Pre step
      debug:
        msg: pre
      changed_when: true
      notify: ping
  tasks:
    - name: Main step 1
      debug:
        msg: main1
      changed_when: true
      notify: ping
    - meta: flush_handlers
    - name: Main step 2
      debug:
        msg: main2
  post_tasks:
    - name: Post step
      debug:
        msg: post
  handlers:
    - name: ping
      debug:
        msg: pong
"#,
    )
    .expect("pb");

    let report = run_playbook(&inv, &pb, &RunOptions::default()).expect("run");
    assert!(report.succeeded());
    // Handler flushed once after pre_tasks and once at meta: flush_handlers = 2 total
    assert_eq!(report.handlers_executed.len(), 2);
}

// =========================================================================
// 4. Local Modules, --check --diff, Sandbox Safety, Idempotency
// =========================================================================

#[test]
fn module_file_directory_touch_link_mode_absent_idempotent() {
    let tmp = TempDir::new().expect("tmp");
    let inv = parse_ini_inventory_full("[local]\nlocalhost\n").expect("inv");
    let pb = parse_playbook(
        r#"
- name: File states
  hosts: localhost
  tasks:
    - name: Create dir
      file:
        path: /srv/app
        state: directory
        mode: "0755"
    - name: Copy target file
      copy:
        content: "hello\n"
        dest: /srv/app/data.txt
        mode: "0644"
    - name: Ensure file mode
      file:
        path: /srv/app/data.txt
        state: file
        mode: "0644"
    - name: Create symlink
      file:
        src: /srv/app/data.txt
        path: /srv/app/current.txt
        state: link
    - name: Ensure absent path stays absent
      file:
        path: /srv/app/does-not-exist
        state: absent
"#,
    )
    .expect("pb");

    let opts = RunOptions {
        target_root: Some(tmp.path().to_path_buf()),
        ..Default::default()
    };

    let r1 = run_playbook(&inv, &pb, &opts).expect("run1");
    assert!(r1.succeeded());
    assert_eq!(r1.total_changed(), 3); // dir, copy, link

    let r2 = run_playbook(&inv, &pb, &opts).expect("run2");
    assert!(r2.succeeded());
    assert_eq!(r2.total_changed(), 0);
}

#[test]
fn module_copy_and_template_check_diff_and_idempotency() {
    let tmp = TempDir::new().expect("tmp");
    let inv = parse_ini_inventory_full("[web]\nweb1 port=8080 app=demo\n").expect("inv");
    let pb = parse_playbook(
        r#"
- name: Render template
  hosts: web
  tasks:
    - name: Deploy nginx config
      template:
        src: app.conf.j2
        dest: /etc/app/app.conf
        mode: "0644"
"#,
    )
    .expect("pb");

    let mut inline = BTreeMap::new();
    inline.insert(
        "app.conf.j2".to_string(),
        "server {{ app | upper }} {\n  listen {{ port }};\n}\n".to_string(),
    );

    // Check + diff mode: predicts change with unified diff, does NOT write file!
    let check_opts = RunOptions {
        check_mode: true,
        diff_mode: true,
        target_root: Some(tmp.path().to_path_buf()),
        inline_files: inline.clone(),
        ..Default::default()
    };
    let check_rep = run_playbook(&inv, &pb, &check_opts).expect("check");
    assert!(check_rep.succeeded());
    assert_eq!(check_rep.total_changed(), 1);
    let diff = check_rep.tasks[0].diff.as_deref().unwrap_or("");
    assert!(diff.contains("+server DEMO {"));
    assert!(diff.contains("+  listen 8080;"));
    assert!(!tmp.path().join("etc/app/app.conf").exists());

    // Real apply run 1
    let apply_opts = RunOptions {
        check_mode: false,
        diff_mode: true,
        target_root: Some(tmp.path().to_path_buf()),
        inline_files: inline,
        ..Default::default()
    };
    let r1 = run_playbook(&inv, &pb, &apply_opts).expect("apply 1");
    assert_eq!(r1.total_changed(), 1);
    let on_disk = fs::read_to_string(tmp.path().join("etc/app/app.conf")).expect("read");
    assert_eq!(on_disk, "server DEMO {\n  listen 8080;\n}\n");

    // Real apply run 2: completely idempotent
    let r2 = run_playbook(&inv, &pb, &apply_opts).expect("apply 2");
    assert_eq!(r2.total_changed(), 0);
    assert!(r2.tasks[0].diff.is_none());
}

#[test]
fn module_lineinfile_present_regexp_absent_idempotent() {
    let tmp = TempDir::new().expect("tmp");
    let inv = parse_ini_inventory_full("[local]\nlocalhost\n").expect("inv");
    let pb = parse_playbook(
        r#"
- name: Lineinfile workflow
  hosts: localhost
  tasks:
    - name: Seed config
      copy:
        content: |
          # config
          PORT=80
          DEBUG=true
        dest: /etc/service.env
      when: false
    - name: Ensure setting with regexp
      lineinfile:
        path: /etc/service.env
        regexp: "^PORT="
        line: "PORT=8443"
    - name: Remove DEBUG line
      lineinfile:
        path: /etc/service.env
        regexp: "^DEBUG="
        state: absent
    - name: Add Workers line
      lineinfile:
        path: /etc/service.env
        line: "WORKERS=4"
"#,
    )
    .expect("pb");

    fs::create_dir_all(tmp.path().join("etc")).expect("mkdir");
    fs::write(
        tmp.path().join("etc/service.env"),
        "# config\nPORT=80\nDEBUG=true\n",
    )
    .expect("seed");

    let opts = RunOptions {
        diff_mode: true,
        target_root: Some(tmp.path().to_path_buf()),
        ..Default::default()
    };

    let r1 = run_playbook(&inv, &pb, &opts).expect("r1");
    assert!(r1.succeeded());
    assert_eq!(r1.total_changed(), 3);
    let final_text = fs::read_to_string(tmp.path().join("etc/service.env")).expect("read");
    assert_eq!(final_text, "# config\nPORT=8443\nWORKERS=4\n");

    let r2 = run_playbook(&inv, &pb, &opts).expect("r2");
    assert!(r2.succeeded());
    assert_eq!(r2.total_changed(), 0);
}

#[test]
fn module_stat_and_conditional_workflow() {
    let tmp = TempDir::new().expect("tmp");
    let inv = parse_ini_inventory_full("[local]\nlocalhost\n").expect("inv");
    let pb = parse_playbook(
        r#"
- name: Stat check
  hosts: localhost
  tasks:
    - name: Check missing
      stat:
        path: /var/app/flag
      register: before_stat
    - name: Create flag if missing
      copy:
        content: "ready\n"
        dest: /var/app/flag
      when: not before_stat.stat.exists
    - name: Check present
      stat:
        path: /var/app/flag
      register: after_stat
    - name: Verify stat fields
      assert:
        that:
          - after_stat.stat.exists
          - after_stat.stat.isreg
          - after_stat.stat.size == 6
"#,
    )
    .expect("pb");

    let opts = RunOptions {
        target_root: Some(tmp.path().to_path_buf()),
        ..Default::default()
    };

    let r1 = run_playbook(&inv, &pb, &opts).expect("r1");
    assert!(r1.succeeded());
    assert_eq!(r1.total_changed(), 1);

    let r2 = run_playbook(&inv, &pb, &opts).expect("r2");
    assert!(r2.succeeded());
    assert_eq!(r2.total_changed(), 0);
}

#[test]
fn module_command_with_creates_and_check_mode() {
    let tmp = TempDir::new().expect("tmp");
    let inv = parse_ini_inventory_full("[local]\nlocalhost\n").expect("inv");
    let pb = parse_playbook(
        r#"
- name: Local command
  hosts: localhost
  tasks:
    - name: Echo greeting
      command: echo hello-ansible-rs
      register: out
      changed_when: false
    - name: Verify stdout
      assert:
        that:
          - out.rc == 0
          - out.stdout == 'hello-ansible-rs'
    - name: Guarded by creates
      shell: "echo ok > marker.txt"
      args:
        creates: /marker.txt
"#,
    )
    .expect("pb");

    let opts = RunOptions {
        target_root: Some(tmp.path().to_path_buf()),
        allow_commands: true,
        ..Default::default()
    };
    let r1 = run_playbook(&inv, &pb, &opts).expect("r1");
    assert!(r1.succeeded());
    assert_eq!(r1.total_changed(), 1);
    assert!(tmp.path().join("marker.txt").exists());

    let r2 = run_playbook(&inv, &pb, &opts).expect("r2");
    assert!(r2.succeeded());
    assert_eq!(r2.total_changed(), 0);
    assert_eq!(r2.tasks[2].status, TaskStatus::Skipped);
}

#[test]
fn sandbox_blocks_parent_directory_escape() {
    let tmp = TempDir::new().expect("tmp");
    let inv = parse_ini_inventory_full("[local]\nlocalhost\n").expect("inv");
    let pb = parse_playbook(
        r#"
- name: Escape attempt
  hosts: localhost
  tasks:
    - name: Bad path
      copy:
        content: evil
        dest: /../../outside.txt
"#,
    )
    .expect("pb");

    let opts = RunOptions {
        target_root: Some(tmp.path().to_path_buf()),
        ..Default::default()
    };
    assert!(run_playbook(&inv, &pb, &opts).is_err());
}

#[test]
fn fqcn_module_names_and_free_form_args() {
    let tmp = TempDir::new().expect("tmp");
    let inv = parse_ini_inventory_full("[local]\nlocalhost\n").expect("inv");
    let pb = parse_playbook(
        r#"
- name: FQCN and free-form
  hosts: localhost
  tasks:
    - name: Create directory via FQCN free-form
      ansible.builtin.file: path=/opt/demo state=directory mode=0755
    - name: Copy file via FQCN
      ansible.builtin.copy:
        content: "fqcn-ok\n"
        dest: /opt/demo/status.txt
"#,
    )
    .expect("pb");

    let opts = RunOptions {
        target_root: Some(tmp.path().to_path_buf()),
        ..Default::default()
    };
    let r1 = run_playbook(&inv, &pb, &opts).expect("r1");
    assert!(r1.succeeded());
    assert_eq!(r1.total_changed(), 2);

    let r2 = run_playbook(&inv, &pb, &opts).expect("r2");
    assert_eq!(r2.total_changed(), 0);
}

#[test]
fn handler_listen_topic_works() {
    let tmp = TempDir::new().expect("tmp");
    let inv = parse_ini_inventory_full("[local]\nlocalhost\n").expect("inv");
    let pb = parse_playbook(
        r#"
- name: Listen topic
  hosts: localhost
  tasks:
    - name: Change file
      copy:
        content: "v1\n"
        dest: /etc/app.cfg
      notify: "restart web stack"
  handlers:
    - name: restart nginx
      listen: "restart web stack"
      debug:
        msg: nginx restarted
    - name: restart php-fpm
      listen: "restart web stack"
      debug:
        msg: php restarted
"#,
    )
    .expect("pb");

    let opts = RunOptions {
        target_root: Some(tmp.path().to_path_buf()),
        ..Default::default()
    };
    let r1 = run_playbook(&inv, &pb, &opts).expect("r1");
    assert_eq!(r1.handlers_executed.len(), 2);
}

// =========================================================================
// 5. Proptest Fuzzing & Idempotency Invariants
// =========================================================================

proptest! {
    #[test]
    fn fuzz_ini_inventory_never_panics(s in ".*") {
        let _ = parse_ini_inventory_full(&s);
    }

    #[test]
    fn fuzz_yaml_inventory_never_panics(s in ".*") {
        let _ = parse_yaml_inventory(&s);
    }

    #[test]
    fn fuzz_host_range_never_panics(s in "[a-z0-9\\[\\]:._-]{0,40}") {
        let _ = expand_host_range(&s);
    }

    #[test]
    fn fuzz_jinja_template_never_panics(s in ".*") {
        let eng = TemplateEngine::new();
        let vars = BTreeMap::new();
        let _ = eng.render_str(&s, &vars);
    }

    #[test]
    fn fuzz_playbook_yaml_never_panics(s in ".*") {
        let _ = parse_playbook(&s);
    }

    #[test]
    fn prop_host_range_count_matches_bounds(start in 0u32..50, len in 0u32..50, stride in 1u32..5) {
        let end = start + len;
        let spec = format!("srv[{start}:{end}:{stride}].local");
        let expanded = expand_host_range(&spec).expect("valid range");
        let expected_len = ((end - start) / stride + 1) as usize;
        prop_assert_eq!(expanded.len(), expected_len);
    }

    #[test]
    fn prop_converged_local_playbook_is_always_idempotent(
        dir_name in "[a-z]{2,8}",
        file_name in "[a-z]{2,8}",
        body in "[a-zA-Z0-9 _=-]{1,40}",
        extra_key in "[A-Z]{2,6}",
        extra_val in "[a-z0-9]{1,12}",
        remove_absent in any::<bool>(),
    ) {
        let tmp = TempDir::new().expect("tmp");
        let inv = parse_ini_inventory_full("[local]\nlocalhost\n").expect("inv");
        let pb_yaml = format!(
r#"- name: Generated idempotent playbook
  hosts: localhost
  vars:
    cfg_val: "{extra_val}"
  tasks:
    - name: Ensure dir
      file:
        path: "/{dir_name}"
        state: directory
        mode: "0755"
    - name: Copy file
      copy:
        content: "{body}\n"
        dest: "/{dir_name}/{file_name}.txt"
        mode: "0644"
    - name: Render template
      template:
        src: "cfg.j2"
        dest: "/{dir_name}/rendered.conf"
    - name: Manage line
      lineinfile:
        path: "/{dir_name}/settings.env"
        regexp: "^{extra_key}="
        line: "{extra_key}={extra_val}"
        create: true
        state: {line_state}
"#,
            line_state = if remove_absent { "absent" } else { "present" }
        );

        let pb = parse_playbook(&pb_yaml).expect("valid generated playbook");
        let mut inline_files = BTreeMap::new();
        inline_files.insert("cfg.j2".to_string(), "BASE={{ cfg_val | upper }}\n".to_string());

        let opts = RunOptions {
            target_root: Some(tmp.path().to_path_buf()),
            inline_files,
            ..Default::default()
        };

        let run1 = run_playbook(&inv, &pb, &opts).expect("run 1");
        prop_assert!(run1.succeeded());

        // Invariant: running any converged local playbook a second time ALWAYS yields changed == 0!
        let run2 = run_playbook(&inv, &pb, &opts).expect("run 2");
        prop_assert!(run2.succeeded());
        prop_assert_eq!(run2.total_changed(), 0);
    }
}

// =========================================================================
// Pass 2 Unit & Property Tests: Vault, Roles, Includes, Facts, Parallel, SSH, New Modules
// =========================================================================

#[test]
fn vault_encrypt_decrypt_roundtrip_and_tamper_detection() {
    use ansible_rs_core::{
        decrypt_bytes, decrypt_string, encrypt_bytes, encrypt_string, is_vault_encrypted,
    };

    let secret = "super-secret-db-password-2026!\nline2: éàü";
    let pw = "correct-horse-battery-staple";

    let enc = encrypt_string(secret, pw).expect("encrypt");
    assert!(is_vault_encrypted(&enc));
    assert!(enc.starts_with("$ANSIBLE_VAULT;1.1;AES256\n"));

    let dec = decrypt_string(&enc, pw).expect("decrypt");
    assert_eq!(dec, secret);

    // Wrong password must fail HMAC verification cleanly.
    assert!(decrypt_string(&enc, "wrong-password").is_err());

    // Tampered ciphertext must fail HMAC verification cleanly.
    let mut tampered = enc.clone();
    if let Some(last) = tampered.pop() {
        let alt = if last == 'a' { 'b' } else { 'a' };
        tampered.push(alt);
    }
    assert!(decrypt_string(&tampered, pw).is_err());

    // Binary payload including 0-byte, 16-byte exact block boundary, and arbitrary bytes.
    for len in [0usize, 1, 15, 16, 17, 32, 63, 64, 100] {
        let payload: Vec<u8> = (0..len).map(|i| (i as u8).wrapping_mul(37)).collect();
        let enc_b = encrypt_bytes(&payload, pw).expect("encrypt bytes");
        let dec_b = decrypt_bytes(&enc_b, pw).expect("decrypt bytes");
        assert_eq!(dec_b, payload);
    }
}

#[test]
fn vault_inline_yaml_tag_in_inventory_and_playbook() {
    use ansible_rs_core::{encrypt_string, parse_inventory_with_vault, parse_playbook_with_vault};

    let pw = "vault-pass-42";
    let enc_db = encrypt_string("p@ssw0rd_db", pw).expect("enc");
    let enc_api = encrypt_string("tok_live_999", pw).expect("enc");

    let indent = |s: &str| -> String {
        s.lines()
            .map(|l| format!("          {l}"))
            .collect::<Vec<_>>()
            .join("\n")
    };

    let inv_yaml = format!(
        "all:\n  hosts:\n    localhost:\n      db_pass: !vault |\n{}\n",
        indent(&enc_db)
    );
    // Without password, parsing inline !vault must return a typed error.
    assert!(parse_inventory_with_vault(&inv_yaml, None).is_err());

    let inv = parse_inventory_with_vault(&inv_yaml, Some(pw)).expect("inv");
    assert_eq!(
        inv.inventory_vars_for_host("localhost")["db_pass"],
        json!("p@ssw0rd_db")
    );

    let pb_yaml = format!(
        "- name: Vault inline test\n  hosts: localhost\n  vars:\n    api_token: !vault |\n{}\n  tasks:\n    - name: Verify decrypted vars\n      assert:\n        that:\n          - db_pass == 'p@ssw0rd_db'\n          - api_token == 'tok_live_999'\n",
        indent(&enc_api)
    );
    let pb = parse_playbook_with_vault(&pb_yaml, Some(pw)).expect("pb");
    let report = run_playbook(&inv, &pb, &RunOptions::default()).expect("run");
    assert!(report.succeeded());
    assert_eq!(report.recap["localhost"].ok, 1);
}

#[test]
fn roles_precedence_templates_and_handlers() {
    let tmp = TempDir::new().expect("tmp");
    let inv = parse_ini_inventory_full("[web]\nlocalhost inv_override=from_inv\n").expect("inv");

    let mut inline_files = BTreeMap::new();
    inline_files.insert(
        "roles/nginx/defaults/main.yml".to_string(),
        "port: 80\ninv_override: from_default\nrole_var_wins: from_default\n".to_string(),
    );
    inline_files.insert(
        "roles/nginx/vars/main.yml".to_string(),
        "role_var_wins: from_role_vars\n".to_string(),
    );
    inline_files.insert(
        "roles/nginx/templates/nginx.conf.j2".to_string(),
        "port={{ port }}\ninv={{ inv_override }}\nrv={{ role_var_wins }}\nparam={{ role_param }}\n"
            .to_string(),
    );
    inline_files.insert(
        "roles/nginx/tasks/main.yml".to_string(),
        r#"
- name: Deploy nginx config from role template
  template:
    src: nginx.conf.j2
    dest: /etc/nginx/nginx.conf
  notify: reload nginx
"#
        .to_string(),
    );
    inline_files.insert(
        "roles/nginx/handlers/main.yml".to_string(),
        r#"
- name: reload nginx
  debug:
    msg: "reloaded nginx on port {{ port }}"
"#
        .to_string(),
    );

    let pb = parse_playbook(
        r#"
- name: Apply nginx role
  hosts: web
  vars:
    role_var_wins: from_play_vars
  roles:
    - role: nginx
      vars:
        role_param: custom_param
"#,
    )
    .expect("pb");

    let opts = RunOptions {
        target_root: Some(tmp.path().to_path_buf()),
        base_dir: Some(tmp.path().to_path_buf()),
        inline_files,
        ..Default::default()
    };

    let rep = run_playbook(&inv, &pb, &opts).expect("run");
    assert!(rep.succeeded());
    assert_eq!(rep.handlers_executed.len(), 1);
    assert_eq!(rep.handlers_executed[0].task, "reload nginx");
    let rendered = fs::read_to_string(tmp.path().join("etc/nginx/nginx.conf")).expect("read");
    assert_eq!(
        rendered,
        "port=80\ninv=from_inv\nrv=from_role_vars\nparam=custom_param\n"
    );
}

#[test]
fn include_tasks_and_import_tasks_with_vars_when_and_loop() {
    let tmp = TempDir::new().expect("tmp");
    let inv = parse_ini_inventory_full("[all]\nlocalhost\n").expect("inv");

    let mut inline_files = BTreeMap::new();
    inline_files.insert(
        "static_part.yml".to_string(),
        "- name: Imported copy\n  copy:\n    content: \"static={{ tag_val }}\\n\"\n    dest: /out/static.txt\n"
            .to_string(),
    );
    inline_files.insert(
        "dynamic_part.yml".to_string(),
        "- name: Write loop item file\n  copy:\n    content: \"svc={{ svc_item }}\\n\"\n    dest: \"/out/{{ svc_item }}.txt\"\n"
            .to_string(),
    );

    let pb = parse_playbook(
        r#"
- name: Include and import tasks
  hosts: localhost
  tasks:
    - import_tasks: static_part.yml
      vars:
        tag_val: imported_ok
    - include_tasks: dynamic_part.yml
      loop:
        - api
        - worker
      loop_control:
        loop_var: svc_item
      when: svc_item != 'skip_me'
    - include_tasks: dynamic_part.yml
      vars:
        svc_item: skipped_one
      when: false
"#,
    )
    .expect("pb");

    let opts = RunOptions {
        target_root: Some(tmp.path().to_path_buf()),
        base_dir: Some(tmp.path().to_path_buf()),
        inline_files,
        ..Default::default()
    };
    let rep = run_playbook(&inv, &pb, &opts).expect("run");
    assert!(rep.succeeded());
    assert_eq!(
        fs::read_to_string(tmp.path().join("out/static.txt")).expect("read"),
        "static=imported_ok\n"
    );
    assert_eq!(
        fs::read_to_string(tmp.path().join("out/api.txt")).expect("read"),
        "svc=api\n"
    );
    assert_eq!(
        fs::read_to_string(tmp.path().join("out/worker.txt")).expect("read"),
        "svc=worker\n"
    );
    assert!(!tmp.path().join("out/skipped_one.txt").exists());
}

#[test]
fn gather_facts_populates_real_local_ansible_facts() {
    let inv = parse_ini_inventory_full("[all]\nlocalhost\n").expect("inv");
    let pb = parse_playbook(
        r#"
- name: Gather facts check
  hosts: localhost
  gather_facts: true
  tasks:
    - name: Verify core facts exist
      assert:
        that:
          - ansible_facts.os_family is defined
          - ansible_facts.distribution is defined
          - ansible_facts.architecture is defined
          - ansible_facts.hostname is defined
          - ansible_facts.processor_vcpus >= 1
          - ansible_facts.env is defined
          - ansible_facts.date_time.year | length == 4
          - ansible_os_family == ansible_facts.os_family
"#,
    )
    .expect("pb");

    let rep = run_playbook(&inv, &pb, &RunOptions::default()).expect("run");
    assert!(rep.succeeded(), "report: {rep:?}");
    assert_eq!(rep.recap["localhost"].ok, 2);
}

#[test]
fn parallel_forks_execution_is_deterministic_across_hosts() {
    let inv = parse_ini_inventory_full("[fleet]\nnode[01:20] tier=prod\n").expect("inv");
    let pb = parse_playbook(
        r#"
- name: Parallel fleet run
  hosts: fleet
  tasks:
    - name: Compute host fact
      set_fact:
        label: "{{ inventory_hostname }}-{{ tier }}"
    - name: Emit host greeting
      debug:
        msg: "hello {{ label }}"
"#,
    )
    .expect("pb");

    let opts_serial = RunOptions {
        forks: 1,
        ..Default::default()
    };
    let opts_parallel = RunOptions {
        forks: 8,
        ..Default::default()
    };

    let rep_serial = run_playbook(&inv, &pb, &opts_serial).expect("serial");
    let rep_parallel = run_playbook(&inv, &pb, &opts_parallel).expect("parallel");
    assert!(rep_parallel.succeeded());
    assert_eq!(rep_serial.recap, rep_parallel.recap);
    assert_eq!(rep_serial.tasks, rep_parallel.tasks);
    assert_eq!(rep_serial.host_facts, rep_parallel.host_facts);
}

#[test]
fn ssh_transport_config_wrapping_and_mock_execution() {
    use ansible_rs_core::{MockSshTransport, SshConfig, SshTransport, Transport};
    use std::path::Path;

    let mut vars = BTreeMap::new();
    vars.insert("ansible_host".to_string(), json!("10.20.30.40"));
    vars.insert("ansible_port".to_string(), json!(2222));
    vars.insert("ansible_user".to_string(), json!("deploy"));
    vars.insert(
        "ansible_ssh_private_key_file".to_string(),
        json!("/home/deploy/.ssh/id_ed25519"),
    );

    let cfg = SshConfig::from_host_vars("web01", &vars, Path::new("/tmp/cp"));
    let ssh_args = cfg.build_ssh_args("uptime");
    assert!(ssh_args.contains(&"ControlMaster=auto".to_string()));
    assert!(ssh_args.contains(&"ControlPersist=60s".to_string()));
    assert!(ssh_args.contains(&"2222".to_string()));
    assert!(ssh_args.contains(&"deploy@10.20.30.40".to_string()));
    assert!(ssh_args.contains(&"/home/deploy/.ssh/id_ed25519".to_string()));

    let sudo_cmd = SshTransport::wrap_remote_command(
        "systemctl reload nginx",
        Some(Path::new("/etc/nginx")),
        true,
        Some("root"),
    );
    assert!(sudo_cmd.starts_with("sudo -n -u 'root' sh -c "));
    assert!(sudo_cmd.contains("/etc/nginx"));

    let mock = MockSshTransport::new();
    mock.write_file(
        Path::new("/etc/app.conf"),
        b"port=8080\n",
        Some(0o640),
        true,
        Some("root"),
    )
    .expect("write");
    let got = mock
        .read_file(Path::new("/etc/app.conf"), true, Some("root"))
        .expect("read");
    assert_eq!(got.as_deref(), Some(b"port=8080\n".as_slice()));
    let cmds = mock.recorded();
    assert_eq!(cmds.len(), 1);
    assert!(cmds[0].contains("base64 -d"));
    assert!(cmds[0].contains("chmod -- 0640 "));
}

#[test]
fn modules_replace_blockinfile_ini_file_tempfile_fail_and_uri() {
    use std::io::{Read, Write};
    use std::net::TcpListener;

    // Spin up a tiny ephemeral local HTTP server for the `uri` module test.
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = listener.local_addr().expect("addr");
    let server_handle = std::thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let mut buf = [0u8; 2048];
            let _ = stream.read(&mut buf);
            let body = r#"{"status":"ok","version":2}"#;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(resp.as_bytes());
            let _ = stream.flush();
        }
    });

    let tmp = TempDir::new().expect("tmp");
    fs::write(tmp.path().join("hosts.txt"), "host=old1\nhost=old2\n").expect("write");
    fs::write(tmp.path().join("cfg.txt"), "header\n").expect("write");

    let inv = parse_ini_inventory_full("[all]\nlocalhost\n").expect("inv");
    let pb = parse_playbook(&format!(
        r#"
- name: New core modules test
  hosts: localhost
  tasks:
    - name: Replace all host entries
      replace:
        path: /hosts.txt
        regexp: "^host=(.+)$"
        replace: "host=new_\\1"
    - name: Manage blockinfile
      blockinfile:
        path: /cfg.txt
        block: |
          k1=v1
          k2=v2
    - name: Manage ini_file
      ini_file:
        path: /app.ini
        section: server
        option: port
        value: "8080"
        create: true
    - name: Create tempfile
      tempfile:
        state: file
        prefix: test_
        suffix: .tmp
      register: tf
    - name: Fetch local HTTP endpoint via uri
      uri:
        url: "http://127.0.0.1:{}/health"
        method: GET
        return_content: true
        status_code: [200]
      register: http_res
    - name: Verify uri JSON and tempfile
      assert:
        that:
          - http_res.status == 200
          - http_res.json.status == 'ok'
          - http_res.json.version == 2
          - tf.path is defined
    - name: Test fail inside block rescue
      block:
        - name: Trigger explicit fail
          fail:
            msg: "controlled failure"
      rescue:
        - name: Capture failed task info
          set_fact:
            rescued_msg: "{{{{ ansible_failed_result.msg }}}}"
"#,
        addr.port()
    ))
    .expect("pb");

    let opts = RunOptions {
        target_root: Some(tmp.path().to_path_buf()),
        base_dir: Some(tmp.path().to_path_buf()),
        diff_mode: true,
        ..Default::default()
    };
    let rep = run_playbook(&inv, &pb, &opts).expect("run");
    let _ = server_handle.join();

    assert!(rep.succeeded(), "report: {rep:?}");
    assert_eq!(rep.recap["localhost"].rescued, 1);
    assert_eq!(
        rep.host_facts["localhost"]["rescued_msg"],
        json!("controlled failure")
    );
    assert_eq!(
        fs::read_to_string(tmp.path().join("hosts.txt")).expect("read"),
        "host=new_old1\nhost=new_old2\n"
    );
    assert_eq!(
        fs::read_to_string(tmp.path().join("cfg.txt")).expect("read"),
        "header\n# BEGIN ANSIBLE MANAGED BLOCK\nk1=v1\nk2=v2\n# END ANSIBLE MANAGED BLOCK\n"
    );
    assert_eq!(
        fs::read_to_string(tmp.path().join("app.ini")).expect("read"),
        "\n[server]\nport = 8080\n"
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]
    #[test]
    fn prop_vault_roundtrip_arbitrary_bytes(
        data in proptest::collection::vec(any::<u8>(), 0..256),
        pw in "[a-zA-Z0-9_!@#$%^&*()-]{1,32}"
    ) {
        let enc = ansible_rs_core::encrypt_bytes(&data, &pw).expect("encrypt");
        let dec = ansible_rs_core::decrypt_bytes(&enc, &pw).expect("decrypt");
        prop_assert_eq!(dec, data);
    }

    #[test]
    fn fuzz_vault_decrypt_never_panics(input in ".*", pw in "[a-zA-Z0-9]{1,16}") {
        let _ = ansible_rs_core::decrypt_bytes(&input, &pw);
    }

    #[test]
    fn prop_shell_escape_roundtrips_verbatim_through_posix_sh(
        s in "[^\0]{0,80}"
    ) {
        let escaped = ansible_rs_core::shell_escape(&s);
        let cmd = format!("printf '%s' {escaped}");
        let out = std::process::Command::new("sh")
            .arg("-c")
            .arg(&cmd)
            .output()
            .expect("sh");
        prop_assert!(out.status.success());
        prop_assert_eq!(out.stdout, s.as_bytes());
    }
}

// =========================================================================
// Adversarial Security, Vault/no_log, SSH Quoting, and Parity Regressions
// =========================================================================

#[test]
fn ssh_option_injection_and_adversarial_posix_quoting_safety() {
    use ansible_rs_core::{LocalTransport, SshConfig, SshTransport, Transport};
    use std::path::Path;

    // 1. SshConfig must insert `--` before target to block `-oProxyCommand=...` option injection.
    let mut hostile_vars = BTreeMap::new();
    hostile_vars.insert("ansible_host".to_string(), json!("-oProxyCommand=id"));
    hostile_vars.insert(
        "ansible_ssh_common_args".to_string(),
        json!("-o StrictHostKeyChecking=no -o 'ProxyCommand=ssh -W %h:%p bastion'"),
    );
    let cfg = SshConfig::from_host_vars("evil", &hostile_vars, Path::new("/tmp/cp"));
    let ssh_args = cfg.build_ssh_args("echo ok");
    let dash_pos = ssh_args
        .iter()
        .position(|a| a == "--")
        .expect("missing `--` option terminator before ssh target");
    assert_eq!(
        ssh_args.get(dash_pos + 1).map(String::as_str),
        Some("-oProxyCommand=id")
    );
    assert!(ssh_args.contains(&"ProxyCommand=ssh -W %h:%p bastion".to_string()));

    let sftp_args = cfg.build_sftp_args();
    let sftp_dash = sftp_args
        .iter()
        .position(|a| a == "--")
        .expect("missing `--` before sftp target");
    assert_eq!(
        sftp_args.get(sftp_dash + 1).map(String::as_str),
        Some("-oProxyCommand=id")
    );

    // 2. Hostile paths with single/double quotes, $(), backticks, newlines, spaces, UTF-8, leading dashes.
    let tmp = TempDir::new().expect("tmp");
    let canary = tmp.path().join("PWNED_CANARY");
    let canary_str = canary.display().to_string();
    let hostile_dir = tmp.path().join("dir with 'quotes' \"dbl\" café");
    let hostile_file = hostile_dir.join(format!(
        "-rf_it's_$(touch {canary_str})_`touch {canary_str}`_\n_日本語.txt"
    ));
    let payload = format!(
        "body 'single' \"double\" $(touch {canary_str}) `touch {canary_str}`\ncafé 日本語\n"
    );

    // Verify build_base64_write_command & build_stdin_write_command use `--` and pre-mv chmod (no TOCTOU).
    let b64_cmd =
        SshTransport::build_base64_write_command(&hostile_file, payload.as_bytes(), Some(0o600));
    assert!(b64_cmd.contains("umask 077"));
    assert!(b64_cmd.contains("chmod -- 0600 "));
    assert!(b64_cmd.contains("mv -f -- "));
    assert!(
        b64_cmd.find("chmod -- 0600 ").expect("chmod") < b64_cmd.find("mv -f -- ").expect("mv"),
        "chmod must happen BEFORE atomic mv to prevent TOCTOU secret leak"
    );

    // Execute generated write/stat/chmod/touch/rm commands for real via LocalTransport sh -c!
    let local = LocalTransport;
    local
        .mkdir_all(&hostile_dir, Some(0o755), false, None)
        .expect("mkdir hostile");
    let wr_res = local
        .exec_command(&b64_cmd, None, false, None)
        .expect("exec write");
    assert_eq!(wr_res.rc, 0, "stderr: {}", wr_res.stderr);
    assert!(!canary.exists(), "command injection occurred!");

    let st = local
        .stat_path(&hostile_file, true, false, None)
        .expect("stat hostile");
    assert!(st.exists && st.isreg);
    assert_eq!(st.mode.as_deref(), Some("0600"));
    assert_eq!(st.size, payload.len() as u64);

    local
        .set_mode(&hostile_file, 0o640, false, None)
        .expect("chmod hostile");
    let st2 = local
        .stat_path(&hostile_file, false, false, None)
        .expect("stat2");
    assert_eq!(st2.mode.as_deref(), Some("0640"));

    // Leading-dash filename with touch, symlink, and remove_path
    let dash_file = tmp.path().join("-rf");
    local
        .touch(&dash_file, Some(0o600), false, None)
        .expect("touch -rf");
    assert!(local.path_exists(&dash_file, false, None).expect("exists"));
    local.remove_path(&dash_file, false, None).expect("rm -rf");
    assert!(!local.path_exists(&dash_file, false, None).expect("gone"));

    // NUL byte rejection in SSH transport
    assert!(local
        .path_exists(Path::new("/tmp/bad\0path"), false, None)
        .is_err());
    assert!(local
        .exec_argv(&["echo".into(), "bad\0arg".into()], None, false, None)
        .is_err());
    assert!(!canary.exists(), "command injection canary was created!");
}

#[test]
fn vault_adversarial_tamper_truncation_headers_empty_and_binary() {
    use ansible_rs_core::{decrypt_bytes, decrypt_string, encrypt_bytes};

    let pw = "strong-vault-pass";

    // 1. Empty plaintext roundtrip
    let enc_empty = encrypt_bytes(b"", pw).expect("enc empty");
    assert_eq!(decrypt_bytes(&enc_empty, pw).expect("dec empty"), b"");
    assert_eq!(decrypt_string(&enc_empty, pw).expect("dec str empty"), "");

    // 2. Non-UTF-8 binary plaintext roundtrip
    let bin = vec![
        0x00, 0x01, 0xfe, 0xff, 0x80, 0x89, 0x50, 0x4e, 0x47, 0x00, 0xff,
    ];
    let enc_bin = encrypt_bytes(&bin, pw).expect("enc bin");
    assert_eq!(decrypt_bytes(&enc_bin, pw).expect("dec bin"), bin);
    assert!(decrypt_string(&enc_bin, pw).is_err());

    // 3. Wrong password & empty password
    assert!(decrypt_bytes(&enc_bin, "wrong").is_err());
    assert!(decrypt_bytes(&enc_bin, "").is_err());
    assert!(encrypt_bytes(b"x", "").is_err());

    // 4. Truncated hex body & odd-length hex
    let mut truncated = enc_bin.clone();
    truncated.truncate(truncated.len() - 10);
    assert!(decrypt_bytes(&truncated, pw).is_err());
    let mut odd_hex = enc_bin.trim_end().to_string();
    odd_hex.pop();
    assert!(decrypt_bytes(&odd_hex, pw).is_err());

    // 5. Malformed headers (1.1 with extra field, 1.2 without vault_id, unknown cipher/version)
    let body: String = enc_bin.lines().skip(1).collect::<Vec<_>>().join("\n");
    assert!(decrypt_bytes(&format!("$ANSIBLE_VAULT;1.1;AES256;extra\n{body}"), pw).is_err());
    assert!(decrypt_bytes(&format!("$ANSIBLE_VAULT;1.2;AES256\n{body}"), pw).is_err());
    assert!(decrypt_bytes(&format!("$ANSIBLE_VAULT;1.2;AES256;\n{body}"), pw).is_err());
    assert!(decrypt_bytes(&format!("$ANSIBLE_VAULT;1.2;AES256;myid\n{body}"), pw).is_ok());
    assert!(decrypt_bytes(&format!("$ANSIBLE_VAULT;9.9;AES256\n{body}"), pw).is_err());
    assert!(decrypt_bytes(&format!("$ANSIBLE_VAULT;1.1;DES\n{body}"), pw).is_err());
}

#[test]
fn no_log_redacts_decrypted_vault_secrets_from_all_report_fields() {
    use ansible_rs_core::{encrypt_string, parse_playbook_with_vault};

    let tmp = TempDir::new().expect("tmp");
    let pw = "secret-vault-pw";
    let secret_val = "TOP_SECRET_CREDENTIAL_XYZ_98765";
    let enc = encrypt_string(secret_val, pw).expect("enc");
    let indented: String = enc
        .lines()
        .map(|l| format!("      {l}"))
        .collect::<Vec<_>>()
        .join("\n");

    let inv = parse_ini_inventory_full("[local]\nlocalhost\n").expect("inv");
    let pb_yaml = format!(
        r#"- name: Secret redaction test
  hosts: localhost
  gather_facts: false
  vars:
    vault_tok: !vault |
{indented}
  tasks:
    - name: Set secret fact
      set_fact:
        my_secret_fact: "{{{{ vault_tok }}}}"
      no_log: true
    - name: Debug secret
      debug:
        msg: "secret={{{{ my_secret_fact }}}}"
      register: dbg_secret
      no_log: true
    - name: Copy secret with diff enabled
      copy:
        content: "TOKEN={{{{ my_secret_fact }}}}\n"
        dest: /out/secret.env
        mode: "0600"
      no_log: true
    - name: Loop secret items
      debug:
        msg: "item={{{{ item }}}}"
      loop:
        - "{{{{ vault_tok }}}}"
      no_log: true
    - name: Failing task with secret in msg under no_log
      fail:
        msg: "leaked={{{{ vault_tok }}}}"
      no_log: true
      ignore_errors: true
"#
    );

    let pb = parse_playbook_with_vault(&pb_yaml, Some(pw)).expect("parse pb");
    let opts = RunOptions {
        diff_mode: true,
        target_root: Some(tmp.path().to_path_buf()),
        vault_password: Some(pw.to_string()),
        ..Default::default()
    };

    let report = run_playbook(&inv, &pb, &opts).expect("run");
    assert!(report.succeeded());
    let serialized = serde_json::to_string(&report).expect("serialize");
    assert!(
        !serialized.contains(secret_val),
        "secret leaked into PlaybookReport JSON: {serialized}"
    );
    // The real decrypted secret MUST still have been written to disk!
    assert_eq!(
        fs::read_to_string(tmp.path().join("out/secret.env")).expect("read"),
        format!("TOKEN={secret_val}\n")
    );
}

#[test]
fn precedence_set_fact_vs_task_vars_and_extra_vars_including_loop() {
    let inv = parse_ini_inventory_full("[web]\nlocalhost v=from_host\n").expect("inv");
    let pb = parse_playbook(
        r#"
- name: Precedence check
  hosts: web
  gather_facts: false
  vars:
    v_fact: from_play
    v_extra: from_play
    chain_a: "{{ chain_b }}"
    chain_b: "{{ chain_c }}"
    chain_c: resolved_ok
  tasks:
    - name: Set facts
      set_fact:
        v_fact: from_set_fact
        v_extra: from_set_fact
    - name: Looped set_fact must not override extra_vars
      set_fact:
        v_extra: "loop_{{ item }}"
      loop: [a, b]
    - name: Assert precedence with task vars
      assert:
        that:
          - v_fact == 'from_set_fact'
          - v_extra == 'from_extra'
          - v_task_only == 'from_task'
          - chain_a == 'resolved_ok'
      vars:
        v_fact: from_task
        v_extra: from_task
        v_task_only: from_task
"#,
    )
    .expect("pb");

    let mut extra_vars = BTreeMap::new();
    extra_vars.insert("v_extra".to_string(), json!("from_extra"));
    let opts = RunOptions {
        extra_vars,
        ..Default::default()
    };
    let report = run_playbook(&inv, &pb, &opts).expect("run");
    assert!(report.succeeded(), "report: {report:?}");
}

#[test]
fn block_rescue_failure_recap_and_include_vars_inside_block() {
    let tmp = TempDir::new().expect("tmp");
    let inv = parse_ini_inventory_full("[local]\nlocalhost\n").expect("inv");
    let mut inline_files = BTreeMap::new();
    inline_files.insert(
        "extra.yml".to_string(),
        "loaded_in_block: yes_ok\n".to_string(),
    );

    let pb = parse_playbook(
        r#"
- name: Include vars inside block and rescue failure recap
  hosts: localhost
  gather_facts: false
  tasks:
    - name: Block with include_vars
      block:
        - include_vars: extra.yml
        - assert:
            that:
              - loaded_in_block == 'yes_ok'
    - name: Block where rescue also fails
      block:
        - fail: { msg: "block boom" }
      rescue:
        - fail: { msg: "rescue boom" }
      always:
        - copy:
            content: "always_ran\n"
            dest: /out/always.txt
"#,
    )
    .expect("pb");

    let opts = RunOptions {
        target_root: Some(tmp.path().to_path_buf()),
        inline_files,
        ..Default::default()
    };
    let report = run_playbook(&inv, &pb, &opts).expect("run");
    assert!(!report.succeeded());
    // Upstream ansible-core recap when block fails AND rescue fails: failed=1, rescued=1!
    assert_eq!(report.recap["localhost"].failed, 1);
    assert_eq!(report.recap["localhost"].rescued, 1);
    assert_eq!(
        fs::read_to_string(tmp.path().join("out/always.txt")).expect("read"),
        "always_ran\n"
    );
}

#[test]
fn module_replace_backup_and_scoping_idempotent() {
    let tmp = TempDir::new().expect("tmp");
    let inv = parse_ini_inventory_full("[local]\nlocalhost\n").expect("inv");
    fs::create_dir_all(tmp.path().join("etc")).expect("mkdir");
    fs::write(
        tmp.path().join("etc/service.conf"),
        "top=old\n# BEGIN\nworker=old\nport=80\n# END\nbottom=old\n",
    )
    .expect("seed");

    let pb = parse_playbook(
        r##"
- name: Replace with after/before and backup
  hosts: localhost
  gather_facts: false
  tasks:
    - name: Scoped replace with backup
      ansible.builtin.replace:
        path: /etc/service.conf
        after: "# BEGIN"
        before: "# END"
        regexp: "^worker=old$"
        replace: "worker=new"
        backup: true
      register: rep_out
    - name: Verify backup_file returned
      assert:
        that:
          - rep_out.changed
          - rep_out.backup_file is defined
          - rep_out.backup_file is search('service\.conf\.\d+\.')
"##,
    )
    .expect("pb");

    let opts = RunOptions {
        target_root: Some(tmp.path().to_path_buf()),
        diff_mode: true,
        ..Default::default()
    };
    let rep1 = run_playbook(&inv, &pb, &opts).expect("run1");
    assert!(rep1.succeeded(), "rep1: {rep1:?}");
    assert_eq!(rep1.total_changed(), 1);
    assert_eq!(
        fs::read_to_string(tmp.path().join("etc/service.conf")).expect("read"),
        "top=old\n# BEGIN\nworker=new\nport=80\n# END\nbottom=old\n"
    );

    // Run 2 without asserting changed==true: verify idempotency
    let pb2 = parse_playbook(
        r##"
- name: Idempotent replace
  hosts: localhost
  gather_facts: false
  tasks:
    - name: Scoped replace
      ansible.builtin.replace:
        path: /etc/service.conf
        after: "# BEGIN"
        before: "# END"
        regexp: "^worker=old$"
        replace: "worker=new"
        backup: true
"##,
    )
    .expect("pb2");
    let rep2 = run_playbook(&inv, &pb2, &opts).expect("run2");
    assert!(rep2.succeeded());
    assert_eq!(rep2.total_changed(), 0);
}

#[test]
fn module_unarchive_zip_and_strict_zip_slip_rejection() {
    let tmp = TempDir::new().expect("tmp");
    let inv = parse_ini_inventory_full("[local]\nlocalhost\n").expect("inv");
    fs::create_dir_all(tmp.path().join("archives")).expect("mkdir");
    fs::create_dir_all(tmp.path().join("opt/safe")).expect("mkdir");

    // Create both a valid .zip and a malicious zip-slip .zip using python3 stdlib zipfile
    let py_script = r#"
import sys, zipfile
root = sys.argv[1]
with zipfile.ZipFile(root + '/archives/good.zip', 'w') as zf:
    zf.writestr('sub/hello.txt', 'hello-from-zip\n')
with zipfile.ZipFile(root + '/archives/evil.zip', 'w') as zf:
    zf.writestr('../../pwned.txt', 'should-never-be-written\n')
"#;
    let st = std::process::Command::new("python3")
        .args(["-c", py_script])
        .arg(tmp.path())
        .status()
        .expect("python3");
    assert!(st.success());

    let pb = parse_playbook(
        r#"
- name: Unarchive valid zip and reject zip-slip
  hosts: localhost
  gather_facts: false
  tasks:
    - name: Extract valid zip
      ansible.builtin.unarchive:
        src: /archives/good.zip
        dest: /opt/safe
        remote_src: true
    - name: Attempt zip-slip extraction
      ansible.builtin.unarchive:
        src: /archives/evil.zip
        dest: /opt/safe
        remote_src: true
      register: evil_res
      ignore_errors: true
    - name: Verify zip-slip rejected
      assert:
        that:
          - evil_res.failed
          - evil_res.msg is search('zip-slip|traversal')
"#,
    )
    .expect("pb");

    let opts = RunOptions {
        target_root: Some(tmp.path().to_path_buf()),
        base_dir: Some(tmp.path().to_path_buf()),
        ..Default::default()
    };
    let rep = run_playbook(&inv, &pb, &opts).expect("run");
    assert!(rep.succeeded(), "rep: {rep:?}");
    assert_eq!(
        fs::read_to_string(tmp.path().join("opt/safe/sub/hello.txt")).expect("read"),
        "hello-from-zip\n"
    );
    assert!(!tmp.path().join("pwned.txt").exists());
}

#[test]
fn module_get_url_ssrf_and_path_traversal_guards() {
    let tmp = TempDir::new().expect("tmp");
    let inv = parse_ini_inventory_full("[local]\nlocalhost\n").expect("inv");
    fs::create_dir_all(tmp.path().join("out")).expect("mkdir");

    let pb = parse_playbook(
        r#"
- name: get_url SSRF and scheme guards
  hosts: localhost
  gather_facts: false
  tasks:
    - name: Block cloud metadata SSRF
      ansible.builtin.get_url:
        url: "http://169.254.169.254/latest/meta-data/"
        dest: /out/meta.txt
      register: ssrf_res
      ignore_errors: true
    - name: Block file scheme
      ansible.builtin.get_url:
        url: "file:///etc/passwd"
        dest: /out/passwd.txt
      register: scheme_res
      ignore_errors: true
    - name: Block URL path traversal into dest dir
      ansible.builtin.get_url:
        url: "http://127.0.0.1:9/../../etc/evil.txt"
        dest: /out/
      register: trav_res
      ignore_errors: true
    - name: Assert all rejected
      assert:
        that:
          - ssrf_res.failed
          - scheme_res.failed
          - trav_res.failed
"#,
    )
    .expect("pb");

    let opts = RunOptions {
        target_root: Some(tmp.path().to_path_buf()),
        ..Default::default()
    };
    let rep = run_playbook(&inv, &pb, &opts).expect("run");
    assert!(rep.succeeded(), "rep: {rep:?}");
    assert!(!tmp.path().join("out/meta.txt").exists());
    assert!(!tmp.path().join("out/passwd.txt").exists());
}

#[test]
fn module_wait_for_tcp_port_and_file_regex_and_timeout() {
    let tmp = TempDir::new().expect("tmp");
    let inv = parse_ini_inventory_full("[local]\nlocalhost\n").expect("inv");
    fs::create_dir_all(tmp.path().join("var")).expect("mkdir");
    fs::write(
        tmp.path().join("var/app.log"),
        "booting...\nREADY port=8443\n",
    )
    .expect("log");

    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().expect("addr").port();

    let pb = parse_playbook(&format!(
        r#"
- name: wait_for TCP port, file regex, and bounded timeout
  hosts: localhost
  gather_facts: false
  tasks:
    - name: Wait for open TCP port
      ansible.builtin.wait_for:
        host: 127.0.0.1
        port: {port}
        state: started
        timeout: 3
      register: wf_port
    - name: Wait for file regex match
      ansible.builtin.wait_for:
        path: /var/app.log
        search_regex: 'READY port=(?P<p>\d+)'
        timeout: 3
      register: wf_file
    - name: Wait for missing file times out cleanly
      ansible.builtin.wait_for:
        path: /var/never_created.flag
        timeout: 0.1
        sleep: 0.02
      register: wf_timeout
      ignore_errors: true
    - name: Assert results
      assert:
        that:
          - not wf_port.changed
          - not wf_file.changed
          - wf_file.match_groupdict.p == '8443'
          - wf_timeout.failed
"#
    ))
    .expect("pb");

    let opts = RunOptions {
        target_root: Some(tmp.path().to_path_buf()),
        ..Default::default()
    };
    let rep = run_playbook(&inv, &pb, &opts).expect("run");
    drop(listener);
    assert!(rep.succeeded(), "rep: {rep:?}");
    assert_eq!(rep.total_changed(), 0);
}

#[test]
fn module_cron_managed_block_add_update_disable_absent_idempotent() {
    let tmp = TempDir::new().expect("tmp");
    let inv = parse_ini_inventory_full("[local]\nlocalhost\n").expect("inv");

    let pb = parse_playbook(
        r#"
- name: Cron lifecycle
  hosts: localhost
  gather_facts: false
  tasks:
    - name: Add nightly backup
      ansible.builtin.cron:
        name: "nightly backup"
        minute: "30"
        hour: "2"
        user: "deploy"
        job: "/usr/local/bin/backup.sh"
        cron_file: /etc/cron.d/app_jobs
    - name: Add disabled reboot job
      ansible.builtin.cron:
        name: "boot init"
        special_time: "reboot"
        user: "deploy"
        job: "/usr/local/bin/init.sh"
        disabled: true
        cron_file: /etc/cron.d/app_jobs
    - name: Remove nonexistent job (no change)
      ansible.builtin.cron:
        name: "never_existed"
        state: absent
        cron_file: /etc/cron.d/app_jobs
"#,
    )
    .expect("pb");

    let opts = RunOptions {
        target_root: Some(tmp.path().to_path_buf()),
        diff_mode: true,
        ..Default::default()
    };
    let rep1 = run_playbook(&inv, &pb, &opts).expect("run1");
    assert!(rep1.succeeded(), "rep1: {rep1:?}");
    assert_eq!(rep1.total_changed(), 2);
    assert_eq!(
        fs::read_to_string(tmp.path().join("etc/cron.d/app_jobs")).expect("read"),
        "#Ansible: nightly backup\n30 2 * * * deploy /usr/local/bin/backup.sh\n#Ansible: boot init\n#@reboot deploy /usr/local/bin/init.sh\n"
    );

    // Run 2 MUST be 0 changed
    let rep2 = run_playbook(&inv, &pb, &opts).expect("run2");
    assert!(rep2.succeeded());
    assert_eq!(rep2.total_changed(), 0);
}

#[test]
fn jinja2_all_21_production_filters_parity() {
    let engine = TemplateEngine::new();
    let mut vars = BTreeMap::new();
    vars.insert(
        "servers".to_string(),
        json!([
            {"name": "web1", "state": "active", "port": 80},
            {"name": "web2", "state": "inactive", "port": 8080},
            {"name": "api1", "state": "active", "port": 443}
        ]),
    );
    vars.insert("nested".to_string(), json!([1, [2, [3, 4]], 5]));
    vars.insert("dups".to_string(), json!(["a", "b", "a", "c", "b"]));
    vars.insert("d1".to_string(), json!({"a": 1, "sub": {"x": 10, "y": 20}}));
    vars.insert("d2".to_string(), json!({"b": 2, "sub": {"y": 99, "z": 30}}));

    assert_eq!(
        engine
            .render_str(
                r#"{{ 'hello-123' | regex_replace('([0-9]+)', 'num=\\1') }}"#,
                &vars
            )
            .expect("regex_replace"),
        "hello-num=123"
    );
    assert_eq!(
        engine
            .render_str(
                "{{ 'v2.4.1-rc1' | regex_search('[0-9]+\\.[0-9]+\\.[0-9]+') }}",
                &vars
            )
            .expect("regex_search"),
        "2.4.1"
    );
    assert_eq!(
        engine
            .render_str(
                "{{ 'a1 b22 c333' | regex_findall('[0-9]+') | to_json }}",
                &vars
            )
            .expect("regex_findall"),
        r#"["1","22","333"]"#
    );
    assert_eq!(
        engine
            .render_str(
                "{{ d1 | combine(d2, recursive=true) | to_nice_yaml }}",
                &vars
            )
            .expect("to_nice_yaml"),
        "a: 1\nb: 2\nsub:\n    x: 10\n    y: 99\n    z: 30\n"
    );
    assert_eq!(
        engine
            .render_str(
                "{{ servers | selectattr('state', 'equalto', 'active') | map(attribute='name') | list | join(',') }}",
                &vars
            )
            .expect("selectattr+map"),
        "web1,api1"
    );
    assert_eq!(
        engine
            .render_str(
                "{{ servers | rejectattr('state', 'equalto', 'active') | map(attribute='name') | list | join(',') }}",
                &vars
            )
            .expect("rejectattr+map"),
        "web2"
    );
    assert_eq!(
        engine
            .render_str("{{ true | ternary('yes_v', 'no_v') }}/{{ false | ternary('yes_v', 'no_v') }}/{{ None | ternary('yes_v', 'no_v', 'none_v') }}", &vars)
            .expect("ternary"),
        "yes_v/no_v/none_v"
    );
    assert_eq!(
        engine
            .render_str(
                "{{ nested | flatten | to_json }}|{{ nested | flatten(levels=1) | to_json }}",
                &vars
            )
            .expect("flatten"),
        "[1,2,3,4,5]|[1,2,[3,4],5]"
    );
    assert_eq!(
        engine
            .render_str("{{ dups | unique | join(',') }}", &vars)
            .expect("unique"),
        "a,b,c"
    );
    assert_eq!(
        engine
            .render_str("{{ 'hello' | hash('sha256') }}", &vars)
            .expect("hash"),
        "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"
    );
}

#[test]
fn rolling_serial_batches_and_max_fail_percentage_abort() {
    let inv = parse_ini_inventory_full("[web]\nh1\nh2\nh3\nh4\n").expect("inv");

    // 1. Rolling serial batch list [1, "50%", 2] -> batches [h1], [h2, h3], [h4]
    let pb_serial = parse_playbook(
        r#"
- name: Rolling deploy
  hosts: web
  gather_facts: false
  serial: [1, "50%", 2]
  tasks:
    - name: Record batch
      set_fact:
        my_batch: "{{ ansible_play_batch | join(',') }}"
"#,
    )
    .expect("pb_serial");

    let rep = run_playbook(&inv, &pb_serial, &RunOptions::default()).expect("run");
    assert!(rep.succeeded());
    assert_eq!(rep.host_facts["h1"]["my_batch"], json!("h1"));
    assert_eq!(rep.host_facts["h2"]["my_batch"], json!("h2,h3"));
    assert_eq!(rep.host_facts["h3"]["my_batch"], json!("h2,h3"));
    assert_eq!(rep.host_facts["h4"]["my_batch"], json!("h4"));

    // 2. max_fail_percentage: 25 with serial: 2 -> 1/2 fails (50% > 25%) aborts batch 1 & skips batch 2!
    let pb_abort = parse_playbook(
        r#"
- name: Abort on max_fail_percentage
  hosts: web
  gather_facts: false
  serial: 2
  max_fail_percentage: 25
  tasks:
    - name: Fail h1
      fail: { msg: "boom" }
      when: inventory_hostname == 'h1'
    - name: Never runs after abort
      debug: { msg: "after" }
"#,
    )
    .expect("pb_abort");

    let rep_abort = run_playbook(&inv, &pb_abort, &RunOptions::default()).expect("run abort");
    assert!(!rep_abort.succeeded());
    assert_eq!(rep_abort.recap["h1"].failed, 1);
    assert_eq!(rep_abort.recap["h2"].skipped, 1);
    assert!(!rep_abort.recap.contains_key("h3"));
    assert!(!rep_abort.recap.contains_key("h4"));
}

#[test]
fn start_at_task_exact_and_glob_skip() {
    let inv = parse_ini_inventory_full("[local]\nlocalhost\n").expect("inv");
    let pb = parse_playbook(
        r#"
- name: Multi-task play
  hosts: localhost
  gather_facts: false
  tasks:
    - name: Step 1 init
      set_fact: { s1: true }
    - name: Step 2 deploy
      set_fact: { s2: true }
    - name: Step 3 verify
      set_fact: { s3: true }
"#,
    )
    .expect("pb");

    let opts = RunOptions {
        start_at_task: Some("*deploy".to_string()),
        ..Default::default()
    };
    let rep = run_playbook(&inv, &pb, &opts).expect("run");
    assert!(rep.succeeded());
    assert_eq!(rep.recap["localhost"].ok, 2);
    assert_eq!(rep.recap["localhost"].skipped, 0);
    assert!(!rep.host_facts["localhost"].contains_key("s1"));
    assert_eq!(rep.host_facts["localhost"]["s2"], json!(true));
    assert_eq!(rep.host_facts["localhost"]["s3"], json!(true));
}

proptest! {
    #[test]
    fn prop_validate_archive_entry_path_blocks_all_traversal_and_abs(
        prefix in "[a-z0-9_/-]{0,16}",
        suffix in "[a-z0-9_.-]{1,12}",
    ) {
        // Parent traversal must ALWAYS be rejected
        let parent_attack = format!("{prefix}/../{suffix}");
        prop_assert!(validate_archive_entry_path(&parent_attack).is_err());

        // Leading slash absolute path must ALWAYS be rejected
        let abs_attack = format!("/{suffix}");
        prop_assert!(validate_archive_entry_path(&abs_attack).is_err());

        // Safe relative path without `..` or leading `/` must be accepted
        let safe_seg: String = suffix.replace("..", "x");
        if !safe_seg.starts_with('/') && !safe_seg.starts_with('\\') {
            let safe_path = format!("dir/{safe_seg}");
            prop_assert!(validate_archive_entry_path(&safe_path).is_ok());
        }
    }

    #[test]
    fn prop_compute_serial_batches_partitions_all_hosts_preserving_order(
        host_count in 1usize..40,
        batch_size in 1usize..15,
        pct in 1u8..=100,
    ) {
        let hosts: Vec<String> = (1..=host_count).map(|i| format!("host{i:02}")).collect();

        // Count-based batching
        let batches_cnt = compute_serial_batches(&hosts, &[SerialSpec::Count(batch_size)]);
        let flat_cnt: Vec<String> = batches_cnt.iter().flatten().cloned().collect();
        prop_assert_eq!(&flat_cnt, &hosts);
        for b in &batches_cnt {
            prop_assert!(!b.is_empty());
            prop_assert!(b.len() <= batch_size);
        }

        // Percentage-based batching
        let batches_pct = compute_serial_batches(&hosts, &[SerialSpec::Percent(f64::from(pct))]);
        let flat_pct: Vec<String> = batches_pct.iter().flatten().cloned().collect();
        prop_assert_eq!(&flat_pct, &hosts);
        for b in &batches_pct {
            prop_assert!(!b.is_empty());
        }
    }

    #[test]
    fn fuzz_lint_playbook_never_panics(input in ".{0,256}") {
        let rep = ansible_rs_core::lint_playbook_str(&input, "fuzz.yml");
        prop_assert_eq!(rep.file, "fuzz.yml");
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]
    #[test]
    fn prop_vault_v12_label_and_rekey_roundtrip(
        data in proptest::collection::vec(any::<u8>(), 0..128),
        label1 in "[a-z][a-z0-9_-]{0,12}",
        label2 in "[a-z][a-z0-9_-]{0,12}",
        pw1 in "[a-zA-Z0-9]{4,16}",
        pw2 in "[a-zA-Z0-9]{4,16}",
    ) {
        let mut kr1 = ansible_rs_core::VaultKeyring::new();
        kr1.add(&label1, &pw1);
        let enc1 = kr1.encrypt_bytes(&data, Some(&label1)).expect("enc1");
        let id1 = ansible_rs_core::parse_vault_header_id(&enc1);
        prop_assert_eq!(id1.as_deref(), Some(label1.as_str()));

        let mut kr2 = ansible_rs_core::VaultKeyring::new();
        kr2.add(&label2, &pw2);
        let enc2 = kr1.rekey_bytes(&enc1, &kr2, Some(&label2)).expect("rekey");
        let id2 = ansible_rs_core::parse_vault_header_id(&enc2);
        prop_assert_eq!(id2.as_deref(), Some(label2.as_str()));
        let dec = kr2.decrypt_bytes(&enc2).expect("dec2");
        prop_assert_eq!(dec, data);
    }
}

// =========================================================================
// Pass 5 Unit Tests: assemble, SSH modules, meta, multi-vault, dynamic inv, lint
// =========================================================================

#[test]
fn module_assemble_fragments_delimiter_regexp_hidden_vault_and_idempotency() {
    let tmp = TempDir::new().expect("tmp");
    let frag_dir = tmp.path().join("etc/conf.d");
    fs::create_dir_all(&frag_dir).expect("mkdir");
    fs::write(frag_dir.join("01-base.conf"), "alpha=1").expect("w1"); // no trailing newline
    fs::write(frag_dir.join("02-net.conf"), "beta=2\n").expect("w2");
    fs::write(frag_dir.join("03-ignore.txt"), "ignored\n").expect("w3");
    fs::write(frag_dir.join(".00-hidden.conf"), "hidden=0\n").expect("w4");
    fs::create_dir_all(frag_dir.join("nested.conf")).expect("subdir");

    let mut kr = ansible_rs_core::VaultKeyring::new();
    kr.add("ops", "ops-vault-pass");
    let enc_frag = kr
        .encrypt_bytes(b"secret_line=ok\n", Some("ops"))
        .expect("encrypt frag");
    fs::write(frag_dir.join("04-vault.conf"), &enc_frag).expect("w5");

    let inv = parse_ini_inventory_full("[local]\nlocalhost\n").expect("inv");
    let pb = parse_playbook(
        r#"
- name: Assemble test
  hosts: localhost
  gather_facts: false
  tasks:
    - name: Assemble conf fragments with delimiter
      ansible.builtin.assemble:
        src: /etc/conf.d
        dest: /etc/app.conf
        regexp: '\.conf$'
        delimiter: '---'
        ignore_hidden: true
        decrypt: true
        mode: '0640'
"#,
    )
    .expect("pb");

    let opts = RunOptions {
        target_root: Some(tmp.path().to_path_buf()),
        base_dir: Some(tmp.path().to_path_buf()),
        diff_mode: true,
        vault_keyring: kr,
        ..Default::default()
    };

    let rep1 = run_playbook(&inv, &pb, &opts).expect("run1");
    assert!(rep1.succeeded());
    assert_eq!(rep1.recap["localhost"].changed, 1);
    let out = fs::read_to_string(tmp.path().join("etc/app.conf")).expect("read");
    assert_eq!(out, "alpha=1\n---\nbeta=2\n---\nsecret_line=ok\n");

    // Second run must be 100% idempotent (changed == 0)
    let rep2 = run_playbook(&inv, &pb, &opts).expect("run2");
    assert!(rep2.succeeded());
    assert_eq!(rep2.recap["localhost"].changed, 0);
}

#[test]
fn module_assemble_find_slurp_tempfile_fetch_over_mock_ssh() {
    use ansible_rs_core::MockSshTransport;
    use std::sync::Arc;

    let tmp = TempDir::new().expect("tmp");
    let mock = Arc::new(MockSshTransport::new());
    let inv = parse_ini_inventory_full("[targets]\nnode1 ansible_host=127.0.0.1\n").expect("inv");

    let mut inline_files = BTreeMap::new();
    inline_files.insert("local_frags/01.cfg".to_string(), "one\n".to_string());
    inline_files.insert("local_frags/02.cfg".to_string(), "two\n".to_string());

    let pb = parse_playbook(
        r####"
- name: SSH modules test
  hosts: targets
  gather_facts: false
  tasks:
    - name: Create remote fragment dir
      file:
        path: /srv/frags
        state: directory
        mode: '0755'
    - name: Copy frag 1
      copy:
        content: "r1=1\n"
        dest: /srv/frags/10.conf
        mode: '0644'
    - name: Copy frag 2
      copy:
        content: "r2=2\n"
        dest: /srv/frags/20.conf
        mode: '0644'
    - name: Assemble remote fragments
      ansible.builtin.assemble:
        src: /srv/frags
        dest: /srv/remote.conf
        remote_src: true
        delimiter: "###"
        mode: '0644'
    - name: Assemble controller fragments
      ansible.builtin.assemble:
        src: local_frags
        dest: /srv/local_assembled.conf
        remote_src: false
        mode: '0644'
    - name: Find remote conf files
      ansible.builtin.find:
        paths: /srv
        patterns: '*.conf'
        recurse: true
        contains: 'r1='
      register: found
    - name: Slurp assembled file
      ansible.builtin.slurp:
        src: /srv/remote.conf
      register: slurped
    - name: Create remote tempfile
      ansible.builtin.tempfile:
        state: file
        prefix: ars_
        suffix: .tmp
        path: /srv
      register: tf
    - name: Fetch remote file flat
      ansible.builtin.fetch:
        src: /srv/remote.conf
        dest: /fetched/remote.conf
        flat: true
    - name: Assert remote results
      assert:
        that:
          - found.matched == 2
          - (slurped.content | b64decode) == "r1=1\n###\nr2=2\n"
          - "'ars_' in tf.path"
"####,
    )
    .expect("pb");

    let opts = RunOptions {
        connection: "ssh".to_string(),
        target_root: Some(tmp.path().to_path_buf()),
        base_dir: Some(tmp.path().to_path_buf()),
        inline_files,
        mock_ssh: Some(Arc::clone(&mock)),
        ..Default::default()
    };

    let rep = run_playbook(&inv, &pb, &opts).expect("run");
    assert!(rep.succeeded(), "failed: {rep:?}");
    let fetched = fs::read_to_string(tmp.path().join("fetched/remote.conf")).expect("fetched");
    assert_eq!(fetched, "r1=1\n###\nr2=2\n");
    let mock_files = mock.file_contents();
    assert_eq!(
        mock_files.get(&std::path::PathBuf::from("/srv/local_assembled.conf")),
        Some(&b"one\ntwo\n".to_vec())
    );
}

#[test]
fn meta_end_host_end_play_noop_and_flush_handlers() {
    let inv = parse_ini_inventory_full("[all]\nh1 stop=true\nh2 stop=false\n").expect("inv");
    let pb = parse_playbook(
        r#"
- name: Meta test
  hosts: all
  gather_facts: false
  tasks:
    - name: Step 1
      set_fact:
        step1: true
      changed_when: true
      notify: run_h
    - name: Noop
      meta: noop
    - name: End h1 early
      meta: end_host
      when: stop | bool
    - name: Step 2 only for h2
      set_fact:
        step2: true
    - name: Flush handlers for remaining hosts
      meta: flush_handlers
    - name: End play conditionally
      meta: end_play
      when: true
    - name: Never runs
      set_fact:
        step3: true
  handlers:
    - name: run_h
      set_fact:
        handler_ran: true
"#,
    )
    .expect("pb");

    let rep = run_playbook(&inv, &pb, &RunOptions::default()).expect("run");
    assert!(rep.succeeded());
    assert_eq!(rep.host_facts["h1"].get("step1"), Some(&json!(true)));
    assert!(!rep.host_facts["h1"].contains_key("step2"));
    assert!(!rep.host_facts["h1"].contains_key("handler_ran"));
    assert_eq!(rep.host_facts["h2"].get("step1"), Some(&json!(true)));
    assert_eq!(rep.host_facts["h2"].get("step2"), Some(&json!(true)));
    assert_eq!(rep.host_facts["h2"].get("handler_ran"), Some(&json!(true)));
    assert!(!rep.host_facts["h2"].contains_key("step3"));
}

#[test]
fn vault_keyring_multi_id_rekey_and_redacted_debug() {
    let mut kr = ansible_rs_core::VaultKeyring::new();
    kr.add("dev", "dev-pass-111");
    kr.add("prod", "prod-pass-222");

    // Debug formatting must never leak passwords!
    let dbg_str = format!("{kr:?}");
    assert!(!dbg_str.contains("dev-pass-111"));
    assert!(!dbg_str.contains("prod-pass-222"));
    assert!(dbg_str.contains("dev") && dbg_str.contains("prod"));

    let enc_dev = kr
        .encrypt_bytes(b"dev-secret", Some("dev"))
        .expect("enc dev");
    let enc_prod = kr
        .encrypt_bytes(b"prod-secret", Some("prod"))
        .expect("enc prod");
    assert!(enc_dev.starts_with("$ANSIBLE_VAULT;1.2;AES256;dev\n"));
    assert!(enc_prod.starts_with("$ANSIBLE_VAULT;1.2;AES256;prod\n"));

    assert_eq!(kr.decrypt_string(&enc_dev).expect("dec dev"), "dev-secret");
    assert_eq!(
        kr.decrypt_string(&enc_prod).expect("dec prod"),
        "prod-secret"
    );

    // Rekey from dev -> prod
    let mut kr_new = ansible_rs_core::VaultKeyring::new();
    kr_new.add("prod", "prod-pass-222");
    let rekeyed = kr
        .rekey_bytes(&enc_dev, &kr_new, Some("prod"))
        .expect("rekey");
    assert!(rekeyed.starts_with("$ANSIBLE_VAULT;1.2;AES256;prod\n"));
    assert_eq!(
        kr_new.decrypt_string(&rekeyed).expect("dec rekeyed"),
        "dev-secret"
    );
}

#[test]
fn dynamic_inventory_json_and_graph_and_checked_host() {
    let raw = r#"{
        "_meta": {
            "hostvars": {
                "web1": {"http_port": 8080},
                "db1": {"pg_port": 5432}
            }
        },
        "web": {"hosts": ["web1"], "vars": {"tier": "frontend"}},
        "db": {"hosts": ["db1"]},
        "prod": {"children": ["web", "db"], "vars": {"env": "prod"}}
    }"#;
    let inv = ansible_rs_core::parse_dynamic_inventory_json(raw, None).expect("parse dyn");
    let web1 = inv.inventory_vars_for_host_checked("web1").expect("web1");
    assert_eq!(web1["http_port"], json!(8080));
    assert_eq!(web1["tier"], json!("frontend"));
    assert_eq!(web1["env"], json!("prod"));
    assert!(inv.inventory_vars_for_host_checked("missing_host").is_err());

    let graph = inv.to_ansible_inventory_graph("all", false);
    assert!(graph.starts_with("@all:\n  |--@ungrouped:\n  |--@prod:\n"));
    assert!(graph.contains("|--web1"));
    assert!(graph.contains("|--db1"));
}

#[test]
fn lint_playbook_detects_all_rules_and_accepts_clean_playbook() {
    let dirty = r#"---
- name: Dirty playbook
  hosts: all
  vars:
    db_password: "plaintext-secret-123"
    safe_ref: "{{ vaulted_pw }}"
    vaulted_secret: !vault |
      $ANSIBLE_VAULT;1.1;AES256
      3030
  tasks:
    - name: Unquoted truthy when and shell without pipes
      shell: uptime
      when: yes
    - name: Duplicate key and missing file mode
      copy:
        content: "hello\n"
        dest: /tmp/hello.txt
      tags: [a]
      tags: [b]
    - debug:
        msg: "unnamed task"
"#;
    let report = ansible_rs_core::lint_playbook_str(dirty, "dirty.yml");
    assert!(!report.passed);
    let rules: Vec<&str> = report.findings.iter().map(|f| f.rule.as_str()).collect();
    assert!(rules.contains(&"hardcoded-secret"), "rules: {rules:?}");
    assert!(rules.contains(&"when-truthy"), "rules: {rules:?}");
    assert!(
        rules.contains(&"command-instead-of-shell"),
        "rules: {rules:?}"
    );
    assert!(rules.contains(&"duplicate-key"), "rules: {rules:?}");
    assert!(
        rules.contains(&"risky-file-permissions"),
        "rules: {rules:?}"
    );
    assert!(rules.contains(&"unnamed-task"), "rules: {rules:?}");
    // Vaulted secret and templated ref must NOT be flagged!
    let secret_msgs: Vec<&str> = report
        .findings
        .iter()
        .filter(|f| f.rule == "hardcoded-secret")
        .map(|f| f.message.as_str())
        .collect();
    assert_eq!(secret_msgs.len(), 1, "secret_msgs: {secret_msgs:?}");

    let clean = r#"---
- name: Clean playbook
  hosts: all
  gather_facts: false
  vars:
    api_token: "{{ vault_api_token }}"
  tasks:
    - name: Copy file with explicit mode
      ansible.builtin.copy:
        content: "ok\n"
        dest: /tmp/ok.txt
        mode: '0644'
      when: deploy_enabled | default(true) | bool
    - name: Run pipeline with shell
      ansible.builtin.shell: "echo ok | wc -l"
"#;
    let clean_report = ansible_rs_core::lint_playbook_str(clean, "clean.yml");
    assert!(
        clean_report.passed,
        "expected clean playbook to pass, findings: {:?}",
        clean_report.findings
    );
    assert_eq!(clean_report.error_count, 0);
    assert_eq!(clean_report.warning_count, 0);
}

// =========================================================================
// Pass 6: Ad-Hoc CLI/Core, Setup & Local Facts, Patch/Raw/Ini/Assert, Role DAG & Galaxy
// =========================================================================

#[test]
fn adhoc_host_pattern_algebra_and_core_modules() {
    let tmp = TempDir::new().expect("tmp");
    let inv = parse_ini_inventory_full(
        "[web]\nweb1\nweb2\n[staging]\nweb2\n[db]\ndb1\ndb2\n[prod]\nweb1\ndb1\n",
    )
    .expect("inv");
    let opts = RunOptions {
        target_root: Some(tmp.path().to_path_buf()),
        base_dir: Some(tmp.path().to_path_buf()),
        allow_commands: true,
        diff_mode: true,
        ..Default::default()
    };

    // 1. Exclusion pattern: web:!staging -> [web1]
    let ping_rep =
        ansible_rs_core::run_adhoc(&inv, "web:!staging", "ping", None, &opts).expect("adhoc ping");
    assert!(ping_rep.succeeded);
    assert_eq!(ping_rep.matched_hosts, vec!["web1".to_string()]);
    assert_eq!(ping_rep.hosts["web1"].data["ping"], json!("pong"));
    assert!(!ping_rep.hosts["web1"].changed);

    // 2. Intersection pattern: db:&prod -> [db1] with custom ping data
    let ping_custom =
        ansible_rs_core::run_adhoc(&inv, "db:&prod", "ping", Some("data=hello"), &opts)
            .expect("adhoc ping custom");
    assert!(ping_custom.succeeded);
    assert_eq!(ping_custom.matched_hosts, vec!["db1".to_string()]);
    assert_eq!(ping_custom.hosts["db1"].data["ping"], json!("hello"));

    // 3. Explicit comma host list: web1,db2 with raw module
    let raw_rep =
        ansible_rs_core::run_adhoc(&inv, "web1,db2", "raw", Some("echo raw_adhoc_ok"), &opts)
            .expect("adhoc raw");
    assert!(raw_rep.succeeded);
    assert_eq!(
        raw_rep.matched_hosts,
        vec!["db2".to_string(), "web1".to_string()]
    );
    assert!(raw_rep.hosts["web1"].changed);
    assert_eq!(raw_rep.hosts["web1"].data["rc"], json!(0));
    assert!(raw_rep.hosts["web1"].data["stdout"]
        .as_str()
        .unwrap_or("")
        .contains("raw_adhoc_ok"));

    // 4. copy + stat + file --check --diff via ad-hoc
    let copy_rep = ansible_rs_core::run_adhoc(
        &inv,
        "web1",
        "copy",
        Some("content='hello adhoc' dest=/out/msg.txt mode=0644"),
        &opts,
    )
    .expect("adhoc copy");
    assert!(copy_rep.succeeded);
    assert!(copy_rep.hosts["web1"].changed);
    assert!(copy_rep.hosts["web1"]
        .diff
        .as_deref()
        .unwrap_or("")
        .contains("+hello adhoc"));

    let stat_rep =
        ansible_rs_core::run_adhoc(&inv, "web1", "stat", Some("path=/out/msg.txt"), &opts)
            .expect("adhoc stat");
    assert!(stat_rep.succeeded);
    assert_eq!(stat_rep.hosts["web1"].data["stat"]["exists"], json!(true));

    // 5. ping data=crash fails cleanly
    let crash_rep =
        ansible_rs_core::run_adhoc(&inv, "web1", "ping", Some("data=crash"), &opts).expect("crash");
    assert!(!crash_rep.succeeded);
    assert!(crash_rep.hosts["web1"].failed);
}

#[test]
fn setup_facts_custom_local_facts_json_ini_filter_and_remote_mock() {
    let tmp = TempDir::new().expect("tmp");
    let facts_dir = tmp.path().join("etc/ansible/facts.d");
    fs::create_dir_all(&facts_dir).expect("mkdir");
    fs::write(
        facts_dir.join("service.fact"),
        r#"{"name": "payments", "replicas": 3, "tls": true}"#,
    )
    .expect("write json fact");
    fs::write(
        facts_dir.join("deploy.fact"),
        "[cluster]\nregion = eu-west-1\ntier = gold\n",
    )
    .expect("write ini fact");

    let inv = parse_ini_inventory_full("[local]\nlocalhost\n").expect("inv");
    let pb = parse_playbook(
        r#"
- name: Gather facts with custom local facts and wildcard filter
  hosts: localhost
  gather_facts: true
  tasks:
    - name: Run filtered setup
      ansible.builtin.setup:
        fact_path: /etc/ansible/facts.d
        filter:
          - "ansible_local"
          - "ansible_kernel"
          - "ansible_pkg_mgr"
          - "ansible_user_id"
      register: setup_out
    - name: Assert core and local facts
      ansible.builtin.assert:
        that:
          - ansible_facts.kernel is defined
          - ansible_facts.pkg_mgr is defined
          - ansible_facts.user_id is defined
          - ansible_facts.os_family is defined
          - ansible_facts.ansible_local.service.name == 'payments'
          - ansible_facts.ansible_local.service.replicas == 3
          - ansible_local.deploy.cluster.region == 'eu-west-1'
          - setup_out.ansible_facts.ansible_kernel is defined
          - setup_out.ansible_facts.ansible_local.service.tls == true
          - setup_out.ansible_facts.ansible_os_family is not defined
        quiet: true
        success_msg: "facts verified"
      register: assert_out
"#,
    )
    .expect("pb");

    let opts = RunOptions {
        target_root: Some(tmp.path().to_path_buf()),
        base_dir: Some(tmp.path().to_path_buf()),
        allow_commands: true,
        ..Default::default()
    };
    let rep = run_playbook(&inv, &pb, &opts).expect("run");
    assert!(rep.succeeded(), "report: {rep:?}");
    // quiet: true hides TaskRecord.msg while preserving registered msg
    let assert_rec = rep
        .tasks
        .iter()
        .find(|t| t.task == "Assert core and local facts")
        .expect("assert rec");
    assert!(assert_rec.msg.is_none());
    assert_eq!(
        rep.host_facts["localhost"]["assert_out"]["msg"],
        json!("facts verified")
    );

    // Remote fact gathering over MockSshTransport with .fact files in mock FS
    let mock = std::sync::Arc::new(ansible_rs_core::MockSshTransport::new());
    use ansible_rs_core::Transport;
    mock.write_file(
        std::path::Path::new("/etc/ansible/facts.d/node.fact"),
        br#"{"rack":"r42"}"#,
        Some(0o644),
        false,
        None,
    )
    .expect("mock write");
    let remote_facts = ansible_rs_core::gather_remote_facts(
        mock.as_ref(),
        "ssh01",
        Some("/etc/ansible/facts.d"),
        false,
        None,
    )
    .expect("remote facts");
    assert_eq!(remote_facts["ansible_local"]["node"]["rack"], json!("r42"));
    assert!(remote_facts.contains_key("kernel"));
    assert!(remote_facts.contains_key("pkg_mgr"));
    assert!(remote_facts.contains_key("user_id"));
}

#[test]
fn patch_module_unified_diff_strip_remote_src_reverse_and_idempotency() {
    let tmp = TempDir::new().expect("tmp");
    fs::create_dir_all(tmp.path().join("etc")).expect("mkdir");
    let orig = "line1\nport = 8000\nworkers = 2\nline4\n";
    let patched = "line1\nport = 9090\nworkers = 8\nline4\n";
    fs::write(tmp.path().join("etc/app.conf"), orig).expect("write");

    let diff_text = "--- a/etc/app.conf\n+++ b/etc/app.conf\n@@ -1,4 +1,4 @@\n line1\n-port = 8000\n-workers = 2\n+port = 9090\n+workers = 8\n line4\n".to_string();

    let inv = parse_ini_inventory_full("[local]\nlocalhost\n").expect("inv");
    let mut inline = BTreeMap::new();
    inline.insert("files/update.patch".to_string(), diff_text);

    // 1. Apply with basedir + strip: 1 + backup: true
    let pb = parse_playbook(
        r#"
- name: Patch test
  hosts: localhost
  gather_facts: false
  tasks:
    - name: Apply unified diff
      ansible.builtin.patch:
        src: update.patch
        basedir: /
        strip: 1
        backup: true
      register: p_res
"#,
    )
    .expect("pb");

    let opts = RunOptions {
        target_root: Some(tmp.path().to_path_buf()),
        base_dir: Some(tmp.path().to_path_buf()),
        diff_mode: true,
        inline_files: inline.clone(),
        ..Default::default()
    };

    // Check mode leaves file untouched
    let mut check_opts = opts.clone();
    check_opts.check_mode = true;
    let check_rep = run_playbook(&inv, &pb, &check_opts).expect("check");
    assert!(check_rep.succeeded());
    assert_eq!(check_rep.total_changed(), 1);
    assert_eq!(
        fs::read_to_string(tmp.path().join("etc/app.conf")).expect("r"),
        orig
    );

    // Real apply
    let rep1 = run_playbook(&inv, &pb, &opts).expect("apply 1");
    assert!(rep1.succeeded(), "rep1: {rep1:?}");
    assert_eq!(rep1.total_changed(), 1);
    assert_eq!(
        fs::read_to_string(tmp.path().join("etc/app.conf")).expect("r"),
        patched
    );
    assert!(rep1.host_facts["localhost"]["p_res"]["backup_file"].is_string());

    // Idempotent second apply -> changed == 0!
    let rep2 = run_playbook(&inv, &pb, &opts).expect("apply 2");
    assert!(rep2.succeeded(), "rep2: {rep2:?}");
    assert_eq!(rep2.total_changed(), 0);

    // Reverse patch (state: absent) restores exact original!
    let pb_rev = parse_playbook(
        r#"
- name: Reverse patch
  hosts: localhost
  gather_facts: false
  tasks:
    - name: Revert patch
      ansible.builtin.patch:
        src: update.patch
        dest: /etc/app.conf
        state: absent
"#,
    )
    .expect("pb rev");
    let rep_rev1 = run_playbook(&inv, &pb_rev, &opts).expect("rev 1");
    assert!(rep_rev1.succeeded());
    assert_eq!(rep_rev1.total_changed(), 1);
    assert_eq!(
        fs::read_to_string(tmp.path().join("etc/app.conf")).expect("r"),
        orig
    );
    // Second reverse is idempotent (changed == 0)!
    let rep_rev2 = run_playbook(&inv, &pb_rev, &opts).expect("rev 2");
    assert!(rep_rev2.succeeded());
    assert_eq!(rep_rev2.total_changed(), 0);

    // Path traversal rejection (`../escape.txt`)
    let mut bad_inline = BTreeMap::new();
    bad_inline.insert(
        "files/evil.patch".to_string(),
        "--- a/../escape.txt\n+++ b/../escape.txt\n@@ -0,0 +1,1 @@\n+pwn\n".to_string(),
    );
    let mut bad_opts = opts.clone();
    bad_opts.inline_files = bad_inline;
    let pb_evil = parse_playbook(
        r#"
- name: Reject traversal
  hosts: localhost
  tasks:
    - name: Evil patch
      ansible.builtin.patch:
        src: evil.patch
        basedir: /etc
        strip: 1
"#,
    )
    .expect("pb evil");
    let evil_rep = run_playbook(&inv, &pb_evil, &bad_opts).expect("evil");
    assert!(!evil_rep.succeeded());
}

#[test]
fn role_meta_dependencies_allow_duplicates_and_cycle_detection() {
    let inv = parse_ini_inventory_full("[all]\nlocalhost\n").expect("inv");

    // 1. Cycle detection: A -> B -> A MUST return Playbook error even with allow_duplicates: false
    let mut cycle_files = BTreeMap::new();
    cycle_files.insert(
        "roles/role_a/meta/main.yml".to_string(),
        "dependencies:\n  - role: role_b\n".to_string(),
    );
    cycle_files.insert(
        "roles/role_a/tasks/main.yml".to_string(),
        "- debug:\n    msg: a\n".to_string(),
    );
    cycle_files.insert(
        "roles/role_b/meta/main.yml".to_string(),
        "dependencies:\n  - role: role_a\n".to_string(),
    );
    cycle_files.insert(
        "roles/role_b/tasks/main.yml".to_string(),
        "- debug:\n    msg: b\n".to_string(),
    );
    let pb_cycle = parse_playbook(
        r#"
- name: Circular role test
  hosts: localhost
  roles:
    - role_a
"#,
    )
    .expect("pb");
    let opts_cycle = RunOptions {
        inline_files: cycle_files,
        ..Default::default()
    };
    let err =
        run_playbook(&inv, &pb_cycle, &opts_cycle).expect_err("circular role dependency must fail");
    let err_msg = err.to_string();
    assert!(
        err_msg.contains("circular role dependency"),
        "unexpected error: {err_msg}"
    );
    assert!(err_msg.contains("role_a -> role_b -> role_a"));

    // 2. allow_duplicates: true executes shared dependency twice while default dedup runs once
    let mut dup_files = BTreeMap::new();
    dup_files.insert(
        "roles/repeatable/meta/main.yml".to_string(),
        "allow_duplicates: true\n".to_string(),
    );
    dup_files.insert(
        "roles/repeatable/tasks/main.yml".to_string(),
        "- set_fact:\n    rep_count: \"{{ (rep_count | default(0) | int) + 1 }}\"\n".to_string(),
    );
    dup_files.insert(
        "roles/once_only/meta/main.yml".to_string(),
        "allow_duplicates: false\n".to_string(),
    );
    dup_files.insert(
        "roles/once_only/tasks/main.yml".to_string(),
        "- set_fact:\n    once_count: \"{{ (once_count | default(0) | int) + 1 }}\"\n".to_string(),
    );
    dup_files.insert(
        "roles/app/meta/main.yml".to_string(),
        "dependencies:\n  - role: repeatable\n  - role: once_only\n  - role: repeatable\n  - role: once_only\n"
            .to_string(),
    );
    dup_files.insert(
        "roles/app/tasks/main.yml".to_string(),
        "- assert:\n    that:\n      - rep_count | int == 2\n      - once_count | int == 1\n"
            .to_string(),
    );
    let pb_dup =
        parse_playbook("- name: Dup test\n  hosts: localhost\n  roles:\n    - app\n").expect("pb");
    let opts_dup = RunOptions {
        inline_files: dup_files,
        ..Default::default()
    };
    let rep_dup = run_playbook(&inv, &pb_dup, &opts_dup).expect("run dup");
    assert!(rep_dup.succeeded(), "rep_dup: {rep_dup:?}");
}

#[test]
fn galaxy_requirements_parser_and_dag_verification() {
    let v2_yaml = r#"
roles:
  - name: common
    src: https://github.com/example/ansible-role-common.git
    version: v1.2.0
    scm: git
  - name: web
collections:
  - name: community.general
    version: ">=8.0.0"
  - ansible.posix
"#;
    let reqs = ansible_rs_core::parse_requirements_yaml(v2_yaml).expect("v2 reqs");
    assert_eq!(reqs.roles.len(), 2);
    assert_eq!(reqs.roles[0].name, "common");
    assert_eq!(reqs.roles[0].version.as_deref(), Some("v1.2.0"));
    assert_eq!(reqs.collections.len(), 2);
    assert_eq!(reqs.collections[1].name, "ansible.posix");

    let legacy_yaml = "- src: https://github.com/example/role-db.git\n- geerlingguy.nginx\n";
    let legacy = ansible_rs_core::parse_requirements_yaml(legacy_yaml).expect("legacy");
    assert_eq!(legacy.roles[0].name, "role-db");
    assert_eq!(legacy.roles[1].name, "geerlingguy.nginx");

    // Check installed roles + cycle detection
    let tmp = TempDir::new().expect("tmp");
    let roles_dir = tmp.path().join("roles");
    fs::create_dir_all(roles_dir.join("common/tasks")).expect("mkdir");
    fs::create_dir_all(roles_dir.join("web/meta")).expect("mkdir");
    fs::create_dir_all(roles_dir.join("web/tasks")).expect("mkdir");
    fs::write(
        roles_dir.join("common/tasks/main.yml"),
        "- debug: { msg: ok }\n",
    )
    .expect("w");
    fs::write(
        roles_dir.join("web/meta/main.yml"),
        "dependencies:\n  - role: common\n",
    )
    .expect("w");
    fs::write(
        roles_dir.join("web/tasks/main.yml"),
        "- debug: { msg: w }\n",
    )
    .expect("w");

    let ok_rep =
        ansible_rs_core::check_galaxy_requirements(Some(&reqs), std::slice::from_ref(&roles_dir))
            .expect("check ok");
    assert!(ok_rep.passed, "errors: {:?}", ok_rep.errors);
    assert!(ok_rep.missing_roles.is_empty());
    assert!(ok_rep.cycles.is_empty());

    // Introduce a cycle common -> web -> common
    fs::create_dir_all(roles_dir.join("common/meta")).expect("mkdir");
    fs::write(
        roles_dir.join("common/meta/main.yml"),
        "dependencies:\n  - role: web\n",
    )
    .expect("w");
    let bad_rep =
        ansible_rs_core::check_galaxy_requirements(Some(&reqs), &[roles_dir]).expect("check cycle");
    assert!(!bad_rep.passed);
    assert!(!bad_rep.cycles.is_empty());
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn fuzz_local_fact_and_requirements_parsers_never_panic(input in ".*") {
        let _ = ansible_rs_core::parse_local_fact_content(&input);
        let _ = ansible_rs_core::parse_requirements_yaml(&input);
    }

    #[test]
    fn prop_patch_roundtrip_apply_idempotent_and_reverse(
        before_lines in proptest::collection::vec("[a-zA-Z0-9 _=.-]{1,24}", 2..10),
        after_lines in proptest::collection::vec("[a-zA-Z0-9 _=.-]{1,24}", 2..10),
    ) {
        let before = format!("{}\n", before_lines.join("\n"));
        let after = format!("{}\n", after_lines.join("\n"));
        if before == after {
            return Ok(());
        }
        let udiff = ansible_rs_core::compute_unified_diff("a/doc.txt", &before, "b/doc.txt", &after);
        let tmp = TempDir::new().expect("tmp");
        fs::write(tmp.path().join("doc.txt"), &before).expect("write");

        let inv = parse_ini_inventory_full("[local]\nlocalhost\n").expect("inv");
        let mut inline = BTreeMap::new();
        inline.insert("files/p.diff".to_string(), udiff);
        let opts = RunOptions {
            target_root: Some(tmp.path().to_path_buf()),
            base_dir: Some(tmp.path().to_path_buf()),
            inline_files: inline,
            ..Default::default()
        };

        let pb_apply = parse_playbook(
            "- name: Apply\n  hosts: localhost\n  tasks:\n    - patch:\n        src: p.diff\n        dest: /doc.txt\n",
        ).expect("pb");
        let r1 = run_playbook(&inv, &pb_apply, &opts).expect("r1");
        prop_assert!(r1.succeeded());
        prop_assert_eq!(r1.total_changed(), 1);
        prop_assert_eq!(fs::read_to_string(tmp.path().join("doc.txt")).expect("read"), after);

        // Second apply must be idempotent (0 changed)
        let r2 = run_playbook(&inv, &pb_apply, &opts).expect("r2");
        prop_assert!(r2.succeeded());
        prop_assert_eq!(r2.total_changed(), 0);

        // Reverse must restore exact `before`
        let pb_rev = parse_playbook(
            "- name: Reverse\n  hosts: localhost\n  tasks:\n    - patch:\n        src: p.diff\n        dest: /doc.txt\n        state: absent\n",
        ).expect("pb rev");
        let r3 = run_playbook(&inv, &pb_rev, &opts).expect("r3");
        prop_assert!(r3.succeeded());
        prop_assert_eq!(r3.total_changed(), 1);
        prop_assert_eq!(fs::read_to_string(tmp.path().join("doc.txt")).expect("read"), before);
    }

    #[test]
    fn fuzz_sequence_spec_and_xml_escape_never_panic(input in ".*") {
        let _ = ansible_rs_core::expand_sequence_spec(&input);
        let escaped = ansible_rs_core::escape_xml(&input);
        prop_assert!(!escaped.contains('<'));
        prop_assert!(!escaped.contains('>'));
        prop_assert!(!escaped.contains('"'));
        prop_assert!(!escaped.contains('\''));
        for ch in escaped.chars() {
            let code = ch as u32;
            prop_assert!(code >= 0x20 || ch == '\t' || ch == '\n' || ch == '\r');
        }
    }

    #[test]
    fn prop_sysctl_idempotent_present_and_absent(
        key_suffix in "[a-z][a-z0-9_]{1,12}",
        val in 0u32..65535u32,
    ) {
        let tmp = TempDir::new().expect("tmp");
        let inv = parse_ini_inventory_full("[local]\nlocalhost\n").expect("inv");
        let opts = RunOptions {
            target_root: Some(tmp.path().to_path_buf()),
            base_dir: Some(tmp.path().to_path_buf()),
            diff_mode: true,
            ..Default::default()
        };
        let key = format!("net.test.{key_suffix}");
        let pb_set = parse_playbook(&format!(
            "- hosts: localhost\n  tasks:\n    - ansible.posix.sysctl:\n        name: {key}\n        value: \"{val}\"\n        sysctl_file: /etc/sysctl.d/prop.conf\n        reload: false\n        state: present\n"
        ))
        .expect("pb set");
        let r1 = run_playbook(&inv, &pb_set, &opts).expect("r1");
        prop_assert!(r1.succeeded());
        prop_assert_eq!(r1.total_changed(), 1);
        let r2 = run_playbook(&inv, &pb_set, &opts).expect("r2");
        prop_assert!(r2.succeeded());
        prop_assert_eq!(r2.total_changed(), 0);

        let pb_rm = parse_playbook(&format!(
            "- hosts: localhost\n  tasks:\n    - ansible.posix.sysctl:\n        name: {key}\n        sysctl_file: /etc/sysctl.d/prop.conf\n        reload: false\n        state: absent\n"
        ))
        .expect("pb rm");
        let r3 = run_playbook(&inv, &pb_rm, &opts).expect("r3");
        prop_assert!(r3.succeeded());
        prop_assert_eq!(r3.total_changed(), 1);
        let r4 = run_playbook(&inv, &pb_rm, &opts).expect("r4");
        prop_assert!(r4.succeeded());
        prop_assert_eq!(r4.total_changed(), 0);
    }
}

#[test]
fn ssh_control_master_pool_and_raii_drop_lifecycle() {
    use ansible_rs_core::{SshConfig, SshControlPool, SshTransport};

    let tmp = TempDir::new().expect("tmp");
    let mut vars = BTreeMap::new();
    vars.insert("ansible_host".to_string(), json!("127.0.0.1"));
    vars.insert("ansible_port".to_string(), json!(2222));
    vars.insert("ansible_user".to_string(), json!("deploy"));

    // Short deterministic ControlPath prevents Unix sun_path 104-byte overflow
    let cfg = SshConfig::from_host_vars("web01", &vars, tmp.path());
    assert!(cfg.multiplexing_enabled());
    assert!(cfg.control_path.file_name().is_some());
    let name_len = cfg
        .control_path
        .file_name()
        .and_then(|s| s.to_str())
        .map(str::len)
        .unwrap_or(999);
    assert!(
        name_len <= 20,
        "control socket filename too long: {name_len}"
    );

    let on_args = cfg.build_ssh_args("echo hi");
    assert!(on_args.contains(&"ControlMaster=auto".to_string()));
    assert!(on_args.contains(&"ControlPersist=60s".to_string()));

    let off_cfg = cfg.clone().with_control_master(false);
    assert!(!off_cfg.multiplexing_enabled());
    let off_args = off_cfg.build_ssh_args("echo hi");
    assert!(off_args.contains(&"ControlMaster=no".to_string()));
    assert!(off_args.contains(&"ControlPath=none".to_string()));

    // SshControlPool caches and shares the same ControlMaster guard across calls
    let pool = SshControlPool::new();
    let t1 = pool.transport_for_host("web01", &vars).expect("t1");
    let t2 = pool.transport_for_host("web01", &vars).expect("t2");
    assert_eq!(pool.active_host_count(), 1);
    assert_eq!(t1.config.control_path, t2.config.control_path);
    assert!(!t1.is_master_running());
    drop(t1);
    drop(t2);
    drop(pool);

    // Standalone SshTransport::for_host cleans up its owned temp control directory on Drop
    let standalone = SshTransport::for_host("web01", &vars);
    let owned_dir = standalone
        .config
        .control_path
        .parent()
        .expect("parent")
        .to_path_buf();
    fs::create_dir_all(&owned_dir).expect("mkdir");
    assert!(owned_dir.exists());
    drop(standalone);
    assert!(!owned_dir.exists(), "Drop must clean up owned control_dir");
}

#[test]
fn complete_with_loops_and_sequence_edge_cases() {
    assert_eq!(
        ansible_rs_core::expand_sequence_spec("start=1 end=5 stride=2 format=n%02d").expect("s1"),
        vec!["n01", "n03", "n05"]
    );
    assert_eq!(
        ansible_rs_core::expand_sequence_spec("start=10 end=4 stride=-3").expect("s2"),
        vec!["10", "7", "4"]
    );
    assert_eq!(
        ansible_rs_core::expand_sequence_spec("2-6/2:h-%02x").expect("s3"),
        vec!["h-02", "h-04", "h-06"]
    );
    assert_eq!(
        ansible_rs_core::expand_sequence_spec("count=0").expect("s4"),
        Vec::<String>::new()
    );
    assert!(ansible_rs_core::expand_sequence_spec("start=5 end=1 stride=1").is_err());
    assert!(ansible_rs_core::expand_sequence_spec("start=1 end=5 count=3").is_err());

    // Multiple loop directives on one task must be rejected cleanly
    let bad_pb = parse_playbook(
        "- hosts: localhost\n  tasks:\n    - debug: { msg: x }\n      loop: [1, 2]\n      with_items: [3, 4]\n",
    );
    assert!(bad_pb.is_err());
}

#[test]
fn plan_playbook_and_junit_xml_unit_checks() {
    let inv = parse_ini_inventory_full("[web]\nweb1\nweb2\n[db]\ndb1\n").expect("inv");
    let pb = parse_playbook(
        r#"
- name: Plan & JUnit Play
  hosts: web
  gather_facts: false
  tasks:
    - name: Write file <a & b>
      copy:
        content: "ok\n"
        dest: /etc/never_touched.txt
      tags: [deploy]
    - name: Secret step
      debug:
        msg: "SUPER_SECRET_XYZ_123"
      no_log: true
      tags: [deploy]
    - name: Skipped by tag
      debug:
        msg: skip
      tags: [other]
"#,
    )
    .expect("pb");

    let tmp = TempDir::new().expect("tmp");
    let opts = RunOptions {
        target_root: Some(tmp.path().to_path_buf()),
        base_dir: Some(tmp.path().to_path_buf()),
        tags: vec!["deploy".to_string()],
        ..Default::default()
    };

    // plan_playbook must NOT touch target filesystem
    let plan = ansible_rs_core::plan_playbook(&inv, &pb, &opts).expect("plan");
    assert_eq!(plan.total_plays, 1);
    assert_eq!(plan.total_unique_hosts, 2);
    assert_eq!(plan.total_tasks, 3);
    assert_eq!(plan.total_active_tasks, 2);
    assert_eq!(plan.total_host_task_executions, 4);
    assert!(!tmp.path().join("etc/never_touched.txt").exists());

    // Execute and verify JUnit XML escaping & no_log redaction
    let rep = run_playbook(&inv, &pb, &opts).expect("run");
    let xml = ansible_rs_core::render_junit_xml(&rep);
    assert!(xml.contains("tests=\"4\" failures=\"0\" errors=\"0\" skipped=\"0\""));
    assert!(xml.contains("Write file &lt;a &amp; b&gt; [web1]"));
    assert!(!xml.contains("SUPER_SECRET_XYZ_123"));
    assert!(xml.contains("no_log: true"));
}

#[test]
fn ansible_cfg_full_precedence_and_env_overrides() {
    use ansible_rs_core::{AnsibleConfig, GatheringPolicy};
    use std::path::PathBuf;

    let tmp = TempDir::new().expect("tmp");
    let etc_dir = tmp.path().join("etc_ansible");
    let home_dir = tmp.path().join("home_user");
    let cwd_dir = tmp.path().join("project");
    let explicit_dir = tmp.path().join("override_cfg");
    fs::create_dir_all(&etc_dir).expect("etc");
    fs::create_dir_all(&home_dir).expect("home");
    fs::create_dir_all(&cwd_dir).expect("cwd");
    fs::create_dir_all(&explicit_dir).expect("explicit");

    let etc_cfg = etc_dir.join("ansible.cfg");
    fs::write(
        &etc_cfg,
        "[defaults]\nforks = 3\ntimeout = 15\ngathering = explicit\n[ssh_connection]\nretries = 1\n",
    )
    .expect("write etc");

    // 4th tier: /etc/ansible/ansible.cfg fallback
    let mut env = BTreeMap::new();
    env.insert("HOME".to_string(), home_dir.display().to_string());
    let c4 = AnsibleConfig::load_with_env_and_system_path(Some(&cwd_dir), &env, &etc_cfg)
        .expect("etc cfg");
    assert_eq!(c4.source_file.as_deref(), Some(etc_cfg.as_path()));
    assert_eq!(c4.forks, 3);
    assert_eq!(c4.timeout, 15);
    assert_eq!(c4.gathering, GatheringPolicy::Explicit);
    assert_eq!(c4.ssh_connection.retries, 1);

    // 3rd tier: ~/.ansible.cfg beats /etc/ansible/ansible.cfg
    let home_cfg = home_dir.join(".ansible.cfg");
    fs::write(
        &home_cfg,
        "[defaults]\nforks = 7\nhost_key_checking = false\n[ssh_connection]\npipelining = true\n",
    )
    .expect("write home");
    let c3 = AnsibleConfig::load_with_env_and_system_path(Some(&cwd_dir), &env, &etc_cfg)
        .expect("home cfg");
    assert_eq!(c3.source_file.as_deref(), Some(home_cfg.as_path()));
    assert_eq!(c3.forks, 7);
    assert!(!c3.host_key_checking);
    assert!(c3.ssh_connection.pipelining);

    // 2nd tier: ./ansible.cfg beats ~/.ansible.cfg
    let cwd_cfg = cwd_dir.join("ansible.cfg");
    fs::write(
        &cwd_cfg,
        r#"[defaults]
inventory = ./hosts.ini ; inline comment
roles_path = ./custom_roles:./shared_roles
forks = 12
timeout = 30
stdout_callback = json
gathering = smart
fact_path = /etc/ansible/custom_facts.d
host_key_checking = False
vault_password_file = ./vault.pass
vault_identity_list = dev@./dev.pass, prod@./prod.pass

[ssh_connection]
pipelining = True
ssh_args = -o ControlMaster=auto -o ControlPersist=120s
control_path = %(directory)s/%%h-%%p-%%r
retries = 4
"#,
    )
    .expect("write cwd");
    let c2 = AnsibleConfig::load_with_env_and_system_path(Some(&cwd_dir), &env, &etc_cfg)
        .expect("cwd cfg");
    assert_eq!(c2.source_file.as_deref(), Some(cwd_cfg.as_path()));
    assert_eq!(c2.inventory, Some(cwd_dir.join("hosts.ini")));
    assert_eq!(
        c2.roles_path,
        vec![cwd_dir.join("custom_roles"), cwd_dir.join("shared_roles")]
    );
    assert_eq!(c2.forks, 12);
    assert_eq!(c2.timeout, 30);
    assert_eq!(c2.stdout_callback, "json");
    assert_eq!(c2.gathering, GatheringPolicy::Smart);
    assert_eq!(
        c2.fact_path,
        Some(PathBuf::from("/etc/ansible/custom_facts.d"))
    );
    assert!(!c2.host_key_checking);
    assert_eq!(c2.vault_password_file, Some(cwd_dir.join("vault.pass")));
    assert_eq!(c2.vault_identity_list.len(), 2);
    assert!(c2.ssh_connection.pipelining);
    assert_eq!(
        c2.ssh_connection.ssh_args.as_deref(),
        Some("-o ControlMaster=auto -o ControlPersist=120s")
    );
    assert_eq!(
        c2.ssh_connection.control_path.as_deref(),
        Some("%(directory)s/%%h-%%p-%%r")
    );
    assert_eq!(c2.ssh_connection.retries, 4);

    // 1st tier: ANSIBLE_CONFIG (directory form!) beats ./ansible.cfg, and ANSIBLE_* env vars override everything!
    let exp_cfg = explicit_dir.join("ansible.cfg");
    fs::write(&exp_cfg, "[defaults]\nforks = 20\n").expect("write exp");
    env.insert(
        "ANSIBLE_CONFIG".to_string(),
        explicit_dir.display().to_string(),
    );
    env.insert("ANSIBLE_FORKS".to_string(), "33".to_string());
    env.insert("ANSIBLE_TIMEOUT".to_string(), "45".to_string());
    env.insert("ANSIBLE_SSH_RETRIES".to_string(), "6".to_string());
    env.insert("ANSIBLE_SSH_PIPELINING".to_string(), "yes".to_string());
    let c1 = AnsibleConfig::load_with_env_and_system_path(Some(&cwd_dir), &env, &etc_cfg)
        .expect("explicit cfg");
    assert_eq!(c1.source_file.as_deref(), Some(exp_cfg.as_path()));
    assert_eq!(c1.forks, 33);
    assert_eq!(c1.timeout, 45);
    assert_eq!(c1.ssh_connection.retries, 6);
    assert!(c1.ssh_connection.pipelining);
}

#[test]
fn git_module_local_bare_repo_clone_tag_sha_force_update_and_check_diff() {
    use serde_json::Value;
    use std::process::Command;

    let tmp = TempDir::new().expect("tmp");
    let bare = tmp.path().join("repo.git");
    let seed = tmp.path().join("seed");
    let sandbox = tmp.path().join("sandbox");
    fs::create_dir_all(&sandbox).expect("sandbox");

    assert!(Command::new("git")
        .args(["init", "--bare", "-b", "main"])
        .arg(&bare)
        .output()
        .expect("git init bare")
        .status
        .success());
    assert!(Command::new("git")
        .args(["clone"])
        .arg(&bare)
        .arg(&seed)
        .output()
        .expect("git clone")
        .status
        .success());

    let git_env = [
        ("GIT_AUTHOR_NAME", "CI"),
        ("GIT_AUTHOR_EMAIL", "ci@example.com"),
        ("GIT_COMMITTER_NAME", "CI"),
        ("GIT_COMMITTER_EMAIL", "ci@example.com"),
    ];
    fs::write(seed.join("version.txt"), "v1\n").expect("v1");
    assert!(Command::new("git")
        .args(["-C"])
        .arg(&seed)
        .args(["add", "."])
        .envs(git_env)
        .status()
        .expect("add")
        .success());
    assert!(Command::new("git")
        .args(["-C"])
        .arg(&seed)
        .args(["commit", "-m", "v1"])
        .envs(git_env)
        .output()
        .expect("commit1")
        .status
        .success());
    assert!(Command::new("git")
        .args(["-C"])
        .arg(&seed)
        .args(["tag", "v1.0.0"])
        .envs(git_env)
        .status()
        .expect("tag")
        .success());
    let sha1 = String::from_utf8(
        Command::new("git")
            .args(["-C"])
            .arg(&seed)
            .args(["rev-parse", "HEAD"])
            .output()
            .expect("rev1")
            .stdout,
    )
    .expect("utf8")
    .trim()
    .to_string();

    fs::write(seed.join("version.txt"), "v2\n").expect("v2");
    assert!(Command::new("git")
        .args(["-C"])
        .arg(&seed)
        .args(["add", "."])
        .envs(git_env)
        .status()
        .expect("add2")
        .success());
    assert!(Command::new("git")
        .args(["-C"])
        .arg(&seed)
        .args(["commit", "-m", "v2"])
        .envs(git_env)
        .output()
        .expect("commit2")
        .status
        .success());
    let sha2 = String::from_utf8(
        Command::new("git")
            .args(["-C"])
            .arg(&seed)
            .args(["rev-parse", "HEAD"])
            .output()
            .expect("rev2")
            .stdout,
    )
    .expect("utf8")
    .trim()
    .to_string();
    assert!(Command::new("git")
        .args(["-C"])
        .arg(&seed)
        .args(["push", "origin", "main", "--tags"])
        .output()
        .expect("push")
        .status
        .success());

    let inv = parse_ini_inventory_full("[local]\nlocalhost\n").expect("inv");
    let pb = parse_playbook(&format!(
        r#"
- name: Git lifecycle
  hosts: localhost
  gather_facts: false
  tasks:
    - name: Clone main
      ansible.builtin.git:
        repo: "{}"
        dest: /srv/app
        version: main
      register: g_clone
    - name: Checkout tag v1.0.0
      ansible.builtin.git:
        repo: "{}"
        dest: /srv/app
        version: v1.0.0
      register: g_tag
    - name: Update false preserves v1.0.0
      ansible.builtin.git:
        repo: "{}"
        dest: /srv/app
        version: main
        update: false
      register: g_noupdate
"#,
        bare.display(),
        bare.display(),
        bare.display()
    ))
    .expect("pb");

    // Check mode must not create /srv/app
    let check_opts = RunOptions {
        check_mode: true,
        diff_mode: true,
        target_root: Some(sandbox.clone()),
        ..Default::default()
    };
    let check_rep = run_playbook(&inv, &pb, &check_opts).expect("check run");
    assert!(check_rep.succeeded());
    assert!(!sandbox.join("srv/app").exists());
    assert_eq!(
        check_rep.tasks[0].data.get("after"),
        Some(&Value::String(sha2.clone()))
    );

    // Apply mode
    let apply_opts = RunOptions {
        diff_mode: true,
        target_root: Some(sandbox.clone()),
        ..Default::default()
    };
    let rep = run_playbook(&inv, &pb, &apply_opts).expect("apply");
    assert!(rep.succeeded());
    assert_eq!(rep.tasks[0].data.get("before"), Some(&Value::Null));
    assert_eq!(
        rep.tasks[0].data.get("after"),
        Some(&Value::String(sha2.clone()))
    );
    assert!(rep.tasks[0].changed);
    assert_eq!(rep.tasks[1].data.get("before"), Some(&Value::String(sha2)));
    assert_eq!(
        rep.tasks[1].data.get("after"),
        Some(&Value::String(sha1.clone()))
    );
    assert!(rep.tasks[1].changed);
    assert!(!rep.tasks[2].changed);
    assert_eq!(
        rep.tasks[2].data.get("after"),
        Some(&Value::String(sha1.clone()))
    );
    assert_eq!(
        fs::read_to_string(sandbox.join("srv/app/version.txt")).expect("read"),
        "v1\n"
    );

    // Dirty working tree: force: false fails, force: true resets
    fs::write(sandbox.join("srv/app/version.txt"), "DIRTY\n").expect("dirty");
    let dirty_pb = parse_playbook(&format!(
        r#"
- name: Dirty git force test
  hosts: localhost
  gather_facts: false
  tasks:
    - name: Fail without force
      ansible.builtin.git:
        repo: "{}"
        dest: /srv/app
        version: "{}"
        force: false
      ignore_errors: true
      register: g_fail
    - name: Reset with force
      ansible.builtin.git:
        repo: "{}"
        dest: /srv/app
        version: "{}"
        force: true
      register: g_force
"#,
        bare.display(),
        sha1,
        bare.display(),
        sha1
    ))
    .expect("dirty pb");
    let dirty_rep = run_playbook(&inv, &dirty_pb, &apply_opts).expect("dirty run");
    assert!(dirty_rep.succeeded());
    assert!(dirty_rep.tasks[0].failed);
    assert!(dirty_rep.tasks[1].changed);
    assert_eq!(
        fs::read_to_string(sandbox.join("srv/app/version.txt")).expect("clean"),
        "v1\n"
    );
}

#[test]
fn copy_template_validate_guard_archive_wait_for_connection_file_hard_and_systemd() {
    let tmp = TempDir::new().expect("tmp");
    fs::create_dir_all(tmp.path().join("etc")).expect("etc");
    fs::create_dir_all(tmp.path().join("src_data")).expect("src_data");
    fs::write(tmp.path().join("etc/script.sh"), "#!/bin/sh\necho orig\n").expect("orig");
    fs::write(tmp.path().join("src_data/one.txt"), "one\n").expect("one");
    fs::write(tmp.path().join("src_data/two.txt"), "two\n").expect("two");

    let inv = parse_ini_inventory_full("[local]\nlocalhost\n").expect("inv");
    let pb = parse_playbook(
        r##"
- name: Modules Pass 8 comprehensive test
  hosts: localhost
  gather_facts: false
  vars:
    greeting: hello_world
  tasks:
    - name: Wait for connection
      ansible.builtin.wait_for_connection:
        timeout: 5
      register: wfc
    - name: Copy with failing validate preserves original
      ansible.builtin.copy:
        content: "#!/bin/sh\nif [ true\n"
        dest: /etc/script.sh
        validate: "sh -n %s"
      ignore_errors: true
      register: bad_val
    - name: Template with passing validate updates file
      ansible.builtin.template:
        template_content: "#!/bin/sh\necho {{ greeting }}\n"
        dest: /etc/script.sh
        mode: "0755"
        validate: "sh -n %s"
    - name: Create hardlink
      ansible.builtin.file:
        src: /src_data/one.txt
        dest: /src_data/one_hard.txt
        state: hard
    - name: Archive to zip
      ansible.builtin.archive:
        path: /src_data
        dest: /out/data.zip
        format: zip
        remove: false
    - name: Archive to tar.gz
      ansible.builtin.archive:
        path: /src_data
        dest: /out/data.tar.gz
        format: gz
        remove: false
    - name: Systemd unit + drop-in + enable + started
      ansible.builtin.systemd_service:
        name: demoapp
        unit_content: |
          [Unit]
          Description=Demo App
          [Service]
          ExecStart=/usr/bin/true
          [Install]
          WantedBy=multi-user.target
        dropin_name: limits
        dropin_content: |
          [Service]
          LimitNOFILE=65536
        enabled: true
        state: started
        daemon_reload: true
"##,
    )
    .expect("pb");

    let opts = RunOptions {
        diff_mode: true,
        target_root: Some(tmp.path().to_path_buf()),
        ..Default::default()
    };
    let rep1 = run_playbook(&inv, &pb, &opts).expect("run 1");
    assert!(rep1.succeeded());
    assert!(rep1.tasks[0].data.contains_key("elapsed"));
    assert!(rep1.tasks[1].failed);
    assert_eq!(
        fs::read_to_string(tmp.path().join("etc/script.sh")).expect("script"),
        "#!/bin/sh\necho hello_world\n"
    );
    assert!(tmp.path().join("src_data/one_hard.txt").exists());
    assert!(tmp.path().join("out/data.zip").is_file());
    assert!(tmp.path().join("out/data.tar.gz").is_file());
    assert!(tmp
        .path()
        .join("etc/systemd/system/demoapp.service")
        .is_file());
    assert!(tmp
        .path()
        .join("etc/systemd/system/demoapp.service.d/limits.conf")
        .is_file());
    assert!(tmp
        .path()
        .join("etc/systemd/system/multi-user.target.wants/demoapp.service")
        .symlink_metadata()
        .expect("wants link")
        .file_type()
        .is_symlink());

    // Run 2 idempotency (only the ignored bad_val task fails again; all mutating tasks must be changed=false!)
    let rep2 = run_playbook(&inv, &pb, &opts).expect("run 2");
    assert!(rep2.succeeded());
    assert_eq!(rep2.total_changed(), 0);
}

#[test]
fn pass8_jinja2_filters_and_version_test_parity() {
    let eng = TemplateEngine::new();
    let mut vars = BTreeMap::new();
    vars.insert(
        "users".to_string(),
        serde_json::json!([
            {"name": "alice", "groups": ["wheel", "dev"]},
            {"name": "bob"}
        ]),
    );
    vars.insert(
        "infra".to_string(),
        serde_json::json!({
            "servers": [
                {"name": "web1", "status": "active", "port": 8080},
                {"name": "web2", "status": "standby", "port": 8081},
                {"name": "api1", "status": "active", "port": 9000}
            ]
        }),
    );

    assert_eq!(
        eng.eval_expr(
            "users | ansible.builtin.subelements('groups', skip_missing=true) | length",
            &vars
        )
        .expect("subelements"),
        serde_json::json!(2)
    );
    assert_eq!(
        eng.eval_expr(
            "infra | json_query(\"servers[?status=='active'].name\")",
            &vars
        )
        .expect("json_query filter"),
        serde_json::json!(["web1", "api1"])
    );
    assert_eq!(
        eng.eval_expr("infra | json_query('servers[*].port')", &vars)
            .expect("json_query wildcard"),
        serde_json::json!([8080, 8081, 9000])
    );
    assert_eq!(
        eng.eval_expr("['a', 'b'] | product([1, 2]) | list", &vars)
            .expect("product"),
        serde_json::json!([["a", 1], ["a", 2], ["b", 1], ["b", 2]])
    );
    assert_eq!(
        eng.eval_expr(
            "[1, 2] | zip_longest(['a', 'b', 'c'], fillvalue='X') | list",
            &vars
        )
        .expect("zip_longest"),
        serde_json::json!([[1, "a"], [2, "b"], ["X", "c"]])
    );
    assert_eq!(
        eng.eval_expr("'/path/to/archive.tar.gz' | splitext", &vars)
            .expect("splitext"),
        serde_json::json!(["/path/to/archive.tar", ".gz"])
    );
    assert_eq!(
        eng.eval_expr("'/path/to/.bashrc' | splitext", &vars)
            .expect("splitext dotfile"),
        serde_json::json!(["/path/to/.bashrc", ""])
    );
    assert_eq!(
        eng.eval_expr("'/a/b/c' | relpath('/a')", &vars)
            .expect("relpath"),
        serde_json::json!("b/c")
    );
    assert_eq!(
        eng.eval_expr("'/a/b' | relpath('/a/c/d')", &vars)
            .expect("relpath up"),
        serde_json::json!("../../b")
    );
    assert_eq!(
        eng.eval_expr(
            "'https://u:p@example.com:8443/x?a=1#f' | urlsplit('hostname')",
            &vars
        )
        .expect("urlsplit host"),
        serde_json::json!("example.com")
    );
    assert_eq!(
        eng.eval_expr(
            "'https://u:p@example.com:8443/x?a=1#f' | urlsplit('port')",
            &vars
        )
        .expect("urlsplit port"),
        serde_json::json!(8443)
    );
    assert_eq!(
        eng.eval_expr("'10M' | human_to_bytes", &vars)
            .expect("human_to_bytes 10M"),
        serde_json::json!(10_485_760)
    );
    assert_eq!(
        eng.eval_expr("'1.5KB' | human_to_bytes", &vars)
            .expect("human_to_bytes 1.5KB"),
        serde_json::json!(1536)
    );
    assert_eq!(
        eng.eval_expr("'1Kb' | human_to_bytes(isbits=true)", &vars)
            .expect("human_to_bytes bits"),
        serde_json::json!(1024)
    );
    assert_eq!(
        eng.eval_expr("'2.10' is version('2.9', '>=')", &vars)
            .expect("version ge"),
        serde_json::json!(true)
    );
    assert_eq!(
        eng.eval_expr(
            "'1.0.0-alpha' is ansible.builtin.version('1.0.0', '<', version_type='semver')",
            &vars
        )
        .expect("version semver"),
        serde_json::json!(true)
    );
    assert_eq!(
        eng.eval_expr(
            "'2.0' is version('2.0.0', '==', version_type='pep440')",
            &vars
        )
        .expect("version pep440"),
        serde_json::json!(true)
    );
}

proptest! {
    #[test]
    fn fuzz_ansible_cfg_parser_never_panics(input in ".*") {
        let _ = ansible_rs_core::parse_ansible_cfg(&input, None);
    }

    #[test]
    fn fuzz_version_test_and_urlsplit_never_panic(
        v1 in "[0-9a-zA-Z._+-]{0,24}",
        v2 in "[0-9a-zA-Z._+-]{0,24}",
        url in "https?://[a-z0-9.-]{0,20}(:[0-9]{0,6})?/[a-z0-9/_.-]{0,20}"
    ) {
        let eng = TemplateEngine::new();
        let mut vars = BTreeMap::new();
        vars.insert("v1".to_string(), serde_json::Value::String(v1));
        vars.insert("v2".to_string(), serde_json::Value::String(v2));
        vars.insert("u".to_string(), serde_json::Value::String(url));
        let _ = eng.eval_expr("v1 is version(v2, '>=')", &vars);
        let _ = eng.eval_expr("v1 is version(v2, '<', version_type='semver')", &vars);
        let _ = eng.eval_expr("u | urlsplit", &vars);
    }

    #[test]
    fn fuzz_unarchive_corrupt_bytes_never_panic(
        ext in prop_oneof![Just("zip"), Just("tar.gz"), Just("tar.bz2"), Just("tar.xz"), Just("tar")],
        payload in proptest::collection::vec(any::<u8>(), 0..256),
    ) {
        let tmp = TempDir::new().expect("tmp");
        let dest = tmp.path().join("out");
        fs::create_dir_all(&dest).expect("mkdir");
        let arc = tmp.path().join(format!("fuzz.{ext}"));
        fs::write(&arc, &payload).expect("write");

        let inv = parse_ini_inventory_full("[local]\nlocalhost\n").expect("inv");
        let pb_yaml = format!(
            "- hosts: localhost\n  gather_facts: false\n  tasks:\n    - ansible.builtin.unarchive:\n        src: /fuzz.{ext}\n        dest: /out\n        remote_src: true\n"
        );
        let pb = parse_playbook(&pb_yaml).expect("pb");
        let opts = RunOptions {
            target_root: Some(tmp.path().to_path_buf()),
            base_dir: Some(tmp.path().to_path_buf()),
            ..Default::default()
        };
        // Must never panic on arbitrary corrupt/truncated bytes
        let _ = run_playbook(&inv, &pb, &opts);
    }

    #[test]
    fn fuzz_cron_env_and_job_inputs_never_panic(
        name in "[A-Za-z][A-Za-z0-9_]{0,12}",
        val in "[A-Za-z0-9_/:.,-]{1,24}",
        env_flag in any::<bool>(),
        disabled in any::<bool>(),
    ) {
        let tmp = TempDir::new().expect("tmp");
        fs::create_dir_all(tmp.path().join("etc/cron.d")).expect("mkdir");
        let inv = parse_ini_inventory_full("[local]\nlocalhost\n").expect("inv");
        let pb_yaml = if env_flag {
            format!(
                "- hosts: localhost\n  gather_facts: false\n  tasks:\n    - ansible.builtin.cron:\n        name: \"{name}\"\n        env: true\n        value: \"{val}\"\n        user: root\n        cron_file: /etc/cron.d/fuzz\n"
            )
        } else {
            format!(
                "- hosts: localhost\n  gather_facts: false\n  tasks:\n    - ansible.builtin.cron:\n        name: \"{name}\"\n        minute: \"5\"\n        user: root\n        disabled: {disabled}\n        job: \"/bin/echo {val}\"\n        cron_file: /etc/cron.d/fuzz\n"
            )
        };
        let pb = parse_playbook(&pb_yaml).expect("pb");
        let opts = RunOptions {
            target_root: Some(tmp.path().to_path_buf()),
            base_dir: Some(tmp.path().to_path_buf()),
            ..Default::default()
        };
        let r1 = run_playbook(&inv, &pb, &opts).expect("r1");
        prop_assert!(r1.succeeded());
        let r2 = run_playbook(&inv, &pb, &opts).expect("r2");
        prop_assert!(r2.succeeded());
        prop_assert_eq!(r2.total_changed(), 0);
    }

    #[test]
    fn fuzz_synchronize_delete_always_converges_and_idempotent(
        files in proptest::collection::btree_map("[a-z]{1,6}\\.txt", "[a-zA-Z0-9 ]{0,40}", 0..6),
        stale in proptest::collection::btree_map("stale_[a-z]{1,5}\\.txt", "[a-z0-9]{0,20}", 0..4),
    ) {
        let tmp = TempDir::new().expect("tmp");
        let src = tmp.path().join("src");
        let dst = tmp.path().join("dst");
        fs::create_dir_all(&src).expect("src");
        fs::create_dir_all(&dst).expect("dst");
        for (k, v) in &files {
            fs::write(src.join(k), v).expect("write src");
        }
        for (k, v) in &stale {
            fs::write(dst.join(k), v).expect("write stale");
        }

        let inv = parse_ini_inventory_full("[local]\nlocalhost\n").expect("inv");
        let pb = parse_playbook(
            "- hosts: localhost\n  gather_facts: false\n  tasks:\n    - ansible.posix.synchronize:\n        src: /src/\n        dest: /dst/\n        delete: true\n        recursive: true\n        checksum: true\n        archive: true\n",
        ).expect("pb");
        let opts = RunOptions {
            target_root: Some(tmp.path().to_path_buf()),
            base_dir: Some(tmp.path().to_path_buf()),
            ..Default::default()
        };
        let r1 = run_playbook(&inv, &pb, &opts).expect("r1");
        prop_assert!(r1.succeeded());
        for (k, v) in &files {
            let got = fs::read_to_string(dst.join(k)).ok();
            prop_assert_eq!(got.as_deref(), Some(v.as_str()));
        }
        for k in stale.keys() {
            prop_assert!(!dst.join(k).exists());
        }
        let r2 = run_playbook(&inv, &pb, &opts).expect("r2");
        prop_assert!(r2.succeeded());
        prop_assert_eq!(r2.total_changed(), 0);
    }
}

#[test]
fn pass9_cron_extended_env_special_time_disabled_and_validation() {
    let tmp = TempDir::new().expect("tmp");
    fs::create_dir_all(tmp.path().join("etc/cron.d")).expect("mkdir");
    let inv = parse_ini_inventory_full("[local]\nlocalhost\n").expect("inv");
    let pb = parse_playbook(
        r#"
- hosts: localhost
  gather_facts: false
  tasks:
    - ansible.builtin.cron:
        name: PATH
        env: true
        value: /usr/bin:/bin
        user: root
        cron_file: /etc/cron.d/unit_cron
    - ansible.builtin.cron:
        name: MAILTO
        env: true
        value: ops@example.org
        insertafter: PATH
        user: root
        cron_file: /etc/cron.d/unit_cron
    - ansible.builtin.cron:
        name: daily_job
        special_time: daily
        disabled: true
        user: root
        job: /bin/true
        cron_file: /etc/cron.d/unit_cron
"#,
    )
    .expect("pb");
    let opts = RunOptions {
        target_root: Some(tmp.path().to_path_buf()),
        base_dir: Some(tmp.path().to_path_buf()),
        diff_mode: true,
        ..Default::default()
    };
    let r1 = run_playbook(&inv, &pb, &opts).expect("r1");
    assert!(r1.succeeded());
    assert_eq!(r1.total_changed(), 3);
    let content = fs::read_to_string(tmp.path().join("etc/cron.d/unit_cron")).expect("read");
    assert_eq!(
        content,
        "PATH=\"/usr/bin:/bin\"\nMAILTO=\"ops@example.org\"\n#Ansible: daily_job\n#@daily root /bin/true\n"
    );
    let r2 = run_playbook(&inv, &pb, &opts).expect("r2");
    assert!(r2.succeeded());
    assert_eq!(r2.total_changed(), 0);
}

#[test]
fn pass9_synchronize_mock_ssh_push_and_pull_idempotent() {
    let tmp = TempDir::new().expect("tmp");
    let local_src = tmp.path().join("push_src");
    fs::create_dir_all(local_src.join("sub")).expect("mkdir");
    fs::write(local_src.join("a.txt"), "alpha\n").expect("a");
    fs::write(local_src.join("sub/b.txt"), "beta\n").expect("b");

    let mock = std::sync::Arc::new(MockSshTransport::new());
    mock.mkdir_all(Path::new("/srv/remote"), Some(0o755), false, None)
        .expect("mkdir");
    mock.write_file(
        Path::new("/srv/remote/stale.txt"),
        b"old\n",
        Some(0o644),
        false,
        None,
    )
    .expect("stale");

    let inv = parse_ini_inventory_full("[targets]\nssh1 ansible_host=127.0.0.1\n").expect("inv");
    let pb = parse_playbook(&format!(
        r#"
- hosts: targets
  gather_facts: false
  tasks:
    - ansible.posix.synchronize:
        src: "{}/"
        dest: /srv/remote/
        delete: true
        recursive: true
        checksum: true
    - ansible.posix.synchronize:
        mode: pull
        src: /srv/remote/
        dest: "{}/pulled/"
        delete: true
        recursive: true
        checksum: true
"#,
        local_src.display(),
        tmp.path().display()
    ))
    .expect("pb");
    let opts = RunOptions {
        base_dir: Some(tmp.path().to_path_buf()),
        connection: "ssh".to_string(),
        mock_ssh: Some(std::sync::Arc::clone(&mock)),
        ..Default::default()
    };
    let r1 = run_playbook(&inv, &pb, &opts).expect("r1");
    assert!(r1.succeeded());
    assert_eq!(r1.total_changed(), 2);
    let remote_files = mock.file_contents();
    assert!(!remote_files.contains_key(Path::new("/srv/remote/stale.txt")));
    assert_eq!(
        remote_files
            .get(Path::new("/srv/remote/a.txt"))
            .map(Vec::as_slice),
        Some(b"alpha\n".as_slice())
    );
    assert_eq!(
        fs::read_to_string(tmp.path().join("pulled/sub/b.txt")).expect("pulled"),
        "beta\n"
    );
    let r2 = run_playbook(&inv, &pb, &opts).expect("r2");
    assert!(r2.succeeded());
    assert_eq!(r2.total_changed(), 0);
}

#[test]
fn pass9_nested_block_rescue_always_and_meta_clear_facts_end_host() {
    let tmp = TempDir::new().expect("tmp");
    fs::create_dir_all(tmp.path().join("out")).expect("mkdir");
    let inv = parse_ini_inventory_full(
        "[targets]\nh1 ansible_connection=local\nh2 ansible_connection=local\n",
    )
    .expect("inv");
    let pb = parse_playbook(
        r#"
- hosts: targets
  gather_facts: true
  tasks:
    - ansible.builtin.set_fact:
        keep_me: "yes"
    - ansible.builtin.meta: clear_facts
    - block:
        - ansible.builtin.meta: end_host
          when: inventory_hostname == 'h1'
        - block:
            - name: deep_boom
              ansible.builtin.fail:
                msg: "deep-err"
          always:
            - ansible.builtin.copy:
                content: "inner-always\n"
                dest: /out/inner_always.txt
      rescue:
        - ansible.builtin.copy:
            content: "{{ ansible_failed_task.name }}|{{ ansible_failed_result.msg }}|{{ keep_me }}|{{ ansible_os_family | default('CLEARED') }}\n"
            dest: /out/rescued.txt
      always:
        - ansible.builtin.copy:
            content: "outer-always-{{ inventory_hostname }}\n"
            dest: "/out/outer_always_{{ inventory_hostname }}.txt"
"#,
    )
    .expect("pb");
    let opts = RunOptions {
        target_root: Some(tmp.path().to_path_buf()),
        base_dir: Some(tmp.path().to_path_buf()),
        ..Default::default()
    };
    let rep = run_playbook(&inv, &pb, &opts).expect("rep");
    assert!(rep.succeeded());
    assert!(!tmp.path().join("out/outer_always_h1.txt").exists());
    assert_eq!(
        fs::read_to_string(tmp.path().join("out/rescued.txt")).expect("rescued"),
        "deep_boom|deep-err|yes|CLEARED\n"
    );
    assert_eq!(
        fs::read_to_string(tmp.path().join("out/outer_always_h2.txt")).expect("outer"),
        "outer-always-h2\n"
    );
}

// =========================================================================
// Pass 10: mount, ini_file, replace validate, galaxy SemVer resolver, SARIF 2.1.0 lint
// =========================================================================

#[test]
fn pass10_mount_fstab_crud_escaping_boot_swap_and_check_diff() {
    let tmp = TempDir::new().expect("tmp");
    fs::create_dir_all(tmp.path().join("etc")).expect("mkdir");
    fs::write(
        tmp.path().join("etc/fstab"),
        "# Base mounts\n/dev/sda1 / ext4 defaults 0 1\n/swap1 none swap sw 0 0\n/swap2 none swap sw 0 0\n/dev/sdb1 /mnt/legacy ext4 defaults\n",
    )
    .expect("seed fstab");

    let inv = parse_ini_inventory_full("[local]\nlocalhost\n").expect("inv");
    let pb = parse_playbook(
        r#"
- name: Mount fstab file-mode lifecycle
  hosts: localhost
  gather_facts: false
  tasks:
    - name: Add ext4 data mount
      ansible.posix.mount:
        fstab: /etc/fstab
        path: /mnt/data
        src: UUID=abcd-1234
        fstype: ext4
        opts: defaults,noatime
        dump: "0"
        passno: "2"
        state: present
    - name: Add mount with spaces, ampersand, and boot=false
      ansible.posix.mount:
        fstab: /etc/fstab
        path: "/mnt/team share"
        src: "//files/r&d"
        fstype: cifs
        opts: rw,vers=3.0
        boot: false
        opts_no_log: true
        state: present
      register: cifs_res
    - name: Canonicalize 4-field fstab entry
      ansible.posix.mount:
        fstab: /etc/fstab
        path: /mnt/legacy
        src: /dev/sdb1
        fstype: ext4
        opts: defaults
        dump: "0"
        passno: "0"
        state: present
    - name: Remove only /swap1 leaving /swap2 intact
      ansible.posix.mount:
        fstab: /etc/fstab
        path: none
        src: /swap1
        fstype: swap
        state: absent_from_fstab
"#,
    )
    .expect("pb");

    let check_opts = RunOptions {
        target_root: Some(tmp.path().to_path_buf()),
        base_dir: Some(tmp.path().to_path_buf()),
        check_mode: true,
        diff_mode: true,
        ..Default::default()
    };
    let check_rep = run_playbook(&inv, &pb, &check_opts).expect("check");
    assert!(check_rep.succeeded());
    assert_eq!(check_rep.total_changed(), 4);
    assert!(check_rep.tasks.iter().all(|t| t.diff.is_some()));

    let opts = RunOptions {
        target_root: Some(tmp.path().to_path_buf()),
        base_dir: Some(tmp.path().to_path_buf()),
        diff_mode: true,
        ..Default::default()
    };
    let r1 = run_playbook(&inv, &pb, &opts).expect("r1");
    assert!(r1.succeeded(), "r1={r1:?}");
    assert_eq!(r1.total_changed(), 4);
    // `opts_no_log: true` suppresses `opts` from returned module data.
    assert!(!r1.tasks[1].data.contains_key("opts"));

    let fstab_text = fs::read_to_string(tmp.path().join("etc/fstab")).expect("read fstab");
    assert_eq!(
        fstab_text,
        "# Base mounts\n\
/dev/sda1 / ext4 defaults 0 1\n\
/swap2 none swap sw 0 0\n\
/dev/sdb1 /mnt/legacy ext4 defaults 0 0\n\
UUID=abcd-1234 /mnt/data ext4 defaults,noatime 0 2\n\
//files/r\\046d /mnt/team\\040share cifs rw,vers=3.0,noauto 0 0\n"
    );

    // Run 2 must be strictly idempotent (0 changed).
    let r2 = run_playbook(&inv, &pb, &opts).expect("r2");
    assert!(r2.succeeded());
    assert_eq!(r2.total_changed(), 0);
}

#[test]
fn pass10_ini_file_exclusive_modify_inactive_ignore_spaces_and_section_has_values() {
    let tmp = TempDir::new().expect("tmp");
    fs::create_dir_all(tmp.path().join("etc")).expect("mkdir");
    fs::write(
        tmp.path().join("etc/wg.conf"),
        "[main]\n# workers = 2\nkeep=spaced\n\n[Peer]\nAllowedIps = 10.0.0.1/32\nPublicKey = OLD_A\n\n[Peer]\nAllowedIps = 10.0.0.2/32\nPublicKey = OLD_B\n",
    )
    .expect("seed ini");

    let inv = parse_ini_inventory_full("[local]\nlocalhost\n").expect("inv");
    let pb = parse_playbook(
        r#"
- name: Advanced community.general.ini_file options
  hosts: localhost
  gather_facts: false
  tasks:
    - name: Uncomment inactive workers option
      community.general.ini_file:
        path: /etc/wg.conf
        section: main
        option: workers
        value: "8"
    - name: Ignore spaces on already-matching key
      community.general.ini_file:
        path: /etc/wg.conf
        section: main
        option: keep
        value: spaced
        ignore_spaces: true
    - name: Add multiple values with exclusive=false
      community.general.ini_file:
        path: /etc/wg.conf
        section: main
        option: allow
        values: ["10.0.0.1", "10.0.0.2"]
        exclusive: false
    - name: Update second Peer using section_has_values
      community.general.ini_file:
        path: /etc/wg.conf
        section: Peer
        section_has_values:
          - option: AllowedIps
            value: 10.0.0.2/32
        option: PublicKey
        value: NEW_B
"#,
    )
    .expect("pb");

    let opts = RunOptions {
        target_root: Some(tmp.path().to_path_buf()),
        base_dir: Some(tmp.path().to_path_buf()),
        diff_mode: true,
        ..Default::default()
    };
    let r1 = run_playbook(&inv, &pb, &opts).expect("r1");
    assert!(r1.succeeded(), "r1={r1:?}");
    // Task 2 (ignore_spaces) should NOT mark changed!
    assert_eq!(r1.recap["localhost"].changed, 3);
    let content = fs::read_to_string(tmp.path().join("etc/wg.conf")).expect("read");
    assert!(content.contains("workers = 8\n"));
    assert!(content.contains("keep=spaced\n"));
    assert!(content.contains("allow = 10.0.0.1\nallow = 10.0.0.2\n"));
    assert!(content.contains("PublicKey = OLD_A\n"));
    assert!(content.contains("PublicKey = NEW_B\n"));

    let r2 = run_playbook(&inv, &pb, &opts).expect("r2");
    assert!(r2.succeeded());
    assert_eq!(r2.total_changed(), 0);
}

#[test]
fn pass10_replace_validate_named_backrefs_and_greedy_before_anchor() {
    let tmp = TempDir::new().expect("tmp");
    fs::create_dir_all(tmp.path().join("etc")).expect("mkdir");
    fs::write(
        tmp.path().join("etc/app.sh"),
        "PORT=80\n# MARK\nPORT=81\n# MARK\nPORT=82\n",
    )
    .expect("seed sh");

    let inv = parse_ini_inventory_full("[local]\nlocalhost\n").expect("inv");
    let pb = parse_playbook(
        r#"
- name: Replace validate and backrefs
  hosts: localhost
  gather_facts: false
  tasks:
    - name: Valid shell edit with before-only greedy anchor and named backref
      ansible.builtin.replace:
        path: /etc/app.sh
        before: '# MARK'
        regexp: '^(?P<k>PORT)=([0-9]+)$'
        replace: '\g<k>=\g<2>00 # $usd'
        validate: 'sh -n %s'
    - name: Invalid shell edit rejected by validate without touching file
      block:
        - name: Attempt broken shell syntax
          ansible.builtin.replace:
            path: /etc/app.sh
            regexp: '^PORT=82$'
            replace: 'if [ broken'
            validate: 'sh -n %s'
      rescue:
        - name: Record validate failure
          ansible.builtin.set_fact:
            validate_rejected: true
"#,
    )
    .expect("pb");

    let opts = RunOptions {
        target_root: Some(tmp.path().to_path_buf()),
        base_dir: Some(tmp.path().to_path_buf()),
        allow_commands: true,
        ..Default::default()
    };
    let r1 = run_playbook(&inv, &pb, &opts).expect("r1");
    assert!(r1.succeeded(), "r1={r1:?}");
    assert_eq!(r1.recap["localhost"].rescued, 1);
    assert_eq!(r1.host_facts["localhost"]["validate_rejected"], json!(true));
    assert_eq!(
        fs::read_to_string(tmp.path().join("etc/app.sh")).expect("read"),
        "PORT=8000 # $usd\n# MARK\nPORT=8100 # $usd\n# MARK\nPORT=82\n"
    );
}

#[test]
fn pass10_galaxy_semver_backtracking_conflicts_cycles_and_lockfile() {
    use ansible_rs_core::{
        parse_galaxy_catalog_yaml, parse_requirements_yaml, resolve_galaxy_dependencies, SemVer,
        VersionReq,
    };

    // SemVer operators: >=, <=, >, <, ==, !=, ~=
    let req = VersionReq::parse(">=1.2.0,<2.0.0,!=1.5.0").expect("req");
    assert!(req.matches(&SemVer::parse("1.2.0").expect("v")));
    assert!(req.matches(&SemVer::parse("1.9.9").expect("v")));
    assert!(!req.matches(&SemVer::parse("1.5.0").expect("v")));
    assert!(!req.matches(&SemVer::parse("2.0.0").expect("v")));

    let compat = VersionReq::parse("~=1.4.2").expect("compat");
    assert!(compat.matches(&SemVer::parse("1.4.2").expect("v")));
    assert!(compat.matches(&SemVer::parse("1.4.9").expect("v")));
    assert!(!compat.matches(&SemVer::parse("1.4.1").expect("v")));
    assert!(!compat.matches(&SemVer::parse("1.5.0").expect("v")));

    // Diamond dependency requiring backtracking from app.web 2.0.0 -> 1.5.0!
    let catalog = parse_galaxy_catalog_yaml(
        r#"
collections:
  app.web:
    - version: "2.0.0"
      dependencies:
        core.net: ">=2.0.0"
    - version: "1.5.0"
      dependencies:
        core.net: ">=1.0.0,<2.0.0"
  app.db:
    - version: "1.2.0"
      dependencies:
        core.net: "~=1.4.0"
  core.net:
    - version: "2.1.0"
    - version: "1.4.3"
    - version: "1.4.0"
    - version: "1.2.0"
"#,
    )
    .expect("catalog");
    let reqs = parse_requirements_yaml(
        r#"
collections:
  - name: app.web
    version: ">=1.0.0"
  - name: app.db
    version: ">=1.0.0"
"#,
    )
    .expect("reqs");

    let lock = resolve_galaxy_dependencies(&reqs, &[], &[], Some(&catalog)).expect("resolve");
    assert!(lock.passed, "lock={lock:?}");
    assert_eq!(lock.resolved_collections["app.web"].version, "1.5.0");
    assert_eq!(lock.resolved_collections["app.db"].version, "1.2.0");
    assert_eq!(lock.resolved_collections["core.net"].version, "1.4.3");
    let net_pos = lock
        .install_order
        .iter()
        .position(|x| x == "collection:core.net")
        .expect("core.net in install_order");
    let web_pos = lock
        .install_order
        .iter()
        .position(|x| x == "collection:app.web")
        .expect("app.web in install_order");
    assert!(net_pos < web_pos);

    // Unsatisfiable range conflict
    let bad_reqs = parse_requirements_yaml(
        r#"
collections:
  - name: core.net
    version: ">=2.0.0"
  - name: core.net
    version: "<1.5.0"
"#,
    )
    .expect("bad_reqs");
    let conflict_lock =
        resolve_galaxy_dependencies(&bad_reqs, &[], &[], Some(&catalog)).expect("resolve conflict");
    assert!(!conflict_lock.passed);
    assert!(!conflict_lock.conflicts.is_empty());

    // Transitive cycle detection
    let cyc_catalog = parse_galaxy_catalog_yaml(
        r#"
collections:
  acme.alpha:
    - version: "1.0.0"
      dependencies:
        acme.beta: ">=1.0.0"
  acme.beta:
    - version: "1.0.0"
      dependencies:
        acme.alpha: ">=1.0.0"
"#,
    )
    .expect("cyc_catalog");
    let cyc_reqs = parse_requirements_yaml("collections:\n  - name: acme.alpha\n").expect("r");
    let cyc_lock =
        resolve_galaxy_dependencies(&cyc_reqs, &[], &[], Some(&cyc_catalog)).expect("cyc");
    assert!(!cyc_lock.passed);
    assert!(!cyc_lock.cycles.is_empty());
}

#[test]
fn pass10_lint_sarif_210_rules_and_schema() {
    use ansible_rs_core::{lint_playbook_str, render_lint_sarif};

    let dirty = r#"---
- name: SARIF test playbook
  hosts: all
  vars:
    db_credential: "plain-sample-value"
  tasks:
    - ansible.builtin.copy:
        content: "hi\n"
        dest: /etc/hi.conf
    - name: Unpinned octal mode
      ansible.builtin.file:
        path: /etc/app
        state: directory
        mode: '0777'
    - name: Risky command without creates or changed_when
      ansible.builtin.command: /usr/bin/true
      ignore_errors: true
"#;
    let rep = lint_playbook_str(dirty, "site.yml");
    assert!(!rep.passed);
    assert!(!rep.passed_strict());

    let sarif = render_lint_sarif(&rep);
    assert_eq!(sarif["version"], "2.1.0");
    assert!(sarif["$schema"]
        .as_str()
        .expect("schema")
        .contains("sarif-2.1.0"));
    let rules = sarif["runs"][0]["tool"]["driver"]["rules"]
        .as_array()
        .expect("rules");
    let results = sarif["runs"][0]["results"].as_array().expect("results");
    let mut seen_ids = std::collections::BTreeSet::new();
    for res in results {
        let rid = res["ruleId"].as_str().expect("ruleId");
        let ridx = res["ruleIndex"].as_u64().expect("ruleIndex") as usize;
        assert_eq!(rules[ridx]["id"].as_str(), Some(rid));
        assert!(
            res["locations"][0]["physicalLocation"]["region"]["startLine"]
                .as_u64()
                .expect("startLine")
                >= 1
        );
        seen_ids.insert(rid.to_string());
    }
    assert!(seen_ids.contains("unnamed-task"), "seen={seen_ids:?}");
    assert!(
        seen_ids.contains("risky-file-permissions"),
        "seen={seen_ids:?}"
    );
    assert!(seen_ids.contains("no-changed-when"), "seen={seen_ids:?}");
    assert!(seen_ids.contains("ignore-errors"), "seen={seen_ids:?}");
    assert!(seen_ids.contains("hardcoded-secret"), "seen={seen_ids:?}");
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn fuzz_semver_and_version_req_never_panics(raw in ".{0,96}") {
        let _ = ansible_rs_core::SemVer::parse(&raw);
        let _ = ansible_rs_core::VersionReq::parse(&raw);
    }

    #[test]
    fn prop_semver_total_order_and_compatible_range(
        maj in 0u64..10,
        min in 0u64..10,
        pat in 0u64..10,
        bump in 0u64..5,
    ) {
        let base = ansible_rs_core::SemVer::parse(&format!("{maj}.{min}.{pat}")).expect("base");
        let patched = ansible_rs_core::SemVer::parse(&format!("{maj}.{min}.{}", pat + bump)).expect("patched");
        let next_minor = ansible_rs_core::SemVer::parse(&format!("{maj}.{}.0", min + 1)).expect("next_minor");
        let req = ansible_rs_core::VersionReq::parse(&format!("~={maj}.{min}.{pat}")).expect("req");
        prop_assert!(req.matches(&base));
        prop_assert!(req.matches(&patched));
        prop_assert!(!req.matches(&next_minor));
        prop_assert!(base <= patched);
        prop_assert!(patched < next_minor);
    }

    #[test]
    fn fuzz_lint_sarif_210_always_valid_schema(input in ".{0,192}") {
        let rep = ansible_rs_core::lint_playbook_str(&input, "fuzz.yml");
        let sarif = ansible_rs_core::render_lint_sarif(&rep);
        prop_assert_eq!(sarif["version"].as_str(), Some("2.1.0"));
        let rules = sarif["runs"][0]["tool"]["driver"]["rules"].as_array().expect("rules");
        let results = sarif["runs"][0]["results"].as_array().expect("results");
        for r in results {
            let rid = r["ruleId"].as_str().expect("rid");
            let ridx = r["ruleIndex"].as_u64().expect("ridx") as usize;
            prop_assert_eq!(rules[ridx]["id"].as_str(), Some(rid));
            let line = r["locations"][0]["physicalLocation"]["region"]["startLine"].as_u64().expect("line");
            prop_assert!(line >= 1);
        }
    }
}
