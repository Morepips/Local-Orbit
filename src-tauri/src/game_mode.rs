//! Game Mode: free GPU memory by stopping the local llama-server, then start it again later.
use serde::{Deserialize, Serialize};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;

const NO_WINDOW: u32 = 0x0800_0000;

#[derive(Serialize, Deserialize)]
struct Saved { exe: String, args: String, dir: String, port: u16 }

struct Found { pid: u32, exe: String, cmd: String, port: u16 }

enum Target { Llama(Found), Other(String), Nothing }

#[derive(Serialize)]
pub struct GameModeInfo { pub state: String, pub program: Option<String>, pub message: String }

fn info(state: &str, program: Option<String>, message: &str) -> GameModeInfo {
    GameModeInfo { state: state.into(), program, message: message.into() }
}

fn state_path() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("Orbit").join("game-mode.json"))
}

fn ps(script: &str, envs: &[(&str, &str)]) -> Result<(i32, String), String> {
    let mut c = Command::new("powershell");
    c.args(["-NoProfile", "-NonInteractive", "-Command", script]).creation_flags(NO_WINDOW);
    for (k, v) in envs { c.env(k, v); }
    let o = c.output().map_err(|e| e.to_string())?;
    Ok((o.status.code().unwrap_or(-1), String::from_utf8_lossy(&o.stdout).trim().to_string()))
}

fn local_port(base_url: &str) -> Result<u16, String> {
    let u = url::Url::parse(base_url).map_err(|_| "Orbit's model address is not a valid URL.".to_string())?;
    match u.host_str() {
        Some("localhost") | Some("127.0.0.1") | Some("[::1]") | Some("::1") => {}
        _ => return Err("Game Mode only works with a model server on this PC.".into()),
    }
    u.port_or_known_default().ok_or_else(|| "The model address has no port.".to_string())
}

fn parse_found(out: &str, port: u16) -> Result<Found, String> {
    let v: serde_json::Value = serde_json::from_str(out).map_err(|_| "Unreadable server details.".to_string())?;
    Ok(Found {
        pid: v["pid"].as_u64().unwrap_or(0) as u32,
        exe: v["exe"].as_str().unwrap_or("").to_string(),
        cmd: v["cmd"].as_str().unwrap_or("").to_string(),
        port: v["port"].as_u64().map(|p| p as u16).unwrap_or(port),
    })
}

fn find_server(port: u16) -> Result<Option<Found>, String> {
    let script = format!(
        "[Console]::OutputEncoding=[Text.Encoding]::UTF8; \
         $c=Get-NetTCPConnection -LocalPort {port} -State Listen -ErrorAction SilentlyContinue | Select-Object -First 1; \
         if(-not $c){{exit 3}}; \
         $p=Get-CimInstance Win32_Process -Filter ('ProcessId=' + $c.OwningProcess); \
         if(-not $p){{exit 3}}; \
         ConvertTo-Json @{{pid=[int]$p.ProcessId;exe=[string]$p.ExecutablePath;cmd=[string]$p.CommandLine;port={port}}} -Compress"
    );
    let (code, out) = ps(&script, &[])?;
    if code == 3 { return Ok(None); }
    if code != 0 { return Err("Could not look up the model server.".into()); }
    Ok(Some(parse_found(&out, port)?))
}

// Exactly one llama-server listening on this PC, wherever it is. More than one: refuse to guess.
fn find_llama() -> Result<Option<Found>, String> {
    let script = "[Console]::OutputEncoding=[Text.Encoding]::UTF8; \
        $c=@(Get-NetTCPConnection -State Listen -ErrorAction SilentlyContinue | Where-Object { $_.LocalAddress -in '127.0.0.1','::1','0.0.0.0','::' }); \
        $m=@(); foreach($i in ($c | Select-Object -ExpandProperty OwningProcess -Unique)){ $p=Get-CimInstance Win32_Process -Filter ('ProcessId=' + $i); if($p -and $p.Name -like 'llama-server*'){ $m+=$p } }; \
        if($m.Count -ne 1){ exit 3 }; \
        $p=$m[0]; $port=($c | Where-Object { $_.OwningProcess -eq $p.ProcessId } | Select-Object -First 1).LocalPort; \
        ConvertTo-Json @{pid=[int]$p.ProcessId;exe=[string]$p.ExecutablePath;cmd=[string]$p.CommandLine;port=[int]$port} -Compress";
    let (code, out) = ps(script, &[])?;
    if code == 3 { return Ok(None); }
    if code != 0 { return Err("Could not look up the model server.".into()); }
    Ok(Some(parse_found(&out, 0)?))
}

