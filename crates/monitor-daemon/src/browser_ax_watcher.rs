//! Native Rust macOS Accessibility (`AXUIElement`) watcher for browsers & Outlook.
//!
//! Legally inspects window/tab titles of running browsers (Chrome, Edge, Safari, Arc)
//! and Microsoft Outlook using Apple's `ApplicationServices` Accessibility API,
//! detecting unattended unread badges (e.g. `Inbox (3) - Outlook`) or important keywords
//! (e.g. `Apply`, `Deadline`, `Urgent`) without browser extensions or RAM tampering.

use monitor_common::{ChatScope, IncomingNotification};
use monitor_core::AssistantEngine;
use serde::Serialize;
use std::collections::HashSet;
use std::sync::Arc;
use tokio::sync::Mutex;
use tracing::info;

#[derive(Debug, Clone, Serialize)]
pub struct BrowserAxStatus {
    pub available: bool,
    pub detail: String,
    pub scanned_windows: usize,
    pub matched_count: u64,
}

impl Default for BrowserAxStatus {
    fn default() -> Self {
        Self {
            available: false,
            detail: "Initializing...".to_string(),
            scanned_windows: 0,
            matched_count: 0,
        }
    }
}

const TARGET_PROCESSES: &[(&str, &str)] = &[
    ("Google Chrome", "Google Chrome"),
    ("Microsoft Edge", "Microsoft Edge"),
    ("Safari", "Safari"),
    ("Arc", "Arc"),
    ("Microsoft Outlook", "Microsoft Outlook"),
];

const IMPORTANT_TITLE_KEYWORDS: &[&str] = &[
    "outlook",
    "apply",
    "deadline",
    "urgent",
    "interview",
    "offer",
    "contract",
    "reminder",
    "unread",
];

/// Extracts an unread count like `(3)` or `[12]` from a browser/Outlook window title.
pub fn extract_unread_count(title: &str) -> Option<u32> {
    let bytes = title.as_bytes();
    for (open, close) in [(b'(', b')'), (b'[', b']')] {
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == open {
                let start = i + 1;
                let mut end = start;
                while end < bytes.len() && bytes[end].is_ascii_digit() {
                    end += 1;
                }
                if end > start && end < bytes.len() && bytes[end] == close {
                    if let Ok(n) = title[start..end].parse::<u32>() {
                        if n > 0 && n < 10_000 {
                            return Some(n);
                        }
                    }
                }
            }
            i += 1;
        }
    }
    None
}

/// Checks whether a browser or Outlook window title should be tracked by `AssistantEngine`.
pub fn classify_window_title(
    app_name: &str,
    title: &str,
    timestamp_ms: i64,
) -> Option<IncomingNotification> {
    let trimmed = title.trim();
    if trimmed.is_empty() {
        return None;
    }

    let lower = trimmed.to_ascii_lowercase();
    let unread = extract_unread_count(trimmed);
    let has_keyword = IMPORTANT_TITLE_KEYWORDS
        .iter()
        .any(|kw| lower.contains(kw));

    if unread.is_none() && !has_keyword {
        return None;
    }

    let social_group = if lower.contains("facebook") && !lower.contains("messenger") {
        Some("Facebook")
    } else if lower.contains("youtube") {
        Some("YouTube")
    } else if lower.contains("reddit") {
        Some("Reddit")
    } else if lower.contains("instagram") {
        Some("Instagram")
    } else if lower.contains("tiktok") {
        Some("TikTok")
    } else {
        None
    };

    let (chat_scope, group_name, sender) = if let Some(site) = social_group {
        let s = if let Some(n) = unread {
            format!("{site} ({n} unread)")
        } else {
            site.to_string()
        };
        (ChatScope::Group, Some(site.to_string()), s)
    } else {
        let s = if let Some(n) = unread {
            format!("{app_name} ({n} unread)")
        } else {
            app_name.to_string()
        };
        (ChatScope::Private, None, s)
    };

    let normalized_key: String = lower
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == ' ')
        .take(64)
        .collect();

    Some(IncomingNotification {
        app_name: app_name.to_string(),
        conversation_key: format!(
            "ax:{}:{}",
            app_name.to_ascii_lowercase(),
            normalized_key.trim()
        ),
        sender,
        group_name,
        chat_scope,
        body_preview: trimmed.chars().take(240).collect(),
        timestamp_ms,
    })
}

