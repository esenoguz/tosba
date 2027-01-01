# Tosba

Tosba, küçük arkadaş grupları için Rust ile geliştirilmiş bir sesli sohbet, mesajlaşma ve ekran paylaşımı uygulamasıdır. Bu depo hem Windows istemcisini hem Linux sunucusunu içerir.

## Windows için indir

[Tosba’yı doğrudan indir ve çalıştır](https://github.com/esenoguz/tosba/releases/latest/download/Tosba-Client-Windows-x64.exe) veya [MSI ile kur](https://github.com/esenoguz/tosba/releases/latest/download/Tosba-Client-Windows-x64.msi). Otomatik güncelleme için EXE dosyasını yazma iznin olan bir klasörde çalıştır.

v0.6.0 kullanıyorsan Tosba’yı tepsiden tamamen kapat ve güncel sürümü bir kez elle indir. Eski istemci girişte sunucunun gönderdiği rol bilgisini okuyamıyor.

Hazır Windows paketi projenin canlı sunucusuna bağlanır. Genel kanalda paylaştıklarını diğer katılımcılar görebilir.

## Kaynak kodu

| Bileşen | Dosyalar |
| --- | --- |
| Windows istemcisi | [Başlangıç](src/main.rs) · [Bağlantı ve oturum](src/client.rs) · [Arayüz](src/ui.rs) |
| Linux sunucusu | [Başlangıç](src/bin/ses-server.rs) · [Hesaplar, kanallar ve SQLite](src/server.rs) · [Medya aktarımı](src/relay.rs) |
| Ses ve ekran paylaşımı | [Ses](src/live.rs) · [Eşler arası bağlantı](src/peer.rs) · [Ekran](src/screen.rs) |
| Ortak iletişim protokolü | [Mesajlar ve bağlantı ayarları](src/wire.rs) |
| Otomatik güncelleme | [İstemci](src/update.rs) · [Yayınlama belgeleri](deploy/README.md) |

## Derleme

Rust 2024 destekleyen bir Rust araç zinciriyle depo kökünde çalıştır.

**Windows x64 istemcisi**

```powershell
cargo build --locked --release --bin tosba
```

**Linux sunucusu**

```sh
cargo build --locked --release --bin ses-server
```

Sunucu için derleme hedefinin adı `ses-server`. Sunucu TLS sertifikasını ve PKCS#8 özel anahtarını sırasıyla `/etc/ses/tls.der` ve `/etc/ses/key.der` dosyalarından okur. SQLite veritabanı için `/var/lib/ses` dizinine yazma izni gerekir. Uygulama `127.0.0.1:8443` üzerinde dinler.

Kendi sunucunu kullanacaksan istemcideki [sunucu adresini](src/wire.rs), [TLS sunucu adını](src/client.rs) ve `src/server.der` sertifikasını kendi kurulumuna göre değiştir. Otomatik güncelleme için kendi imza anahtarlarını ve yayın hedefini yapılandır. Sunucunun özel anahtarını, güncelleme imza sırrını ve kullanıcı veritabanını depoya ekleme.
