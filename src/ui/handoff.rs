use super::*;
use crate::control::Permit;

pub(super) const HOTKEY: i32 = 0x2a10;
pub(super) struct Bar {
    pub window: HWND,
    permit: Permit,
    name: String,
    shortcut: String,
    active: bool,
    created: std::time::Instant,
}
impl Ui {
    pub(super) unsafe fn stop_handoff(&self) {
        let old = self.handoff.borrow_mut().take();
        if let Some(bar) = old {
            bar.permit.stop();
            UnregisterHotKey(self.hwnd, HOTKEY);
            if IsWindow(bar.window) != 0 {
                DestroyWindow(bar.window);
            }
        }
    }
    pub(super) unsafe fn handoff_tick(&self) {
        let mut guard = self.handoff.borrow_mut();
        let Some(bar) = guard.as_mut() else { return };
        if bar.permit.stopped()
            || IsWindowVisible(bar.window) == 0
            || IsIconic(bar.window) != 0
            || (!bar.permit.active() && bar.created.elapsed().as_secs() >= 30)
        {
            drop(guard);
            self.stop_handoff();
            return;
        }
        if !bar.active && bar.permit.active() {
            bar.active = true;
            let label = format!(
                "Kontrol {} kullanıcısında   •   Durdur   {}",
                bar.name, bar.shortcut
            );
            SetWindowTextW(bar.window, wide(&label).as_ptr());
        }
    }
    pub(super) unsafe fn sharing_menu(&self) {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return;
        }
        let viewers: Vec<_> = self
            .state
            .borrow()
            .media()
            .iter()
            .filter_map(|m| m.watcher.map(|id| (id, m.name.clone())))
            .collect();
        AppendMenuW(menu, MF_STRING, 1, w!("Yayını bitir"));
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
        if self.handoff.borrow().is_some() {
            AppendMenuW(menu, MF_STRING, 2, w!("Kontrolü geri al"));
        } else if viewers.is_empty() {
            AppendMenuW(
                menu,
                MF_STRING | MF_GRAYED,
                0,
                w!("Kontrol için aynı ses kanalında bir ekranı paylaş"),
            );
            AppendMenuW(
                menu,
                MF_STRING | MF_GRAYED,
                0,
                w!("Arkadaşın güncel Tosba ile yayını izlemeli"),
            );
        } else {
            for (i, (_, name)) in viewers.iter().enumerate() {
                AppendMenuW(
                    menu,
                    MF_STRING,
                    10 + i,
                    wide(&format!("Kontrolü ver  ·  {name}")).as_ptr(),
                );
            }
        }
        let mut r = RECT::default();
        GetWindowRect(self.child(SCREEN), &mut r);
        let selection = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_BOTTOMALIGN | TPM_NONOTIFY,
            r.left,
            r.top,
            0,
            self.hwnd,
            null(),
        );
        DestroyMenu(menu);
        if selection == 1 || selection == 2 {
            self.stop_handoff();
            if selection == 1 {
                let _ = self.bridge.actions.send(Action::Share(false));
            }
            return;
        }
        let Some(((id, session), name)) = viewers.get((selection - 10) as usize) else {
            return;
        };
        let key = settings::get().revoke_key;
        let shortcut = format!("Ctrl + Shift + {}", preferences::key_name(key));
        let question = format!(
            "{name} fare ve klavyenle bilgisayarını yönetebilecek. Diğer uygulamalara ve dosyalarına erişebilir. Yalnızca güvendiğin kişiye izin ver.\n\nKontrolü geri almak için üstteki düğmeye tıkla veya {shortcut} tuşlarına bas.\n\n{name} için kontrol daveti gönderilsin mi?"
        );
        if MessageBoxW(
            self.hwnd,
            wide(&question).as_ptr(),
            w!("Bilgisayar kontrolünü paylaş"),
            MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2,
        ) != IDYES
        {
            return;
        }
        if !self
            .state
            .borrow()
            .media()
            .iter()
            .any(|m| m.watcher == Some((*id, *session)) && &m.name == name)
        {
            return;
        }
        if RegisterHotKey(
            self.hwnd,
            HOTKEY,
            MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT,
            key,
        ) == 0
        {
            self.status("Durdurma kısayolu kullanılamıyor. Kontrol verilmedi.");
            return;
        }
        let dpi = self.dpi.get();
        let width = scaled(548, dpi).min(GetSystemMetrics(SM_CXSCREEN));
        let label = wide(&format!(
            "{name} yanıtı bekleniyor   •   İptal et   {shortcut}"
        ));
        let window = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            w!("BUTTON"),
            label.as_ptr(),
            WS_POPUP | WS_VISIBLE,
            (GetSystemMetrics(SM_CXSCREEN) - width) / 2,
            0,
            width,
            scaled(38, dpi),
            null_mut(),
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        if window.is_null() {
            UnregisterHotKey(self.hwnd, HOTKEY);
            self.status("Durdurma düğmesi açılamadı.");
            return;
        }
        let permit = Permit::default();
        self.handoff.replace(Some(Bar {
            window,
            permit: permit.clone(),
            shortcut,
            active: false,
            name: name.clone(),
            created: std::time::Instant::now(),
        }));
        if self
            .bridge
            .actions
            .send(Action::OfferControl(*id, *session, permit))
            .is_err()
        {
            self.stop_handoff();
        }
    }
}
