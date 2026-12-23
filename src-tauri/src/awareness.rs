use serde::Serialize;
use std::{thread, time::Duration};
use tauri::{AppHandle, Emitter};

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ForegroundAppEvent {
    pub category: String,
    pub title: String,
    pub is_fullscreen_game: bool,
}

pub fn classify_window(title: &str) -> (&'static str, bool) {
    let lower = title.to_ascii_lowercase();
    if lower.contains("valorant") {
        return ("valorant", true);
    }
    if lower.contains("counter-strike")
        || lower.contains("cs2")
        || lower.contains("apex legends")
        || lower.contains("overwatch")
        || lower.contains("fortnite")
        || lower.contains("league of legends")
        || lower.contains("minecraft")
    {
        return ("game", true);
    }
    if lower.contains("visual studio code")
        || lower.contains(" - code")
        || lower.contains("intellij")
        || lower.contains("pycharm")
        || lower.contains("cursor")
        || lower.contains("rustrover")
        || lower.contains("obsidian")
        || lower.contains("notion")
        || lower.contains(".pdf")
    {
        return ("coding", false);
    }
    if lower.contains("spotify")
        || lower.contains("youtube")
        || lower.contains("soundcloud")
        || lower.contains("apple music")
    {
        return ("music", false);
    }
    ("other", false)
}

#[cfg(windows)]
fn foreground_window_info() -> Option<ForegroundAppEvent> {
    use windows_sys::Win32::{
        Foundation::RECT,
        UI::WindowsAndMessaging::{
            GetDesktopWindow, GetForegroundWindow, GetWindowRect, GetWindowTextW,
        },
    };
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_null() {
            return None;
        }
        let mut buf = [0u16; 256];
        let len = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
        let title = if len > 0 {
            String::from_utf16_lossy(&buf[..len as usize])
        } else {
            String::new()
        };
        let (category, is_game_title) = classify_window(&title);
        // Lightweight fullscreen check: compare window rect to desktop rect
        let mut is_fullscreen = false;
        if is_game_title {
            let mut win_rect = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            let mut desk_rect = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            if GetWindowRect(hwnd, &mut win_rect) != 0
                && GetWindowRect(GetDesktopWindow(), &mut desk_rect) != 0
            {
                is_fullscreen = (win_rect.right - win_rect.left)
                    >= (desk_rect.right - desk_rect.left) - 4
                    && (win_rect.bottom - win_rect.top)
                        >= (desk_rect.bottom - desk_rect.top) - 4;
            }
        }
        Some(ForegroundAppEvent {
            category: category.to_string(),
            title,
            is_fullscreen_game: is_game_title && is_fullscreen,
        })
    }
}

pub fn start_awareness_poller(app: AppHandle) {
    #[cfg(windows)]
    thread::Builder::new()
        .name("aethermate-awareness".into())
        .spawn(move || {
            let mut last_category = String::new();
            let mut last_fullscreen = false;
            loop {
                thread::sleep(Duration::from_secs(6));
                if let Some(info) = foreground_window_info() {
                    if info.category != last_category || info.is_fullscreen_game != last_fullscreen {
                        last_category = info.category.clone();
                        last_fullscreen = info.is_fullscreen_game;
                        let _ = app.emit("foreground-app", &info);
                    }
                }
            }
        })
        .ok();
}

#[cfg(test)]
mod tests {
    use super::classify_window;

    #[test]
    fn classifies_common_desktop_apps() {
        assert_eq!(classify_window("VALORANT  "), ("valorant", true));
        assert_eq!(classify_window("main.rs - Visual Studio Code"), ("coding", false));
        assert_eq!(classify_window("Spotify Premium"), ("music", false));
        assert_eq!(classify_window("File Explorer"), ("other", false));
    }
}
