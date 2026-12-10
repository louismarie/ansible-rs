use crate::error::AnsibleError;
use crate::runner::{PlaybookReport, TaskRecord, TaskStatus};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

const JUNIT_NO_LOG_MSG: &str =
    "the output has been hidden due to the fact that 'no_log: true' was specified for this result";

/// Escape arbitrary text for safe inclusion in XML 1.0 text nodes and attribute values.
/// Strips illegal XML 1.0 control characters (`< 0x20` except `\t`, `\n`, `\r`).
pub fn escape_xml(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 16);
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            '\t' | '\n' | '\r' => out.push(ch),
            c if (c as u32) < 0x20 || c == '\u{FFFE}' || c == '\u{FFFF}' => {
                // Strip illegal XML 1.0 control characters so CI parsers never reject the report.
            }
            c => out.push(c),
        }
    }
    out
}

/// Render a deterministic JUnit XML `<testsuites>` report for GitLab CI, GitHub Actions,
/// and Jenkins from a `PlaybookReport`. Strictly XML-escaped and `no_log`-redacted.
pub fn render_junit_xml(report: &PlaybookReport) -> String {
    // Group all tasks + executed handlers by play name while preserving `plays_run` order.
    let mut by_play: BTreeMap<String, Vec<&TaskRecord>> = BTreeMap::new();
    for play_name in &report.plays_run {
        by_play.entry(play_name.clone()).or_default();
    }
    for rec in report.tasks.iter().chain(report.handlers_executed.iter()) {
        by_play.entry(rec.play.clone()).or_default().push(rec);
    }

    let mut ordered_plays: Vec<String> = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for p in &report.plays_run {
        if seen.insert(p.clone()) {
            ordered_plays.push(p.clone());
        }
    }
    for p in by_play.keys() {
        if seen.insert(p.clone()) {
            ordered_plays.push(p.clone());
        }
    }

    let total_tests: usize = by_play.values().map(Vec::len).sum();
    let total_failures: usize = by_play
        .values()
        .flat_map(|v| v.iter())
        .filter(|r| r.status == TaskStatus::Failed)
        .count();
    let total_skipped: usize = by_play
        .values()
        .flat_map(|v| v.iter())
        .filter(|r| r.status == TaskStatus::Skipped)
        .count();

    let mut xml = String::with_capacity(512 + total_tests * 180);
    xml.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    xml.push_str(&format!(
        "<testsuites name=\"ansible-rs\" tests=\"{total_tests}\" failures=\"{total_failures}\" errors=\"0\" skipped=\"{total_skipped}\">\n"
    ));

    for play_name in ordered_plays {
        let records = by_play.get(&play_name).map(Vec::as_slice).unwrap_or(&[]);
        let suite_tests = records.len();
        let suite_failures = records
            .iter()
            .filter(|r| r.status == TaskStatus::Failed)
            .count();
        let suite_skipped = records
            .iter()
            .filter(|r| r.status == TaskStatus::Skipped)
            .count();

        xml.push_str(&format!(
            "  <testsuite name=\"{}\" tests=\"{suite_tests}\" failures=\"{suite_failures}\" errors=\"0\" skipped=\"{suite_skipped}\">\n",
            escape_xml(&play_name)
        ));

        for rec in records {
            let status_str = match rec.status {
                TaskStatus::Ok => "ok",
                TaskStatus::Changed => "changed",
                TaskStatus::Skipped => "skipped",
                TaskStatus::Failed => "failed",
                TaskStatus::Ignored => "ignored",
            };
            let prefix = if rec.is_handler { "[handler] " } else { "" };
            let tc_name = format!("{prefix}{} [{}]", rec.task, rec.host);
            let classname = format!("{}.{}", rec.play, rec.host);

            let has_child = rec.status == TaskStatus::Skipped
                || rec.status == TaskStatus::Failed
                || rec.no_log
                || rec.msg.is_some()
                || rec.diff.is_some();

            if !has_child {
                xml.push_str(&format!(
                    "    <testcase classname=\"{}\" name=\"{}\" status=\"{status_str}\" />\n",
                    escape_xml(&classname),
                    escape_xml(&tc_name),
                ));
                continue;
            }

            xml.push_str(&format!(
                "    <testcase classname=\"{}\" name=\"{}\" status=\"{status_str}\">\n",
                escape_xml(&classname),
                escape_xml(&tc_name),
            ));

            match rec.status {
                TaskStatus::Skipped => {
                    let skip_msg = if rec.no_log {
                        JUNIT_NO_LOG_MSG
                    } else {
                        rec.msg.as_deref().unwrap_or("Conditional result was False")
                    };
                    xml.push_str(&format!(
                        "      <skipped message=\"{}\" />\n",
                        escape_xml(skip_msg)
                    ));
                }
                TaskStatus::Failed => {
                    let fail_msg = if rec.no_log {
                        JUNIT_NO_LOG_MSG
                    } else {
                        rec.msg.as_deref().unwrap_or("Task failed")
                    };
                    xml.push_str(&format!(
                        "      <failure type=\"TaskFailed\" message=\"{}\">{}</failure>\n",
                        escape_xml(fail_msg),
                        escape_xml(fail_msg)
                    ));
                }
                _ => {}
            }

            if rec.no_log {
                if rec.status != TaskStatus::Failed && rec.status != TaskStatus::Skipped {
                    xml.push_str(&format!(
                        "      <system-out>{}</system-out>\n",
                        escape_xml(JUNIT_NO_LOG_MSG)
                    ));
                }
            } else if rec.status != TaskStatus::Failed && rec.status != TaskStatus::Skipped {
                let mut sys_out = String::new();
                if let Some(m) = &rec.msg {
                    if !m.is_empty() {
                        sys_out.push_str(m);
                    }
                }
                if let Some(d) = &rec.diff {
                    if !d.is_empty() {
                        if !sys_out.is_empty() {
                            sys_out.push('\n');
                        }
                        sys_out.push_str(d);
                    }
                }
                if !sys_out.is_empty() {
                    xml.push_str(&format!(
                        "      <system-out>{}</system-out>\n",
                        escape_xml(&sys_out)
                    ));
                }
            }

            xml.push_str("    </testcase>\n");
        }

        xml.push_str("  </testsuite>\n");
    }

    xml.push_str("</testsuites>\n");
    xml
}

/// Write a JUnit XML report for `report` to `path` (creating parent directories if needed).
pub fn write_junit_xml(report: &PlaybookReport, path: &Path) -> Result<(), AnsibleError> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() && !parent.exists() {
            fs::create_dir_all(parent)
                .map_err(|e| AnsibleError::io(parent.display().to_string(), e))?;
        }
    }
    let xml = render_junit_xml(report);
    fs::write(path, xml.as_bytes()).map_err(|e| AnsibleError::io(path.display().to_string(), e))
}