pub fn spawn_browser_ax_watcher(
    assistant: Arc<AssistantEngine>,
    ax_status: Arc<Mutex<BrowserAxStatus>>,
) {
    tokio::spawn(async move {
        #[cfg(not(target_os = "macos"))]
        {
            let mut st = ax_status.lock().await;
            st.available = false;
            st.detail = "AXUIElement browser watcher is macOS-only.".to_string();
            let _ = assistant;
            return;
        }

        #[cfg(target_os = "macos")]
        {
            info!("Starting native Rust macOS Accessibility (AXUIElement) browser watcher");
            let mut seen_titles: HashSet<String> = HashSet::new();
            let mut interval = tokio::time::interval(std::time::Duration::from_secs(10));

            loop {
                interval.tick().await;
                let cfg = match assistant.get_config().await {
                    Ok(c) => c,
                    Err(_) => continue,
                };
                if !cfg.enabled || !cfg.notification_watcher_enabled {
                    let mut st = ax_status.lock().await;
                    st.detail = "Paused by user settings.".to_string();
                    continue;
                }

                if !macos_ax::is_ax_trusted() {
                    let mut st = ax_status.lock().await;
                    st.available = false;
                    st.scanned_windows = 0;
                    st.detail = "Accessibility permission required in System Settings → Privacy & Security → Accessibility to read Outlook/Browser tabs.".to_string();
                    continue;
                }

                let now_ms = chrono::Utc::now().timestamp_millis();
                let snapshots = tokio::task::spawn_blocking(collect_browser_window_titles)
                    .await
                    .unwrap_or_default();

                let scanned = snapshots.len();
                let mut newly_matched = 0u64;

                if seen_titles.len() > 500 {
                    seen_titles.clear();
                }

                for (app_name, title) in snapshots {
                    if let Some(notif) = classify_window_title(&app_name, &title, now_ms) {
                        let dedup_key = format!("{}:{}", notif.conversation_key, notif.body_preview);
                        if seen_titles.insert(dedup_key) {
                            if let Ok(Some(_)) = assistant.ingest_notification(notif).await {
                                newly_matched += 1;
                            }
                        }
                    }
                }

                let mut st = ax_status.lock().await;
                st.available = true;
                st.scanned_windows = scanned;
                st.matched_count += newly_matched;
                st.detail = format!("Active (AXUIElement · {scanned} browser/Outlook windows)");
            }
        }
    });
}

#[cfg(target_os = "macos")]
fn collect_browser_window_titles() -> Vec<(String, String)> {
    let mut out = Vec::new();
    let Ok(ps_out) = std::process::Command::new("ps")
        .args(["-eo", "pid=,comm="])
        .output()
    else {
        return out;
    };
    if !ps_out.status.success() {
        return out;
    }

    let text = String::from_utf8_lossy(&ps_out.stdout);
    let mut pids: Vec<(i32, &'static str)> = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        let Some((pid_str, comm)) = trimmed.split_once(char::is_whitespace) else {
            continue;
        };
        let Ok(pid) = pid_str.trim().parse::<i32>() else {
            continue;
        };
        let comm_trim = comm.trim();
        for (proc_pat, label) in TARGET_PROCESSES {
            if comm_trim.ends_with(proc_pat) && !comm_trim.contains("Helper") {
                pids.push((pid, *label));
                break;
            }
        }
    }

    for (pid, label) in pids {
        for title in macos_ax::window_titles_for_pid(pid) {
            out.push((label.to_string(), title));
        }
    }
    out
}

#[cfg(target_os = "macos")]
mod macos_ax {
    use std::ffi::{c_void, CStr};
    use std::ptr;

    type CFTypeRef = *const c_void;
    type CFStringRef = *const c_void;
    type CFArrayRef = *const c_void;
    type AXUIElementRef = *const c_void;

