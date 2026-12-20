# CloudTide

**OneDrive (kiÅŸisel ve iÅŸ) ve iCloud Drive iÃ§in, istediÄŸim an durdurabildiÄŸim bir Windows eÅŸitleme uygulamasÄ±.**

![CloudTide genel bakÄ±ÅŸ](docs/images/overview.png)

## Neden yazdÄ±m?

Uzun sÃ¼re hazÄ±r bir eÅŸitleme uygulamasÄ± kullandÄ±m. En bÃ¼yÃ¼k derdim, eÅŸitlemeyi **durduramamaktÄ±**: bÃ¼yÃ¼k bir yÃ¼kleme baÅŸladÄ±ÄŸÄ±nda ya bitmesini bekliyordum ya da uygulamayÄ± kapatÄ±yordum. BaÄŸlantÄ±m yavaÅŸken, toplantÄ±dayken ya da sadece o an aÄŸÄ± baÅŸka bir ÅŸeye ayÄ±rmak istediÄŸimde elimde bir dÃ¼ÄŸme yoktu.

CloudTide'Ä± bu yÃ¼zden yazdÄ±m. Burada duraklat dÃ¼ÄŸmesi gerÃ§ekten duraklatÄ±yor: aÄŸ trafiÄŸi o saniye kesiliyor, yarÄ±m kalan dosya kaldÄ±ÄŸÄ± yerden devam ediyor. Bunun Ã¼stÃ¼ne her gÃ¼n iÅŸime yarayacak ÅŸeyleri ekledim: hÄ±z sÄ±nÄ±rÄ±, eÅŸitleme saatleri, klasÃ¶r bazÄ±nda seÃ§im ve dosyalarÄ± diskte yer kaplamadan "online" tutabilmek.

Rust ve Tauri ile yazÄ±ldÄ±. Arka planda sessizce Ã§alÄ±ÅŸÄ±yor ve sistem tepsisinde duruyor.

## Ã–ne Ã§Ä±kanlar

- **GerÃ§ek duraklatma:** Duraklat, SÃ¼rdÃ¼r ve Durdur her an Ã§alÄ±ÅŸÄ±r; duraklatÄ±nca indirme ve gÃ¶nderme baÄŸlantÄ±larÄ± hemen kapanÄ±r. Uygulama kapanÄ±p aÃ§Ä±lsa bile aktarÄ±m kaldÄ±ÄŸÄ± yerden sÃ¼rer.
- **Ä°ki yÃ¶nlÃ¼ eÅŸitleme:** Bilgisayarda ve bulutta yapÄ±lan deÄŸiÅŸiklikler iki tarafa da geÃ§er. Bir dosya iki yerde birden deÄŸiÅŸtiyse iki sÃ¼rÃ¼m de korunur.
- **Silmeden Ã¶nce sorar:** Bilgisayardan bir dosya silindiÄŸinde buluttan da silinsin mi, yoksa online mÄ± kalsÄ±n, yoksa eÅŸitlemeden mi Ã§Ä±ksÄ±n diye sorar.
- **KapalÄ± / Online / Lokal:** Her klasÃ¶r, alt klasÃ¶r ve kÃ¶k dosya iÃ§in ayrÄ± ayrÄ± seÃ§ilir.
- **HÄ±z sÄ±nÄ±rÄ±:** Toplam ve hesap baÅŸÄ±na, gÃ¶nderme ve alma iÃ§in ayrÄ± ayrÄ±.
- **EÅŸitleme saatleri:** HaftalÄ±k gÃ¼n Ã— saat tablosu.
- **CanlÄ± hÄ±z grafiÄŸi**, sistem tepsisi menÃ¼sÃ¼, 3 tema ve 6 dil.
- **GÃ¼venli giriÅŸ:** OneDrive iÃ§in Microsoft'un kendi sayfasÄ±, iCloud iÃ§in Apple ID ve iki adÄ±mlÄ± doÄŸrulama. Parolalar hiÃ§bir yerde saklanmaz.

## Ekranlar ve ne iÅŸe yaradÄ±klarÄ±

### Genel BakÄ±ÅŸ

UygulamayÄ± aÃ§Ä±nca ilk gÃ¶rdÃ¼ÄŸÃ¼m yer (yukarÄ±daki gÃ¶rsel).

