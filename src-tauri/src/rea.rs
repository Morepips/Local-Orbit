//! Read-only JavaScript structure reports from the REA runtime bundled with Orbit.

use serde_json::{json, Value};
use std::{
    collections::BTreeSet,
    io::Read,
    os::windows::process::CommandExt,
    path::{Component, Path, Prefix},
    process::{Command, ExitStatus, Stdio},
    time::{Duration, Instant},
};
use wait_timeout::ChildExt;

const MAX_OUTPUT: u64 = 32 * 1024 * 1024;
const MAX_DIAGNOSTICS: usize = 8 * 1024;
const FIRST_SOURCE_TIMEOUT_MS: u32 = 15_000;
const RETRY_SOURCE_TIMEOUT_MS: u32 = 30_000;
const ANALYSIS_TIMEOUT: Duration = Duration::from_secs(90);

pub fn definition() -> Value {
    json!({"type":"function","function":{
        "name":"rea_inspect",
        "description":"Use Orbit's bundled REA to inspect the structure of an extracted JavaScript or Electron app you own or have permission to inspect. Supply its local folder containing package.json. Returns relative module paths and analysis counts. Reads static files and does not execute the target.",
        "parameters":{"type":"object","properties":{"path":{"type":"string","description":"Local application folder with package.json."}},"required":["path"],"additionalProperties":false}
    }})
}

pub fn inspect(
    runtime: &Path,
    target: &Path,
    check_running: impl Fn() -> Result<(), String>,
) -> Result<String, String> {
    inspect_with_timeout(runtime, target, &check_running, FIRST_SOURCE_TIMEOUT_MS)
}

fn inspect_with_timeout(
    runtime: &Path,
    target: &Path,
    check_running: &impl Fn() -> Result<(), String>,
    source_timeout_ms: u32,
) -> Result<String, String> {
    let target = target
        .canonicalize()
        .map_err(|_| "The REA application folder could not be opened.")?;
    if !matches!(target.components().next(), Some(Component::Prefix(prefix))
        if matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
        || !target.is_dir()
        || !target.join("package.json").is_file()
    {
        return Err("Choose an extracted JavaScript or Electron application folder on a local drive that contains package.json.".into());
    }
    let node = runtime.join("node.exe");
    let cli = runtime.join("node_modules/rea-agents/scripts/rea.mjs");
    if !node.is_file() || !cli.is_file() {
        return Err("This development build has no bundled REA runtime. Build Orbit with its Windows packaging command.".into());
    }

    let start = Instant::now();
    let first = run_attempt(runtime, &target, source_timeout_ms, start, check_running)?;
    match first.report() {
        Ok(report) => summarize(&report).map(|summary| summary.to_string()),
        Err(failure) if failure.retryable => {
            let retry = run_attempt(
                runtime,
                &target,
                RETRY_SOURCE_TIMEOUT_MS,
                start,
                check_running,
            )?;
            let mut summary: Value = match retry.report() {
                Ok(report) => summarize(&report)?,
                Err(retry_failure) => {
                    return Err(format!(
                        "{} One retry also failed: {}",
                        failure.message, retry_failure.message
                    ));
                }
            };
            summary["recovered_after_retry"] = json!(true);
            summary["initial_failure"] = json!(failure.message);
            Ok(summary.to_string())
        }
        Err(failure) => Err(failure.message),
    }
}

fn run_attempt(
    runtime: &Path,
    target: &Path,
    source_timeout_ms: u32,
    start: Instant,
    check_running: &impl Fn() -> Result<(), String>,
) -> Result<Attempt, String> {
    let check_budget = || {
        check_running()?;
        if start.elapsed() >= ANALYSIS_TIMEOUT {
            return Err(
                "REA reached its 90-second analysis limit. Try a smaller application folder."
                    .into(),
            );
        }
        Ok(())
    };
    check_budget()?;
    let mut child = Command::new(runtime.join("node.exe"))
        .arg(runtime.join("node_modules/rea-agents/scripts/rea.mjs"))
        .arg("analyze-javascript-application")
        .arg(target)
        .args([
            "--semantic-analysis",
            "structure-only",
            "--max-heap-mb",
            "512",
            "--analysis-timeout-ms",
            &source_timeout_ms.to_string(),
            "--detail",
            "complete",
            "--no-retain",
            "--filter-output",
            "error,message,normalized_result.statistics,normalized_result.graph.nodes",
            "--json",
        ])
        .current_dir(runtime)
        .env_remove("NODE_OPTIONS")
        .env_remove("NODE_PATH")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .spawn()
        .map_err(|_| "Orbit could not start the bundled REA runtime.")?;
    let stdout = child.stdout.take().expect("REA stdout is piped");
    let reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        stdout
            .take(MAX_OUTPUT + 1)
            .read_to_end(&mut bytes)
            .map(|_| bytes)
    });
    let stderr = child.stderr.take().expect("REA stderr is piped");
    let diagnostics = std::thread::spawn(move || diagnostics_tail(stderr));
    let status = loop {
        if let Err(error) = check_budget() {
            let _ = child.kill();
            let _ = child.wait();
            return Err(error);
        }
        match child.wait_timeout(Duration::from_millis(100)) {
            Ok(Some(status)) => break status,
            Ok(None) => continue,
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("Windows could not wait for the bundled REA runtime.".into());
            }
        }
    };

    let output = reader
        .join()
        .ok()
        .and_then(Result::ok)
        .ok_or("Orbit could not read the REA report.")?;
    if output.len() as u64 > MAX_OUTPUT {
        return Err(
            "The REA report exceeded its size limit. Try a smaller application folder.".into(),
        );
    }
    let diagnostics = diagnostics
        .join()
        .ok()
        .and_then(Result::ok)
        .ok_or("Orbit could not read the REA diagnostics.")?;
    Ok(Attempt {
        status,
        output,
        diagnostics,
    })
}

