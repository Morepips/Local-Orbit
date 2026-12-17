use serde_json::{json, Value};
use std::io::Read;
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

pub fn definition() -> Value {
    json!({"type":"function","function":{
        "name":"verify",
        "description":"Read-only check that a result really happened. Use it after an action instead of guessing. kind=file_exists (path), file_contains (path, text, case-insensitive, files up to 5 MB), file_size (path), process_running (exact executable name, optional .exe), port_open (port, on this computer). Returns PASS or FAIL with the observed fact.",
        "parameters":{"type":"object","properties":{
            "kind":{"type":"string","enum":["file_exists","file_contains","file_size","process_running","port_open"]},
            "path":{"type":"string","maxLength":400},
            "text":{"type":"string","maxLength":400},
            "name":{"type":"string","maxLength":100},
            "port":{"type":"integer","minimum":1,"maximum":65535}
        },"required":["kind"],"additionalProperties":false}
    }})
}

fn text_arg<'a>(args: &'a Value, key: &str) -> Result<&'a str, String> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("{key} is required."))
}

pub fn run(args: &Value) -> Result<String, String> {
    let kind = text_arg(args, "kind")?;
    let fact = match kind {
        "file_exists" | "file_size" | "file_contains" => {
            let path = crate::resolve_wait_path(text_arg(args, "path")?)?;
            let meta = std::fs::metadata(&path)
                .map_err(|e| format!("FAIL: could not inspect {}: {e}", path.display()))?;
            if meta.is_dir() && kind == "file_exists" {
                format!("folder exists: {}", path.display())
            } else if !meta.is_file() {
                return Err(format!("FAIL: not a file: {}", path.display()));
            } else if kind == "file_contains" {
                const LIMIT: u64 = 5_000_000;
                let needle = args["text"]
                    .as_str()
                    .filter(|t| !t.is_empty() && t.chars().count() <= 400)
                    .ok_or("Provide between 1 and 400 characters to verify.")?;
                if meta.len() > LIMIT {
                    return Err("File exceeds the 5 MB verification limit.".into());
                }
                let mut data = Vec::with_capacity(meta.len() as usize);
                std::fs::File::open(&path)
                    .and_then(|file| file.take(LIMIT + 1).read_to_end(&mut data))
                    .map_err(|e| format!("Could not read the file: {e}"))?;
                if data.len() as u64 > LIMIT {
                    return Err("File changed and exceeds 5 MB.".into());
                }
                let text =
                    std::str::from_utf8(&data).map_err(|_| "Verification requires UTF-8 text.")?;
                if !text.contains(needle) && !text.to_lowercase().contains(&needle.to_lowercase()) {
                    return Err(format!("FAIL: text not found in {}", path.display()));
                }
                format!("found the text in {}", path.display())
            } else {
                format!("file exists ({} bytes): {}", meta.len(), path.display())
            }
        }
        "process_running" => {
            let name = text_arg(args, "name")?;
            if !crate::watch_tool::process_running(name)? {
                return Err(format!("FAIL: {name} is not running"));
            }
            format!("{name} is running")
        }
        "port_open" => {
            let port = args["port"]
                .as_u64()
                .filter(|p| (1..=65535).contains(p))
                .ok_or("port must be 1 to 65535.")? as u16;
            let addr = SocketAddr::from(([127, 0, 0, 1], port));
            TcpStream::connect_timeout(&addr, Duration::from_millis(800))
                .map_err(|e| format!("FAIL: could not connect to {addr}: {e}"))?;
            format!("{addr} accepts connections")
        }
        _ => return Err("Unknown verification kind.".into()),
    };
    Ok(format!("PASS: {fact}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn verification_requires_real_evidence() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
        assert!(run(&json!({"kind":"file_contains","path":path,"text":"[PACKAGE]"})).is_ok());
        assert!(
            run(&json!({"kind":"file_contains","path":path,"text":"missing sentinel 93417"}))
                .is_err()
        );
        assert!(run(&json!({"kind":"file_size","path":path.parent()})).is_err());
        assert!(run(&json!({"kind":"file_exists","path":path.join("missing")})).is_err());
        assert!(run(&json!({"kind":"port_open","port":65536})).is_err());
    }
    #[cfg(windows)]
    #[test]
    fn exact_process_name() {
        let current = std::env::current_exe().unwrap();
        let name = current.file_name().unwrap().to_str().unwrap();
        assert!(run(&json!({"kind":"process_running","name":name})).is_ok());
        assert!(run(&json!({"kind":"process_running","name":"local_orbit-"})).is_err());
    }
}
