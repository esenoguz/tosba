//! Verify the release independently of the HTTPS transport.
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use ring::{digest, signature};
use semver::Version;
use serde::Deserialize;
use std::{
    fs::{File, OpenOptions},
    io::{Read, Write},
    os::windows::fs::OpenOptionsExt,
    path::Path,
    time::Duration,
};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT;

const KEY: &[u8] = include_bytes!("update-key.der");
const SPKI: &[u8] = b"\x30\x2a\x30\x05\x06\x03\x2b\x65\x70\x03\x21\x00";
const MAX_SIZE: u64 = 40 * 1024 * 1024;
const MAX_HEADERS: usize = 16 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Release {
    version: String,
    size: u64,
    sha256: String,
    signature: String,
    file: String,
}

fn hex(s: &str, len: usize) -> bool {
    s.len() == len
        && s.bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

fn version(text: &str) -> Result<Version> {
    let value = Version::parse(text)?;
    ensure!(
        value.pre.is_empty() && value.build.is_empty(),
        "Geçersiz sürüm"
    );
    Ok(value)
}

fn manifest(json: &str, current: &str, key: &[u8]) -> Result<Option<Release>> {
    ensure!(json.len() <= 4096, "Güncelleme bilgisi çok büyük");
    let release: Release = serde_json::from_str(json)?;
    ensure!(
        (1..=MAX_SIZE).contains(&release.size)
            && hex(&release.sha256, 64)
            && release
                .file
                .strip_suffix(".exe")
                .is_some_and(|id| hex(id, 48)),
        "Geçersiz güncelleme bilgisi"
    );
    let public = key
        .strip_prefix(SPKI)
        .filter(|k| k.len() == 32)
        .context("Güncelleme anahtarı geçersiz")?;
    let signed = format!(
        "SES-UPDATE-v1\n{}\n{}\n{}\n",
        release.version, release.size, release.sha256
    );
    signature::UnparsedPublicKey::new(&signature::ED25519, public)
        .verify(signed.as_bytes(), &STANDARD.decode(&release.signature)?)
        .map_err(|_| anyhow::anyhow!("Güncelleme imzası doğrulanamadı"))?;
    Ok((version(&release.version)? > version(current)?).then_some(release))
}

pub(crate) fn required(json: &str, current: &str) -> Result<bool> {
    Ok(manifest(json, current, KEY)?.is_some())
}
fn check_digest(hash: digest::Digest, release: &Release) -> Result<()> {
    let actual: String = hash.as_ref().iter().map(|b| format!("{b:02x}")).collect();
    ensure!(actual == release.sha256, "Güncelleme dosyası doğrulanamadı");
    Ok(())
}

pub fn verify(json: &str, current: &str, path: &Path) -> Result<bool> {
    let Some(release) = manifest(json, current, KEY)? else {
        return Ok(false);
    };
    verify_file(path, &release)?;
    Ok(true)
}

fn verify_file(path: &Path, release: &Release) -> Result<()> {
    let mut file = OpenOptions::new()
        .read(true)
        .share_mode(0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let meta = file.metadata()?;
    ensure!(
        meta.is_file() && meta.len() == release.size,
        "Güncelleme boyutu hatalı"
    );
    let mut hash = digest::Context::new(&digest::SHA256);
    let mut buffer = vec![0; 64 * 1024];
    let mut total = 0;
    loop {
        let n = file.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        total += n as u64;
        ensure!(total <= release.size);
        hash.update(&buffer[..n]);
    }
    ensure!(total == release.size);
    check_digest(hash.finish(), release)
}

// Only arm cleanup after create_new succeeds. Dropping a timed-out or cancelled
// future also closes the file before unlinking it on Windows.
struct Partial<'a> {
    file: Option<File>,
    path: &'a Path,
}

impl Drop for Partial<'_> {
    fn drop(&mut self) {
        if let Some(file) = self.file.take() {
            drop(file);
            let _ = std::fs::remove_file(self.path);
        }
    }
}

fn headers(bytes: &[u8], size: u64) -> Result<()> {
    let mut lines = std::str::from_utf8(bytes)?.split("\r\n");
    let mut status = lines.next().unwrap_or_default().split_ascii_whitespace();
    ensure!(
        matches!(status.next(), Some("HTTP/1.0" | "HTTP/1.1")) && status.next() == Some("200"),
        "Güncelleme indirilemedi"
    );
    let mut length = None;
    for line in lines {
        let (name, value) = line.split_once(':').context("Geçersiz HTTP yanıtı")?;
        ensure!(!name.is_empty() && !name.bytes().any(|b| b.is_ascii_whitespace()));
        if name.eq_ignore_ascii_case("Content-Length") {
            ensure!(length.is_none() && value.trim().bytes().all(|b| b.is_ascii_digit()));
            length = Some(value.trim().parse::<u64>()?);
        }
        ensure!(!name.eq_ignore_ascii_case("Transfer-Encoding"));
        ensure!(
            !name.eq_ignore_ascii_case("Content-Encoding")
                || value.trim().eq_ignore_ascii_case("identity")
        );
    }
    ensure!(length == Some(size), "Güncelleme boyutu uyuşmuyor");
    Ok(())
}