fn diagnostics_tail(mut input: impl Read) -> std::io::Result<Vec<u8>> {
    let mut tail = Vec::with_capacity(MAX_DIAGNOSTICS);
    let mut chunk = [0; MAX_DIAGNOSTICS / 2];
    loop {
        let count = input.read(&mut chunk)?;
        if count == 0 {
            return Ok(tail);
        }
        let extra = (tail.len() + count).saturating_sub(MAX_DIAGNOSTICS);
        tail.drain(..extra);
        tail.extend_from_slice(&chunk[..count]);
    }
}

struct Attempt {
    status: ExitStatus,
    output: Vec<u8>,
    diagnostics: Vec<u8>,
}

struct AttemptFailure {
    message: String,
    retryable: bool,
}

impl Attempt {
    fn report(self) -> Result<Value, AttemptFailure> {
        let report = serde_json::from_slice::<Value>(&self.output);
        if self.status.success() {
            return report.map_err(|_| AttemptFailure {
                message: "REA returned an invalid report.".into(),
                retryable: false,
            });
        }
        Err(attempt_failure(
            self.status.code(),
            report.as_ref().ok(),
            &String::from_utf8_lossy(&self.diagnostics),
        ))
    }
}

fn diagnostic_label(value: &Value) -> Option<&str> {
    value.as_str().filter(|text| {
        !text.is_empty()
            && text.len() <= 64
            && text
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
    })
}

fn attempt_failure(exit: Option<i32>, report: Option<&Value>, stderr: &str) -> AttemptFailure {
    let code = report
        .and_then(|value| value.get("code"))
        .and_then(diagnostic_label);
    let phase = stderr.lines().rev().find_map(|line| {
        let event: Value = serde_json::from_str(line).ok()?;
        event
            .pointer("/rea_progress/phase")
            .and_then(diagnostic_label)
            .map(str::to_owned)
    });
    let cleanup_incomplete = code == Some("cleanup_incomplete")
        || report
            .and_then(|value| value.pointer("/details/cleanup"))
            .and_then(Value::as_str)
            == Some("incomplete")
        || stderr.contains("Failed to close CLI resources:")
        || stderr.contains("CLI resource cleanup failed");
    let invalid_runtime = stderr.contains("REA configuration is invalid:")
        || stderr.contains("ERR_MODULE_NOT_FOUND")
        || stderr.contains("Unsupported Node.js");
    let mut message = format!(
        "REA could not produce a static report (exit {}).",
        exit.unwrap_or(-1)
    );
    if let Some(code) = code {
        message.push_str(&format!(" REA error: {code}."));
    }
    if let Some(phase) = phase {
        message.push_str(&format!(" Last analysis phase: {phase}."));
    }
    if cleanup_incomplete {
        message.push_str(" REA reported incomplete cleanup.");
    } else if invalid_runtime {
        message.push_str(" Check the bundled REA runtime and its configuration.");
    }
    let retryable = exit == Some(1)
        && !cleanup_incomplete
        && !invalid_runtime
        && report
            .and_then(|value| value.get("retryable"))
            .and_then(Value::as_bool)
            == Some(true);
    AttemptFailure { message, retryable }
}

