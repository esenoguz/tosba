//! Per-user Windows preferences. Saved passwords are protected with DPAPI.
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    env, fs,
    io::{self, Write},
    os::windows::ffi::OsStrExt,
    path::PathBuf,
    ptr::{null, null_mut},
    sync::{Arc, LazyLock, Mutex, RwLock},
};
use windows_sys::{
    Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, LocalFree},
        Security::Cryptography::{
            CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
        },
        System::Registry::{HKEY_CURRENT_USER, REG_SZ, RegDeleteKeyValueW, RegSetKeyValueW},
    },
    core::w,
};

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub name: String,
    pub remember: bool,
    pub startup: bool,
    pub tray: bool,
    pub minimize_on_close: bool,
    pub personality: u8,
    #[serde(default)]
    pub rpg_resume: Option<(bool, bool)>,
    pub crew: bool,
    pub rpg: bool,
    pub sprite_monitor: String,
    pub sprite_scale: u16,
    pub crew_chat: bool,
    pub crew_names: bool,
    pub crew_fullscreen: bool,
    pub mute_key: u32,
    pub deafen_key: u32,
    pub leave_key: u32,
    pub preferences_key: u32,
    pub accept_key: u32,
    pub refresh_key: u32,
    pub revoke_key: u32,
    pub crew_key: u32,
    pub overlay: bool,
    pub overlay_games_only: bool,
    pub overlay_speakers: bool,
    pub overlay_names: bool,
    pub overlay_corner: u32,
    pub overlay_size: u32,
    pub overlay_opacity: u32,
    pub overlay_key: u32,
    pub input: String,
    pub output: String,
    pub input_volume: u32,
    pub output_volume: u32,
    pub noise: bool,
    pub echo: bool,
    pub auto_sensitivity: bool,
    pub sensitivity: u32,
    pub ptt: bool,
    pub ptt_key: u32,
    pub server_only: bool,
    pub resolution: u32,
    pub fps: u32,
    pub quality: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            name: String::new(),
            remember: false,
            startup: false,
            tray: true,
            minimize_on_close: true,
            personality: 5,
            rpg_resume: None,
            crew: true,
            rpg: true,
            sprite_monitor: String::new(),
            sprite_scale: 0,
            crew_chat: true,
            crew_names: true,
            crew_fullscreen: true,
            mute_key: 0x4d,
            deafen_key: 0x44,
            leave_key: 0x4c,
            preferences_key: 0xbc,
            accept_key: 0x75,
            refresh_key: 0x74,
            revoke_key: 0x7b,
            crew_key: 0x77, // F8
            overlay: false,
            overlay_games_only: true,
            overlay_speakers: false,
            overlay_names: true,
            overlay_corner: 0,
            overlay_size: 32,
            overlay_opacity: 90,
            overlay_key: 0x78, // VK_F9
            input: String::new(),
            output: String::new(),
            input_volume: 100,
            output_volume: 100,
            noise: true,
            echo: true,
            auto_sensitivity: true,
            sensitivity: 50,
            ptt: false,
            ptt_key: b'V' as u32,
            server_only: false,
            resolution: 720,
            fps: 30,
            quality: 68,
        }
    }
}