- **Durum kartÄ±:** O an ne yapÄ±ldÄ±ÄŸÄ±nÄ± gÃ¶sterir, Ã¶rneÄŸin hangi dosyanÄ±n yÃ¼zde kaÃ§ta olduÄŸunu. **Åimdi eÅŸitle** beklemeden yeni bir tur baÅŸlatÄ±r. **TÃ¼mÃ¼nÃ¼ duraklat** bÃ¼tÃ¼n hesaplarda aktarÄ±mÄ± o an keser; aynÄ± dÃ¼ÄŸme **SÃ¼rdÃ¼r**'e dÃ¶nÃ¼ÅŸÃ¼r.
- **BaÄŸlantÄ± hÄ±zÄ±:** Son iki dakikanÄ±n gÃ¶nderme (turuncu) ve alma (mavi) hÄ±zÄ±. SaÄŸ Ã¼stte geÃ§erli hÄ±z sÄ±nÄ±rlarÄ± yazar.
- **Hesap kartlarÄ±:** Her hesabÄ±n bu bilgisayardaki klasÃ¶rÃ¼, kotasÄ± ve kaÃ§ klasÃ¶rÃ¼nÃ¼n eÅŸitlendiÄŸi.
- **Etkinlik:** Ä°nen, giden ve silinen dosyalarÄ±n ve hatalarÄ±n gÃ¼nlÃ¼ÄŸÃ¼. BaÅŸlÄ±ÄŸÄ±na tÄ±klayÄ±nca aÃ§Ä±lÄ±p kapanÄ±r.
- **Alt Ã§ubuk:** AnlÄ±k durum ile toplam gÃ¶nderme ve alma hÄ±zÄ±. Onay bekleyen silme ya da yeni bir sÃ¼rÃ¼m olduÄŸunda burada bir dÃ¼ÄŸme Ã§Ä±kar.

### Sol menÃ¼

Genel BakÄ±ÅŸ, Ayarlar ve hesaplar burada. Bir hesabÄ±n yanÄ±nda dÃ¶nen oklar o hesabÄ±n ÅŸu an eÅŸitlendiÄŸini gÃ¶sterir. Sol alttaki **Â«** dÃ¼ÄŸmesi menÃ¼yÃ¼ yalnÄ±zca simgelere indirir; simgelerin Ã¼zerine gelince adlarÄ± gÃ¶rÃ¼nÃ¼r.

![DaraltÄ±lmÄ±ÅŸ menÃ¼, Siyah tema](docs/images/black-mini.png)

### Hesap sayfasÄ±: Genel

Bir hesaba tÄ±klayÄ±nca aÃ§Ä±lÄ±r. YalnÄ±zca o hesabÄ±n durumunu, hÄ±z grafiÄŸini, sÄ±nÄ±rlarÄ±nÄ± ve etkinlik gÃ¼nlÃ¼ÄŸÃ¼nÃ¼ gÃ¶sterir.

![Hesap sayfasÄ±, Genel sekmesi](docs/images/account-general.png)

### Hesap sayfasÄ±: KlasÃ¶rler

Neyin nasÄ±l eÅŸitleneceÄŸini burada seÃ§iyorum. Her satÄ±rda Ã¼Ã§ seÃ§enek var:

| SeÃ§enek | Ne olur? |
|---|---|
| **KapalÄ±** | Bu bilgisayara gelmez, bulutta kalÄ±r. |
| **Online** | Gezgin'de bulut simgesiyle gÃ¶rÃ¼nÃ¼r ama diskte yer kaplamaz; aÃ§tÄ±ÄŸÄ±m an iner. |
| **Lokal** | Her ÅŸey bu bilgisayarda da durur, internet olmadan da aÃ§Ä±lÄ±r. |

- Bir klasÃ¶rÃ¼n seÃ§imi iÃ§indeki her ÅŸeye geÃ§er. Alt klasÃ¶rleri **â€º** okuyla aÃ§Ä±p ayrÄ± ayrÄ± deÄŸiÅŸtirebilirim; Ã¶rneÄŸin "Projeler" Lokal'ken iÃ§indeki "Mobil Uygulama" KapalÄ± olabilir.
- **KÃ¶k klasÃ¶rdeki dosyalar** satÄ±rÄ±nÄ± aÃ§Ä±nca dosyalar tek tek listelenir. Gezgin'deki gibi **Shift** ile aralÄ±k, **Ctrl** ile tek tek seÃ§ebilirim. SeÃ§ili dosyalardan birinin ayarÄ±nÄ± deÄŸiÅŸtirince hepsi birlikte deÄŸiÅŸir.

![KlasÃ¶r seÃ§imi](docs/images/account-folders.png)

