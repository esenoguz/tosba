//! Download during a session, but replace the executable only at its boundaries.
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
    if BUSY.swap(true, Ordering::AcqRel) {
        return;
    }
    report("Kontrol ediliyor…");
    tokio::spawn(async move {
        let result = tokio::time::timeout(Duration::from_secs(120), stage(exe, &json)).await;
        report(match result {
            Ok(Ok(true)) => "Çıkışta güncellenecek",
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

pub fn startup() -> bool {
    let result = (|| -> Result<bool> {
        let exe = env::current_exe()?;
        let id = identity(&exe)?;
        ensure!(RUNNING.set((exe, id)).is_ok());
        apply(true)
    })();
    result.unwrap_or_else(|_| {
        report("Kurulum başarısız");
        false
    })
}

pub fn shutdown() {
    let _ = apply(false);
}

#[cfg(test)]
mod tests {
    use super::*;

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
