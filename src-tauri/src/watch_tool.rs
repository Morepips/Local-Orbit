use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::{Duration, Instant};

pub const MAX_WAIT_SECS: u64 = 60;
const MAX_READ_BYTES: u64 = 1024 * 1024;

/// Something Orbit can watch for. None of these run commands, they only look.
pub enum Condition {
    FileExists(PathBuf),
    FileContains(PathBuf, String),
    ProcessExited(String),
}

/// True when the condition is already met.
pub fn is_met(condition: &Condition) -> Result<bool, String> {
    match condition {
        Condition::FileExists(path) => Ok(path.exists()),
        Condition::FileContains(path, text) => file_contains(path, text),
        Condition::ProcessExited(name) => process_running(name).map(|running| !running),
    }
}

/// Polls until the condition is met or the timeout passes (capped at 60 seconds).
pub fn wait(
    condition: &Condition,
    timeout_secs: u64,
    keep_going: impl Fn() -> Result<(), String>,
) -> Result<bool, String> {
    let deadline = Instant::now() + Duration::from_secs(timeout_secs.min(MAX_WAIT_SECS));
    loop {
        keep_going()?;
        if is_met(condition)? {
            return Ok(true);
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Ok(false);
        }
        sleep(remaining.min(Duration::from_millis(500)));
    }
}

fn file_contains(path: &Path, text: &str) -> Result<bool, String> {
    if text.is_empty() {
        return Err("The text to look for cannot be empty.".into());
    }
    let mut file = match File::open(path) {
        Ok(file) => file,
        Err(_) => return Ok(false),
    };
    let len = file
        .metadata()
        .map_err(|e| format!("Could not inspect the file: {e}"))?
        .len();
    if len > MAX_READ_BYTES {
        file.seek(SeekFrom::Start(len - MAX_READ_BYTES))
            .map_err(|e| format!("Could not read the file: {e}"))?;
    }
    let mut bytes = Vec::new();
    file.take(MAX_READ_BYTES)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("Could not read the file: {e}"))?;
    Ok(String::from_utf8_lossy(&bytes).to_lowercase().contains(&text.to_lowercase()))
}

#[cfg(windows)]
pub(crate) fn process_running(name: &str) -> Result<bool, String> {
    use windows::Win32::{
        Foundation::{CloseHandle, ERROR_NO_MORE_FILES},
        System::Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
            TH32CS_SNAPPROCESS,
        },
    };
    const ALLOWED_PUNCTUATION: &str = "._- ";
    let name = name.trim();
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || ALLOWED_PUNCTUATION.contains(c)) {
        return Err("Use a plain program name such as cargo.exe.".into());
    }
    let name = if name.contains('.') { name.to_owned() } else { format!("{name}.exe") };
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }
        .map_err(|error| format!("Could not list programs: {error}"))?;
    let mut entry = PROCESSENTRY32W {
        dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let result = unsafe {
        let mut status = Process32FirstW(snapshot, &mut entry);
        while status.is_ok() {
            let len = entry.szExeFile.iter().position(|&unit| unit == 0).unwrap_or(entry.szExeFile.len());
            let executable = String::from_utf16_lossy(&entry.szExeFile[..len]);
            if executable.eq_ignore_ascii_case(&name) {
                break;
            }
            status = Process32NextW(snapshot, &mut entry);
        }
        let _ = CloseHandle(snapshot);
        status
    };
    match result {
        Ok(()) => Ok(true),
        Err(error) if error.code() == ERROR_NO_MORE_FILES.to_hresult() => Ok(false),
        Err(error) => Err(format!("Could not list programs: {error}")),
    }
}

#[cfg(not(windows))]
pub(crate) fn process_running(_name: &str) -> Result<bool, String> {
    Err("process_exited is only available on Windows.".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_file(label: &str) -> PathBuf {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        std::env::temp_dir().join(format!("orbit-watch-{label}-{nanos}.txt"))
    }

    #[test]
    fn wait_stops_when_cancelled() {
        let path = temp_file("cancel");
        let condition = Condition::FileExists(path);
        assert_eq!(wait(&condition, 60, || Err("Stopped".into())), Err("Stopped".into()));
    }

    #[test]
    fn file_exists_follows_the_file() {
        let path = temp_file("exists");
        assert!(!is_met(&Condition::FileExists(path.clone())).unwrap());
        std::fs::write(&path, "x").unwrap();
        assert!(is_met(&Condition::FileExists(path.clone())).unwrap());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn file_contains_ignores_case_and_is_false_when_missing() {
        let path = temp_file("contains");
        let cond = Condition::FileContains(path.clone(), "build FINISHED".to_string());
        assert!(!is_met(&cond).unwrap());
        std::fs::write(&path, "step 1\nBuild finished in 3s\n").unwrap();
        assert!(is_met(&cond).unwrap());
        std::fs::write(&path, "still going\n").unwrap();
        assert!(!is_met(&cond).unwrap());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn file_contains_rejects_empty_text() {
        let path = temp_file("empty");
        assert!(is_met(&Condition::FileContains(path, String::new())).is_err());
    }

    #[test]
    fn wait_times_out_and_reports_false() {
        let path = temp_file("never");
        let started = Instant::now();
        assert!(!wait(&Condition::FileExists(path), 1, || Ok(())).unwrap());
        assert!(started.elapsed() >= Duration::from_secs(1));
    }

    #[cfg(windows)]
    #[test]
    fn process_exited_sees_running_and_missing_programs() {
        let mut child = std::process::Command::new("ping")
            .args(["-n", "20", "127.0.0.1"])
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let finished = is_met(&Condition::ProcessExited("ping.exe".to_string())).unwrap();
        let _ = child.kill();
        let _ = child.wait();
        assert!(!finished, "ping.exe should count as still running");
        assert!(is_met(&Condition::ProcessExited("orbit-no-such-program-xyz.exe".to_string())).unwrap());
    }
}