### Hesap sayfasÄ±: Ayarlar

- **Depolama:** HesabÄ±n kotasÄ±.
- **Bu bilgisayardaki klasÃ¶r:** HesabÄ±n eÅŸitlendiÄŸi yer. **AÃ§** Gezgin'de aÃ§ar, **DeÄŸiÅŸtirâ€¦** baÅŸka bir klasÃ¶re taÅŸÄ±r.
- **HÄ±z sÄ±nÄ±rÄ±:** YalnÄ±zca bu hesap iÃ§in. Genel Ayarlar'daki toplam sÄ±nÄ±r da ayrÄ±ca geÃ§erlidir.
- **Hesap:** **Yeniden oturum aÃ§** (Ã¶rneÄŸin parolam deÄŸiÅŸtiyse) ve **Oturumu kapat**. Oturum kapatÄ±lÄ±nca bilgisayardaki dosyalara dokunulmaz.

![Hesap ayarlarÄ±](docs/images/account-settings.png)

### Ayarlar

![Ayarlar](docs/images/settings.png)

- **EÅŸitleme:** DeÄŸiÅŸikliklerin ne sÄ±klÄ±kla denetleneceÄŸi, Windows aÃ§Ä±lÄ±nca baÅŸlama ve baÅŸlarken pencereyi aÃ§madan tepside bekleme.
- **Toplam hÄ±z sÄ±nÄ±rÄ±:** BÃ¼tÃ¼n hesaplar iÃ§in gÃ¶nderme ve alma sÄ±nÄ±rÄ±. HazÄ±r deÄŸerler var (1â€“50 MB/sn, 50â€“900 KB/sn); istenen deÄŸer **Manuelâ€¦** ile de yazÄ±labilir. DeÄŸiÅŸiklik sÃ¼ren aktarÄ±ma hemen uygulanÄ±r.
- **Zamanlama:** "YalnÄ±zca belirli saatlerde eÅŸitle" aÃ§Ä±kken tablodaki dolu saatlerde eÅŸitleme serbest olur. Saat dÄ±ÅŸÄ±nda aktarÄ±mlar duraklar, saat gelince kaldÄ±ÄŸÄ± yerden sÃ¼rer. Tabloyu fareyle sÃ¼rÃ¼kleyerek boyuyorum. GÃ¼n adÄ±na tÄ±klayÄ±nca o gÃ¼nÃ¼n tamamÄ±, saat baÅŸlÄ±ÄŸÄ±na tÄ±klayÄ±nca o saat her gÃ¼n iÃ§in deÄŸiÅŸir. HazÄ±r ÅŸablonlar: Her zaman, Geceleri, Mesai dÄ±ÅŸÄ±nda, YalnÄ±zca hafta sonu.
- **GÃ¶rÃ¼nÃ¼m:** Dil (English, TÃ¼rkÃ§e, Deutsch, FranÃ§ais, Italiano, PortuguÃªs), tema (Dark Fusion, AÃ§Ä±k, Siyah) ve menÃ¼ simgelerinin boyutu.
- **GÃ¼ncellemeler:** GÃ¼nde bir kez yeni sÃ¼rÃ¼m denetimi ve sÃ¼rÃ¼m bilgisi. Yeni sÃ¼rÃ¼m bulununca kurmadan Ã¶nce sorar.

![Zamanlama ve gÃ¶rÃ¼nÃ¼m](docs/images/settings-schedule.png)

### Bilgisayardan silinen dosyalar

Bilgisayardan bir dosya sildiÄŸimde CloudTide onu buluttan hemen silmez, Ã¶nce sorar:

- **Her iki yerden sil:** Buluttan da silinir ve bulutun Ã§Ã¶p kutusuna gider; oradan geri alÄ±nabilir.
- **YalnÄ±zca bilgisayardan sil:** ArdÄ±ndan ikinci bir soru gelir:
  - **Online kalsÄ±n:** Dosya bulut simgesiyle geri gelir ve yer kaplamaz.
  - **EÅŸitlemeden Ã§Ä±kar:** Dosya bulutta kalÄ±r, bu bilgisayarda gÃ¶rÃ¼nmez.
- **Sonra karar ver:** Dosyalar bekler. Alt Ã§ubuktaki turuncu dÃ¼ÄŸmeyle soru yeniden aÃ§Ä±lÄ±r.

![Silme sorusu](docs/images/delete-dialog.png)

