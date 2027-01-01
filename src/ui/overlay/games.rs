use super::*;
use std::time::{Duration, Instant};
use windows_sys::Win32::System::{Registry::*, Threading::*};

#[derive(Default)]
pub(super) struct Detector {
    last: Option<(HWND, u32, Instant, bool)>,
    paths: Vec<String>,
    scanned: Option<Instant>,
}
impl Detector {
    pub(super) unsafe fn matches(&mut self, window: HWND) -> bool {
        let mut pid = 0;
        if GetWindowThreadProcessId(window, &mut pid) == 0
            || pid == GetCurrentProcessId()
            || IsIconic(window) != 0
        {
            return false;
        }
        if let Some((old, id, stamp, result)) = self.last {
            if window == old && pid == id && stamp.elapsed() < Duration::from_secs(5) {
                return result;
            }
        }
        let mut buf = [0u16; 256];
        let n = GetClassNameW(window, buf.as_mut_ptr(), buf.len() as i32);
        let class = String::from_utf16_lossy(&buf[..n as usize]);
        let path = executable(pid);
        let mut result = looks_like_game(&path, &class);
        if !result && !path.is_empty() && !excluded(&path) {
            if self
                .scanned
                .is_none_or(|t| t.elapsed() > Duration::from_secs(60))
            {
                self.paths = registered_games();
                self.scanned = Some(Instant::now());
            }
            result = self.paths.contains(&path);
        }
        self.last = Some((window, pid, Instant::now(), result));
        result
    }
}
fn excluded(path: &str) -> bool {
    let name = path.rsplit('\\').next().unwrap_or_default();
    matches!(
        name,
        "explorer.exe"
            | "steam.exe"
            | "steamwebhelper.exe"
            | "epicgameslauncher.exe"
            | "leagueclientux.exe"
            | "riotclientservices.exe"
            | "chrome.exe"
            | "msedge.exe"
            | "firefox.exe"
            | "brave.exe"
            | "opera.exe"
            | "vlc.exe"
            | "discord.exe"
            | "unity.exe"
            | "unrealeditor.exe"
    ) || name.contains("launcher")
        || name.starts_with("crashreport")
}
fn looks_like_game(path: &str, class: &str) -> bool {
    if excluded(path) {
        return false;
    }
    matches!(
        class,
        "UnityWndClass" | "UnrealWindow" | "Valve001" | "LWJGL" | "CryENGINE" | "grcWindow"
    ) || path.ends_with("-win64-shipping.exe")
        || [
            r"\steamapps\common\",
            r"\xboxgames\",
            r"\epic games\",
            r"\gog galaxy\games\",
        ]
        .iter()
        .any(|p| path.contains(p))
}
unsafe fn executable(pid: u32) -> String {
    let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
    if process.is_null() {
        return String::new();
    }
    let mut buf = [0u16; 2048];
    let mut len = buf.len() as u32;
    let ok = QueryFullProcessImageNameW(process, 0, buf.as_mut_ptr(), &mut len);
    CloseHandle(process);
    if ok == 0 {
        String::new()
    } else {
        String::from_utf16_lossy(&buf[..len as usize]).to_lowercase()
    }
}
unsafe fn registered_games() -> Vec<String> {
    let mut key = null_mut();
    let mut games = Vec::new();
    if RegOpenKeyExW(
        HKEY_CURRENT_USER,
        w!("System\\GameConfigStore\\Children"),
        0,
        KEY_READ,
        &mut key,
    ) != ERROR_SUCCESS
    {
        return games;
    }
    let mut name = [0u16; 256];
    let mut path = [0u16; 2048];
    for i in 0..4096 {
        let mut n = name.len() as u32;
        if RegEnumKeyExW(
            key,
            i,
            name.as_mut_ptr(),
            &mut n,
            null(),
            null_mut(),
            null_mut(),
            null_mut(),
        ) != ERROR_SUCCESS
        {
            break;
        }
        let mut len = size_of_val(&path) as u32;
        if RegGetValueW(
            key,
            name.as_ptr(),
            w!("MatchedExeFullPath"),
            RRF_RT_REG_SZ,
            null_mut(),
            path.as_mut_ptr().cast(),
            &mut len,
        ) == ERROR_SUCCESS
            && len > 2
        {
            games.push(String::from_utf16_lossy(&path[..len as usize / 2 - 1]).to_lowercase());
        }
    }
    RegCloseKey(key);
    games
}
#[test]
fn game_windows_and_launchers() {
    assert!(looks_like_game(
        r"d:\steamapps\common\arena\game.exe",
        "SDL_app"
    ));
    assert!(looks_like_game("", "UnityWndClass"));
    assert!(!looks_like_game(
        r"d:\epic games\launcher\epicgameslauncher.exe",
        "UnrealWindow"
    ));
    assert!(!looks_like_game(r"c:\windows\explorer.exe", "WorkerW"));
    assert!(!looks_like_game("chrome.exe", "Chrome_WidgetWin_1"));
}
