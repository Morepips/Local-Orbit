use super::*;

// Opt-in only. Each fixture owns its window and uses synthetic data.
#[test]
#[ignore = "requires an interactive Windows desktop"]
fn desktop_round_trip() {
    for kind in ["wpf", "forms"] {
        let title = format!("OrbitProbe-{}-{kind}", std::process::id());
        let mut child = orbit_powershell()
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-STA",
                "-Command",
                include_str!("desktop_probe.ps1"),
            ])
            .env("ORBIT_TEST_TITLE", &title)
            .env("ORBIT_TEST_KIND", kind)
            .creation_flags(0x08000000)
            .spawn()
            .unwrap();
        let result = std::panic::catch_unwind(|| {
            let state = AgentState::default();
            state.computer_enabled.store(true, Ordering::Release);
            let deadline = Instant::now() + Duration::from_secs(10);
            let before = loop {
                if let Ok(text) = read_window_contents(&title, 0, false, None, true) {
                    if text.contains("Invoice") || text.contains("Review") {
                        break text;
                    }
                }
                assert!(Instant::now() < deadline, "Fixture failed to load");
                thread::sleep(Duration::from_millis(150));
            };
            // The accessibility tree may appear before Windows grants focus.
            let _ = focus_desktop_window(&title, &state);
            thread::sleep(Duration::from_millis(250));
            let controls = inspect_desktop_ui(Some(&title)).unwrap();
            assert!(before.contains("App: ") && !before.contains("App: unknown"));
            assert!(before.contains("Blue 915"));
            assert!(!before.contains("Hidden498"));
            assert!(controls.contains("Review"));
            let mut foreground_pid = 0;
            unsafe {
                windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(
                    GetForegroundWindow(),
                    Some(&mut foreground_pid),
                );
            }
            if foreground_pid == child.id() {
                assert!(controls.contains(&format!("Foreground window: {title}")));
                assert!(controls.contains("Foreground app: "));
                assert!(controls.contains("Keyboard focus: Edit Reference"));
                assert!(read_window_contents("", 0, false, None, true)
                    .unwrap()
                    .contains(&title));
                println!("{kind} foreground verified");
            } else {
                assert!(controls.contains("Keyboard input would go elsewhere"));
                assert!(!controls.contains("Keyboard focus:"));
                println!("{kind} background warning verified");
            }
            if kind == "wpf" {
                assert!(before.contains("Document total 843"));
            }
            let shot = capture_background_window(&title, None, &state).unwrap();
            assert!(shot.screen_text.contains("482"));
            let write = set_window_text(&title, "Reference", "Revised 730", false, &state);
            write.unwrap();
            let after = read_window_contents(&title, 0, false, None, true).unwrap();
            assert!(after.contains("Revised 730") && !after.contains("Blue 915"));
            assert!(set_window_text(&title, "Secret", "blocked", false, &state).is_err());
            click_accessible_element(
                "Review",
                Some(&title),
                Some("Button"),
                None,
                false,
                &state,
                None,
            )
            .unwrap();
            let deadline = Instant::now() + Duration::from_secs(3);
            loop {
                let result = read_window_contents(&title, 0, false, None, true).unwrap();
                if result.contains("Approved 642") {
                    assert!(result.contains("Revised 730"));
                    assert!(!result.contains("Hidden498"));
                    break;
                }
                assert!(Instant::now() < deadline, "No visible change after click");
                thread::sleep(Duration::from_millis(50));
            }
            println!("{kind} verified");
        });
        let _ = child.kill();
        let _ = child.wait();
        if let Err(e) = result {
            std::panic::resume_unwind(e);
        }
    }
}
