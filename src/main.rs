#![windows_subsystem = "windows"]
use std::{
    ptr::{null, null_mut},
    slice,
};
use windows_sys::{
    Win32::{
        Foundation::*,
        System::{
            DataExchange::*, LibraryLoader::GetModuleHandleW, Memory::*, Registry::*, Threading::*,
        },
        UI::WindowsAndMessaging::*,
    },
    core::w,
};

fn convert(text: &str) -> Option<String> {
    let s = text.trim();
    if s.len() > 8192
        || s.chars()
            .any(|c| c.is_whitespace() || c.is_control() || matches!(c, '\\' | '<' | '>' | '"'))
    {
        return None;
    }
    let start = ["https://", "http://", ""]
        .into_iter()
        .find(|p| s.get(..p.len()).is_some_and(|t| t.eq_ignore_ascii_case(p)))?;
    let rest = &s[start.len()..];
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let host = &rest[..end];
    if !host.eq_ignore_ascii_case("x.com") && !host.eq_ignore_ascii_case("www.x.com") {
        return None;
    }
    let prefix = text.len() - text.trim_start().len() + start.len();
    Some(format!(
        "{}vxtwitter.com{}",
        &text[..prefix],
        &text[prefix + end..]
    ))
}
struct Open;
impl Drop for Open {
    fn drop(&mut self) {
        unsafe {
            CloseClipboard();
        }
    }
}
unsafe fn read_text() -> Option<String> {
    unsafe {
        let mem = GetClipboardData(13);
        if mem.is_null() {
            return None;
        }
        let n = GlobalSize(mem) / 2;
        if !(1..=16384).contains(&n) {
            return None;
        }
        let ptr = GlobalLock(mem) as *const u16;
        if ptr.is_null() {
            return None;
        }
        let units = slice::from_raw_parts(ptr, n);
        let result = units
            .iter()
            .position(|u| *u == 0)
            .and_then(|i| String::from_utf16(&units[..i]).ok());
        GlobalUnlock(mem);
        result
    }
}
unsafe fn make_text(s: &str) -> HGLOBAL {
    unsafe {
        let data: Vec<u16> = s.encode_utf16().chain([0]).collect();
        let mem = GlobalAlloc(GMEM_MOVEABLE, data.len() * 2);
        if mem.is_null() {
            return mem;
        }
        let p = GlobalLock(mem) as *mut u16;
        if p.is_null() {
            GlobalFree(mem);
            return null_mut();
        }
        p.copy_from_nonoverlapping(data.as_ptr(), data.len());
        GlobalUnlock(mem);
        mem
    }
}
unsafe fn changed(h: HWND) -> bool {
    unsafe {
        if GetClipboardOwner() == h || IsClipboardFormatAvailable(13) == 0 {
            return true;
        }
        if OpenClipboard(h) == 0 {
            return false;
        }
        let _guard = Open;
        if GetClipboardOwner() == h
            || [
                2,
                8,
                15,
                17,
                RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing")),
                RegisterClipboardFormatW(w!("CanIncludeInClipboardHistory")),
                RegisterClipboardFormatW(w!("Clipboard Viewer Ignore")),
            ]
            .into_iter()
            .any(|f| f != 0 && IsClipboardFormatAvailable(f) != 0)
        {
            return true;
        }
        let Some(before) = read_text() else {
            return true;
        };
        let Some(after) = convert(&before) else {
            return true;
        };
        let new = make_text(&after);
        let old = make_text(&before);
        if new.is_null() || old.is_null() || EmptyClipboard() == 0 {
            GlobalFree(new);
            GlobalFree(old);
            return true;
        }
        if SetClipboardData(13, new).is_null() {
            GlobalFree(new);
            if SetClipboardData(13, old).is_null() {
                GlobalFree(old);
            }
        } else {
            GlobalFree(old);
        }
        true
    }
}
unsafe extern "system" fn events(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match m {
            WM_CLIPBOARDUPDATE => {
                KillTimer(h, 1);
                if !changed(h) {
                    SetTimer(h, 1, 40, None);
                }
            }
            WM_TIMER => {
                KillTimer(h, 1);
                changed(h);
            }
            WM_DESTROY => {
                RemoveClipboardFormatListener(h);
                PostQuitMessage(0);
            }
            _ => return DefWindowProcW(h, m, wp, lp),
        }
        0
    }
}
fn main() {
    unsafe {
        let name = w!("Xtovxtwitter");
        let run = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
        if std::env::args().nth(1).as_deref() == Some("--disable") {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, run, name);
            let h = FindWindowExW(HWND_MESSAGE, null_mut(), name, null());
            if !h.is_null() {
                PostMessageW(h, WM_CLOSE, 0, 0);
            }
            return;
        }
        let lock = CreateMutexW(null(), 0, w!("Local\\Xtovxtwitter"));
        if lock.is_null() || GetLastError() == ERROR_ALREADY_EXISTS {
            return;
        }
        let wc = WNDCLASSW {
            lpfnWndProc: Some(events),
            hInstance: GetModuleHandleW(null()),
            lpszClassName: name,
            ..Default::default()
        };
        if RegisterClassW(&wc) == 0 {
            return;
        }
        let h = CreateWindowExW(
            0,
            name,
            name,
            0,
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            null_mut(),
            wc.hInstance,
            null(),
        );
        if h.is_null() || AddClipboardFormatListener(h) == 0 {
            return;
        }
        if let Ok(path) = std::env::current_exe() {
            let cmd: Vec<u16> = format!("\"{}\"", path.display())
                .encode_utf16()
                .chain([0])
                .collect();
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                run,
                name,
                REG_SZ,
                cmd.as_ptr().cast(),
                (cmd.len() * 2) as u32,
            );
        }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            DispatchMessageW(&msg);
        }
    }
}
#[test]
fn standalone() {
    for (a, b) in [
        (
            "https://x.com/u/status/1?s=20#x.com",
            "https://vxtwitter.com/u/status/1?s=20#x.com",
        ),
        (" X.COM/a\n", " vxtwitter.com/a\n"),
        ("http://www.x.com/a", "http://vxtwitter.com/a"),
    ] {
        assert_eq!(convert(a).as_deref(), Some(b))
    }
}
#[test]
fn unrelated() {
    for s in [
        "https://x.com.evil/a",
        "x.com@other.org",
        "https://a.org/x.com",
        "text x.com/u",
        "x.com/a x.com/b",
        "vxtwitter.com",
        "user@x.com",
        "https://x.com\\@evil.com",
        "file://x.com/a",
        "x.com:123",
        "👀👀👀",
    ] {
        assert!(convert(s).is_none())
    }
}