    const K_CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;
    const K_AX_ERROR_SUCCESS: i32 = 0;

    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFRelease(cf: CFTypeRef);
        fn CFGetTypeID(cf: CFTypeRef) -> usize;
        fn CFStringGetTypeID() -> usize;
        fn CFArrayGetTypeID() -> usize;
        fn CFStringCreateWithBytes(
            alloc: CFTypeRef,
            bytes: *const u8,
            num_bytes: isize,
            encoding: u32,
            is_external_rep: u8,
        ) -> CFStringRef;
        fn CFStringGetCString(
            the_string: CFStringRef,
            buffer: *mut i8,
            buffer_size: isize,
            encoding: u32,
        ) -> u8;
        fn CFArrayGetCount(the_array: CFArrayRef) -> isize;
        fn CFArrayGetValueAtIndex(the_array: CFArrayRef, idx: isize) -> *const c_void;
    }

    #[link(name = "ApplicationServices", kind = "framework")]
    extern "C" {
        fn AXIsProcessTrusted() -> u8;
        fn AXUIElementCreateApplication(pid: i32) -> AXUIElementRef;
        fn AXUIElementCopyAttributeValue(
            element: AXUIElementRef,
            attribute: CFStringRef,
            value: *mut CFTypeRef,
        ) -> i32;
    }

    pub fn is_ax_trusted() -> bool {
        unsafe { AXIsProcessTrusted() != 0 }
    }

    struct CfGuard(CFTypeRef);
    impl Drop for CfGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { CFRelease(self.0) };
            }
        }
    }

    fn make_cf_string(s: &str) -> Option<CfGuard> {
        let ptr = unsafe {
            CFStringCreateWithBytes(
                ptr::null(),
                s.as_ptr(),
                s.len() as isize,
                K_CF_STRING_ENCODING_UTF8,
                0,
            )
        };
        if ptr.is_null() {
            None
        } else {
            Some(CfGuard(ptr))
        }
    }

    fn cf_string_to_rust(cf_str: CFStringRef) -> Option<String> {
        if cf_str.is_null() {
            return None;
        }
        unsafe {
            if CFGetTypeID(cf_str) != CFStringGetTypeID() {
                return None;
            }
            let mut buf = [0i8; 1024];
            if CFStringGetCString(
                cf_str,
                buf.as_mut_ptr(),
                buf.len() as isize,
                K_CF_STRING_ENCODING_UTF8,
            ) != 0
            {
                let cstr = CStr::from_ptr(buf.as_ptr());
                return Some(cstr.to_string_lossy().into_owned());
            }
        }
        None
    }

    pub fn window_titles_for_pid(pid: i32) -> Vec<String> {
        let mut titles = Vec::new();
        let app_el = unsafe { AXUIElementCreateApplication(pid) };
        if app_el.is_null() {
            return titles;
        }
        let _app_guard = CfGuard(app_el);

        let Some(attr_windows) = make_cf_string("AXWindows") else {
            return titles;
        };
        let Some(attr_title) = make_cf_string("AXTitle") else {
            return titles;
        };

        let mut windows_val: CFTypeRef = ptr::null();
        let err = unsafe {
            AXUIElementCopyAttributeValue(app_el, attr_windows.0, &mut windows_val)
        };
        if err != K_AX_ERROR_SUCCESS || windows_val.is_null() {
            return titles;
        }
        let _win_guard = CfGuard(windows_val);

        unsafe {
            if CFGetTypeID(windows_val) != CFArrayGetTypeID() {
                return titles;
            }
            let count = CFArrayGetCount(windows_val);
            for idx in 0..count {
                let win_el = CFArrayGetValueAtIndex(windows_val, idx);
                if win_el.is_null() {
                    continue;
                }
                let mut title_val: CFTypeRef = ptr::null();
                if AXUIElementCopyAttributeValue(win_el, attr_title.0, &mut title_val)
                    == K_AX_ERROR_SUCCESS
                    && !title_val.is_null()
                {
                    let _t_guard = CfGuard(title_val);
                    if let Some(s) = cf_string_to_rust(title_val) {
                        if !s.trim().is_empty() {
                            titles.push(s);
                        }
                    }
                }
            }
        }

        titles
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_unread_count_from_outlook_and_browser_titles() {
        assert_eq!(extract_unread_count("Inbox (3) - Outlook"), Some(3));
        assert_eq!(extract_unread_count("[12] Gmail - Google Chrome"), Some(12));
        assert_eq!(extract_unread_count("GitHub - Pull Requests"), None);
    }

    #[test]
    fn classifies_outlook_and_apply_tabs() {
        let outlook = classify_window_title(
            "Google Chrome",
            "Mail - Nguyễn Văn A - Outlook (4)",
            1000,
        )
        .expect("should match outlook unread");
        assert_eq!(outlook.app_name, "Google Chrome");
        assert_eq!(outlook.chat_scope, ChatScope::Private);
        assert!(outlook.sender.contains("4 unread"));

        let apply_tab = classify_window_title(
            "Safari",
            "Apply for Senior Rust Engineer - Lever",
            2000,
        )
        .expect("should match Apply keyword");
        assert_eq!(apply_tab.app_name, "Safari");
        assert!(apply_tab.body_preview.contains("Apply"));

        let normal = classify_window_title("Google Chrome", "YouTube - Music", 3000);
        assert!(normal.is_none());

        let safari_fb = classify_window_title("Safari", "(1) Facebook", 4000)
            .expect("should match unread count");
        assert_eq!(safari_fb.app_name, "Safari");
        assert_eq!(safari_fb.chat_scope, ChatScope::Group);
        assert_eq!(safari_fb.group_name.as_deref(), Some("Facebook"));
    }
}
