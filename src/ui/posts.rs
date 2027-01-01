use super::*;
use crate::wire::{Attachment, FILE_LIMIT};
use std::{os::windows::ffi::OsStringExt, path::PathBuf};
use windows_sys::Win32::UI::Controls::Dialogs::*;

fn allowed(s: &State, p: &Post) -> bool {
    s.me.as_ref() == Some(&p.name) || (!s.dm && s.manages())
}

fn suggestion(name: &str) -> String {
    let safe:String=name.chars().filter(|c| !c.is_control()&&!matches!(c,'/'|'\\'|':'|'*'|'?'|'"'|'<'|'>'|'|'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')).take(160).collect();
    let safe = safe.trim_matches([' ', '.']);
    if safe.is_empty() {
        "dosya".into()
    } else {
        safe.to_string()
    }
}

unsafe fn file_dialog(owner: HWND, save: Option<&str>) -> Result<Option<PathBuf>> {
    let mut path = vec![0u16; 32768];
    if let Some(name) = save {
        let clean = wide(&suggestion(name));
        path[..clean.len()].copy_from_slice(&clean);
    }
    let filter = wide("Tüm dosyalar\0*.*\0");
    let mut d = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner,
        lpstrFile: path.as_mut_ptr(),
        nMaxFile: path.len() as u32,
        lpstrFilter: filter.as_ptr(),
        lpstrTitle: if save.is_some() {
            w!("Eki farklı kaydet")
        } else {
            w!("Dosya gönder · En fazla 20 MB")
        },
        Flags: OFN_EXPLORER
            | OFN_NOCHANGEDIR
            | OFN_DONTADDTORECENT
            | OFN_PATHMUSTEXIST
            | OFN_HIDEREADONLY
            | if save.is_some() {
                OFN_NOREADONLYRETURN
            } else {
                OFN_FILEMUSTEXIST
            },
        ..Default::default()
    };
    let ok = if save.is_some() {
        GetSaveFileNameW(&mut d)
    } else {
        GetOpenFileNameW(&mut d)
    };
    if ok == 0 {
        ensure!(CommDlgExtendedError() == 0, "Dosya penceresi açılamadı.");
        return Ok(None);
    }
    let end = path.iter().position(|c| *c == 0).unwrap_or(path.len());
    Ok(Some(std::ffi::OsString::from_wide(&path[..end]).into()))
}
fn download_button(r: RECT) -> RECT {
    let right = r.right.min(r.left + 370);
    rect(right - 84, r.top + 10, 75, 32)
}
fn size_text(n: u64) -> String {
    if n >= 1048576 {
        format!("{:.1} MB", n as f64 / 1048576.)
    } else if n >= 1024 {
        format!("{:.1} KB", n as f64 / 1024.)
    } else {
        format!("{n} bayt")
    }
}
impl Ui {
    pub(super) unsafe fn chat_enabled(&self) {
        let enabled = self.state.borrow().writable();
        for id in [CHAT, SEND, CLIP] {
            EnableWindow(self.child(id), enabled as i32);
        }
    }
    pub(super) unsafe fn hide_reader(&self) {
        let e = self.child(READER);
        if !e.is_null() && GetWindowLongW(e, GWL_STYLE) as u32 & WS_VISIBLE != 0 {
            ShowWindow(e, SW_HIDE);
        }
    }
    pub(super) unsafe fn pick_upload(&self) {
        let dest = {
            let s = self.state.borrow();
            if !s.writable() || IsWindowEnabled(self.child(CLIP)) == 0 {
                return;
            }
            (s.active, s.text_id, s.peer.clone(), s.me.clone())
        };
        match file_dialog(self.hwnd, None) {
            Ok(Some(path)) => {
                let s = self.state.borrow();
                if !s.writable() || dest != (s.active, s.text_id, s.peer.clone(), s.me.clone()) {
                    return;
                }
                drop(s);
                let (space, channel, peer, _) = dest;
                if self
                    .bridge
                    .actions
                    .send(Action::Upload {
                        source: crate::model::UploadSource::File(path),
                        peer,
                        space,
                        channel,
                    })
                    .is_err()
                {
                    self.status("Bağlantı kesildi.");
                }
            }
            Ok(None) => {}
            Err(e) => self.status(&e.to_string()),
        }
    }
    unsafe fn save_file(&self, id: i64, file: &Attachment) {
        if file.size > FILE_LIMIT {
            return;
        }
        match file_dialog(self.hwnd, Some(&file.name)) {
            Ok(Some(path)) => {
                if !self.state.borrow().messages.iter().any(|m| m.post.id == id) {
                    return;
                }
                let _ = self.bridge.actions.send(Action::Download {
                    id,
                    size: file.size,
                    path,
                });
            }
            Ok(None) => {}
            Err(e) => self.status(&e.to_string()),
        }
    }
    pub(super) unsafe fn post_body(
        &self,
        dc: HDC,
        f: &Fonts,
        s: &State,
        message: &Message,
        r: RECT,
    ) {
        let p = &message.post;
        let body = message.body(r);
        let w = body.right - body.left;
        let action = |x, color, icon: &str| {
            draw(
                dc,
                f.symbols,
                color,
                icon,
                rect(x, r.top, 30, 22),
                LINE_TEXT | DT_CENTER,
            );
        };
        let hot = s.hovered == Hover::Post(p.id);
        if hot && allowed(s, p) {
            action(r.right - 30, rgb(0xd88490), "\u{e74d}");
        }
        if let Some(file) = &p.file {
            let b = rect(body.left, body.top + 1, w.min(370), 50);
            panel(dc, b, PANEL, 8);
            draw(
                dc,
                f.symbols,
                rgb(0xa8b4ff),
                "\u{e8e5}",
                rect(b.left + 8, b.top, 28, 50),
                LINE_TEXT | DT_CENTER,
            );
            draw(
                dc,
                f.strong,
                TEXT,
                &file.name,
                rect(b.left + 41, b.top + 3, b.right - b.left - 130, 23),
                LINE_TEXT,
            );
            draw(
                dc,
                f.small,
                MUTED,
                &size_text(file.size),
                rect(b.left + 41, b.top + 25, b.right - b.left - 130, 20),
                LINE_TEXT,
            );
            let button = download_button(body);
            panel(dc, button, BRAND, 7);
            draw(
                dc,
                f.symbols,
                TEXT,
                "\u{e896}",
                rect(button.left + 7, button.top, 20, 32),
                LINE_TEXT | DT_CENTER,
            );
            draw(
                dc,
                f.strong,
                TEXT,
                "İndir",
                rect(button.left + 31, button.top, 41, 32),
                LINE_TEXT,
            );
        } else {
            if hot {
                action(r.right - 62, MUTED, "\u{e8c8}");
            }
            draw(dc, f.body, TEXT, &p.text, body, WRAP);
        }
    }
    pub(super) unsafe fn post_event(&self, msg: u32, lp: LPARAM) -> bool {
        if msg != WM_LBUTTONDOWN
            || self.prefs.borrow().is_some()
            || self.space_dialog.get().is_some()
            || self.picker.borrow().is_some()
        {
            return false;
        }
        let s = self.state.borrow();
        if s.me.is_none() || s.switching || !s.mentions.is_empty() {
            return false;
        }
        let dpi = self.dpi.get();
        let (x, y) = (
            lp as i16 as i32 * 96 / dpi,
            (lp >> 16) as i16 as i32 * 96 / dpi,
        );
        let pt = POINT { x, y };
        if PtInRect(&s.viewport, pt) == 0 {
            return false;
        }
        let Some(&(id, r)) = s.hit_rows.iter().find(|(_, r)| PtInRect(r, pt) != 0) else {
            return false;
        };
        let Some(m) = s.messages.iter().find(|m| m.post.id == id) else {
            return false;
        };
        let delete = allowed(&s, &m.post);
        let body = m.body(r);
        let post = m.post.clone();
        let bounds = s.viewport;
        drop(s);
        if y < r.top + 24 && (y < body.top || x >= body.right) {
            if x >= r.right - 30 && delete {
                if MessageBoxW(
                    self.hwnd,
                    w!("Bu mesaj herkes için silinecek. Devam etmek istiyor musun?"),
                    w!("Mesajı sil"),
                    MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2,
                ) == IDYES
                {
                    let _ = self.bridge.actions.send(Action::Delete(id));
                }
            } else if (r.right - 62..r.right - 32).contains(&x) && post.file.is_none() {
                let e = self.child(READER);
                SetWindowTextW(e, wide(&post.text).as_ptr());
                textbox::select_all(e);
                SendMessageW(e, WM_COPY, 0, 0);
            }
            return true;
        }
        if let Some(file) = post.file {
            if PtInRect(&download_button(body), pt) != 0 {
                self.save_file(id, &file);
            }
            return true;
        }
        // Reuse one EDIT for the active selection, regardless of history length.
        let e = self.child(READER);
        let r = body;
        let top = r.top;
        let (left, py, w, h) = (
            scaled(r.left, dpi),
            scaled(top, dpi),
            scaled(r.right - r.left, dpi),
            scaled(r.bottom - top, dpi),
        );
        let clip = CreateRectRgn(
            0,
            scaled((bounds.top - top).max(0), dpi),
            w,
            h.min(scaled(bounds.bottom - top, dpi)),
        );
        if SetWindowRgn(e, clip, 0) == 0 {
            DeleteObject(clip);
        }
        SetWindowTextW(e, wide(&post.text).as_ptr());
        SetWindowPos(e, HWND_TOP, left, py, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        SetFocus(e);
        let a = lp as i16 as i32 - left;
        let b = (lp >> 16) as i16 as i32 - py;
        SendMessageW(
            e,
            WM_LBUTTONDOWN,
            1,
            ((a & 0xffff) | ((b & 0xffff) << 16)) as isize,
        );
        true
    }
}
#[test]
fn post_scope_and_names() {
    let mut s = State {
        role: Role::Admin,
        me: Some("A".into()),
        ..Default::default()
    };
    let p = Post {
        id: 1,
        name: "B".into(),
        file: None,
        text: "x".into(),
    };
    assert!(allowed(&s, &p));
    s.dm = true;
    assert!(!allowed(&s, &p));
    s.role = Role::ReadOnly;
    s.dm = false;
    assert!(!s.writable() && !allowed(&s, &p));
    let b = download_button(rect(100, 24, 380, 58));
    assert!(b.left > 300 && b.right < 470 && b.top >= 25 && b.bottom <= 75);
    assert_eq!(suggestion("../rapor.txt"), "rapor.txt");
}