fn file_name(exe: &str) -> String {
    std::path::Path::new(exe).file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()
}

fn supported(exe: &str) -> bool { file_name(exe).to_lowercase().contains("llama-server") }

fn protected(exe: &str) -> bool { let e = exe.to_lowercase(); e.is_empty() || ["ollama", "lm studio", "lm-studio", "lmstudio", "docker", "wsl", "vmmem", "svchost", "\\windows\\"].iter().any(|s| e.contains(s)) }  fn resolve(front: u16) -> Result<Target, String> {
    let other = match find_server(front)? {
        Some(x) => {
            if protected(&x.exe) { return Ok(Target::Other(file_name(&x.exe))); } if supported(&x.exe) { return Ok(Target::Llama(x)); }
            Some(file_name(&x.exe))
        }
        None => None,
    };
    if let Some(l) = find_gpu_server()? { return Ok(if protected(&l.exe) { Target::Other(file_name(&l.exe)) } else { Target::Llama(l) }); }
    if let Some(l) = find_llama()? { if !protected(&l.exe) { return Ok(Target::Llama(l)); } }
    Ok(match other { Some(n) => Target::Other(n), None => Target::Nothing })
}

fn strip_exe(cmd: &str, exe: &str) -> String {
    let c = cmd.trim_start();
    if let Some(rest) = c.strip_prefix('"') {
        if let Some(i) = rest.find('"') { return rest[i + 1..].trim().to_string(); }
    }
    if !exe.is_empty() && c.to_lowercase().starts_with(&exe.to_lowercase()) {
        return c[exe.len()..].trim().to_string();
    }
    c.splitn(2, char::is_whitespace).nth(1).unwrap_or("").trim().to_string()
}

fn load_saved() -> Option<Saved> {
    let t = std::fs::read_to_string(state_path()?).ok()?;
    serde_json::from_str(&t).ok()
}

fn status_blocking(base_url: String) -> Result<GameModeInfo, String> {
    if let Some(r) = custom_status(&base_url) { return r; }
    let front = local_port(&base_url)?;
    let saved = load_saved();
    Ok(match resolve(front)? {
        Target::Llama(f) => info("off", Some(file_name(&f.exe)), "The model server is running."),
        Target::Other(n) => if saved.is_some() {
            info("on", None, "Game Mode is on: the model is unloaded and the GPU is free.")
        } else {
            info("unsupported", Some(n), "Game Mode does not support this model server yet.")
        },
        Target::Nothing => if saved.is_some() {
            info("on", None, "Game Mode is on: the model is unloaded and the GPU is free.")
        } else {
            info("no_server", None, "No model server is running on this PC.")
        },
    })
}

