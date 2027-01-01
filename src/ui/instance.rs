use super::*;
use windows_sys::Win32::System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject};
use windows_sys::core::PCWSTR;

pub(super) const CLASS: PCWSTR = w!("Tosba.MainWindow");
pub(super) const ACTIVATE: u32 = WM_APP + 33;

pub(crate) struct Instance(HANDLE);

impl Drop for Instance {
    fn drop(&mut self) {
        unsafe {
            ReleaseMutex(self.0);
            CloseHandle(self.0);
        }
    }
}

pub(crate) fn acquire() -> Result<Option<Instance>> {
    unsafe { claim(w!("Local\\Tosba.MainWindow"), CLASS) }
}

unsafe fn claim(name: PCWSTR, class: PCWSTR) -> Result<Option<Instance>> {
    let handle = CreateMutexW(null(), 0, name);
    if handle.is_null() {
        return Err(std::io::Error::last_os_error().into());
    }
    // A simultaneous launch may precede window creation. An updater may also
    // hand ownership to the new executable without ever showing a window.
    for _ in 0..200 {
        match WaitForSingleObject(handle, 50) {
            WAIT_OBJECT_0 | WAIT_ABANDONED => return Ok(Some(Instance(handle))),
            WAIT_TIMEOUT => {}
            _ => {
                let err = std::io::Error::last_os_error();
                CloseHandle(handle);
                return Err(err.into());
            }
        }
        let hwnd = FindWindowW(class, null());
        let mut pid = 0;
        if !hwnd.is_null() && GetWindowThreadProcessId(hwnd, &mut pid) != 0 {
            AllowSetForegroundWindow(pid);
            if PostMessageW(hwnd, ACTIVATE, 0, 0) != 0 {
                CloseHandle(handle);
                return Ok(None);
            }
        }
    }
    CloseHandle(handle);
    anyhow::bail!("Tosba zaten çalışıyor ancak pencere yanıt vermiyor")
}

#[test]
fn duplicate_notifies_hidden_window_and_exit_releases_lock() {
    const TEST_CLASS: PCWSTR = w!("Tosba.InstanceTest");
    const NAME: PCWSTR = w!("Local\\Tosba.InstanceTest");
    unsafe {
        let owner = claim(NAME, TEST_CLASS).unwrap().unwrap();
        let class = WNDCLASSW {
            lpfnWndProc: Some(DefWindowProcW),
            hInstance: GetModuleHandleW(null()),
            lpszClassName: TEST_CLASS,
            ..Default::default()
        };
        assert_ne!(RegisterClassW(&class), 0);
        let hwnd = CreateWindowExW(
            0,
            TEST_CLASS,
            null(),
            WS_POPUP,
            0,
            0,
            1,
            1,
            null_mut(),
            null_mut(),
            class.hInstance,
            null(),
        );
        assert!(!hwnd.is_null());
        assert!(
            std::thread::spawn(|| claim(NAME, TEST_CLASS).unwrap().is_none())
                .join()
                .unwrap()
        );
        let mut msg = MSG::default();
        assert_ne!(
            PeekMessageW(&mut msg, hwnd, ACTIVATE, ACTIVATE, PM_REMOVE),
            0
        );
        DestroyWindow(hwnd);
        UnregisterClassW(TEST_CLASS, class.hInstance);
        drop(owner);
        assert!(
            std::thread::spawn(|| claim(NAME, TEST_CLASS).unwrap().is_some())
                .join()
                .unwrap()
        );
    }
}
