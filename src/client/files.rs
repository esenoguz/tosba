//! One bounded chunk in flight per client. Save only to an explicit local path;
//! the attachment name received from a sender is never used as a filesystem path.
use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    os::windows::{ffi::OsStrExt, fs::OpenOptionsExt},
    path::{Component, Path, PathBuf, Prefix},
};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_FLAG_OPEN_REPARSE_POINT, FILE_FLAG_SEQUENTIAL_SCAN, FILE_SHARE_READ, MoveFileW,
};

const INTERVAL: Duration = Duration::from_millis(40);
const TIMEOUT: Duration = Duration::from_secs(30);

fn local_name(path: &Path) -> Result<&str> {
    let mut parts = path.components();
    ensure!(
        matches!(parts.next(), Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::Disk(_)))
            && matches!(parts.next(), Some(Component::RootDir)),
        "Yerel bir dosya yolu seç."
    );
    for part in parts {
        let Component::Normal(piece) = part else {
            return Err(anyhow!("Geçersiz dosya yolu."));
        };
        let piece = piece
            .to_str()
            .ok_or_else(|| anyhow!("Geçersiz dosya adı."))?;
        let stem = piece
            .split('.')
            .next()
            .unwrap_or_default()
            .trim_end()
            .to_ascii_uppercase();
        let port = stem
            .strip_prefix("COM")
            .or_else(|| stem.strip_prefix("LPT"));
        ensure!(
            !piece.ends_with([' ', '.'])
                && !piece
                    .chars()
                    .any(|c| c.is_control() || "<>:\"|?*".contains(c))
                && !matches!(
                    stem.as_str(),
                    "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
                )
                && !port.is_some_and(|n| n.chars().count() == 1 && "0123456789¹²³".contains(n)),
            "Geçersiz dosya yolu."
        );
    }
    path.file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| anyhow!("Bir dosya adı seç."))
}

struct Save {
    handle: Option<File>,
    temporary: PathBuf,
    destination: PathBuf,
    committed: bool,
}

impl Save {
    fn new(destination: PathBuf) -> Result<Self> {
        local_name(&destination)?;
        ensure!(
            !destination.try_exists()?,
            "Dosya zaten var. Başka bir ad seç."
        );
        let temporary =
            destination.with_file_name(format!(".tosba-{:032x}.part", rand::random::<u128>()));
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .share_mode(0)
            .open(&temporary)?;
        Ok(Self {
            handle: Some(file),
            temporary,
            destination,
            committed: false,
        })
    }

    fn finish(&mut self) -> Result<()> {
        let file = self
            .handle
            .take()
            .ok_or_else(|| anyhow!("İndirme zaten tamamlandı."))?;
        file.sync_all()?;
        drop(file);
        // Propagate Mark of the Web through the same-volume rename. On
        // filesystems lacking named streams only passive data formats can
        // be saved unmarked, never executable or active-content files.
        let mut zone = self.temporary.as_os_str().to_os_string();
        zone.push(":Zone.Identifier");
        let extension = self
            .destination
            .extension()
            .and_then(|x| x.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        if fs::write(zone, b"[ZoneTransfer]\r\nZoneId=3\r\n").is_err() {
            ensure!(
                matches!(
                    extension.as_str(),
                    "txt"
                        | "png"
                        | "jpg"
                        | "jpeg"
                        | "webp"
                        | "gif"
                        | "bmp"
                        | "mp3"
                        | "ogg"
                        | "wav"
                        | "flac"
                        | "mp4"
                        | "mkv"
                        | "webm"
                ),
                "İnternet güvenlik işareti eklenemedi. NTFS biçimli bir konum seç."
            );
        }
        // MoveFileW on the same volume cannot replace a destination created
        // between the Save dialog and the final chunk.
        let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
        let from = wide(&self.temporary);
        let to = wide(&self.destination);
        if unsafe { MoveFileW(from.as_ptr(), to.as_ptr()) } == 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        self.committed = true;
        Ok(())
    }
}

impl Drop for Save {
    fn drop(&mut self) {
        if !self.committed {
            drop(self.handle.take());
            let _ = fs::remove_file(&self.temporary);
        }
    }
}

enum Direction {
    Send(Box<dyn Read + Send>),
    Receive(Save),
}

pub(super) struct Transfer {
    direction: Direction,
    id: Option<i64>,
    size: u64,
    offset: u64,
    waiting: bool,
    sent: Instant,
    reported: u64,
}

impl Transfer {
    pub(super) fn image(
        bytes: Vec<u8>,
        peer: Option<String>,
        space: i64,
        channel: i64,
    ) -> Result<(Self, Request)> {
        let size = bytes.len() as u64;
        ensure!((1..=FILE_LIMIT).contains(&size));
        let name = format!("Tosba-{:08x}.png", rand::random::<u32>());
        Ok((
            Self::new(
                Direction::Send(Box::new(std::io::Cursor::new(bytes))),
                None,
                size,
            ),
            Request::Upload {
                peer,
                name,
                size,
                space,
                channel,
            },
        ))
    }
    pub(super) fn upload(
        path: PathBuf,
        peer: Option<String>,
        space: i64,
        channel: i64,
    ) -> Result<(Self, Request)> {
        let name = local_name(&path)?.to_owned();
        let file = OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_SEQUENTIAL_SCAN)
            .open(&path)?;
        let meta = file.metadata()?;
        let size = meta.len();
        ensure!(
            meta.is_file() && (1..=FILE_LIMIT).contains(&size),
            "Boş olmayan, en fazla 20 MiB bir dosya seç."
        );
        Ok((
            Self::new(Direction::Send(Box::new(file)), None, size),
            Request::Upload {
                peer,
                name,
                size,
                space,
                channel,
            },
        ))
    }
    pub(super) fn download(path: PathBuf, id: i64, size: u64) -> Result<(Self, Request)> {
        ensure!(
            id > 0 && (1..=FILE_LIMIT).contains(&size),
            "Geçersiz dosya bilgisi."
        );
        Ok((
            Self::new(Direction::Receive(Save::new(path)?), Some(id), size),
            Request::Download { id, offset: 0 },
        ))
    }
    fn new(direction: Direction, id: Option<i64>, size: u64) -> Self {
        Self {
            direction,
            id,
            size,
            offset: 0,
            waiting: true,
            sent: Instant::now(),
            reported: 0,
        }
    }
    pub(super) fn cancel(&self) -> Option<Request> {
        if matches!(self.direction, Direction::Send(_)) {
            self.id.map(Request::Cancel)
        } else {
            None
        }
    }

