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

## Derleme

Gerekenler: Rust (stable), Windows 10/11 (WebView2 Windows 11'de hazır gelir).

```
cargo run -p cloudtide-app      # uygulama
cargo test                      # testler
```

## OneDrive: Azure uygulama kaydı

OneDrive girişi için kendi (ücretsiz) Azure uygulama kaydınız gerekir; uygulamada gömülü bir kimlik yoktur.

1. portal.azure.com → **App registrations → New registration**
2. Supported account types: **Accounts in any organizational directory and personal Microsoft accounts**
3. **Authentication → Add a platform → Mobile and desktop applications** → `http://localhost`
4. **Authentication → Allow public client flows: Yes**
5. **API permissions**: Microsoft Graph → `Files.ReadWrite`, `offline_access` (delegated)
6. **Overview** sayfasındaki **Application (client) ID**'yi uygulamada **Ayarlar → Microsoft uygulama kaydı** alanına yapıştırın (ya da `CLOUDTIDE_CLIENT_ID` ortam değişkeniyle verin).

Client secret gerekmez; oluşturmayın.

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
