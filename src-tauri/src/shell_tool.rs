//! One persistent PowerShell session: cwd, variables and env survive between calls.
//! Callers must gate this behind the same approval as run_terminal.
#![allow(dead_code)]

use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, ChildStdin, Stdio};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const MAX_OUTPUT: usize = 16_000;

struct Shell {
    child: Child,
    stdin: ChildStdin,
    lines: Receiver<String>,
}

impl Drop for Shell {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

static SHELL: Mutex<Option<Shell>> = Mutex::new(None);

/// Runs `command` in the persistent shell. `reset` starts a fresh shell first.
/// A timeout or a dead shell discards the session; the next call starts a new one.
pub fn run(command: &str, timeout_secs: u64, reset: bool) -> Result<String, String> {
    let mut slot = SHELL.lock().unwrap_or_else(|e| e.into_inner());
    if reset {
        *slot = None;
    }
    // Taken out of the slot, so every early return drops (kills) the shell.
    let mut shell = match slot.take() {
        Some(shell) => shell,
        None => spawn()?,
    };
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let marker = format!("__ORBIT_DONE_{nanos}__");
    // Discard anything left over from background jobs.
    while shell.lines.try_recv().is_ok() {}
    writeln!(shell.stdin, "{}", wrap(command, &marker))
        .and_then(|_| shell.stdin.flush())
        .map_err(|e| format!("Could not send the command to the shell: {e}"))?;

    let deadline = Instant::now() + Duration::from_secs(timeout_secs);
    let mut output = String::new();
    let mut truncated = false;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(format!("Timed out after {timeout_secs}s. Shell was reset.\n{output}"));
        }
        match shell.lines.recv_timeout(left) {
            Ok(line) => {
                if let Some((before, code)) = line.split_once(&marker) {
                    push(&mut output, before, &mut truncated);
                    *slot = Some(shell);
                    let note = if truncated { "[output truncated]\n" } else { "" };
                    return Ok(format!("{note}{output}Exit code: {}", code.trim()));
                }
                push(&mut output, &line, &mut truncated);
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                return Err(format!("The shell exited. It was reset.\n{output}"));
            }
        }
    }
}

fn push(output: &mut String, line: &str, truncated: &mut bool) {
    if line.is_empty() {
        return;
    }
    output.push_str(line);
    output.push('\n');
    if output.len() > MAX_OUTPUT {
        let mut cut = output.len() - MAX_OUTPUT;
        while !output.is_char_boundary(cut) {
            cut += 1;
        }
        output.drain(..cut);
        *truncated = true;
    }
}

/// Builds a single input line, so multi-line commands and quotes arrive intact.
/// The script block is dot-sourced so variables stay in the session.
fn wrap(command: &str, marker: &str) -> String {
    let encoded = base64(command.as_bytes());
    format!(
        "$global:LASTEXITCODE = 0; $Error.Clear(); $orbitHadError = $false; \
         try {{ . ([scriptblock]::Create([Text.Encoding]::UTF8.GetString([Convert]::FromBase64String('{encoded}')))) 2>&1 \
         | ForEach-Object {{ if ($_ -is [System.Management.Automation.ErrorRecord] -and $_.FullyQualifiedErrorId -notlike 'NativeCommandError*') {{ $orbitHadError = $true }}; $_ }} \
         | Out-String -Stream | ForEach-Object {{ [Console]::Out.WriteLine($_) }} }} \
         catch {{ [Console]::Out.WriteLine($_.ToString()); $global:LASTEXITCODE = 1 }}; \
         $orbitCode = if ($global:LASTEXITCODE) {{ $global:LASTEXITCODE }} elseif ($orbitHadError) {{ 1 }} else {{ 0 }}; \
         [Console]::Out.WriteLine('{marker}' + $orbitCode)"
    )
}

fn base64(bytes: &[u8]) -> String {
    const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, b)| n | (u32::from(*b) << (16 - 8 * i)));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(TABLE[((n >> (18 - 6 * i)) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

fn spawn() -> Result<Shell, String> {
    #[cfg(windows)]
    let mut command = crate::orbit_powershell();
    #[cfg(not(windows))]
    let mut command = std::process::Command::new("powershell.exe");
    command
        .args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let mut child = command
        .spawn()
        .map_err(|e| format!("Could not start PowerShell: {e}"))?;
    let (Some(mut stdin), Some(stdout), Some(stderr)) =
        (child.stdin.take(), child.stdout.take(), child.stderr.take())
    else {
        let _ = child.kill();
        return Err("Could not open the shell pipes.".into());
    };
    let (sender, lines) = channel();
    forward(stdout, sender.clone());
    forward(stderr, sender);
    writeln!(
        stdin,
        "$ProgressPreference = 'SilentlyContinue'; [Console]::OutputEncoding = [Text.Encoding]::UTF8"
    )
    .map_err(|e| format!("Could not set up the shell: {e}"))?;
    Ok(Shell { child, stdin, lines })
}

/// Reads a pipe on its own thread so the timeout in `run` can always fire.
fn forward(pipe: impl Read + Send + 'static, sender: Sender<String>) {
    thread::spawn(move || {
        let mut reader = BufReader::new(pipe);
        let mut bytes = Vec::new();
        while matches!(reader.read_until(b'\n', &mut bytes), Ok(n) if n > 0) {
            let line = String::from_utf8_lossy(&bytes).trim_end().to_string();
            if sender.send(line).is_err() {
                break;
            }
            bytes.clear();
        }
    });
}