impl Settings {
    fn normalize(&mut self) {
        if ![0, 100, 125, 150, 175, 200, 250].contains(&self.sprite_scale) {
            self.sprite_scale = 0;
        }
        self.personality = self.personality.min(9);
        let d = Self::default();
        if !(0x70..=0x7b).contains(&self.accept_key) {
            self.accept_key = d.accept_key;
        }
        if !(0x70..=0x7b).contains(&self.refresh_key) {
            self.refresh_key = d.refresh_key;
        }
        for (k, default) in [
            (&mut self.mute_key, d.mute_key),
            (&mut self.deafen_key, d.deafen_key),
            (&mut self.leave_key, d.leave_key),
            (&mut self.preferences_key, d.preferences_key),
            (&mut self.accept_key, d.accept_key),
            (&mut self.revoke_key, d.revoke_key),
        ] {
            if !(1..=254).contains(k) {
                *k = default;
            }
        }

        self.input_volume = self.input_volume.min(200);
        self.output_volume = self.output_volume.min(200);
        self.sensitivity = self.sensitivity.min(100);
        if !(1..=254).contains(&self.ptt_key) {
            self.ptt_key = b'V' as u32;
        }
        if !(1..=254).contains(&self.crew_key) {
            self.crew_key = 0x77;
        }
        if !(1..=254).contains(&self.overlay_key) {
            self.overlay_key = 0x78;
        }
        if self.overlay_corner > 3 {
            self.overlay_corner = 0;
        }
        if !matches!(self.overlay_size, 24 | 32 | 40 | 48) {
            self.overlay_size = 32;
        }
        self.overlay_opacity = self.overlay_opacity.clamp(20, 100);
        if !matches!(self.resolution, 360 | 480 | 540 | 720 | 1080) {
            self.resolution = 720;
        }
        self.fps = self.fps.clamp(5, 30);
        self.quality = self.quality.clamp(35, 90);
    }
}

#[derive(Default, Serialize, Deserialize)]
struct Stored {
    settings: Settings,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    encrypted_password: Vec<u8>,
}

fn path() -> Result<PathBuf> {
    let local = env::var_os("LOCALAPPDATA").context("Yerel uygulama klasörü bulunamadı")?;
    Ok(PathBuf::from(local).join("Tosba").join("settings.json"))
}

fn read() -> Result<Stored> {
    match fs::read(path()?) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(Stored::default()),
        Err(err) => Err(err.into()),
    }
}

static CURRENT: LazyLock<RwLock<Arc<Settings>>> = LazyLock::new(|| {
    let mut settings = read().unwrap_or_default().settings;
    settings.normalize();
    RwLock::new(Arc::new(settings))
});

pub fn get() -> Arc<Settings> {
    CURRENT.read().unwrap().clone()
}

// The DPAPI scope is the current Windows account. No prompts on login.
fn dpapi(bytes: &[u8], protect: bool) -> Result<Vec<u8>> {
    ensure!(
        !bytes.is_empty() && bytes.len() <= 8192,
        "Geçersiz kod boyutu"
    );
    let input = CRYPT_INTEGER_BLOB {
        cbData: bytes.len() as u32,
        pbData: bytes.as_ptr().cast_mut(),
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    unsafe {
        let ok = if protect {
            CryptProtectData(
                &input,
                w!("Tosba"),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &input,
                null_mut(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error().into());
        }
        ensure!(!output.pbData.is_null(), "Parola işlenemedi");
        let data = std::slice::from_raw_parts_mut(output.pbData, output.cbData as usize);
        let result = data.to_vec();
        if !protect {
            data.fill(0);
        }
        LocalFree(output.pbData.cast());
        Ok(result)
    }
}

fn valid_password(password: &str) -> bool {
    (10..=128).contains(&password.chars().count()) && !password.trim().is_empty()
}

pub fn remembered_password() -> String {
    read()
        .ok()
        .filter(|s| s.settings.remember)
        .and_then(|s| dpapi(&s.encrypted_password, false).ok())
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .filter(|password| valid_password(password))
        .unwrap_or_default()
}

fn set_startup(enabled: bool) -> Result<()> {
    let run = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
    let value = w!("Tosba");
    let status = if enabled {
        let exe = env::current_exe()?;
        let mut command = vec![b'"' as u16];
        command.extend(exe.as_os_str().encode_wide());
        command.extend([b'"' as u16, 0]);
        ensure!(
            command.len() <= 260,
            "Başlangıç için uygulama yolu çok uzun"
        );
        unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                run,
                value,
                REG_SZ,
                command.as_ptr().cast(),
                (command.len() * 2) as u32,
            )
        }
    } else {
        unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, run, value) }
    };
    if status != ERROR_SUCCESS && (enabled || status != ERROR_FILE_NOT_FOUND) {
        return Err(io::Error::from_raw_os_error(status as i32).into());
    }
    Ok(())
}