Bir gÃ¼venlik kuralÄ± daha var: hesabÄ±n yerel klasÃ¶rÃ¼ tamamen boÅŸsa ya da hiÃ§ yoksa (Ã¶rneÄŸin disk takÄ±lÄ± deÄŸilse) CloudTide bunu "her ÅŸey silindi" diye yorumlamaz ve buluttan hiÃ§bir ÅŸey silmez.

### Kurulum yardÄ±mcÄ±sÄ±

Ä°lk aÃ§Ä±lÄ±ÅŸta adÄ±m adÄ±m ÅŸunlarÄ± seÃ§tirir: dosyalarÄ±n duracaÄŸÄ± ana klasÃ¶r, eklenecek hesap, oturum aÃ§ma ve eÅŸitlenecek klasÃ¶rler. Sonradan sol menÃ¼deki **Hesap ekle** ile yeniden aÃ§Ä±lÄ±r.

![Kurulum yardÄ±mcÄ±sÄ±](docs/images/wizard.png)

### Sistem tepsisi

Pencereyi kapatÄ±nca CloudTide kapanmaz, tepside eÅŸitlemeye devam eder. Tepsi simgesine saÄŸ tÄ±klayÄ±nca ÅŸunlar Ã§Ä±kar: **DriveSync'i aÃ§**, **Duraklat / SÃ¼rdÃ¼r**, **Åimdi eÅŸitle**, **HÄ±z sÄ±nÄ±rÄ±** (SÄ±nÄ±rsÄ±z, 1â€“50 MB/sn) ve **Ã‡Ä±kÄ±ÅŸ**. UygulamayÄ± gerÃ§ekten kapatmanÄ±n tek yolu Ã‡Ä±kÄ±ÅŸ'tÄ±r.

### Temalar

Dark Fusion (varsayÄ±lan), AÃ§Ä±k ve Siyah.

![AÃ§Ä±k tema](docs/images/light.png)

## Kurulum

