//! Validate the signed release before the UI or authentication can start.
use crate::update;
use anyhow::{Context, Result, ensure};
use std::{
    env, fs,
    io::{self, Read, Write},
    os::windows::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use windows_sys::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT,
    GetFileInformationByHandle, MOVEFILE_WRITE_THROUGH, MoveFileExW,
};

const CURRENT: &str = env!("CARGO_PKG_VERSION");
static STATUS: Mutex<&str> = Mutex::new("Kontrol bekleniyor");
static RESTART: AtomicBool = AtomicBool::new(false);
pub fn restarting() -> bool {
    RESTART.load(Ordering::Acquire)
}
pub fn finish() -> Result<()> {
    if restarting() {
        ensure!(apply(true)?, "İndirilen sürüm başlatılamadı");
    }
    Ok(())
}
static BUSY: AtomicBool = AtomicBool::new(false);
static RUNNING: OnceLock<(PathBuf, [u32; 3])> = OnceLock::new();

pub fn status() -> String {
    STATUS.lock().unwrap().to_string()
}

fn report(value: &'static str) {
    *STATUS.lock().unwrap() = value;
}

fn identity(path: &Path) -> Result<[u32; 3]> {
    let file = fs::File::open(path)?;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(io::Error::last_os_error().into());
    }
    Ok([
        info.dwVolumeSerialNumber,
        info.nFileIndexHigh,
        info.nFileIndexLow,
    ])
}

fn sibling(exe: &Path, suffix: &str) -> PathBuf {
    let mut name = std::ffi::OsString::from(".");
    name.push(exe.file_name().unwrap());
    name.push(".tosba-");
    name.push(suffix);
    exe.with_file_name(name)
}

