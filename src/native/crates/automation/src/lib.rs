//! System-wide shortcuts and focused-executable profile automation.
//!
//! The MVP polls the foreground executable at a modest interval with
//! debouncing and registers global recovery hotkeys through
//! `global-hotkey`. It does not force application routing.

use anyhow::Context;
use cleanchannel_core::Core;
use global_hotkey::hotkey::HotKey;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use parking_lot::Mutex;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const TICK_INTERVAL: Duration = Duration::from_millis(20);
const FOCUS_POLL_INTERVAL: Duration = Duration::from_millis(150);
const FOCUS_SETTLE_TIME: Duration = Duration::from_millis(300);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    FullMute,
    FullOff,
}

/// Parse a configured shortcut such as `CTRL+SHIFT+M`.
pub fn parse_shortcut(text: &str) -> Result<HotKey, String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err("shortcut is empty".into());
    }
    trimmed
        .parse::<HotKey>()
        .map_err(|error| format!("invalid shortcut `{trimmed}`: {error}"))
}

/// Manages global shortcut registration and focused-profile automation.
pub struct Automation {
    core: Core,
    stop: Arc<AtomicBool>,
    worker: Mutex<Option<JoinHandle<()>>>,
}

impl Automation {
    pub fn new(core: Core) -> Arc<Self> {
        Arc::new(Self {
            core,
            stop: Arc::new(AtomicBool::new(false)),
            worker: Mutex::new(None),
        })
    }

    pub fn is_running(&self) -> bool {
        self.worker.lock().is_some()
    }

    /// Start hotkey registration and foreground monitoring in a dedicated
    /// thread that also pumps its own Win32 message queue.
    pub fn start(self: &Arc<Self>) -> anyhow::Result<()> {
        if self.worker.lock().is_some() {
            return Ok(());
        }
        self.stop.store(false, Ordering::Release);
        let core = self.core.clone();
        let stop = self.stop.clone();
        let handle = thread::Builder::new()
            .name("cleanchannel-automation".into())
            .spawn(move || automation_loop(core, stop))
            .context("could not start automation thread")?;
        *self.worker.lock() = Some(handle);
        Ok(())
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::Release);
        if let Some(worker) = self.worker.lock().take() {
            let _ = worker.join();
        }
    }
}

impl Drop for Automation {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(worker) = self.worker.lock().take() {
            let _ = worker.join();
        }
    }
}

fn automation_loop(core: Core, stop: Arc<AtomicBool>) {
    let manager = match GlobalHotKeyManager::new() {
        Ok(manager) => Some(manager),
        Err(error) => {
            tracing::warn!(%error, "global hotkey manager unavailable; continuing focus automation");
            None
        }
    };
    let mut registrations: BTreeMap<u32, (HotKey, Action)> = BTreeMap::new();
    if let Some(manager) = &manager {
        let shortcuts = core.snapshot().settings.shortcuts;
        register(
            manager,
            shortcuts.get("full_mute").map(String::as_str),
            Action::FullMute,
            &mut registrations,
        );
        register(
            manager,
            shortcuts.get("full_off").map(String::as_str),
            Action::FullOff,
            &mut registrations,
        );
    }

    let mut reported_focus = core.snapshot().runtime.focused_process;
    let mut candidate: Option<String> = None;
    let mut candidate_since = Instant::now();
    let mut last_focus_poll = Instant::now() - FOCUS_POLL_INTERVAL;

    while !stop.load(Ordering::Acquire) {
        pump_messages();
        while let Ok(event) = GlobalHotKeyEvent::receiver().try_recv() {
            if event.state != HotKeyState::Pressed {
                continue;
            }
            match registrations.get(&event.id).map(|(_, action)| *action) {
                Some(Action::FullMute) => {
                    let next = !core.snapshot().runtime.full_mute;
                    if let Err(error) = core.set_full_mute(next) {
                        tracing::warn!(%error, "failed to toggle full mute");
                    }
                }
                Some(Action::FullOff) => {
                    let next = !core.snapshot().runtime.full_off;
                    if let Err(error) = core.set_full_off(next) {
                        tracing::warn!(%error, "failed to toggle full off");
                    }
                }
                None => {}
            }
        }

        if last_focus_poll.elapsed() >= FOCUS_POLL_INTERVAL {
            last_focus_poll = Instant::now();
            if core.snapshot().settings.automation {
                let focus = foreground_process();
                if focus == reported_focus {
                    candidate = None;
                } else if candidate == focus {
                    if candidate_since.elapsed() >= FOCUS_SETTLE_TIME {
                        if let Err(error) = core.set_focus(focus.clone()) {
                            tracing::warn!(%error, "failed to apply focused profile");
                        }
                        reported_focus = focus;
                    }
                } else {
                    candidate = focus;
                    candidate_since = Instant::now();
                }
            } else {
                candidate = None;
            }
        }

        thread::sleep(TICK_INTERVAL);
    }

    if let Some(manager) = manager {
        let hotkeys: Vec<HotKey> = registrations.values().map(|(hotkey, _)| *hotkey).collect();
        let _ = manager.unregister_all(&hotkeys);
    }
}

fn register(
    manager: &GlobalHotKeyManager,
    shortcut: Option<&str>,
    action: Action,
    registrations: &mut BTreeMap<u32, (HotKey, Action)>,
) {
    let Some(shortcut) = shortcut else {
        return;
    };
    match parse_shortcut(shortcut) {
        Ok(hotkey) => match manager.register(hotkey) {
            Ok(()) => {
                registrations.insert(hotkey.id(), (hotkey, action));
            }
            Err(error) => tracing::warn!(
                shortcut,
                %error,
                "global shortcut could not be registered; it may be owned by another application"
            ),
        },
        Err(error) => tracing::warn!(shortcut, %error, "invalid global shortcut"),
    }
}

#[cfg(windows)]
fn pump_messages() {
    use windows::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, PeekMessageW, TranslateMessage, MSG, PM_REMOVE,
    };
    unsafe {
        let mut message = MSG::default();
        while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}

#[cfg(not(windows))]
fn pump_messages() {}

#[cfg(windows)]
fn foreground_process() -> Option<String> {
    use windows::core::PWSTR;
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    unsafe {
        let window = GetForegroundWindow();
        if window.0.is_null() {
            return None;
        }
        let mut process_id = 0u32;
        GetWindowThreadProcessId(window, Some(&mut process_id));
        if process_id == 0 {
            return None;
        }
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process_id).ok()?;
        let mut buffer = [0u16; 1024];
        let mut length = buffer.len() as u32;
        let result = QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &mut length,
        );
        let _ = CloseHandle(process);
        result.ok()?;
        let path = String::from_utf16_lossy(&buffer[..length as usize]);
        std::path::Path::new(&path)
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
    }
}

#[cfg(not(windows))]
fn foreground_process() -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_default_shortcuts_case_insensitively() {
        let mute = parse_shortcut("CTRL+SHIFT+M").unwrap();
        let off = parse_shortcut("ctrl+shift+o").unwrap();
        assert_eq!(mute.mods, off.mods);
        assert_ne!(mute.key, off.key);
    }

    #[test]
    fn rejects_empty_or_malformed_shortcut() {
        assert!(parse_shortcut("   ").is_err());
        assert!(parse_shortcut("CTRL+NOTAKEY").is_err());
    }

    #[test]
    fn default_shortcuts_produce_distinct_registration_ids() {
        let mute = parse_shortcut("CTRL+SHIFT+M").unwrap();
        let off = parse_shortcut("CTRL+SHIFT+O").unwrap();
        assert_ne!(mute.id(), off.id());
    }
}
