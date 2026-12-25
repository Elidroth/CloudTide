# CloudTide

**OneDrive (kişisel ve iş) ve iCloud Drive için, istediğim an durdurabildiğim bir Windows eşitleme uygulaması.**

![CloudTide ana ekran](docs/images/overview.png)

## Neden?

Uzun süre hazır bir eşitleme uygulaması kullandım. En büyük derdim, eşitlemeyi **durduramamaktı**: büyük bir yükleme başladığında ya bitmesini bekliyordum ya da uygulamayı kapatıyordum. Bağlantım yavaşken, toplantıdayken ya da sadece o an ağı başka bir şeye ayırmak istediğimde elimde bir düğme yoktu.

CloudTide'ı bu yüzden geliştridim. Burada duraklat düğmesi gerçekten duraklatıyor: ağ trafiği o saniye kesiliyor, yarım kalan dosya kaldığı yerden devam ediyor. Bunun üstüne her gün işime yarayacak şeyleri ekledim: hız sınırı, eşitleme saatleri, klasör bazında seçim ve dosyaları diskte yer kaplamadan "online" tutabilmek.

Rust ve Tauri ile yazıldı. Arka planda sessizce çalışıyor ve sistem tepsisinde duruyor.

## Öne çıkanlar

- **Gerçek duraklatma:** Duraklat, Sürdür ve Durdur her an çalışır; duraklatınca indirme ve gönderme bağlantıları hemen kapanır. Uygulama kapanıp açılsa bile aktarım kaldığı yerden sürer.
- **İki yönlü eşitleme:** Bilgisayarda ve bulutta yapılan değişiklikler iki tarafa da geçer. Bir dosya iki yerde birden değiştiyse iki sürüm de korunur.
- **Silmeden önce sorar:** Bilgisayardan bir dosya silindiğinde buluttan da silinsin mi, yoksa online mı kalsın, yoksa eşitlemeden mi çıksın diye sorar.
- **Kapalı / Online / Lokal:** Her klasör, alt klasör ve kök dosya için ayrı ayrı seçilir.
- **Hız sınırı:** Toplam ve hesap başına, gönderme ve alma için ayrı ayrı.
- **Eşitleme saatleri:** Haftalık gün × saat tablosu.
- **Canlı hız grafiği**, sistem tepsisi menüsü, 3 tema ve 6 dil.
- **Güvenli giriş:** OneDrive için Microsoft'un kendi sayfası, iCloud için Apple ID ve iki adımlı doğrulama. Parolalar hiçbir yerde saklanmaz.

## Ekranlar ve ne işe yaradıkları

### Ana ekran

Uygulamayı açınca ilk gördüğüm yer (yukarıdaki görsel).

- **Durum kartı:** O an ne yapıldığını gösterir, örneğin hangi dosyanın yüzde kaçta olduğunu. **Şimdi eşitle** beklemeden yeni bir tur başlatır. **Tümünü duraklat** bütün hesaplarda aktarımı o an keser; aynı düğme **Sürdür**'e dönüşür.
- **Bağlantı hızı:** Son iki dakikanın gönderme (turuncu) ve alma (mavi) hızı. Sağ üstte geçerli hız sınırları yazar.
- **Hesap kartları:** Her hesabın bu bilgisayardaki klasörü, kotası ve kaç klasörünün eşitlendiği.
- **Etkinlik:** İnen, giden ve silinen dosyaların ve hataların günlüğü. Başlığına tıklayınca açılıp kapanır.
- **Alt çubuk:** Anlık durum ile toplam gönderme ve alma hızı. Onay bekleyen silme ya da yeni bir sürüm olduğunda burada bir düğme çıkar.

### Sol menü

Üstte Ana ekran, ortada hesaplar, en altta Ayarlar var. Bir hesabın yanında dönen oklar o hesabın şu an eşitlendiğini gösterir. Sol alttaki **«** düğmesi menüyü yalnızca simgelere indirir; simgelerin üzerine gelince adları görünür.

