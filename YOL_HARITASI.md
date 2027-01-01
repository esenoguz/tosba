# SES — Proje ve yol haritası

**Amaç** — 10 kişilik arkadaş grubumuz için oyun oynarken açık bırakabileceğimiz, mümkün olduğunca az RAM kullanan bir Discord alternatifi geliştirmek. Hem Linux sunucusunu hem Windows masaüstü uygulamasını Rust ile yazacağız.

Kapsam üç işle sınırlı. Bunları sade, güzel ve hızlı bir arayüzde sunacağız.

- **Mesajlaşma** — Gruba yazmak ve önceki mesajları okumak.
- **Sesli sohbet** — Oyun sırasında konuşmak, kimin konuştuğunu görmek ve mikrofonu hızlıca kapatmak.
- **Ekran paylaşımı** — Bir oyun penceresini veya ekranı paylaşmak ve arkadaşımızın yayınını izlemek.

**İlk hedefimiz** oyun oynarken klavye sesinin konuşmayı bastırmadığı, kısa komutların kesilmediği iki kişilik bir görüşme. Bunu doğrudan bağlantıda ve sunucu üzerinden doğruladıktan sonra 10 kişiye çıkacağız.

**Bölümler** · [Hibrit bağlantı](#kararlaştırılan-hibrit-mimari) · [Ses kalitesi](#ses-netliği-ve-gürültü-temizleme) · [Geliştirme sırası](#geliştirme-sırası) · [RAM hedefleri](#ram-ve-oyun-performansı)

## İlk kullanım deneyimi

### Çalışan ilk sürüm · 27 Aralık 2026

Windows’ta Tosba.exe doğrudan çalışır. Başlat menüsüne eklemek için Tosba-Client-Windows-x64.msi kullanılabilir. Kullanıcı adı ve parola ile kayıt olunur.

- **Görüşme** — “Sese katıl” ile başlar. Mikrofon kapatma, ses odasından ayrılma ve konuşan kişi göstergesi hazır. Canlı görüşmede Sonora orta düzey gürültü azaltma, SES'in çaldığı sese göre yankı giderme ve Opus kullanılır. Oyunun ayrı bir hoparlörden mikrofona sızması ve farklı cihazlardaki yankı gerçek görüşmede sınanacak.
- **Ekran** — “Ekran paylaş” menüsünden ana ekranı veya açık bir pencereyi seç. Diğer kullanıcı “Yayını izle” ile açar. 0.1.1 sürümü JPEG kullanıyor. Üst sınır 720p, 30 kare/sn. Yaklaşık 3 Mbit/sn görüntü bütçesinde 25 kB boyutlu kareler için hedef 15 kare/sn. Sabit görüntü saniyede bir yenilenir. Bazı oyunlarda pencere yakalama siyah görüntü verebilir. Donanım destekli H.264 geliştirme hedefi.
- **Sohbet** — Oracle'daki SQLite veritabanı mesajları saklar. Bağlanınca son 100 mesaj gelir. Eski mesajları sayfa sayfa getirme sonraki sürüme kaldı.
- **Bağlantı** — Oracle'da `ses.service` otomatik başlıyor. 443/TCP üzerinden şifreli WebSocket bağlantısı sohbeti ve gerekirse ses ile görüntüyü taşıyor. Tek izleyicide WebRTC bağlantısı hazırsa ekran oradan gider. Birden fazla izleyicide sunucu tek görüntü akışını çoğaltır. Bu ilk sürümdeki dağıtım WebSocket üzerinden çalışır.

**Doğrulama.** İki test hesabıyla mesajın karşıya ulaştığı ve sunucuda saklandığı doğrulandı. Her biri 15 saniyelik iki ayrı 10 istemci denemesinde, sunucu üzerinden toplam 135.000 ses deneme paketinin 134.999'u ve 2.700 görüntü deneme paketinin 2.683'ü ulaştı. Gönderene geri dönen paket görülmedi. Testte medya boyutunda yapay veriler kullanıldı. Sunucu işleminin o sırada ölçülen belleği yaklaşık 6,7 MiB, Windows giriş penceresinin çalışma kümesi yaklaşık 30 MiB idi.

**Dış ağ doğrulaması.** Oracle güvenlik listesinde SES ve SES 2 kurallarının kaynak portu All olarak düzeltildi. Windows'tan 3478/UDP üzerinden STUN yanıtı alındı. Sunucuya 49160 ve 49359 UDP portlarında test paketleri ulaştı. Aynı bilgisayardaki iki WebRTC istemcisi yalnızca TURN kullanarak 14 KiB veriyi başarıyla aktardı. 443/TCP üzerinden yedek aktarım testi de geçti.

**Kalan doğrulamalar.** İki farklı CGNAT bağlantısı, arkadaş grubuyla gerçek oyun testi, Türkçe dinleme ve yankı değerlendirmesi henüz doğrulanmadı.

### Arayüz hedefi

Önerim, grubun tamamı için tek sohbet ve tek ses odası. Uygulama doğrudan sohbete açılır. Solda on kişiyi görebilecek genişlikte bir arkadaş listesi, ortada mesajlar, altta her zaman erişilebilir ses ve paylaşım düğmeleri bulunur. Koyu zemin, okunaklı yazılar ve tek vurgu rengi kullanırız. Konuşan kişiyi ve kapalı mikrofonu simgelerle de belirtiriz.

Bir kişi paylaşım başlattığında diğerleri **İzle** düğmesiyle yayını açar. Görüntü büyüdüğünde sohbet yana çekilir, ses kontrolleri görünür kalır. Paylaşan kişi hangi pencereyi yayınladığını görür ve tek tıkla paylaşımı durdurabilir.

İlk denemede aynı anda bir kişi yayın yapacak ve diğer dokuz kişi isterse izleyecek. İlk görüntü hedefi 720p ve saniyede 30 kare. Bağlantı zorlandığında önce görüntü kalitesini düşüreceğiz. Oyun sırasında konuşmanın anlaşılır kalması öncelikli.

## Kararlaştırılan hibrit mimari

| İşlem | Normal durumda | Bağlantı veya katılım değişince |
| --- | --- | --- |
| Mesajlar ve bağlantı yönetimi | Oracle üzerindeki Rust uygulaması gruba erişimi denetler, kullanıcıları tanıştırır ve mesajları şifreli WebSocket üzerinden iletir. | Yeniden bağlanan istemci eksik mesajları sunucudaki SQLite veritabanından alır. Eski mesajlar sayfa sayfa yüklenir. |
| Sesli sohbet | Her kullanıcı çifti önce doğrudan bağlantıyı (P2P) dener. Bu kural 10 kişi için de geçerli. | Doğrudan yol kurulamayan çiftin sesini Oracle'daki TURN servisi aktarır. Diğer çiftler kendi bağlantılarını korur. |
| Ekranı bir kişi izliyor | Yayıncı görüntüyü doğrudan izleyiciye gönderir. | Doğrudan yol bulunamazsa bu bağlantı da TURN kullanır. |
| Ekranı 2–9 kişi izliyor | Yayıncı görüntüyü sunucuya bir kez gönderir. Sunucudaki SFU, sıkıştırılmış görüntüyü yalnızca izleyenlere dağıtır. | Tek izleyici kaldığında kısa bir beklemenin ardından bire bir yola dönülür. Son izleyici ayrılınca görüntü aktarımı durur. |

**CGNAT arkasında** iki bilgisayarın da doğrudan konuşma şansı var. WebRTC'nin ICE mekanizması, STUN yardımıyla bulduğu adresler dahil erişilebilir yolları sınar. Doğrudan bağlantının başarısı her iki ağın davranışına bağlı. Ağ değişirse etkilenen çiftin bağlantısını yeniden kuracağız. [ICE standardı](https://www.rfc-editor.org/rfc/rfc8445.html) · [TURN standardı](https://www.rfc-editor.org/rfc/rfc8656.html)

**Yayın yolu izleyici sayısına göre değişecek.** Örneğin odada 10 kişi varken yalnızca bir kişi izliyorsa yayın bire bir iletilecek. İkinci izleyici geldiğinde yeni yoldan ilk görüntü çözülene kadar eski yayını açık tutacağız. Geçiş başarısız olursa mevcut izleyicinin yayını sürecek. Ses bağlantılarını bağımsız yöneteceğiz. Bu yaklaşımı Rust ile yazılmış AppRTC'nin bağlantı geçişinden uyarlayacağız. [AppRTC örneği](https://github.com/webrtc-rs/apprtc)

Bağlantıyı grubun on üyesiyle sınırlayacağız. Mesaj geçmişini saklayacağız. Ses ve ekran paylaşımı yalnızca canlı aktarılacak. Sunucuya erişim için kullanılan özel SSH anahtarı uygulama paketlerinin ve sürüm takibinin dışında tutulacak.

## Ses netliği ve gürültü temizleme

**Başarı ölçümüz** mekanik klavye ve fan çalışırken “sağdan iki kişi geliyor” gibi kısa bir uyarının ilk hecesinden son kelimesine kadar doğal ve anlaşılır duyulması. İki kişi aynı anda konuştuğunda ikisinin de sesi korunmalı.

**Zorunlu koşul — Kimse kendi sesini karşı taraftan geri duymamalı.** Bu koşul kulaklıkta, hoparlörde, ekran paylaşımı sırasında ve bağlantı yeniden kurulduğunda da geçerli. İki ayrı kaynağı kontrol edeceğiz.

- **Hoparlör yankısı** — Ahmet konuşurken sesi Mehmet'in hoparlöründen mikrofonuna sızarsa Mehmet'in uygulaması bu yankıyı göndermeden önce temizleyecek. Mehmet aynı anda konuşursa kendi sesi Ahmet'e ulaşmaya devam edecek.
- **Uygulama içindeki ses döngüsü** — İstemci kendi gönderdiği sesi oynatma listesine almayacak. Ekran paylaşımı yalnızca görüntü taşıyacak. Yankıyı hesaplamak için bilgisayarda dinlenen ses, mikrofon veya yayın sesi olarak karşıya gönderilmeyecek.

Mikrofonu konuşan kişinin bilgisayarında bir kez temizleyip sıkıştıracağız. On kişilik odada aynı sıkıştırılmış sesi dokuz bağlantıya ayrı ayrı göndereceğiz. Böylece en pahalı filtreyi her dinleyici için tekrar çalıştırmayacağız.

### Mikrofon tarafı

1. **Temiz giriş.** Windows'ta WASAPI üzerinden cihaz destekliyorsa işlenmemiş mikrofon sesi alacağız. Windows veya kulaklık aynı filtreyi uyguluyorsa çift işlemeyi önleyeceğiz. İlk deneme 48 kHz, tek kanal ve 10 ms'lik ses bloklarıyla yapılacak. [Windows ses işleme modları](https://learn.microsoft.com/en-us/windows-hardware/drivers/audio/audio-signal-processing-modes) · [WebRTC ses işleme arayüzü](https://webrtc.googlesource.com/src/+/refs/heads/main/api/audio/audio_processing.h)
2. **Yankı giderme.** Hoparlörden çıkan arkadaş ve oyun sesini zamanlamasıyla birlikte yankı gidericiye referans vereceğiz. Bu karışım yalnızca yerel hesaplama için kullanılacak. Kulaklık, hoparlör ve görüşme sırasında cihaz değiştirme senaryolarını ayrı deneyeceğiz. [Windows ses çıkışını okuma](https://learn.microsoft.com/en-us/windows/win32/coreaudio/loopback-recording) · [Sonora gecikme ayarı](https://docs.rs/sonora/latest/sonora/struct.AudioProcessing.html)
3. **Gürültü azaltma.** İlk tercihim Sonora'nın orta düzey filtresi. Aşağıdaki adayları aynı mikrofon örneklerinde, her seferinde yalnızca bir gürültü filtresi açıkken karşılaştıracağız. Yankı giderme ayarı sabit kalacak. [Sonora filtre düzeyleri](https://docs.rs/sonora/latest/sonora/config/enum.NoiseSuppressionLevel.html)
4. **Ses seviyesi.** Kısık konuşmayı anlaşılır tutmak için gerektiğinde kontrollü otomatik seviye ayarı kullanacağız. Bağırınca sesin çatlamasını sınırlayacağız. Sessizlikte fanın yükselmesini ve konuşma başında ilk hecenin kesilmesini ayrıca sınayacağız.

| Gürültü filtresi | Neyi sınayacağız? |
| --- | --- |
| [Sonora](https://github.com/dignifiedquire/sonora) | WebRTC'nin yankı giderme, gürültü azaltma ve ses seviyesi işlevlerini Rust'ta birleştiriyor. Windows x64 üzerinde test ediliyor. İlk karşılaştırma noktası olacak. |
| [RNNoise](https://github.com/xiph/rnnoise) ve [Rust uyarlaması nnnoiseless](https://github.com/jneem/nnnoiseless) | Özellikle konuşmayla çakışan klavye ve fare seslerinde deneyeceğiz. Rust uyarlamasıyla güncel RNNoise modelinin sonuçlarını ayrı ölçeceğiz. |
| [DeepFilterNet3](https://github.com/Rikorose/DeepFilterNet) | Rust tarafındaki libDF ile yoğun arka plan gürültüsünde deneyeceğiz. Ek gecikme, CPU ve bellek maliyetine karşı dinleyicinin duyduğu iyileşmeyi ölçeceğiz. |

### İnternet üzerinden ses

- **Opus** ile 48 kHz mono konuşma, değişken bit hızı, 32 kbit/sn ve 20 ms'lik paketlerle başlayacağız. Aynı örneği önce 40 kbit/sn, sonra ayrı bir deneyde 10 ms paketlerle karşılaştıracağız. [Opus standardı](https://www.rfc-editor.org/rfc/rfc6716.html#section-2.1)
- Her konuşmacının paketlerini alıcıda ayrı bir tamponla zamanlayacağız. Paketler düzensiz gelirse bekleme süresini uyarlayacağız. Kayıpta, sonraki paket zamanında geldiyse içindeki onarım verisini (FEC) kullanacağız. Aksi halde kayıp kısmı ses çözücüsüyle tahmin ederek dolduracağız. [Opus ile kayıp onarımı](https://www.rfc-editor.org/rfc/rfc7587.html#section-3.3)
- Alıcıda arkadaşların sesini birleştirirken aynı anda konuşanların toplam sesinin çatlamasını önleyeceğiz. Dokuz ayrı ses akışının işlemci ve RAM maliyetini en düşük donanımlı bilgisayarda ölçeceğiz.

### Hangi ayarın daha iyi olduğunu nasıl anlayacağız?

İzinli Türkçe test kayıtlarını aynı ses yüksekliğinde, karışık sırayla dinleteceğiz. En az beş kişi hangi filtrenin açık olduğunu bilmeden konuşmanın doğallığına, arka planın ne kadar az rahatsız ettiğine ve genel kaliteye ayrı ayrı 1–5 puan verecek. Filtresiz örneği de karşılaştırmaya katacağız. Yöntem, ITU P.835 ve Microsoft'un ses değerlendirme çalışmalarından uyarlanacak. [ITU P.835](https://www.itu.int/rec/T-REC-P.835/en) · [DNS Challenge](https://github.com/microsoft/DNS-Challenge) · [AEC Challenge](https://github.com/microsoft/AEC-Challenge)

| Deney | Önerilen ilk kabul hedefi |
| --- | --- |
| Sessiz oda, fan, mekanik klavye ve fare tıklaması | Her ortamda doğallık ve genel kalite ortalaması en az 4/5. Gürültülü örneklerde arka plan puanı filtresiz hâle göre iyileşmeli. |
| Alçak ses, hızlı oyun komutları, “s, ş, ç, f” sesleri | Temiz bağlantıda 100 hedef kelimenin en az 95'i doğru anlaşılmalı. İlk ve son hecelerde tekrarlayan kesilme olmamalı. |
| İki kişi önce sırayla, sonra aynı anda konuşuyor. Bir uçta hoparlör açık. | Roller değiştiğinde de kimse kendi sesini geri duymamalı. Görüşme P2P ve TURN üzerinden, yayın açılıp kapatılırken ve cihaz değiştirildikten sonra sınanacak. Tekrarlanabilen duyulur yankı sürümün çıkışını engeller. |
| Doğrudan bağlantı ve TURN, ayrı ayrı | Gidiş dönüş süresi 50 ms altında ve kayıpsız test ağında mikrofondan kulaklığa gecikme ölçümlerinin en az %95'i 150 ms'yi aşmamalı. |
| %2 ve %5 paket kaybı, art arda üç paket kaybı, değişken gecikme | Her koşulda anlaşılan kelime oranını, en uzun kesintiyi ve gecikmeyi kaydedeceğiz. Paket onarımını açık ve kapalı karşılaştıracağız. |

Kalite hedefini geçen seçenekler arasında oyun performansını en az etkileyeni seçeceğiz. Sessizliği artırırken konuşmayı boğan bir filtreyi eleyeceğiz.

## Geliştirme sırası

### Aşama 1 · Windows ses deneyi

`target\release\ses-deney.exe` dosyasını çalıştır. İlk deneyi kulaklıkla, ikinci deneyi hoparlörle yap.

1. **Mikrofon** — Menüde 1'i seç. Sekiz saniye boyunca klavyeye bas, ardından normal ve kısık sesle aynı komutu söyle. Kayıt bitince 1–4 tuşlarıyla örnekleri dinle. Sıralama her denemede karışır. Tercihini yaptıktan sonra `s` ile filtre adlarını gör. Dört örnek de Opus'tan geçer. `opus` tek başına yazdığında ek filtreler kapalıdır.
2. **Yankı** — Hoparlörden konuşma çalarken 4'ü seç. İlk dört saniye dinle, sonra sen de konuş. Bu deney mikrofonla birlikte bilgisayarda çalan sesi sekiz saniyeliğine belleğe alır. Filtreli örneklerde hoparlör sesi azalırken senin kelimelerin anlaşılır kalmalı. Kayıtlar diske yazılmaz.
3. **Tekrarlanabilir ölçüm** — Menüde 3'ü seç. Yapay yankıda `aec` yalnızca yankı giderme ile Opus'u kullanır. Paket p95, paketlerin %95'inin hangi sürede işlendiğini gösterir. Gerçek ağ ve cihaz gecikmesini ikinci aşamada ayrıca ölçeceğiz.

Windows'ta `cargo build --release --locked --bin ses --bin ses-deney`, Linux'ta `cargo build --release --locked --bin ses-server` ile derlenir. Windows'ta otomatik denetim komutu `cargo test --release --locked --bin ses --bin ses-deney`. Aynı 48 kHz mono, 16 bit PCM WAV örneğini (1–30 sn) kullanmak için `ses-deney.exe --dinle örnek.wav` veya `ses-deney.exe --test örnek.wav` çalıştırılabilir. Sunucunun uygulamaya gömülü açık TLS sertifikasının süresi 25 Aralık 2028 UTC'de doluyor. Yenileme sırasında `src/server.der` de güncellenip istemci yeniden dağıtılmalı.

### Aşama hedefleri

| Aşama | Yapılacak iş | Ne zaman tamamlanmış sayacağız? |
| --- | --- | --- |
| 1. Mikrofon ve ses deneyi | Windows'ta mikrofon, yankı giderme, gürültü filtreleri ve Opus'u birlikte sınayacağız. | Türkçe dinleme sonuçları, gecikme ve kaynak tüketimiyle ilk filtreyi seçmiş olacağız. |
| 2. İki kişiyle ses | Farklı ağlarda doğrudan bağlantı, iki tarafın da CGNAT arkasında olduğu durum ve zorunlu TURN denenecek. | İki kişi 30 dakika oynarken kendi sesini geri duymadan konuşabiliyor. Kullanılan yolu doğrulayabiliyoruz. Kısa bir kopmadan sonra bağlantı geri geliyor ve mikrofonun kapalı durumu korunuyor. |
| 3. On kişilik oda | Sırayla 3, 5 ve 10 kişiyle deneyeceğiz. Bir çiftin doğrudan yolunu kesip ardından tüm bağlantıları TURN üzerinden sınayacağız. | Sorun yaşayan çift toparlanırken diğerleri konuşmaya devam ediyor. Kaynak tüketimi ve gecikme her koşulda ölçülmüş oluyor. |
| 4. Ekran paylaşımı | Oyun penceresi ve tam ekran yayınında izleyici sayısını 0 → 1 → 2 → 9 → 1 → 0 olarak değiştireceğiz. | Sesi kesmeden yayın yolu değişiyor. Yük altında görüntü kalitesi düşerken ses anlaşılır kalıyor. Son izleyici ayrılınca aktarım ve gereksiz kaynak kullanımı bitiyor. |
| 5. Mesajlaşma ve arayüz | Üç işlevi tek pencerede birleştireceğiz. Türkçe karakterleri, farklı ekran ölçeklerini ve uzun sohbet geçmişini deneyeceğiz. | Yayını izlerken yazışılabiliyor. Sunucu yeniden başlatıldığında mesajlar korunuyor. Geçmişte gezinirken arayüz akıcı kalıyor. |
| 6. Gerçek oyun gecesi | Windows kurulum paketini hazırlayıp grubun tamamıyla bir saatlik deneme yapacağız. | On kişi aynı anda konuşup yazışabiliyor. Yayıncı değişebiliyor. Ses, bellek ve oyun performansı hedefleri gerçek cihazlarda doğrulanıyor. |

## RAM ve oyun performansı

Aşağıdaki değerler ilk mühendislik hedeflerim. İlk ölçümler kısa sunucu denemelerini ve giriş ekranını kapsıyor. Her aşamada aynı senaryoları tekrarlayacağız.

| Deneme | Hedef RAM kullanımı |
| --- | ---: |
| Windows uygulaması açık, yalnızca sohbet | En fazla 50 MiB |
| Windows uygulaması, 10 kişi sesli görüşmede | En fazla 90 MiB |
| Windows uygulaması, ses açıkken yayıncı ve izleyici ayrı ayrı | Kişi başına en fazla 180 MiB |
| Oracle'da SES, görüntü dağıtımı ve TURN toplamı, 10 kişi seste ve 9 izleyici | En fazla 100 MiB |

Oracle makinesinde 2 vCPU ve toplam 498 MiB RAM var. On kişilik odada 45 kullanıcı çifti bulunur. 32 kbit/sn ile konuşan bir kişi dokuz kişiye toplam yaklaşık 288 kbit/sn ses gönderir. 2 Mbit/sn'lik ekran yayınında dokuz izleyici için sunucu çıkışı yaklaşık 18 Mbit/sn olur. Bu hesaplar ağ ek yükünü içermez. Tüm sesin TURN üzerinden geçtiği sınamada sunucuya gelen ve sunucudan çıkan ses trafiğini ayrıca ölçeceğiz.

Yayıma hazır derlemeyle aynı denemeyi üç kez yapacağız. Windows'ta uygulamaya özel fiziksel belleği, Linux'ta sunucu işleminin fiziksel belleğini ve sistemde kalan kullanılabilir RAM'i kaydedeceğiz. Her senaryoda tipik tüketimi ve en yüksek değeri raporlayacağız. Ses odasına on kez girip çıkıp yayını açıp kapatarak belleğin sürekli artıp artmadığını kontrol edeceğiz.

Aynı oyun sahnesini uygulama kapalıyken, ses açıkken ve yayın sırasında karşılaştıracağız. Özellikle yayıncının ve gruptaki en düşük donanımlı bilgisayarın kare hızını, takılmaları ve ekran kartı belleğini ölçeceğiz.

## Birlikte çalışma biçimimiz

- Proje sahibinin yazılım bilgisi olması gerekmiyor. Teknik kararlarda önce net önerimi, gerekçesini ve kullanıcıya etkisini sade Türkçeyle açıklayacağım. Ürün tercihlerini proje sahibi belirleyecek.
- Bağımsız işler olduğunda bir ajan sunucuyu, diğeri Windows uygulamasını ele alacak. Önce iki tarafın hangi bilgileri nasıl ileteceğini belirleyeceğim. Sonuçları birleştirip uçtan uca doğrulayacağım.
- Küçük işleri tek ajan yürütecek. Aynı araştırmayı veya dosya değişikliğini birden çok ajana vermeyeceğim. Her aşamanın sonunda çalışan sonucu, ölçümleri ve kalan sorunları paylaşacağım.

## Aralık 2026 araştırması ve geliştirmeyi hızlandıracak parçalar

Hibrit mimari kararlaştırıldı. Aşağıdaki kütüphaneler prototip adayları. Sürüm numaraları araştırma sırasında incelenen sürümleri gösteriyor.

| Alan | İlk deneme ve seçim gerekçesi |
| --- | --- |
| Bağlantı | Windows için WebRTC.rs 0.21.5 ile başlayacağım. TURN bilgilerini ayarlama, yalnızca aracı üzerinden test etme ve bağlantıyı yeniden kurma örnekleri var. [WebRTC.rs](https://docs.rs/crate/webrtc/0.21.5) · [Bağlantı seçenekleri](https://docs.rs/webrtc/latest/webrtc/peer_connection/struct.RTCConfigurationBuilder.html) · [Yeniden bağlanma örneği](https://github.com/webrtc-rs/webrtc/blob/master/examples/ice-restart/README.md) |
| Sunucu | Ana Rust uygulamasına mesaj yönetimi, SQLite ve görüntü dağıtımını koyacağız. TURN için aynı makinede Rust ile yazılmış turn-rs'yi süreli erişim bilgileriyle deneyeceğiz. UDP engelliyken TCP/TLS yolunu iki uçta da doğrulayacağız. [SQLite](https://www.sqlite.org/whentouse.html) · [Rust SFU](https://github.com/webrtc-rs/sfu) · [turn-rs ayarları](https://github.com/mycrl/turn-rs/blob/main/turn-server.toml) |
| Ses işleme | Sonora 0.3.0, Opus için ropus 0.14.0 ve ağ dalgalanması için neteq 1.0.4 birlikte denenecek. NetEq ekibi sürümü erken aşama olarak tanımlıyor. Karşılaştırma için aynı sesleri referans libopus ile de çözeceğiz. [Sonora](https://docs.rs/crate/sonora/latest) · [ropus](https://docs.rs/crate/ropus/latest) · [neteq](https://docs.rs/crate/neteq/latest) · [libopus](https://opus-codec.org/downloads/) |
| Ekran | windows-capture ile görüntüyü ekran kartında alıp Media Foundation üzerinden düşük gecikmeli H.264 kodlamayı deneyeceğiz. Kareleri ana belleğe kopyalamanın önüne geçebildiğimizi ve donanım kodlayıcısının gerçekten çalıştığını ölçeceğiz. [Kareye erişim](https://docs.rs/windows-capture/latest/windows_capture/frame/struct.Frame.html) · [H.264](https://learn.microsoft.com/en-us/windows/win32/medfound/h-264-video-encoder) · [Düşük gecikme](https://learn.microsoft.com/en-us/windows/win32/medfound/codecapi-avlowlatencymode) |
| Arayüz | Windows'un kendi pencere ve çizim araçları ilk tercih. Slint'in canlı önizlemesi tasarımı hızlandırabilir. Aynı sohbet ekranında RAM ve oynatılan görüntünün akıcılığını karşılaştıracağız. [Rust for Windows](https://github.com/microsoft/windows-rs) · [Direct2D](https://learn.microsoft.com/en-us/windows/win32/direct2d/direct2d-overview) · [Slint](https://slint.dev/) |

GoodComms, Windows üzerinde yerel Rust istemcisi, SQLite, Opus ve donanım destekli ekran paylaşımını aynı üründe tarif ediyor. Noor'un yayımladığı Rust istemci kodu mikrofon işleme ve ses oynatma için örnek sunuyor. Noor'un ekran paylaşımı örneği macOS'a özgü. SES için Windows yakalama yolunu kendi cihazlarımızda sınayacağız. [GoodComms](https://github.com/GoodComms/goodcomms) · [Noor istemci kodu](https://github.com/inline-chat/webrtc-client-rust)

## 0.1.4 sunucu geçişi

SES artık 92.6.56.131 üzerindeki Ubuntu sunucusunda ayrı bir sistem kullanıcısıyla çalışıyor. OpenKO varsayılan Nginx sitesi olarak kaldı. İstemci TLS bağlantısında ses.internal adını ve src/server.der sertifikasını kullanıyor. Nginx /etc/nginx/conf.d/ses.conf üzerinden /room WebSocket trafiğini doğrulanmış TLS ile 127.0.0.1:8443 adresine iletiyor. STUN ve TURN için UDP 3478 ile UDP 49160–49359 kullanılıyor.

Sunucu ikilisi /usr/local/bin/ses-server, systemd birimi ses.service, veritabanı /var/lib/ses/chat.sqlite ve özel ayarlar /etc/ses altında. Önceki sunucunun sohbet geçmişi aktarılmadı. Sunucu IP adresi değişirse src/wire.rs ve src/relay.rs birlikte güncellenmeli. Sertifika değişirse istemci de yeni açık sertifikayla derlenmeli. Dağıtım paketine sunucu anahtarları eklenmemeli.

## 0.2.0 • Windows kullanıcı ayarları

- Dişli simgesi girişte sağ üstte, odada sol altta. Ctrl + virgül ayarları açar. Kaydet veya Enter seçimleri uygular. Esc değişikliklerden vazgeçer.
- Hesabım bölümünde ad değişikliği ve sadece sunucu moduna geçiş yeni bağlantı gerektirir. Ses üyeliği ve susturma durumu korunur. Ekran paylaşımı sona erer.
- Beni hatırla açılırsa parola Windows DPAPI ile korunarak saklanır.
- Sistem tepsisine küçültme varsayılan olarak açık. Simgeye tıklamak ekranı geri getirir. Sağ tık menüsünden çıkılabilir. Windows ile başlatma ve parolayı hatırlama isteğe bağlıdır.
- Ses ve mikrofon bölümünde 48 kHz destekli giriş ve çıkış aygıtları, yüzde 0–200 ses seviyeleri, gürültü ve yankı engelleme, otomatik veya elle hassasiyet ve bas konuş tuşu ayarlanır. Mikrofon testi iki saniye kayıt ve iki saniye yerel dinleme şeklinde çalışır. Bas konuş için varsayılan tuş V'dir.
- Ekran paylaşımında 360p–1080p, 5–30 FPS ve yüzde 35–90 JPEG kalite sınırları seçilebilir. 375.000 bayt/sn yükleme hedefi korunur. 1080p yayın izlemek için iki tarafta da güncel istemci kullanılır.
- Bağlantı sayfasında sunucu ping süresi, gelen ses paket kaybı, medya gönderim ve alım hızları, bağlantı türleri ve oturum süresi gösterilir. Ping doğrudan P2P eşlerin gecikmesini ölçmez.


## 0.3.0 • Kullanıcı adıyla hesap kaydı

Sunucuya ulaşan herkes kullanıcı adı ve 10–128 karakterlik parola ile kaydolup ortak odaya katılabilir. On kişi sınırı eşzamanlı bağlantılara uygulanır. Önceki sürümün giriş ekranı yeni sunucuyla uyumlu değil.

Sunucuda /var/lib/ses/chat.sqlite içindeki accounts tablosu benzersiz kullanıcı adını ve tuzlanmış Argon2id parola özetini saklar. Sesli görüşmeyi aksatmamak için parola işlemi ayrı iş parçacığında sırayla yürür. Nginx /room bağlantılarını IP başına sınırlar. “Beni hatırla” seçilirse Windows istemcisi parolayı yerel DPAPI korumasıyla saklar. Kullanıcı adı değişikliği sunucudan onay alınca geçerli olur.

Özel gruptan açık kayda geçişte ses_meta tablosuna önceki son mesajın satır numarası kaydedildi. Eski mesajlar silinmeden yeni hesapların geçmişinden ayrıldı. Yeni dönemde odadaki son 100 mesaj yeni katılanlara açıktır.

## Oyun içi konuşmacı göstergesi • Tasarım araştırması

- [Discord Game Overlay 101](https://support.discord.com/hc/en-us/articles/217659737-Game-Overlay-101) katılımcıları sürekli veya yalnızca konuşurken göstermeyi, isim görünürlüğünü ve avatar boyutunu ayrı ayrı ayarlıyor. [Discord tam ekran uyumluluğu](https://support.discord.com/hc/en-us/articles/25289844838551--Known-Issue-Game-Overlay) yenilenen arayüz için pencere ve kenarlıksız tam ekran kullanımını öneriyor.
- [Mumble belgeleri](https://www.mumble.info/documentation/user/in-game-overlay/) göstergenin serbest yerleşimini ve 3B görüntüleme API’leriyle bütünleşen yöntemi açıklıyor. Destek oyun ve grafik API’sine göre değişiyor.
- [Microsoft Game Bar](https://learn.microsoft.com/en-us/xbox/game-bar/guide/click-through) sabitlenmiş bileşenlerde fare olaylarını alttaki oyuna iletebiliyor.

### SES için öneri

İlk sürümde mevcut Rust istemcisinde odak almayan şeffaf bir Win32 penceresi kullan. Oyun dosyalarını değiştirmeden pencere ve kenarlıksız tam ekran modlarını hedefle. Özel tam ekran desteğini oyun bazında ayrıca doğrula. Sunucuya ek paket gönderme. Katılımcı listesi, konuşma ve susturma olaylarından yararlan.

Başlangıç görünümünde sol üstte konuşanların renkli baş harfleri, yeşil çerçeve ve adları görünsün. Konuşma bittiğinde kısa bir gecikmeyle gizlensin. Ayarlarda dört köşe, saydamlık, boyut, adları gizleme, yalnızca konuşanlar veya tüm ses kanalı ve göster/gizle kısayolu sun. Konumlandırma için ayarlarda örnek göster. Oyun sırasında tıklamalar oyuna ulaşsın. Sistem tepsisinde de çalışsın. Oyun açıkken bellek, CPU ve kare süresi farkını ölç. Bu madde araştırma aşamasında.


## 0.4.0 • Profil fotoğrafları, oyun içi katman ve özel sunucular

- Oturum açtıktan sonra Ayarlar → Profil fotoğrafı bölümünden PNG, JPEG veya BMP dosyası seçilir. 16 MB ve 32 megapiksel üst sınırı uygulanır. İstemci görseli ortadan kare kırpar ve 64×64 piksele küçültür. Sunucuda yalnızca bu küçük RGB görüntü tutulur. Fotoğraf tüm sunucularda aynı hesabı temsil eder. Kaldırıldığında baş harf görünür.
- Ayarlar → Oyun içi katman varsayılan olarak kapalıdır. Açıp kaydettikten sonra ses kanalına katıl. F9 geçici olarak görünürlüğü değiştirir. Konum, isimler, yalnızca konuşanlar, fotoğraf boyutu, saydamlık ve kısayol seçilebilir. Katman etkin ekranda sesli görüşme boyunca çalışır, masaüstünde de görünebilir. Odağı almaz ve tıklamaları alttaki pencereye bırakır. Özel tam ekran oyunlarda görünürlük garanti edilmez.
- Sol şeritteki + ile sunucu oluşturulur. Özel sunucu adına tıklayıp kullanıcı adıyla üye ekleyebilirsin. Her hesap en fazla sekiz sunucuya üye olabilir.
- Sunucular mevcut SES hizmetindeki bağımsız topluluklardır. SQLite tabloları spaces, space_members, space_chat ve account_photos eklendi. Üye listesi, sohbet geçmişi, sinyalleşme ve yayın trafiği etkin sunucuyla sınırlıdır. Sunucu değiştirirken ses ve ekran paylaşımı kesilir. Yeniden giriş ortak SES odasında başlar.


## 0.4.1 • Paylaşım seçici ve menüler

- Paylaşım penceresi her seferinde soldaki Ekranlar sekmesinde açılır. İkinci sekme Pencereler. İki sekmede de kaynak seçimi kullanıcıya aittir. Windows Masaüstü Pencere Yöneticisi (DWM) desteklediğinde canlı pencere önizlemesi kullanılır. Monitör önizlemeleri yalnızca bellekte tutulan küçük anlık görüntülerdir. Yayın ancak kaynak seçildikten ve Paylaş düğmesi onaylandıktan sonra başlar.
- Sekmeler arasında Tab, kaynaklar arasında ok tuşları, sayfalar arasında Page Up ve Page Down veya fare tekerleği kullanılır. F5 listeyi yeniler, Esc kapatır. Sol alttaki çözünürlük ve kare hızı düğmesi yayın ayarlarını açar.
- Ekran düzeni değiştiğinde kaynak yeniden doğrulanır. Monitör yer değiştirdiğinde veya bağlantısı koptuğunda görüntünün başka bir ekrana kaymasını önlemek için yayın durur.
- Ses cihazı, çözünürlük, FPS, katman konumu ve profil simgesi boyutu seçimlerinde açık menüler uygulamanın kendi koyu temasını kullanır. Sistem tepsisi menüsü de yenilendi.


## 0.10.0 • Kanallar ve özel mesajlar

- Metin ve ses başlıklarındaki + ile her türden 12 ek kanal açılabilir. Metin kanalını değiştirmek sesi kesmez. Ses kanalına adına basarak girilir. Kırmızı ahize sesi kapatır.
- Tosba simgesi özel mesajları açar. Mesajlar SQLite içinde saklanır. Konuşmayı yalnızca taraflar uygulamadan okuyabilir. Uçtan uca şifreleme yoktur.
- @ ile çevrimiçi kişilerden seçim yapılır. Etiketlenen kişi aynı sunucudaki başka bir kanaldaysa kanal satırı işaretlenir. Sağ üstteki kişiler düğmesi üye listesini açar ve kapatır.

## 0.11.0 • Sunucu rolleri, sohbet ve ekler

- Sunucu adının yanındaki dişli üzerinden sunucu sahibi adı ve üye rollerini düzenler. Yöneticiler üye ekleyebilir, kanal açabilir ve kanallardaki mesajları silebilir. Üyeler kendi mesajlarını silebilir. Salt okunur rolü özel mesajları etkilemez. Özel mesajları yalnızca gönderen silebilir.
- Ortak metin alanı Ctrl+A kısayolunu destekler. Mesaj metni sürüklenerek seçilebilir. Kopyala düğmesi mesajın tamamını kopyalar.
- Mesaj kutusunun yanındaki + ile 20 MiB’a kadar dosya gönderilir. Sohbete yalnızca ek bilgileri gelir. İndir düğmesi ve kayıt yeri seçimiyle veri aktarımı başlar. İstemci mevcut dosyaların üzerine yazmaz. Sunucu depolama sınırı hesap başına 100 MiB ve toplam 512 MiB. Mesaj silindiğinde ona bağlı ek de silinir.
- Hesabım bölümündeki × düğmesiyle küçült seçeneği varsayılan olarak açıktır. Sistem tepsisi ayrı ayarlanır. Alt+F4 veya tepsi menüsündeki Çıkış uygulamayı sonlandırır.
- Aynı ses kanalındaki karakterler için açık metin kanalında yeni yazılan mesajlar üç saniyelik balonlarda gösterilir. Geçmiş ve özel mesaj metinleri balona girmez. İki kişi aynı ses kanalındayken yeni özel mesaj gönderirse o ses kanalındaki güncel istemciler fısıltı hareketini görür. Diğerlerine yalnızca iki kullanıcı adı ve hareket zamanı iletilir.

## 0.12.0 • Pencere düzeni

- Yan panellerin iç sınırları sürüklenerek daraltılır. Çift tıklama varsayılan genişliği geri getirir.
- Kopyala ve sil düğmeleri mesaj satırının, kanal ekleme düğmeleri ilgili başlığın üzerine gelince gösterilir.