// std::fs::rename replaces existing files. Fail on every collision instead.
fn move_new(from: &Path, to: &Path) -> io::Result<()> {
    let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
    let (a, b) = (wide(from), wide(to));
    if unsafe { MoveFileExW(a.as_ptr(), b.as_ptr(), MOVEFILE_WRITE_THROUGH) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

async fn stage(exe: &Path, json: &str) -> Result<bool> {
    let pending = sibling(exe, "pending");
    if pending.try_exists()? {
        return ready(&pending);
    }
    let nonce = rand::random::<u128>();
    let part = sibling(exe, &format!("{nonce:x}.part"));
    if !update::download(json, CURRENT, &part).await? {
        return Ok(false);
    }
    // We own the downloaded path only after download returns true. Publish the
    // complete pair with one rename, so startup never reads a partial manifest.
    let staging = sibling(exe, &format!("{nonce:x}.tmp"));
    if let Err(e) = fs::create_dir(&staging) {
        let _ = fs::remove_file(&part);
        return Err(e.into());
    }
    let manifest = staging.join("release.json");
    let candidate = staging.join("next.exe");
    let mut own_manifest = false;
    let mut moved = false;
    let result = (|| -> Result<bool> {
        let mut file = fs::File::create_new(&manifest)?;
        own_manifest = true;
        file.write_all(json.as_bytes())?;
        file.sync_all()?;
        drop(file);
        move_new(&part, &candidate)?;
        moved = true;
        move_new(&staging, &pending)?;
        Ok(true)
    })();
    if result.is_err() {
        let _ = fs::remove_file(if moved { &candidate } else { &part });
        if own_manifest {
            let _ = fs::remove_file(manifest);
        }
        let _ = fs::remove_dir(staging);
    }
    result
}

pub fn offer(json: String) {
    let Some((exe, _)) = RUNNING.get() else {
        return;
    };
    if restarting() || BUSY.swap(true, Ordering::AcqRel) {
        return;
    }
    report("Kontrol ediliyor…");
    match update::required(&json, CURRENT) {
        Ok(true) => {}
        result => {
            BUSY.store(false, Ordering::Release);
            report(if result.is_ok() {
                "Güncel"
            } else {
                "Kontrol başarısız"
            });
            return;
        }
    }
    tokio::spawn(async move {
        let result = tokio::time::timeout(Duration::from_secs(120), stage(exe, &json)).await;
        report(match result {
            Ok(Ok(true)) => {
                RESTART.store(true, Ordering::Release);
                "Güncellendi, yeniden başlatılıyor…"
            }
            Ok(Ok(false)) => "Güncel",
            _ => "Güncelleme başarısız",
        });
        BUSY.store(false, Ordering::Release);
    });
}

fn read_pending(dir: &Path) -> Result<(fs::File, String)> {
    for (path, folder) in [
        (dir.to_owned(), true),
        (dir.join("next.exe"), false),
        (dir.join("release.json"), false),
    ] {
        let meta = fs::symlink_metadata(path)?;
        ensure!(
            meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0
                && if folder {
                    meta.is_dir()
                } else {
                    meta.is_file()
                }
        );
    }
    // A second SES process must not attempt another swap simultaneously.
    let mut file = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(dir.join("release.json"))?;
    ensure!(file.metadata()?.len() <= 4096);
    let mut json = String::new();
    file.read_to_string(&mut json)?;
    Ok((file, json))
}

fn ready(dir: &Path) -> Result<bool> {
    let (_lock, json) = read_pending(dir)?;
    update::verify(&json, CURRENT, &dir.join("next.exe"))
}

fn swap(
    exe: &Path,
    candidate: &Path,
    backup: &Path,
    finish: impl FnOnce() -> Result<()>,
) -> Result<()> {
    move_new(exe, backup)?;
    if let Err(error) = move_new(candidate, exe) {
        move_new(backup, exe).context("Önceki sürüm yedekte kaldı")?;
        return Err(error.into());
    }
    if let Err(error) = finish() {
        move_new(exe, candidate)?;
        move_new(backup, exe).context("Önceki sürüm yedekte kaldı")?;
        return Err(error);
    }
    Ok(())
}

fn apply(relaunch: bool) -> Result<bool> {
    let (exe, id) = RUNNING.get().context("Tosba yolu bulunamadı")?;
    let pending = sibling(exe, "pending");
    let candidate = pending.join("next.exe");
    if !candidate.try_exists()? {
        return Ok(false);
    }
    let (lock, json) = read_pending(&pending)?;
    if !update::verify(&json, CURRENT, &candidate)? {
        // A manual install already reached this version. Only clean up a
        // verified SES image, never an arbitrary file sharing the same name.
        ensure!(update::verify(&json, "0.0.0", &candidate)?);
        fs::remove_file(&candidate)?;
        drop(lock);
        fs::remove_file(pending.join("release.json"))?;
        let _ = fs::remove_dir(pending);
        return Ok(false);
    }
    // Another installer or another running instance may have replaced us.
    ensure!(identity(exe)? == *id, "Tosba dosyası değişti");
    let backup = sibling(exe, &format!("{CURRENT}.bak"));
    swap(exe, &candidate, &backup, || {
        ensure!(update::verify(&json, CURRENT, exe)?);
        if relaunch {
            Command::new(exe).args(env::args_os().skip(1)).spawn()?;
        }
        Ok(())
    })?;
    drop(lock);
    let _ = fs::remove_file(pending.join("release.json"));
    let _ = fs::remove_dir(pending);
    Ok(relaunch)
}

fn launch_check() -> Result<bool> {
    if RUNNING.get().is_none() {
        let exe = env::current_exe()?;
        let id = identity(&exe)?;
        ensure!(RUNNING.set((exe, id)).is_ok());
    }
    let (exe, _) = RUNNING.get().unwrap();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let json = runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(12), crate::client::check_update()).await?
    })?;
    let required = update::required(&json, CURRENT)?;
    if !required {
        report("Güncel");
        return Ok(false);
    }
    // A previously staged, verified release can be installed immediately.
    // Its new process runs this gate again before showing any login UI.
    if apply(true)? {
        return Ok(true);
    }
    let staged = runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(180), stage(exe, &json)).await?
    })?;
    ensure!(staged && apply(true)?, "Yeni sürüm yüklenemedi");
    Ok(true)
}
pub fn startup() -> bool {
    use windows_sys::{Win32::UI::WindowsAndMessaging::*, core::w};
    loop {
        match launch_check() {
            Ok(exit) => return exit,
            Err(e) => {
                let text:Vec<u16>=format!("Tosba güncellenemedi. Giriş için güncel sürüm gerekiyor.\n\n{e}\n\nYeniden denemek için Tekrar Dene'ye bas.").encode_utf16().chain(Some(0)).collect();
                let button = unsafe {
                    MessageBoxW(
                        std::ptr::null_mut(),
                        text.as_ptr(),
                        w!("Tosba · Güncelleme"),
                        MB_ICONWARNING | MB_RETRYCANCEL | MB_SETFOREGROUND,
                    )
                };
                if button != IDRETRY {
                    return true;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "Checks the signed release without signing into an account"]
    fn prelogin_update_live() -> Result<()> {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        let json = rt.block_on(crate::client::check_update())?;
        let release: serde_json::Value = serde_json::from_str(&json)?;
        let ver = release["version"].as_str().unwrap();
        assert!(!update::required(&json, ver)?);
        assert!(update::required(&json, "0.0.0")?);
        let dir = env::temp_dir().join(format!("tosba-start-{:x}", rand::random::<u128>()));
        fs::create_dir(&dir)?;
        let exe = dir.join("Tosba.exe");
        let candidate = dir.join("next.exe");
        let backup = dir.join("backup");
        fs::write(&exe, b"previous")?;
        assert!(rt.block_on(update::download(&json, "0.0.0", &candidate))?);
        swap(&exe, &candidate, &backup, || {
            ensure!(update::verify(&json, "0.0.0", &exe)?);
            Ok(())
        })?;
        assert_eq!(fs::read(&backup)?, b"previous");
        fs::remove_file(exe)?;
        fs::remove_file(backup)?;
        fs::remove_dir(dir)?;
        println!("Signed prelogin release {ver} verified and installed in a temporary directory.");
        Ok(())
    }
    #[test]
    fn updater_preserves_backup_and_rolls_back_failed_launch() -> Result<()> {
        let dir = env::temp_dir().join(format!("ses-swap-{:x}", rand::random::<u128>()));
        fs::create_dir(&dir)?;
        let exe = dir.join("Tosba.exe");
        let next = dir.join("next.exe");
        let backup = sibling(&exe, "test.bak");
        fs::write(&exe, b"old")?;
        fs::write(&next, b"new")?;
        fs::write(&backup, b"unrelated")?;
        assert!(swap(&exe, &next, &backup, || Ok(())).is_err());
        assert_eq!(fs::read(&backup)?, b"unrelated");
        fs::remove_file(&backup)?;
        assert!(swap(&exe, &next, &backup, || anyhow::bail!("launch error")).is_err());
        assert_eq!(fs::read(&exe)?, b"old");
        assert_eq!(fs::read(&next)?, b"new");
        swap(&exe, &next, &backup, || Ok(()))?;
        assert_eq!(fs::read(&exe)?, b"new");
        assert_eq!(fs::read(&backup)?, b"old");
        fs::remove_file(&exe)?;
        fs::remove_file(&backup)?;
        fs::remove_dir(&dir)?;
        Ok(())
    }
}