![Daraltılmış menü, Siyah tema](docs/images/black-mini.png)

### Hesap sayfası: Genel

Bir hesaba tıklayınca açılır. Yalnızca o hesabın durumunu, hız grafiğini, sınırlarını ve etkinlik günlüğünü gösterir.

![Hesap sayfası, Genel sekmesi](docs/images/account-general.png)

### Hesap sayfası: Klasörler

Neyin nasıl eşitleneceğini burada seçiyorum. Her satırda üç simge var; farenin üzerinde bekleyince ne işe yaradığı yazar:

| Seçenek | Ne olur? |
|---|---|
| ⊘ **Kapalı** | Bu bilgisayara gelmez, bulutta kalır. |
| ☁ **Online** | Gezgin'de bulut simgesiyle görünür ama diskte yer kaplamaz; açtığım an iner. |
| 🖥 **Lokal** | Her şey bu bilgisayarda da durur, internet olmadan da açılır. |

- Bir klasörün seçimi içindeki her şeye geçer. Alt klasörleri **›** okuyla açıp ayrı ayrı değiştirebilirim; örneğin "Projeler" Lokal'ken içindeki "Mobil Uygulama" Kapalı olabilir.
- **Kök klasördeki dosyalar** satırını açınca dosyalar tek tek listelenir. Gezgin'deki gibi **Shift** ile aralık, **Ctrl** ile tek tek seçebilirim. Seçili dosyalardan birinin ayarını değiştirince hepsi birlikte değişir.

![Klasör seçimi](docs/images/account-folders.png)

### Hesap sayfası: Ayarlar

- **Depolama:** Hesabın kotası.
- **Bu bilgisayardaki klasör:** Hesabın eşitlendiği yer. **Aç** Gezgin'de açar, **Değiştir…** başka bir klasöre taşır.
- **Hız sınırı:** Yalnızca bu hesap için. Genel Ayarlar'daki toplam sınır da ayrıca geçerlidir.
- **Hesap:** **Yeniden oturum aç** (örneğin parolam değiştiyse) ve **Oturumu kapat**. Oturum kapatılınca bilgisayardaki dosyalara dokunulmaz.

![Hesap ayarları](docs/images/account-settings.png)

### Ayarlar

![Ayarlar](docs/images/settings.png)

- **Eşitleme:** Değişikliklerin ne sıklıkla denetleneceği, Windows açılınca başlama ve başlarken pencereyi açmadan tepside bekleme.
- **Toplam hız sınırı:** Bütün hesaplar için gönderme ve alma sınırı. Hazır değerler var (1–50 MB/sn, 50–900 KB/sn); istenen değer **Manuel…** ile de yazılabilir. Değişiklik süren aktarıma hemen uygulanır.
- **Zamanlama:** "Yalnızca belirli saatlerde eşitle" açıkken tablodaki dolu saatlerde eşitleme serbest olur. Saat dışında aktarımlar duraklar, saat gelince kaldığı yerden sürer. Tabloyu fareyle sürükleyerek boyuyorum. Gün adına tıklayınca o günün tamamı, saat başlığına tıklayınca o saat her gün için değişir. Hazır şablonlar: Her zaman, Geceleri, Mesai dışında, Yalnızca hafta sonu.
- **Görünüm:** Dil (English, Türkçe, Deutsch, Français, Italiano, Português), tema (Dark Fusion, Açık, Siyah) ve menü simgelerinin boyutu.
- **Güncellemeler:** Günde bir kez yeni sürüm denetimi ve sürüm bilgisi. Yeni sürüm bulununca kurmadan önce sorar.

![Zamanlama ve görünüm](docs/images/settings-schedule.png)

### Bilgisayardan silinen dosyalar

Bilgisayardan bir dosya sildiğimde CloudTide onu buluttan hemen silmez, önce sorar:

