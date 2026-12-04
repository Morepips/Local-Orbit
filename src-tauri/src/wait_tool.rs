use std::thread::sleep;
use std::time::{Duration, Instant};

use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
};
use windows::Win32::UI::Accessibility::{CUIAutomation, IUIAutomation, TreeScope_Children};

/// Waits until a top-level window whose name contains `name` (case-insensitive) exists.
/// Ok(true) = found, Ok(false) = timed out, Err = COM error.
#[allow(dead_code)]
pub fn wait_for_window_or_control(name: &str, timeout_secs: u64) -> Result<bool, String> {
    let init = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let result = poll(name, timeout_secs);
    if init.is_ok() {
        unsafe { CoUninitialize() };
    }
    result
}

fn poll(name: &str, timeout_secs: u64) -> Result<bool, String> {
    let automation: IUIAutomation =
        unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) }
            .map_err(|e| format!("CoCreateInstance failed: {e}"))?;
    let wanted = name.to_lowercase();
    let deadline = Instant::now() + Duration::from_secs(timeout_secs);
    loop {
        if has_match(&automation, &wanted)? {
            return Ok(true);
        }
        if Instant::now() >= deadline {
            return Ok(false);
        }
        sleep(Duration::from_millis(250));
    }
}

fn has_match(automation: &IUIAutomation, wanted: &str) -> Result<bool, String> {
    unsafe {
        let root = automation.GetRootElement().map_err(|e| format!("GetRootElement failed: {e}"))?;
        let cond = automation.CreateTrueCondition().map_err(|e| format!("CreateTrueCondition failed: {e}"))?;
        let all = root.FindAll(TreeScope_Children, &cond).map_err(|e| format!("FindAll failed: {e}"))?;
        let count = all.Length().map_err(|e| format!("Length failed: {e}"))?;
        for i in 0..count {
            let el = all.GetElement(i).map_err(|e| format!("GetElement failed: {e}"))?;
            if let Ok(n) = el.CurrentName() {
                if n.to_string().to_lowercase().contains(wanted) {
                    return Ok(true);
                }
            }
        }
    }
    Ok(false)
}
