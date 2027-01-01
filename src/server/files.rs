use super::*;
use base64::{Engine as _, engine::general_purpose::STANDARD};

const TOTAL: u64 = 512 * 1024 * 1024;
const PER_ACCOUNT: u64 = 100 * 1024 * 1024;

fn valid_name(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_uppercase();
    !name.is_empty()
        && name.trim() == name
        && !name.ends_with('.')
        && name.encode_utf16().count() <= 180
        && !name
            .chars()
            .any(|c| c.is_control() || r#"<>:"/\|?*"#.contains(c))
        && !matches!(
            stem.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        )
        && !((stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.chars().count() == 4
            && stem.ends_with(|c: char| c.is_ascii_digit() || "¹²³".contains(c)))
}

impl Room {
    pub(super) fn file(&mut self, id: u8, req: Request) -> Result<()> {
        let l = &self.members[&id];
        let result = match req {
            Request::Upload {
                peer,
                name,
                size,
                space,
                channel,
            } => {
                if peer.is_none() && !l.at_channel(space, channel) {
                    return l.send(Reply::FileError(
                        "Kanal değişti, dosya gönderilmedi.".into(),
                    ));
                }
                self.start_upload(l, peer.as_deref(), &name, size)
            }
            Request::Part {
                id: message,
                offset,
                data,
            } => {
                let result = self.accept_part(l, message, offset, &data);
                if result.is_err() {
                    self.cancel(l, message)?;
                }
                result
            }
            Request::Cancel(message) => self.cancel(l, message),
            Request::Download {
                id: message,
                offset,
            } => self.download(l, message, offset),
            _ => return Ok(()),
        };
        if let Err(error) = result {
            let message = if error.is::<rusqlite::Error>() {
                "Dosya işlemi tamamlanamadı.".to_owned()
            } else {
                error.to_string()
            };
            l.send(Reply::FileError(message))?;
        }
        Ok(())
    }

    fn start_upload(&self, l: &Link, peer: Option<&str>, name: &str, size: u64) -> Result<()> {
        ensure!(
            (1..=FILE_LIMIT).contains(&size),
            "Dosya boyutu 1 bayt ile 20 MiB arasında olmalı."
        );
        ensure!(valid_name(name), "Geçersiz dosya adı.");
        let target = if let Some(peer) = peer {
            let user = self
                .account(peer)?
                .ok_or_else(|| anyhow::anyhow!("Kullanıcı bulunamadı."))?;
            ensure!(l.user.name != user, "Kendine dosya gönderemezsin.");
            Some(user)
        } else {
            ensure!(l.role != Role::ReadOnly, "Bu sunucuya dosya gönderemezsin.");
            None
        };
        // Bound the number of tiny files too; their SQLite records can be
        // much larger than the sum of their payload sizes.
        let (total, mine, busy, count, owned) = self.db.query_row(
            "SELECT coalesce(sum(file_size),0),coalesce(sum(file_size) FILTER(WHERE sender=?1),0),
              count(*) FILTER(WHERE sender=?1 AND received<file_size), count(*),
              count(*) FILTER(WHERE sender=?1) FROM messages WHERE file_size>0",
            [l.user.name.to_lowercase()],
            |r| {
                Ok((
                    r.get::<_, u64>(0)?,
                    r.get::<_, u64>(1)?,
                    r.get::<_, u64>(2)?,
                    r.get::<_, u64>(3)?,
                    r.get::<_, u64>(4)?,
                ))
            },
        )?;
        ensure!(busy == 0, "Başka bir yükleme devam ediyor.");
        ensure!(
            total + size <= TOTAL && mine + size <= PER_ACCOUNT && count < 32768 && owned < 4096,
            "Dosya depolama sınırına ulaşıldı."
        );
        let message = self.new_message(l, target.as_deref(), "", Some(name), size)?;
        l.send(Reply::Ready {
            id: message,
            offset: 0,
        })
    }

    fn cancel(&self, l: &Link, message: i64) -> Result<()> {
        self.db.execute(
            "DELETE FROM messages WHERE sender=?1 AND id=?2 AND received<file_size",
            (l.user.name.to_lowercase(), message),
        )?;
        Ok(())
    }

    pub(super) fn cancel_channel_upload(&self, id: u8) -> Result<()> {
        let l = &self.members[&id];
        if self.db.execute(
            "DELETE FROM messages WHERE sender=?1 AND recipient IS NULL AND received<file_size",
            [l.user.name.to_lowercase()],
        )? > 0
        {
            let _ = l.send(Reply::FileError(
                "Kanal değişti veya yükleme izni kaldırıldı.".into(),
            ));
        }
        Ok(())
    }

    fn accept_part(&self, l: &Link, message: i64, offset: u64, encoded: &str) -> Result<()> {
        ensure!(
            offset < FILE_LIMIT
                && offset % (FILE_CHUNK as u64) == 0
                && encoded.len() <= FILE_CHUNK.div_ceil(3) * 4,
            "Geçersiz dosya parçası."
        );
        let (name,size,target)=self.db.query_row(
            "SELECT m.file_name,m.file_size,a.name FROM messages m LEFT JOIN accounts a ON a.name_key=m.recipient
             WHERE m.id=?1 AND m.sender=?2 AND m.received=?3 AND m.received<m.file_size AND
             (m.recipient IS NOT NULL OR (m.space_id=?4 AND m.channel_id IS nullif(?5,0) AND ?6))",
            (message,l.user.name.to_lowercase(),offset,l.space,l.text_channel,l.role!=Role::ReadOnly),
            |r|Ok((r.get::<_,String>(0)?,r.get::<_,u64>(1)?,r.get::<_,Option<String>>(2)?))
        ).optional()?.ok_or_else(||anyhow::anyhow!("Yükleme artık geçerli değil."))?;
        let bytes = STANDARD
            .decode(encoded)
            .map_err(|_| anyhow::anyhow!("Geçersiz dosya kodlaması."))?;
        let count = bytes.len() as u64;
        ensure!(
            count == (size - offset).min(FILE_CHUNK as u64),
            "Dosya parçasının boyutu hatalı."
        );
        // All DB access is serialized by the room lock. No network operation
        // is awaited while the transaction is open.
        let tx = self.db.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO message_parts(message_id,offset,data) VALUES (?1,?2,?3)",
            (message, offset, bytes),
        )?;
        let next = offset + count;
        tx.execute(
            "UPDATE messages SET received=?1,changed_at=unixepoch() WHERE id=?2",
            (next, message),
        )?;
        tx.commit()?;
        l.send(Reply::Ready {
            id: message,
            offset: next,
        })?;
        if next == size {
            self.deliver(
                l,
                target,
                Post {
                    id: message,
                    name: l.user.name.clone(),
                    text: String::new(),
                    file: Some(Attachment { name, size }),
                },
            )?;
        }
        Ok(())
    }

    fn download(&self, l: &Link, message: i64, offset: u64) -> Result<()> {
        ensure!(
            offset < FILE_LIMIT && offset % (FILE_CHUNK as u64) == 0,
            "Geçersiz dosya konumu."
        );
        ensure!(
            l.control.capacity() > l.control.max_capacity().saturating_sub(16),
            "Aktarım kuyruğu dolu."
        );
        let data = self
            .db
            .query_row(
                "SELECT p.data FROM message_parts p JOIN messages m ON p.message_id=m.id
             WHERE m.id=?1 AND p.offset=?2 AND m.received=m.file_size AND (
                (m.recipient IS NOT NULL AND (m.sender=?3 OR m.recipient=?3)) OR
                (m.space_id=?4 AND m.channel_id IS nullif(?5,0)))",
                (
                    message,
                    offset,
                    l.user.name.to_lowercase(),
                    l.space,
                    l.text_channel,
                ),
                |r| r.get::<_, Vec<u8>>(0),
            )
            .optional()?
            .ok_or_else(|| anyhow::anyhow!("Dosyaya erişilemiyor."))?;
        l.send(Reply::Data {
            id: message,
            offset,
            data: STANDARD.encode(data),
        })
    }
}
