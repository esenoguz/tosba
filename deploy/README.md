# Tosba Windows güncellemeleri

1. Cargo.toml ve installer.wxs sürümlerini birlikte yükselt. Cargo.lock dosyasını güncelle. Windows testlerini çalıştır ve x64 release derle.
2. Derlenen EXE dosyasını Tosba-Client-Windows-x64.exe adıyla ve kurulum paketini Tosba-Client-Windows-x64.msi adıyla GitHub'da vX.Y.Z etiketli taslağa ekle. Kararlı sürüm olarak yayımla.
3. Actions bölümünde Tosba Windows Update çalışmasının başarıyla bittiğini kontrol et. Gerekirse aynı etiketi Run workflow ile yeniden çalıştır. Aynı sürümün içeriği değiştirilemez. Hata düzeltmek için sürümü artır.

0.14.5 sürümünden itibaren istemci oturum açmadan önce sunucudan imzalı sürüm bilgisini ister. Güncelleme gerekiyorsa kullanıcıdan onay istemeden indirir, kurar ve yeniden başlar. Denetim veya kurulum başarısız olursa yeniden dene ya da çık seçenekleri sunulur. Eski istemciler ilk geçiş için GitHub sürümünü elle indirebilir. Dosya adresi rastgele oluşturulur. Adresi bilen kişi dosyayı indirebilir. İstemci Ed25519 imzasını, sürümü, uzunluğu ve SHA-256 özetini denetler. Yazılabilir bir klasörde çalıştırılmalıdır. 0.14.8 ve sonrasında oturum sırasında beş dakikada bir kontrol yapılır. İmzalı paket doğrulanınca Tosba otomatik kapanır, yeni sürümü kurar ve yeniden başlar. Önceki sürüm aynı dizinde sürüm numaralı .bak dosyasında kalır. MSI kurulum kaydının sürümü değişmez.

Yayın anahtarı yalnız güvenilen yöneticilerce yönetilen GitHub Actions sırrı SES_UPDATE_SIGNING_KEY içinde PKCS8 base64 biçiminde tutulur. Özel anahtarı depoya koyma. Anahtar kaybında mevcut istemciler yeni bir anahtarla imzalanan sürümü kabul etmez.

Sunucuda /opt/ses-updates altında publisher.py ve update-key.der bulunur. ses-updates.service ayrı yetkisiz ses-updates kullanıcısıyla çalışır. Nginx /updates/publish için POST isteklerini 40 MiB sınırıyla 127.0.0.1:8499 adresine yönlendirir. /updates/files/ altında yalnız 48 küçük onaltılık karakter ve .exe biçimine uyan dosyalar /var/lib/ses-updates içinden sunulur. latest.json dosyası dışarıya açılmaz. Eski sürümlerin ve yerel yedeklerin kapladığı alanı düzenli kontrol et.