- **Her iki yerden sil:** Buluttan da silinir ve bulutun çöp kutusuna gider; oradan geri alınabilir.
- **Yalnızca bilgisayardan sil:** Ardından ikinci bir soru gelir:
  - **Online kalsın:** Dosya bulut simgesiyle geri gelir ve yer kaplamaz.
  - **Eşitlemeden çıkar:** Dosya bulutta kalır, bu bilgisayarda görünmez.
- **Sonra karar ver:** Dosyalar bekler. Alt çubuktaki turuncu düğmeyle soru yeniden açılır.

![Silme sorusu](docs/images/delete-dialog.png)

Bir güvenlik kuralı daha var: hesabın yerel klasörü tamamen boşsa ya da hiç yoksa (örneğin disk takılı değilse) CloudTide bunu "her şey silindi" diye yorumlamaz ve buluttan hiçbir şey silmez.

### Kurulum yardımcısı

İlk açılışta adım adım şunları seçtirir: dosyaların duracağı ana klasör, eklenecek hesap, oturum açma ve eşitlenecek klasörler. Sonradan sol menüdeki **Hesap ekle** ile yeniden açılır.

![Kurulum yardımcısı](docs/images/wizard.png)

### Sistem tepsisi

Pencereyi kapatınca CloudTide kapanmaz, tepside eşitlemeye devam eder. Tepsi simgesine sağ tıklayınca şunlar çıkar: **CloudTide'i aç**, **Duraklat / Sürdür**, **Şimdi eşitle**, **Hız sınırı** (Sınırsız, 1–50 MB/sn) ve **Çıkış**. Uygulamayı gerçekten kapatmanın tek yolu Çıkış'tır.

### Temalar

Dark Fusion (varsayılan), Açık ve Siyah.

![Açık tema](docs/images/light.png)

### Pencere

CloudTide'ın kendi başlık çubuğu var: sağ üstteki düğmeler pencereyi simge durumuna küçültür, ekranı kaplatır ya da tepsiye gizler. Sayfanın üstündeki boş şerit tutulup sürüklenerek pencere taşınır; çift tıklayınca ekranı kaplar.

## Kurulum