fn protect_password(remember: bool, password: &str) -> Result<Vec<u8>> {
    if !remember {
        return Ok(Vec::new());
    }
    if password.is_empty() {
        let old = read()?;
        return Ok(if old.settings.remember {
            old.encrypted_password
        } else {
            Vec::new()
        });
    }
    ensure!(valid_password(password), "Parola 10–128 karakter olmalı");
    dpapi(password.as_bytes(), true).context("Windows parolayı koruyamadı")
}

pub fn save(mut settings: Settings, password: &str) -> Result<()> {
    // Don't hold the audio threads' read lock over disk or registry operations.
    static WRITER: Mutex<()> = Mutex::new(());
    let _guard = WRITER.lock().unwrap();
    settings.normalize();
    let previous = get();
    let encrypted_password = protect_password(settings.remember, password)?;
    let data = Stored {
        settings,
        encrypted_password,
    };
    let bytes = serde_json::to_vec(&data)?;
    let dest = path()?;
    fs::create_dir_all(dest.parent().unwrap())?;
    let tmp = dest.with_extension(format!("{:016x}.tmp", rand::random::<u64>()));
    let mut file = fs::File::create_new(&tmp)?;
    let startup_changed = data.settings.startup != previous.startup;
    let result = (|| -> Result<()> {
        file.write_all(&bytes)?;
        file.sync_all()?;
        drop(file);
        if startup_changed {
            set_startup(data.settings.startup)
                .context("Windows başlangıç ayarı değiştirilemedi")?;
        }
        if let Err(error) = fs::rename(&tmp, &dest) {
            if startup_changed {
                set_startup(previous.startup).context("Başlangıç ayarı geri alınamadı")?;
            }
            return Err(error.into());
        }
        Ok(())
    })();
    if let Err(error) = result {
        let _ = fs::remove_file(&tmp);
        return Err(error);
    }
    *CURRENT.write().unwrap() = Arc::new(data.settings);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_missing_and_out_of_range_preferences() {
        let mut s: Settings = serde_json::from_str(r#"{"fps":0,"input_volume":501}"#).unwrap();
        s.normalize();
        assert!(s.tray && s.minimize_on_close && !s.remember && !s.startup);
        s.minimize_on_close = false;
        let stored: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert!(!stored.minimize_on_close && stored.tray);
        assert_eq!(
            (s.resolution, s.fps, s.quality, s.input_volume),
            (720, 5, 68, 200)
        );
    }

    #[test]
    fn overlay_preferences_are_opt_in_and_bounded() {
        let mut s: Settings = serde_json::from_str(
            r#"{"overlay_opacity":0,"overlay_size":45,"overlay_key":0,"overlay_corner":5}"#,
        )
        .unwrap();
        s.normalize();
        assert!(!s.overlay && !s.overlay_speakers && s.overlay_names);
        assert!(s.overlay_games_only);
        s.overlay_games_only = false;
        assert!(
            !serde_json::from_slice::<Settings>(&serde_json::to_vec(&s).unwrap())
                .unwrap()
                .overlay_games_only
        );
        assert_eq!(
            (
                s.overlay_opacity,
                s.overlay_size,
                s.overlay_key,
                s.overlay_corner
            ),
            (20, 32, 0x78, 0)
        );
    }

    #[test]
    fn password_is_protected_and_can_be_forgotten() {
        let password = format!("  ç{:032x} Ş ", rand::random::<u128>());
        let blob = protect_password(true, &password).unwrap();
        assert!(
            !blob
                .windows(password.len())
                .any(|part| part == password.as_bytes())
        );
        assert_eq!(dpapi(&blob, false).unwrap(), password.as_bytes());
        assert!(protect_password(false, &password).unwrap().is_empty());
    }
}