fn set_blocking(base_url: String, enable: bool) -> Result<GameModeInfo, String> {
    if let Some(r) = custom_set(&base_url, enable) { return r; }
    let front = local_port(&base_url)?;
    let target = resolve(front)?;
    if enable {
        let f = match target {
            Target::Llama(f) => f,
            Target::Other(_) => return Err("Orbit will not stop this server. Unload the model in its own app.".into()),
            Target::Nothing => return Err("No model server is running on this PC.".into()),
        };
        let dir = std::path::Path::new(&f.exe).parent().map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
        let saved = Saved { exe: f.exe.clone(), args: strip_exe(&f.cmd, &f.exe), dir, port: f.port };
        let path = state_path().ok_or("Cannot find a place to save the launch command.")?;
        if let Some(parent) = path.parent() { std::fs::create_dir_all(parent).map_err(|e| e.to_string())?; }
        std::fs::write(&path, serde_json::to_string(&saved).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        ps(&format!("taskkill /PID {} /T /F", f.pid), &[])?;
        for _ in 0..30 {
            if find_server(f.port)?.is_none() {
                return Ok(info("on", None, "Game Mode is on. The GPU memory is free."));
            }
            std::thread::sleep(std::time::Duration::from_millis(500));
        }
        let _ = std::fs::remove_file(&path);
        Err("The model server did not stop.".into())
    } else {
        let path = state_path().ok_or("Cannot find the saved launch command.")?;
        if let Target::Llama(_) = target {
            let _ = std::fs::remove_file(&path);
            return Ok(info("off", None, "The model server is already running."));
        }
        let s = load_saved().ok_or("Game Mode is not on.")?;
        if !std::path::Path::new(&s.exe).is_file() { return Err("The saved model server program no longer exists.".into()); }
        let (code, _) = ps(
            "Start-Process -FilePath $env:GM_EXE -ArgumentList $env:GM_ARGS -WorkingDirectory $env:GM_DIR -WindowStyle Hidden",
            &[("GM_EXE", &s.exe), ("GM_ARGS", &s.args), ("GM_DIR", &s.dir)],
        )?;
        if code != 0 { return Err("The model server could not be started again.".into()); }
        let _ = std::fs::remove_file(&path);
        for _ in 0..180 {
            if find_server(s.port)?.is_some() {
                return Ok(info("off", None, "Game Mode is off. The model server is running."));
            }
            std::thread::sleep(std::time::Duration::from_millis(500));
        }
        Ok(info("off", None, "The model server was started and is still loading."))
    }
}

#[tauri::command]
pub async fn game_mode_status(base_url: String) -> Result<GameModeInfo, String> {
    tauri::async_runtime::spawn_blocking(move || status_blocking(base_url)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn game_mode_set(base_url: String, enable: bool) -> Result<GameModeInfo, String> {
    tauri::async_runtime::spawn_blocking(move || set_blocking(base_url, enable)).await.map_err(|e| e.to_string())?
}
// ---- custom stop/start commands: the universal fallback ----
#[derive(Serialize, Deserialize, Default, Clone)]
pub struct GmConfig { pub stop: Option<String>, pub start: Option<String> }

fn cfg_path() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("Orbit").join("game-mode-config.json"))
}

fn load_cfg() -> GmConfig {
    cfg_path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn custom_cfg() -> Option<(String, String)> {
    let c = load_cfg();
    match (c.stop, c.start) {
        (Some(a), Some(b)) if !a.trim().is_empty() && !b.trim().is_empty() => Some((a, b)),
        _ => None,
    }
}

fn http_status(port: u16, path: &str) -> Option<(u16, String)> {
    use std::io::{Read, Write};
    use std::net::{SocketAddr, TcpStream};
    use std::time::Duration;
    let addr: SocketAddr = ([127, 0, 0, 1], port).into();
    let mut s = TcpStream::connect_timeout(&addr, Duration::from_secs(2)).ok()?;
    s.set_read_timeout(Some(Duration::from_secs(4))).ok()?;
    s.set_write_timeout(Some(Duration::from_secs(2))).ok()?;
    s.write_all(format!("GET {} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n", path).as_bytes()).ok()?;
    let mut buf = Vec::new();
    let _ = s.take(65536).read_to_end(&mut buf);
    let text = String::from_utf8_lossy(&buf).to_string();
    let code = text.split_whitespace().nth(1)?.parse::<u16>().ok()?;
    Some((code, text))
}

fn model_up(base_url: &str) -> Result<bool, String> {
    let port = local_port(base_url)?;
    let u = url::Url::parse(base_url).map_err(|_| "Orbit's model address is not a valid URL.".to_string())?;
    let base = u.path().trim_end_matches('/').trim_end_matches("/v1").to_string();
    Ok(match http_status(port, &format!("{}/v1/models", base)) {
        Some((200, body)) => body.contains("\"id\""),
        _ => false,
    })
}

fn run_cmd(cmd: &str) -> Result<(), String> {
    let o = Command::new("cmd").raw_arg(format!("/S /C \"{}\"", cmd)).creation_flags(NO_WINDOW).output().map_err(|e| e.to_string())?;
    if o.status.success() { Ok(()) } else { Err(format!("Your command failed (exit {}).", o.status.code().unwrap_or(-1))) }
}

fn custom_status(base_url: &str) -> Option<Result<GameModeInfo, String>> {
    custom_cfg()?;
    Some(model_up(base_url).map(|up| if up {
        info("off", Some("your model server".to_string()), "The model is loaded.")
    } else {
        info("on", None, "Game Mode is on: the model is unloaded.")
    }))
}

fn custom_set_inner(base_url: &str, enable: bool, stop: &str, start: &str) -> Result<GameModeInfo, String> {
    let pause = std::time::Duration::from_millis(500);
    if enable {
        run_cmd(stop)?;
        for _ in 0..60 {
            if !model_up(base_url)? { return Ok(info("on", None, "Game Mode is on. The GPU memory is free.")); }
            std::thread::sleep(pause);
        }
        Err("Your stop command ran, but the model is still answering.".to_string())
    } else {
        run_cmd(start)?;
        for _ in 0..360 {
            if model_up(base_url)? { return Ok(info("off", None, "Game Mode is off. The model is running.")); }
            std::thread::sleep(pause);
        }
        Ok(info("off", None, "Your start command ran; the model is still loading."))
    }
}

fn custom_set(base_url: &str, enable: bool) -> Option<Result<GameModeInfo, String>> {
    let (stop, start) = custom_cfg()?;
    Some(custom_set_inner(base_url, enable, &stop, &start))
}

#[tauri::command]
pub fn game_mode_config_get() -> GmConfig { load_cfg() }

#[tauri::command]
pub fn game_mode_config_set(stop: String, start: String) -> Result<(), String> {
    let p = cfg_path().ok_or("Cannot find a place to save the settings.")?;
    if let Some(d) = p.parent() { std::fs::create_dir_all(d).map_err(|e| e.to_string())?; }
    let c = GmConfig { stop: Some(stop.trim().to_string()), start: Some(start.trim().to_string()) };
    std::fs::write(p, serde_json::to_string(&c).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}
// ---- auto-detect: the local OpenAI-style server whose process tree uses the GPU ----
fn find_gpu_server() -> Result<Option<Found>, String> {
    let script = r#"[Console]::OutputEncoding=[Text.Encoding]::UTF8
$gpu=@{}
try { & nvidia-smi --query-compute-apps=pid,used_memory --format=csv,noheader,nounits 2>$null | ForEach-Object { $x=$_ -split ','; if($x.Count -ge 2){ $k=[int]$x[0].Trim(); $gpu[$k]=[double]$gpu[$k] + [double](($x[1].Trim()) -replace '[^0-9.]','0') } } } catch {}
$all=@{}; Get-CimInstance Win32_Process | ForEach-Object { $all[[int]$_.ProcessId]=$_ }; $kids=@{}; foreach($v in $all.Values){ $pp=[int]$v.ParentProcessId; if(-not $kids.ContainsKey($pp)){ $kids[$pp]=@() }; $kids[$pp]+=[int]$v.ProcessId }
function Mem($root){ $seen=@{}; $q=New-Object System.Collections.Queue; $q.Enqueue($root); $sum=0.0; while($q.Count){ $c=[int]$q.Dequeue(); if($seen[$c]){continue}; $seen[$c]=1; $sum+=[double]$all[$c].WorkingSetSize/1MB; foreach($k in $kids[$c]){ if($k -ne $c){ $q.Enqueue($k) } } }; $sum }
$ls=@(Get-NetTCPConnection -State Listen -ErrorAction SilentlyContinue | Where-Object { $_.LocalAddress -in '127.0.0.1','::1','0.0.0.0','::' })
$cand=@(); Add-Type -AssemblyName System.Net.Http; $hd=New-Object Net.Http.HttpClientHandler; $hd.UseProxy=$false; $hc=New-Object Net.Http.HttpClient($hd); $hc.Timeout=[TimeSpan]::FromMilliseconds(800); $tk=@{}; foreach($l in $ls){ if([int]$l.OwningProcess -gt 4){ $tk[[int]$l.LocalPort]=$hc.GetAsync('http://127.0.0.1:'+$l.LocalPort+'/v1/models') } }; try{[Threading.Tasks.Task]::WaitAll(@($tk.Values))}catch{}
foreach($l in $ls){ $op=[int]$l.OwningProcess; if($op -le 4){ continue }; $g=(Mem $op); if($g -lt 200){ continue }; try { $r=$tk[[int]$l.LocalPort]; if($r.Status -eq 'RanToCompletion' -and $r.Result.IsSuccessStatusCode -and $r.Result.Content.ReadAsStringAsync().Result -match '"id"'){ $cand += [pscustomobject]@{ op=$op; port=[int]$l.LocalPort; gpu=$g } } } catch {} }
if($cand.Count -eq 0){ exit 3 }
$best=$cand | Sort-Object gpu -Descending | Select-Object -First 1
$sorted=@($cand | Sort-Object gpu -Descending); if($sorted.Count -gt 1 -and ($sorted[0].gpu -lt 200 -or $sorted[0].gpu -lt 4*$sorted[1].gpu)){ exit 3 }
$p=$all[[int]$best.op]
for($i=0;$i -lt 5;$i++){ $par=$all[[int]$p.ParentProcessId]; if(-not $par -or -not $par.CommandLine -or -not $p.CommandLine){ break }; $a=($p.CommandLine -replace '^\s*("[^"]*"|\S+)\s*',''); $b=($par.CommandLine -replace '^\s*("[^"]*"|\S+)\s*',''); if($a -and $a -eq $b){ $p=$par } else { break } }
ConvertTo-Json @{ pid=[int]$p.ProcessId; exe=[string]$p.ExecutablePath; cmd=[string]$p.CommandLine; port=[int]$best.port } -Compress"#;
    let (code, out) = ps(script, &[])?;
    if code == 3 { return Ok(None); }
    if code != 0 { return Err("Could not look for the model server.".into()); }
    Ok(Some(parse_found(&out, 0)?))
}