[Releases](https://github.com/Elidroth/CloudTide/releases/latest) sayfasÄ±ndan `CloudTide_<sÃ¼rÃ¼m>_x64-setup.exe` dosyasÄ±nÄ± indirip Ã§alÄ±ÅŸtÄ±rÄ±n. YÃ¶netici izni gerekmez; uygulama kullanÄ±cÄ± klasÃ¶rÃ¼ne kurulur.

Kurulu CloudTide gÃ¼nde bir kez yeni sÃ¼rÃ¼m arar. Yeni sÃ¼rÃ¼m bulununca alt Ã§ubukta bildirim Ã§Ä±kar; **GÃ¼ncelle**'ye basÄ±nca imzasÄ± doÄŸrulanÄ±p kurulur ve uygulama yeniden baÅŸlar. YarÄ±m kalan aktarÄ±mlar kaldÄ±ÄŸÄ± yerden sÃ¼rer.

**KaldÄ±rma:** KaldÄ±rÄ±cÄ±, CloudTide verilerinin de silinip silinmeyeceÄŸini sorar. **Evet** derseniz ayarlar, OneDrive ve iCloud giriÅŸleri ve eÅŸitleme kayÄ±tlarÄ± silinir; yeniden kurunca oturum aÃ§manÄ±z gerekir. EÅŸitlenen dosyalarÄ±nÄ±z her iki durumda da silinmez.

## Derleme

Gerekenler: Rust (stable), Windows 10/11 (WebView2 Windows 11'de hazÄ±r gelir).

```
cargo run -p cloudtide-app      # uygulama
cargo test                      # testler
```

Kurulum paketi iÃ§in Tauri CLI gerekir: `cargo install tauri-cli --version "^2" --locked`.

```
cd crates/cloudtide-app
cargo tauri build               # target/release/bundle/nsis/*-setup.exe
```

Beta paketi: `powershell -File scripts\build-beta.ps1`. SÃ¼rÃ¼mÃ¼ derleme anÄ±na gÃ¶re `0.1.0-beta.<yyyyMMddHHmm>` yapar (uygulamada `0.1b Â· tarih saat` gÃ¶rÃ¼nÃ¼r) ve kurulum dosyasÄ±nÄ± `dist\CloudTide_0.1b_<tarih-saat>\` klasÃ¶rÃ¼ne koyar.

### Yeni sÃ¼rÃ¼m yayÄ±nlama

GÃ¼ncellemeler bir imzalama anahtarÄ±yla imzalanÄ±r ve uygulama yalnÄ±zca bu anahtarla imzalanmÄ±ÅŸ sÃ¼rÃ¼mleri kurar. AÃ§Ä±k anahtar `tauri.conf.json` iÃ§indedir; gizli anahtar depoda **yoktur**.

1. **Bir kez:** `cargo tauri signer generate -w %USERPROFILE%\.tauri\cloudtide.key` komutunu Ã§alÄ±ÅŸtÄ±rÄ±n ve Ã§Ä±kan aÃ§Ä±k anahtarÄ± `tauri.conf.json â†’ plugins.updater.pubkey` alanÄ±na yazÄ±n. Gizli anahtarÄ± GitHub deposunun **Settings â†’ Secrets â†’ Actions** bÃ¶lÃ¼mÃ¼ne `TAURI_SIGNING_PRIVATE_KEY` olarak ekleyin (parola verdiyseniz `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` olarak da). AnahtarÄ± kaybederseniz kurulu sÃ¼rÃ¼mler bir daha gÃ¼ncellenemez.
2. **Her sÃ¼rÃ¼mde:** KÃ¶k `Cargo.toml`'daki `version` deÄŸerini artÄ±rÄ±p commit'leyin, sonra aynÄ± sÃ¼rÃ¼mle bir etiket gÃ¶nderin: `git tag v0.2.0 && git push origin v0.2.0`. `.github/workflows/release.yml` kurulum paketini derler, imzalar ve `latest.json` ile birlikte yayÄ±nlar.

GÃ¼ncelleme adresi `tauri.conf.json â†’ plugins.updater.endpoints` alanÄ±ndadÄ±r; projeyi Ã§atallayanlar buraya kendi depolarÄ±nÄ± yazmalÄ±dÄ±r. Depo gizliyse sÃ¼rÃ¼mler indirilemez ve otomatik gÃ¼ncelleme Ã§alÄ±ÅŸmaz.

## OneDrive giriÅŸi

Uygulamada **Oturum aÃ§**'a basÄ±n; Microsoft'un giriÅŸ sayfasÄ± tarayÄ±cÄ±da aÃ§Ä±lÄ±r. ParolanÄ±z yalnÄ±zca Microsoft'a gider.

CloudTide kendi Azure uygulama kaydÄ±yla gelir (client ID gizli bir bilgi deÄŸildir). Projeyi Ã§atallayÄ±p daÄŸÄ±tÄ±yorsanÄ±z kendi kaydÄ±nÄ±zÄ± kullanÄ±n:

1. portal.azure.com â†’ **App registrations â†’ New registration**
2. Supported account types: **Accounts in any organizational directory and personal Microsoft accounts**
3. **Authentication â†’ Add a platform â†’ Mobile and desktop applications** â†’ `http://localhost`
4. **Authentication â†’ Allow public client flows: Yes**
5. **API permissions**: Microsoft Graph â†’ `Files.ReadWrite`, `offline_access` (delegated)
6. **Application (client) ID** deÄŸerini `CLOUDTIDE_CLIENT_ID` ortam deÄŸiÅŸkeniyle verin.

## iCloud Drive

Apple ID ile doÄŸrudan baÄŸlanÄ±r; iCloud for Windows gerekmez. Apple'Ä±n resmi olmayan iCloud.com servislerini kullanÄ±r (rclone ve icloudpd de aynÄ± yolu kullanÄ±yor), bu yÃ¼zden Apple bu servisleri deÄŸiÅŸtirirse baÄŸlantÄ± bozulabilir. GeliÅŸmiÅŸ Veri KorumasÄ± aÃ§Ä±ksa iPhone'da **iCloud Verilerine Web'den EriÅŸ** ayarÄ± aÃ§Ä±k olmalÄ±. Ã‡in hesaplarÄ± (icloud.com.cn) desteklenmez.

## Veriler nerede

- Ayarlar: `%APPDATA%\CloudTide\config.json`
- EÅŸitleme durumu: `%LOCALAPPDATA%\cloudtide\`
- OneDrive oturumu: Windows Kimlik Bilgileri YÃ¶neticisi (`cloudtide`)
- iCloud oturumu: `%LOCALAPPDATA%\cloudtide\icloud.session` (DPAPI ile ÅŸifreli)

Parolalar hiÃ§bir yerde saklanmaz.

## Durum

Proje beta aÅŸamasÄ±nda ve ÅŸu an kendi bilgisayarÄ±mda deniyorum. Hata bulursanÄ±z ya da bir Ã¶neriniz varsa issue aÃ§abilirsiniz.

## Lisans

HenÃ¼z seÃ§ilmedi.