fn summarize(report: &Value) -> Result<Value, String> {
    let statistics = report
        .pointer("/normalized_result/statistics")
        .ok_or("REA returned no analysis statistics.")?;
    let nodes = report
        .pointer("/normalized_result/graph/nodes")
        .and_then(Value::as_array)
        .ok_or("REA returned no application graph.")?;
    let labels: BTreeSet<&str> = nodes
        .iter()
        .filter(|node| {
            matches!(
                node["kind"].as_str(),
                Some("javascript-asset" | "javascript-module")
            )
        })
        .flat_map(|node| node["observations"].as_array().into_iter().flatten())
        .filter_map(|observation| observation["label"].as_str())
        .filter(|label| {
            label.len() <= 240
                && !label.chars().any(char::is_control)
                && !label.contains(':')
                && !label.starts_with(['/', '\\'])
                && !label.split(['/', '\\']).any(|part| part == "..")
        })
        .collect();

    Ok(json!({
        "tool": "REA",
        "analysis": "JavaScript structure",
        "parsed_files": statistics["parsed_javascript_files"].as_u64(),
        "skipped_files": statistics["skipped_javascript_files"].as_u64(),
        "parse_failures": statistics["parse_failures"].as_u64(),
        "module_paths": labels.iter().take(35).copied().collect::<Vec<_>>(),
        "additional_module_paths": labels.len().saturating_sub(35)
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires the Windows REA build staging step"]
    fn bundled_rea_inspects_a_local_fixture() {
        let base = Path::new(env!("CARGO_MANIFEST_DIR"));
        let runtime = base.join("resources/rea-runtime");
        let fixture = base
            .join("../work")
            .join(format!("rea smoke {}", std::process::id()));
        std::fs::create_dir_all(fixture.parent().unwrap()).unwrap();
        std::fs::create_dir(&fixture).unwrap();
        struct Cleanup(std::path::PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                for file in ["main.js", "package.json"] {
                    let _ = std::fs::remove_file(self.0.join(file));
                }
                let _ = std::fs::remove_dir(&self.0);
            }
        }
        let _cleanup = Cleanup(fixture.clone());
        std::fs::write(
            fixture.join("package.json"),
            r#"{"name":"orbit-rea-smoke","type":"module"}"#,
        )
        .unwrap();
        std::fs::write(fixture.join("main.js"), "export const message = 'hello';").unwrap();
        let output = inspect(&runtime, &fixture, || Ok(())).unwrap();
        let result: Value = serde_json::from_str(&output).unwrap();
        assert_eq!(result["parsed_files"], 1);
        assert_eq!(result["module_paths"], json!(["main.js"]));
        assert!(result.get("recovered_after_retry").is_none());

        let recovered: Value =
            serde_json::from_str(&inspect_with_timeout(&runtime, &fixture, &|| Ok(()), 1).unwrap())
                .unwrap();
        assert_eq!(recovered["module_paths"], json!(["main.js"]));
        assert_eq!(recovered["recovered_after_retry"], true);
        assert!(recovered["initial_failure"]
            .as_str()
            .unwrap()
            .contains("provider_timeout"));
    }

    #[test]
    fn retry_uses_typed_diagnostics_and_respects_cleanup() {
        let timeout = json!({"code": "provider_timeout", "retryable": true});
        let progress =
            r#"{"rea_progress":{"phase":"parse_javascript_source","message":"private input"}}"#;
        let failure = attempt_failure(Some(1), Some(&timeout), progress);
        assert!(failure.retryable);
        assert!(failure.message.contains("provider_timeout"));
        assert!(failure.message.contains("parse_javascript_source"));
        assert!(!failure.message.contains("private input"));

        let incomplete = json!({
            "code": "provider_timeout",
            "retryable": true,
            "details": {"cleanup": "incomplete"}
        });
        assert!(!attempt_failure(Some(1), Some(&incomplete), progress).retryable);
        assert!(
            !attempt_failure(
                Some(1),
                Some(&timeout),
                "Failed to close CLI resources: details"
            )
            .retryable
        );
        assert!(!attempt_failure(Some(1), None, "").retryable);
        assert!(
            !attempt_failure(
                Some(1),
                Some(&json!({"code":"CONFIGURATION_INVALID","retryable":false})),
                ""
            )
            .retryable
        );
    }

    #[test]
    fn diagnostics_are_bounded_and_keep_the_end() {
        let mut input = vec![b'a'; MAX_DIAGNOSTICS * 3];
        input.extend_from_slice(b"last message");
        let tail = diagnostics_tail(input.as_slice()).unwrap();
        assert_eq!(tail.len(), MAX_DIAGNOSTICS);
        assert!(tail.ends_with(b"last message"));
    }

    #[test]
    fn summary_returns_relative_module_labels_and_counts() {
        let report = json!({"normalized_result":{
            "statistics":{"parsed_javascript_files":1,"parse_failures":0},
            "graph":{"nodes":[
                {"kind":"javascript-module","observations":[{"label":"src/main.js","properties":"raw text"}]},
                {"kind":"javascript-module","observations":[{"label":"../outside.js"},{"label":"C:/outside.js"}]},
                {"kind":"artifact","observations":[{"label":"secret.txt"}]}
            ]}
        }});
        let result = summarize(&report).unwrap();
        assert_eq!(result["module_paths"], json!(["src/main.js"]));
        assert_eq!(result["parsed_files"], 1);
        assert!(!result.to_string().contains("raw text"));
    }
}
