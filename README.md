# CloudTide

Windows için OneDrive (kişisel ve iş) ve iCloud Drive eşitleme uygulaması. Rust + Tauri.

Neden: eşitleme her an **duraklatılabilir, sürdürülebilir ve durdurulabilir**; duraklatınca ağ trafiği gerçekten kesilir, yarım kalan aktarım kaldığı yerden devam eder.

## Özellikler

- İki yönlü eşitleme; silinenler geri dönüşüm kutusuna gider, çakışmada iki sürüm de korunur
- Klasör ve alt klasör bazında Kapalı / İsteğe bağlı (Windows Cloud Files) / Açık
- Toplam ve hesap başına gönderme/alma hız sınırı
- Haftalık gün × saat eşitleme tablosu
- Canlı hız grafiği, sistem tepsisi menüsü, 3 tema
- Windows ile başlama, istenirse tepside (simge durumunda)

## Kurulum

[Releases](https://github.com/Elidroth/CloudTide/releases/latest) sayfasından `CloudTide_<sürüm>_x64-setup.exe` dosyasını indirip çalıştırın. Yönetici izni gerekmez; kullanıcı klasörüne kurulur.

Kurulu CloudTide günde bir kez yeni sürüm arar (**Ayarlar → Güncellemeler**). Yeni sürüm bulununca alt çubukta bildirim çıkar; **Güncelle**'ye basınca imzası doğrulanıp kurulur ve uygulama yeniden başlar. Yarım kalan aktarımlar kaldığı yerden sürer.

## Derleme

Gerekenler: Rust (stable), Windows 10/11 (WebView2 Windows 11'de hazır gelir).

```
cargo run -p cloudtide-app      # uygulama
cargo test                      # testler
```

Kurulum paketi (Tauri CLI gerekir: `cargo install tauri-cli --version "^2" --locked`):

```
cd crates/cloudtide-app
cargo tauri build               # target/release/bundle/nsis/*-setup.exe
```

Beta paketi: `powershell -File scripts\build-beta.ps1`. Sürümü derleme anına göre `0.1.0-beta.<yyyyMMddHHmm>` yapar (uygulamada `0.1b · tarih saat` görünür) ve kurulum dosyasını `dist\CloudTide_0.1b_<tarih-saat>\` klasörüne koyar.

### Yeni sürüm yayınlama

Güncellemeler bir imzalama anahtarıyla imzalanır; uygulama yalnızca bu anahtarla imzalı sürümleri kurar. Açık anahtar `tauri.conf.json` içindedir, gizli anahtar depoda **yoktur**.

1. Bir kez: `cargo tauri signer generate -w %USERPROFILE%\.tauri\cloudtide.key`, çıkan açık anahtarı `tauri.conf.json → plugins.updater.pubkey`'e yazın. Gizli anahtarı GitHub deposunun **Settings → Secrets → Actions** bölümüne `TAURI_SIGNING_PRIVATE_KEY` (parola verdiyseniz `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`) olarak ekleyin. Anahtarı kaybederseniz kurulu sürümler bir daha güncellenemez.
2. Her sürümde: kök `Cargo.toml`'daki `version`'ı artırın, commit'leyin, aynı sürümle etiket gönderin: `git tag v0.2.0 && git push origin v0.2.0`. `.github/workflows/release.yml` kurulum paketini derler, imzalar ve `latest.json` ile birlikte yayınlar.

Güncelleme adresi `tauri.conf.json → plugins.updater.endpoints`'tedir; çatallayanlar kendi depolarını yazmalıdır. Depo gizliyse sürümler indirilemez, otomatik güncelleme çalışmaz.

## OneDrive girişi

Uygulamada **Oturum aç**'a basın; Microsoft'un giriş sayfası tarayıcıda açılır. Parolanız yalnızca Microsoft'a gider.

CloudTide kendi Azure uygulama kaydıyla gelir (client ID gizli bir bilgi değildir). Çatallayıp dağıtıyorsanız kendi kaydınızı kullanın:

1. portal.azure.com → **App registrations → New registration**
2. Supported account types: **Accounts in any organizational directory and personal Microsoft accounts**
3. **Authentication → Add a platform → Mobile and desktop applications** → `http://localhost`
4. **Authentication → Allow public client flows: Yes**
5. **API permissions**: Microsoft Graph → `Files.ReadWrite`, `offline_access` (delegated)
6. **Application (client) ID**'yi `CLOUDTIDE_CLIENT_ID` ortam değişkeniyle verin.

## iCloud Drive

Apple ID ile doğrudan bağlanır (iCloud for Windows gerekmez). Apple'ın resmi olmayan iCloud.com servislerini kullanır (rclone ve icloudpd ile aynı yol); Apple bunları değiştirirse bozulabilir. Gelişmiş Veri Koruması açıksa iPhone'da **iCloud Verilerine Web'den Eriş** açık olmalı. Çin hesapları (icloud.com.cn) desteklenmez.

## Veriler nerede

- Ayarlar: `%APPDATA%\CloudTide\config.json`
- Eşitleme durumu: `%LOCALAPPDATA%\cloudtide\`
- OneDrive oturumu: Windows Kimlik Bilgileri Yöneticisi (`cloudtide`)
- iCloud oturumu: `%LOCALAPPDATA%\cloudtide\icloud.session` (DPAPI ile şifreli)

Parolalar hiçbir yerde saklanmaz.

## Lisans

Henüz seçilmedi.
