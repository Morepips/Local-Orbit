//! Read-only JavaScript structure reports from the REA runtime bundled with Orbit.

use serde_json::{json, Value};
use std::{
    collections::BTreeSet,
    io::Read,
    os::windows::process::CommandExt,
    path::{Component, Path, Prefix},
    process::{Command, Stdio},
    time::{Duration, Instant},
};
use wait_timeout::ChildExt;

const MAX_OUTPUT: u64 = 32 * 1024 * 1024;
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

    check_running()?;
    let mut child = Command::new(node)
        .arg(cli)
        .arg("analyze-javascript-application")
        .arg(&target)
        .args([
            "--semantic-analysis",
            "structure-only",
            "--max-heap-mb",
            "512",
            "--analysis-timeout-ms",
            "15000",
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
        .stderr(Stdio::null())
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
    let start = Instant::now();
    let status = loop {
        let check = check_running().and_then(|_| {
            if start.elapsed() < ANALYSIS_TIMEOUT {
                Ok(())
            } else {
                Err(
                    "REA reached its 90-second analysis limit. Try a smaller application folder."
                        .into(),
                )
            }
        });
        if let Err(error) = check {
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
    if !status.success() {
        return Err(format!(
            "REA could not produce a static report for that folder (exit {}).",
            status.code().unwrap_or(-1)
        ));
    }
    let report: Value =
        serde_json::from_slice(&output).map_err(|_| "REA returned an invalid report.")?;
    summarize(&report)
}

fn summarize(report: &Value) -> Result<String, String> {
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
    })
    .to_string())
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
        std::fs::create_dir_all(&fixture).unwrap();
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
        let output = summarize(&report).unwrap();
        let result: Value = serde_json::from_str(&output).unwrap();
        assert_eq!(result["module_paths"], json!(["src/main.js"]));
        assert_eq!(result["parsed_files"], 1);
        assert!(!output.contains("raw text"));
    }
}