async fn receive(mut stream: impl AsyncRead + Unpin, release: &Release, path: &Path) -> Result<()> {
    let mut buf = vec![0u8; 64 * 1024];
    let mut used = 0;
    let body = loop {
        let count = stream.read(&mut buf[used..MAX_HEADERS]).await?;
        ensure!(count > 0, "Eksik veya çok uzun HTTP yanıtı");
        let start = used.saturating_sub(3);
        used += count;
        if let Some(offset) = buf[start..used].windows(4).position(|w| w == b"\r\n\r\n") {
            let end = start + offset;
            headers(&buf[..end], release.size)?;
            break end + 4;
        }
        ensure!(used < MAX_HEADERS, "HTTP yanıt başlığı çok büyük");
    };
    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .share_mode(0)
        .open(path)?;
    let mut partial = Partial {
        file: Some(file),
        path,
    };
    let out = partial.file.as_mut().unwrap();
    let mut hash = digest::Context::new(&digest::SHA256);
    let mut remaining = release.size;
    let mut chunk = &buf[body..used];
    loop {
        ensure!(
            chunk.len() as u64 <= remaining,
            "Güncelleme dosyası çok büyük"
        );
        out.write_all(chunk)?;
        hash.update(chunk);
        remaining -= chunk.len() as u64;
        if remaining == 0 {
            break;
        }
        let n = stream.read(&mut buf).await?;
        ensure!(n > 0, "Güncelleme indirmesi yarıda kesildi");
        chunk = &buf[..n];
    }
    check_digest(hash.finish(), release)?;
    out.sync_all()?;
    drop(partial.file.take());
    Ok(())
}

pub async fn download(json: &str, current: &str, destination: &Path) -> Result<bool> {
    let Some(release) = manifest(json, current, KEY)? else {
        return Ok(false);
    };
    tokio::time::timeout(Duration::from_secs(120), async {
        let mut stream = crate::client::secure().await?;
        let request = format!(
            "GET /updates/files/{} HTTP/1.0\r\nHost: ses.internal\r\nAccept-Encoding: identity\r\nConnection: close\r\n\r\n",
            release.file
        );
        stream.write_all(request.as_bytes()).await?;
        stream.flush().await?;
        receive(stream, &release, destination).await
    }).await.context("Güncelleme indirme süresi doldu")??;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::signature::KeyPair;

    fn signed() -> (serde_json::Value, Vec<u8>) {
        let pair = signature::Ed25519KeyPair::from_seed_unchecked(&[7; 32]).unwrap();
        let mut key = SPKI.to_vec();
        key.extend_from_slice(pair.public_key().as_ref());
        let hash = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        let sig = pair.sign(format!("SES-UPDATE-v1\n0.10.0\n3\n{hash}\n").as_bytes());
        (
            serde_json::json!({
                "version":"0.10.0", "size":3, "sha256":hash,
                "signature": STANDARD.encode(sig.as_ref()), "file":format!("{}.exe", "a".repeat(48))
            }),
            key,
        )
    }

    #[test]
    fn signed_versions_and_download_bounds() {
        let (doc, key) = signed();
        let text = doc.to_string();
        assert!(manifest(&text, "0.9.9", &key).unwrap().is_some());
        for v in ["0.10.0", "1.0.0"] {
            assert!(manifest(&text, v, &key).unwrap().is_none());
        }
        assert!(manifest(&text, "0.9.9", &key[1..]).is_err());
        for (field, value) in [
            ("size", serde_json::json!(MAX_SIZE + 1)),
            ("file", serde_json::json!("../payload.exe")),
            ("version", serde_json::json!("1.2.3")),
            ("sha256", serde_json::json!("0".repeat(64))),
        ] {
            let mut changed = doc.clone();
            changed[field] = value;
            assert!(manifest(&changed.to_string(), "0.9.9", &key).is_err());
        }
    }

    #[test]
    fn rejects_ambiguous_http_and_follows_no_redirects() {
        for header in [
            "HTTP/1.1 302 Found\r\nContent-Length: 3",
            "HTTP/1.1 200 OK\r\nContent-Length: 3\r\ncontent-length: 3",
            "HTTP/1.0 200 OK\r\nContent-Length: 3\r\nTransfer-Encoding: chunked",
            "HTTP/1.0 200 OK\r\nContent-Length: 4",
        ] {
            assert!(headers(header.as_bytes(), 3).is_err());
        }
    }

    #[tokio::test]
    async fn create_new_cleanup_and_reverification() -> Result<()> {
        let (doc, key) = signed();
        let release = manifest(&doc.to_string(), "0.9.9", &key)?.unwrap();
        let path =
            std::env::temp_dir().join(format!("ses-test-{:032x}.tmp", rand::random::<u128>()));
        let header = "HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\n";
        for body in ["ab", "bad", "abcd"] {
            let wire = format!("{header}{body}");
            assert!(receive(wire.as_bytes(), &release, &path).await.is_err());
            assert!(!path.exists());
        }
        let wire = format!("{header}abc");
        receive(wire.as_bytes(), &release, &path).await?;
        assert!(receive(wire.as_bytes(), &release, &path).await.is_err());
        verify_file(&path, &release)?;
        std::fs::write(&path, b"abd")?;
        assert!(verify_file(&path, &release).is_err());
        std::fs::remove_file(path)?;
        Ok(())
    }
}

#[tokio::test]
#[ignore = "Requires SES_TEST_MANIFEST from the production publisher"]
async fn live_signed_release() -> Result<()> {
    let json = std::env::var("SES_TEST_MANIFEST")?;
    let path = std::env::temp_dir().join(format!("ses-check-{}.tmp", rand::random::<u64>()));
    assert!(download(&json, "0.0.0", &path).await?);
    assert!(verify(&json, "0.0.0", &path)?);
    assert_eq!(
        std::fs::read(&path)?,
        std::fs::read("target/release/tosba.exe")?
    );
    std::fs::remove_file(&path)?;
    assert!(!download(&json, env!("CARGO_PKG_VERSION"), &path).await?);
    assert!(!path.exists());
    Ok(())
}