[Releases](https://github.com/Elidroth/CloudTide/releases/latest) sayfasından `CloudTide_<sürüm>_x64-setup.exe` dosyasını indirip çalıştırın. Yönetici izni gerekmez; uygulama kullanıcı klasörüne kurulur.

Kurulu CloudTide günde bir kez yeni sürüm arar. Yeni sürüm bulununca alt çubukta bildirim çıkar; **Güncelle**'ye basınca imzası doğrulanıp kurulur ve uygulama yeniden başlar. Yarım kalan aktarımlar kaldığı yerden sürer.

**Kaldırma:** Kaldırıcı, CloudTide verilerinin de silinip silinmeyeceğini sorar. **Evet** derseniz ayarlar, OneDrive ve iCloud girişleri ve eşitleme kayıtları silinir; yeniden kurunca oturum açmanız gerekir. Eşitlenen dosyalarınız her iki durumda da silinmez.

## Derleme

Gerekenler: Rust (stable), Windows 10/11 (WebView2 Windows 11'de hazır gelir).

```
cargo run -p cloudtide-app      # uygulama
cargo test                      # testler
```

Kurulum paketi için Tauri CLI gerekir: `cargo install tauri-cli --version "^2" --locked`.

```
cd crates/cloudtide-app
cargo tauri build               # target/release/bundle/nsis/*-setup.exe
```

Beta paketi: `powershell -File scripts\build-beta.ps1`. Sürümü derleme anına göre `0.1.0-beta.<yyyyMMddHHmm>` yapar (uygulamada `0.1b · tarih saat` görünür) ve kurulum dosyasını `dist\CloudTide_0.1b_<tarih-saat>\` klasörüne koyar. Bilgisayara araç kurmadan derlemek için GitHub'da **Actions → beta → Run workflow**; paket çalıştırmanın **Artifacts** bölümünden indirilir.

### Yeni sürüm yayınlama

Güncellemeler bir imzalama anahtarıyla imzalanır ve uygulama yalnızca bu anahtarla imzalanmış sürümleri kurar. Açık anahtar `tauri.conf.json` içindedir; gizli anahtar depoda **yoktur**.

1. **Bir kez:** `cargo tauri signer generate -w %USERPROFILE%\.tauri\cloudtide.key` komutunu çalıştırın ve çıkan açık anahtarı `tauri.conf.json → plugins.updater.pubkey` alanına yazın. Gizli anahtarı GitHub deposunun **Settings → Secrets → Actions** bölümüne `TAURI_SIGNING_PRIVATE_KEY` olarak ekleyin (parola verdiyseniz `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` olarak da). Anahtarı kaybederseniz kurulu sürümler bir daha güncellenemez.
2. **Her sürümde:** Kök `Cargo.toml`'daki `version` değerini artırıp commit'leyin, sonra aynı sürümle bir etiket gönderin: `git tag v0.2.0 && git push origin v0.2.0`. `.github/workflows/release.yml` kurulum paketini derler, imzalar ve `latest.json` ile birlikte yayınlar.

Güncelleme adresi `tauri.conf.json → plugins.updater.endpoints` alanındadır; projeyi çatallayanlar buraya kendi depolarını yazmalıdır. Depo gizliyse sürümler indirilemez ve otomatik güncelleme çalışmaz.

## OneDrive girişi

Uygulamada **Oturum aç**'a basın; Microsoft'un giriş sayfası tarayıcıda açılır. Parolanız yalnızca Microsoft'a gider.

CloudTide kendi Azure uygulama kaydıyla gelir (client ID gizli bir bilgi değildir). Projeyi çatallayıp dağıtıyorsanız kendi kaydınızı kullanın:

1. portal.azure.com → **App registrations → New registration**
2. Supported account types: **Accounts in any organizational directory and personal Microsoft accounts**
3. **Authentication → Add a platform → Mobile and desktop applications** → `http://localhost`
4. **Authentication → Allow public client flows: Yes**
5. **API permissions**: Microsoft Graph → `Files.ReadWrite`, `offline_access` (delegated)
6. **Application (client) ID** değerini `CLOUDTIDE_CLIENT_ID` ortam değişkeniyle verin.

## iCloud Drive

Apple ID ile doğrudan bağlanır; iCloud for Windows gerekmez. Apple'ın resmi olmayan iCloud.com servislerini kullanır (rclone ve icloudpd de aynı yolu kullanıyor), bu yüzden Apple bu servisleri değiştirirse bağlantı bozulabilir. Gelişmiş Veri Koruması açıksa iPhone'da **iCloud Verilerine Web'den Eriş** ayarı açık olmalı. Çin hesapları (icloud.com.cn) desteklenmez.

## Veriler nerede

- Ayarlar: `%APPDATA%\CloudTide\config.json`
- Eşitleme durumu: `%LOCALAPPDATA%\cloudtide\`
- OneDrive oturumu: Windows Kimlik Bilgileri Yöneticisi (`cloudtide`)
- iCloud oturumu: `%LOCALAPPDATA%\cloudtide\icloud.session` (DPAPI ile şifreli)

Parolalar hiçbir yerde saklanmaz.

## Durum

Proje beta aşamasında ve şu an kendi bilgisayarımda deniyorum. Hata bulursanız ya da bir öneriniz varsa issue açabilirsiniz.

## Lisans

CloudTide, [GNU Genel Kamu Lisansı v3.0](LICENSE) (GPL-3.0-or-later) ile dağıtılır. Kullanabilir, değiştirebilir ve dağıtabilirsiniz; değiştirilmiş bir sürümü dağıtırsanız kaynak kodunu da aynı lisansla paylaşmanız gerekir.