    pub(super) fn next(&mut self) -> Result<Option<Request>> {
        let elapsed = self.sent.elapsed();
        if self.waiting {
            ensure!(elapsed < TIMEOUT, "Dosya aktarımı zaman aşımına uğradı.");
            return Ok(None);
        }
        if elapsed < INTERVAL {
            return Ok(None);
        }
        let id = self.id.ok_or_else(|| anyhow!("Aktarım kimliği eksik."))?;
        let offset = self.offset;
        let req = match &mut self.direction {
            Direction::Send(file) => {
                let mut bytes = vec![0; ((self.size - offset) as usize).min(FILE_CHUNK)];
                file.read_exact(&mut bytes)?;
                self.offset += bytes.len() as u64;
                Request::Part {
                    id,
                    offset,
                    data: STANDARD.encode(bytes),
                }
            }
            Direction::Receive(_) => Request::Download { id, offset },
        };
        self.sent = Instant::now();
        self.waiting = true;
        Ok(Some(req))
    }

    pub(super) fn accept(&mut self, id: i64, offset: u64, data: Option<String>) -> Result<bool> {
        ensure!(
            self.waiting
                && id > 0
                && self.id.is_none_or(|expected| id == expected)
                && offset == self.offset,
            "Dosya aktarım sırası hatalı."
        );
        match (&mut self.direction, data) {
            (Direction::Send(_), None) => self.id = Some(id),
            (Direction::Receive(save), Some(encoded)) => {
                let n = ((self.size - offset) as usize).min(FILE_CHUNK);
                ensure!(
                    encoded.len() == n.div_ceil(3) * 4,
                    "Dosya bloğu boyutu hatalı."
                );
                let bytes = STANDARD.decode(encoded)?;
                ensure!(bytes.len() == n, "Dosya bloğu eksik.");
                save.handle
                    .as_mut()
                    .ok_or_else(|| anyhow!("Dosya kapalı."))?
                    .write_all(&bytes)?;
                self.offset += n as u64;
                if self.offset == self.size {
                    save.finish()?;
                }
            }
            _ => return Err(anyhow!("Beklenmeyen dosya yanıtı.")),
        }
        self.waiting = false;
        Ok(self.offset == self.size)
    }
    pub(super) fn progress(&mut self) -> Option<String> {
        let progress = 100 * self.offset / self.size;
        if progress == 100 {
            return Some(
                if matches!(self.direction, Direction::Send(_)) {
                    "Dosya gönderildi."
                } else {
                    "Dosya kaydedildi."
                }
                .into(),
            );
        }
        if progress < self.reported + 5 {
            return None;
        }
        self.reported = progress;
        Some(format!("Dosya aktarılıyor · %{progress}"))
    }
}
