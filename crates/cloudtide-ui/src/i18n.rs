//! Interface languages. The Turkish text is the key; each entry lists
//! [English, Deutsch, Français, Italiano, Português]. {name} marks a value.
use std::collections::HashMap;
use std::sync::LazyLock;

pub const LANGS: [(&str, &str); 6] =
    [("en", "English"), ("tr", "Türkçe"), ("de", "Deutsch"), ("fr", "Français"), ("it", "Italiano"), ("pt", "Português")];

/// Monday first.
pub fn day_names(lang: &str) -> [&'static str; 7] {
    match lang {
        "tr" => ["Pzt", "Sal", "Çar", "Per", "Cum", "Cmt", "Paz"],
        "de" => ["Mo", "Di", "Mi", "Do", "Fr", "Sa", "So"],
        "fr" => ["Lun", "Mar", "Mer", "Jeu", "Ven", "Sam", "Dim"],
        "it" => ["Lun", "Mar", "Mer", "Gio", "Ven", "Sab", "Dom"],
        "pt" => ["Seg", "Ter", "Qua", "Qui", "Sex", "Sáb", "Dom"],
        _ => ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"],
    }
}

/// The text in `lang`, or None when the key is unknown.
fn lookup(lang: &str, tr: &str) -> Option<&'static str> {
    static MAP: LazyLock<HashMap<&str, usize>> = LazyLock::new(|| TEXT.iter().enumerate().map(|(i, t)| (t.0, i)).collect());
    let (key, cols) = &TEXT[*MAP.get(tr)?];
    Some(match lang {
        "tr" => key,
        "de" => cols[1],
        "fr" => cols[2],
        "it" => cols[3],
        "pt" => cols[4],
        _ => cols[0],
    })
}

pub fn t(lang: &str, tr: &str) -> String {
    lookup(lang, tr).unwrap_or(tr).to_string()
}

/// `t` with values: `{name}` becomes the value given for `name`.
pub fn tv(lang: &str, tr: &str, vars: &[(&str, &str)]) -> String {
    vars.iter().fold(t(lang, tr), |s, (k, v)| s.replace(&format!("{{{k}}}"), v))
}

/// Splits "<account>: <text>"; the engine starts its lines with the account.
pub fn split_label(line: &str) -> (Option<&str>, &str) {
    match line.split_once(": ") {
        Some((l @ ("OneDrive" | "OneDrive İş" | "iCloud"), rest)) => (Some(l), rest),
        _ => (None, line),
    }
}

/// An engine line ("OneDrive: İndirildi: a.txt") in the chosen language.
/// A line no pattern knows is shown as it came.
pub fn te(lang: &str, line: &str) -> String {
    if lang == "tr" {
        return line.into();
    }
    let (label, text) = split_label(line);
    let out = lookup(lang, text).map(str::to_string).or_else(|| engine(lang, text)).unwrap_or_else(|| text.into());
    match label {
        Some(l) => format!("{}: {out}", t(lang, l)),
        None => out,
    }
}

fn engine(lang: &str, s: &str) -> Option<String> {
    // "OneDrive'daki" / "iCloud'dan": the name without its Turkish ending
    let name = |x: &str| x.rsplit_once('\'').map_or(x, |(n, _)| n).to_string();
    // start of the engine's line -> key; the rest of the line is the value
    const AFTER: [(&str, &str, &str); 13] = [
        ("Güncelleme indiriliyor: ", "Güncelleme indiriliyor: {v}", "v"),
        ("Yeni sürüm var: ", "Yeni sürüm var: {v}", "v"),
        ("İsteğe bağlı olarak eklendi: ", "Online olarak eklendi: {p}", "p"),
        ("Yer açıldı (isteğe bağlı): ", "Yer açıldı (online): {p}", "p"),
        ("Gönderiliyor: ", "Gönderiliyor: {p}", "p"),
        ("İndiriliyor: ", "İndiriliyor: {p}", "p"),
        ("İndirildi: ", "İndirildi: {p}", "p"),
        ("Gönderildi: ", "Gönderildi: {p}", "p"),
        ("Bu bilgisayardan silindi (geri dönüşüm kutusunda): ", "Bu bilgisayardan silindi (geri dönüşüm kutusunda): {p}", "p"),
        ("Çakışma: iki tarafta da değişmiş, ikisi de korundu → ", "Çakışma: iki tarafta da değişmiş, ikisi de korundu → {p}", "p"),
        ("HATA ", "HATA {e}", "e"),
        ("eşitleme yapılamadı: ", "eşitleme yapılamadı: {e}", "e"),
        ("Hız sınırı: ", "Hız sınırı: {n} MB/sn", "n"),
    ];
    for (start, key, var) in AFTER {
        if let Some(rest) = s.strip_prefix(start) {
            return Some(tv(lang, key, &[(var, rest.strip_suffix(" MB/sn").filter(|_| var == "n").unwrap_or(rest))]));
        }
    }
    // "<n> dosya ..."
    if let Some((n, rest)) = s.split_once(' ').filter(|(n, _)| n.parse::<u64>().is_ok()) {
        let key = match rest {
            "dosya bu bilgisayardan silindi, ne yapılacağı soruluyor" => "Bu bilgisayardan silindi, soruluyor: {n} dosya".to_string(),
            _ => format!("{{n}} {rest}"),
        };
        return lookup(lang, &key).map(|_| tv(lang, &key, &[("n", n)]));
    }
    if let Some((x, p)) = s.split_once(" silindi (çöp kutusunda): ") {
        return Some(tv(lang, "{x} içinden silindi (çöp kutusunda): {p}", &[("x", &name(x)), ("p", p)]));
    }
    if let Some((x, rest)) = s.split_once(" değişiklikler alınıyor") {
        return Some(match rest.strip_prefix(" (").and_then(|r| r.strip_suffix(" öğe)")) {
            Some(n) => tv(lang, "{x} içindeki değişiklikler alınıyor ({n} öğe)", &[("x", &name(x)), ("n", n)]),
            None => tv(lang, "{x} içindeki değişiklikler alınıyor", &[("x", &name(x))]),
        });
    }
    let parts = s.strip_prefix("eşitleme bitti (")?.strip_suffix(')')?;
    let parts: Vec<String> = parts.split(", ").map(|p| engine(lang, p).unwrap_or_else(|| p.into())).collect();
    Some(tv(lang, "eşitleme bitti ({x})", &[("x", &parts.join(", "))]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engine_lines() {
        for (tr, en) in [
            ("OneDrive: İndirildi: a: b.txt", "OneDrive: Downloaded: a: b.txt"),
            ("OneDrive İş: OneDrive'daki değişiklikler alınıyor (12 öğe)", "OneDrive Work: Getting changes from OneDrive (12 items)"),
            ("iCloud: iCloud'daki değişiklikler alınıyor", "iCloud: Getting changes from iCloud"),
            ("iCloud: iCloud'dan silindi (çöp kutusunda): x", "iCloud: Deleted from iCloud (in its trash): x"),
            ("OneDrive: eşitleme bitti (3 indirildi, 1 hata)", "OneDrive: sync finished (3 downloaded, 1 errors)"),
            ("2 dosya buluttan da silinecek", "2 files will be deleted from the cloud too"),
            ("Hız sınırı: 5 MB/sn", "Speed limit: 5 MB/s"),
            ("Yerel klasör taranıyor", "Scanning the local folder"),
            ("bilinmeyen satır", "bilinmeyen satır"),
        ] {
            assert_eq!(te("en", tr), en);
            assert_eq!(te("tr", tr), tr);
        }
    }

    #[test]
    fn every_translation_keeps_its_placeholders() {
        let marks = |s: &str| {
            let mut m: Vec<String> = s.split('{').skip(1).filter_map(|p| p.split_once('}')).map(|p| p.0.to_string()).collect();
            m.sort();
            m
        };
        for (key, cols) in TEXT {
            for c in cols {
                assert_eq!(marks(key), marks(c), "{key}");
            }
        }
    }
}

#[rustfmt::skip]
const TEXT: &[(&str, [&str; 5])] = &[
    ("{x} içindeki değişiklikler alınıyor ({n} öğe)", ["Getting changes from {x} ({n} items)", "Änderungen von {x} werden abgerufen ({n} Elemente)", "Récupération des modifications de {x} ({n} éléments)", "Recupero delle modifiche da {x} ({n} elementi)", "Obtendo alterações de {x} ({n} itens)"]),
    ("{n} silinen dosya onay bekliyor", ["{n} deleted files waiting for you", "{n} gelöschte Dateien warten auf Sie", "{n} fichiers supprimés en attente", "{n} file eliminati in attesa", "{n} arquivos excluídos aguardando"]),
    ("ve {n} dosya daha", ["and {n} more files", "und {n} weitere Dateien", "et {n} autres fichiers", "e altri {n} file", "e mais {n} arquivos"]),
    ("Yalnızca bilgisayardan sil", ["Delete from this computer only", "Nur von diesem Computer löschen", "Supprimer seulement de cet ordinateur", "Elimina solo da questo computer", "Excluir só deste computador"]),
    ("Bulutta kalır.", ["It stays in the cloud.", "Bleibt in der Cloud.", "Il reste dans le cloud.", "Resta nel cloud.", "Fica na nuvem."]),
    ("Her iki yerden sil", ["Delete from both places", "An beiden Orten löschen", "Supprimer des deux côtés", "Elimina da entrambi", "Excluir dos dois lugares"]),
    ("{name} içinden de silinir; bulutun çöp kutusundan geri alınabilir.", ["Also deleted from {name}; it can be restored from the cloud's recycle bin.", "Wird auch aus {name} gelöscht; aus dem Papierkorb der Cloud wiederherstellbar.", "Aussi supprimé de {name} ; récupérable dans la corbeille du cloud.", "Eliminato anche da {name}; recuperabile dal cestino del cloud.", "Também excluído do {name}; pode ser restaurado da lixeira da nuvem."]),
    ("Online kalsın", ["Keep it online", "Online behalten", "Garder en ligne", "Mantieni online", "Manter online"]),
    ("Gezgin'de bulut simgesiyle görünür, yer kaplamaz; açınca iner.", ["Shows in Explorer with a cloud icon, takes no space; downloads when opened.", "Erscheint im Explorer mit Wolkensymbol, belegt keinen Platz; wird beim Öffnen geladen.", "Visible dans l'Explorateur avec une icône de nuage, sans occuper d'espace ; téléchargé à l'ouverture.", "Visibile in Esplora file con l'icona nuvola, non occupa spazio; si scarica all'apertura.", "Aparece no Explorer com ícone de nuvem, sem ocupar espaço; baixa ao abrir."]),
    ("Eşitlemeden çıkar", ["Stop syncing it", "Nicht mehr synchronisieren", "Ne plus synchroniser", "Non sincronizzare più", "Parar de sincronizar"]),
    ("Bulutta kalır, bu bilgisayarda görünmez.", ["Stays in the cloud, no longer shown on this computer.", "Bleibt in der Cloud, auf diesem Computer nicht mehr sichtbar.", "Reste dans le cloud, n'apparaît plus sur cet ordinateur.", "Resta nel cloud, non compare più su questo computer.", "Fica na nuvem, não aparece mais neste computador."]),
    ("Bu bilgisayardan silinen dosyalar", ["Files deleted from this computer", "Von diesem Computer gelöschte Dateien", "Fichiers supprimés de cet ordinateur", "File eliminati da questo computer", "Arquivos excluídos deste computador"]),
    ("{name} · {n} dosya. Seçiminize göre davranılacak.", ["{name} · {n} files. CloudTide will do what you choose.", "{name} · {n} Dateien. CloudTide richtet sich nach Ihrer Wahl.", "{name} · {n} fichiers. CloudTide suivra votre choix.", "{name} · {n} file. CloudTide seguirà la tua scelta.", "{name} · {n} arquivos. O CloudTide seguirá sua escolha."]),
    ("Geri", ["Back", "Zurück", "Retour", "Indietro", "Voltar"]),
    ("Sonra karar ver", ["Decide later", "Später entscheiden", "Décider plus tard", "Decidi dopo", "Decidir depois"]),
    ("Bu bilgisayardan silindi, soruluyor: {n} dosya", ["Deleted on this computer, asking what to do: {n} files", "Auf diesem Computer gelöscht, Rückfrage: {n} Dateien", "Supprimés sur cet ordinateur, question posée : {n} fichiers", "Eliminati su questo computer, in attesa di risposta: {n} file", "Excluídos neste computador, aguardando resposta: {n} arquivos"]),
    ("{n} dosya buluttan da silinecek", ["{n} files will be deleted from the cloud too", "{n} Dateien werden auch in der Cloud gelöscht", "{n} fichiers seront aussi supprimés du cloud", "{n} file verranno eliminati anche dal cloud", "{n} arquivos serão excluídos também da nuvem"]),
    ("{n} dosya yalnızca bu bilgisayardan silindi, online kalıyor", ["{n} files deleted from this computer only, kept online", "{n} Dateien nur auf diesem Computer gelöscht, bleiben online", "{n} fichiers supprimés de cet ordinateur seulement, gardés en ligne", "{n} file eliminati solo da questo computer, restano online", "{n} arquivos excluídos só deste computador, mantidos online"]),
    ("{n} dosya eşitlemeden çıkarıldı, bulutta kalıyor", ["{n} files no longer synced, kept in the cloud", "{n} Dateien nicht mehr synchronisiert, bleiben in der Cloud", "{n} fichiers plus synchronisés, gardés dans le cloud", "{n} file non più sincronizzati, restano nel cloud", "{n} arquivos não sincronizados mais, mantidos na nuvem"]),
    ("Güncelleme indiriliyor: {v}", ["Downloading update: {v}", "Update wird geladen: {v}", "Téléchargement de la mise à jour : {v}", "Download dell'aggiornamento: {v}", "Baixando atualização: {v}"]),
    ("Yeni sürüm var: {v}", ["New version available: {v}", "Neue Version verfügbar: {v}", "Nouvelle version disponible : {v}", "Nuova versione disponibile: {v}", "Nova versão disponível: {v}"]),
    ("Güncellemeler", ["Updates", "Updates", "Mises à jour", "Aggiornamenti", "Atualizações"]),
    ("Otomatik denetle", ["Check automatically", "Automatisch prüfen", "Vérifier automatiquement", "Controlla automaticamente", "Verificar automaticamente"]),
    ("Günde bir kez yeni sürüm olup olmadığına bakar; kurmadan önce sorar.", ["Looks for a new version once a day; asks before installing.", "Sucht einmal täglich nach einer neuen Version; fragt vor der Installation.", "Recherche une nouvelle version une fois par jour ; demande avant d'installer.", "Cerca una nuova versione una volta al giorno; chiede prima di installare.", "Procura uma nova versão uma vez por dia; pergunta antes de instalar."]),
    ("Sürüm {v}", ["Version {v}", "Version {v}", "Version {v}", "Versione {v}", "Versão {v}"]),
    ("Yeni sürüm hazır: {v}", ["New version ready: {v}", "Neue Version bereit: {v}", "Nouvelle version prête : {v}", "Nuova versione pronta: {v}", "Nova versão pronta: {v}"]),
    ("Yeni sürümler GitHub'dan imzalı olarak indirilir.", ["New versions are downloaded signed from GitHub.", "Neue Versionen werden signiert von GitHub geladen.", "Les nouvelles versions sont téléchargées signées depuis GitHub.", "Le nuove versioni vengono scaricate firmate da GitHub.", "As novas versões são baixadas assinadas do GitHub."]),
    ("Güncelle ve yeniden başlat", ["Update and restart", "Aktualisieren und neu starten", "Mettre à jour et redémarrer", "Aggiorna e riavvia", "Atualizar e reiniciar"]),
    ("Güncellemeleri denetle", ["Check for updates", "Nach Updates suchen", "Rechercher des mises à jour", "Controlla aggiornamenti", "Verificar atualizações"]),
    ("CloudTide güncel", ["CloudTide is up to date", "CloudTide ist aktuell", "CloudTide est à jour", "CloudTide è aggiornato", "O CloudTide está atualizado"]),
    ("Güncelleme denetlenemedi: {e}", ["Could not check for updates: {e}", "Updates konnten nicht geprüft werden: {e}", "Impossible de vérifier les mises à jour : {e}", "Impossibile controllare gli aggiornamenti: {e}", "Não foi possível verificar atualizações: {e}"]),
    ("Güncelleme indiriliyor…", ["Downloading update…", "Update wird geladen…", "Téléchargement de la mise à jour…", "Download dell'aggiornamento…", "Baixando atualização…"]),
    ("Güncelleme kurulamadı: {e}", ["Could not install the update: {e}", "Update konnte nicht installiert werden: {e}", "Impossible d'installer la mise à jour : {e}", "Impossibile installare l'aggiornamento: {e}", "Não foi possível instalar a atualização: {e}"]),
    ("Yeni sürüm {v} · Güncelle", ["New version {v} · Update", "Neue Version {v} · Aktualisieren", "Nouvelle version {v} · Mettre à jour", "Nuova versione {v} · Aggiorna", "Nova versão {v} · Atualizar"]),
    ("Destek ol", ["Support", "Unterstützen", "Soutenir", "Sostieni", "Apoiar"]),
    ("CloudTide'a destek ol", ["Support CloudTide", "CloudTide unterstützen", "Soutenir CloudTide", "Sostieni CloudTide", "Apoie o CloudTide"]),
    ("CloudTide'ı boş zamanlarımda, eşitlemeyi istediğim an durdurabilmek için geliştiriyorum. Reklam yok, abonelik yok, verilerinizi kimseyle paylaşmıyor.", ["I build CloudTide in my spare time so that syncing can be paused whenever I want. No ads, no subscription, and it shares your data with no one.", "Ich entwickle CloudTide in meiner Freizeit, damit sich die Synchronisierung jederzeit anhalten lässt. Keine Werbung, kein Abo, und Ihre Daten werden mit niemandem geteilt.", "Je développe CloudTide sur mon temps libre pour pouvoir suspendre la synchronisation quand je veux. Pas de publicité, pas d'abonnement, et vos données ne sont partagées avec personne.", "Sviluppo CloudTide nel tempo libero per poter mettere in pausa la sincronizzazione quando voglio. Niente pubblicità, niente abbonamento, e i tuoi dati non vengono condivisi con nessuno.", "Desenvolvo o CloudTide no meu tempo livre para poder pausar a sincronização quando quiser. Sem anúncios, sem assinatura, e seus dados não são compartilhados com ninguém."]),
    ("İşinize yaradıysa bir kahve ısmarlayarak destek olabilirsiniz. Her destek yeni özelliklere ve daha fazla bulut hizmetine zaman ayırmamı sağlıyor.", ["If it helps you, you can support it by buying me a coffee. Every bit of support gives me time for new features and more cloud services.", "Wenn es Ihnen hilft, können Sie mich mit einem Kaffee unterstützen. Jede Unterstützung schenkt mir Zeit für neue Funktionen und weitere Cloud-Dienste.", "S'il vous est utile, vous pouvez me soutenir en m'offrant un café. Chaque soutien me donne du temps pour de nouvelles fonctions et d'autres services cloud.", "Se ti è utile, puoi sostenermi offrendomi un caffè. Ogni supporto mi dà tempo per nuove funzioni e altri servizi cloud.", "Se ele te ajuda, você pode apoiar me pagando um café. Cada apoio me dá tempo para novos recursos e mais serviços de nuvem."]),
    ("Teşekkürler, iyi ki varsınız!", ["Thank you, it means a lot!", "Danke, das bedeutet mir viel!", "Merci, ça compte beaucoup !", "Grazie, significa molto!", "Obrigado, significa muito!"]),
    ("Belki sonra", ["Maybe later", "Vielleicht später", "Peut-être plus tard", "Forse più tardi", "Talvez depois"]),
    ("Bir kahve ısmarla", ["Buy me a coffee", "Spendier mir einen Kaffee", "Offrez-moi un café", "Offrimi un caffè", "Pague-me um café"]),
    ("Bu bilgisayara gelmez, bulutta kalır.", ["Not on this PC, stays in the cloud.", "Nicht auf diesem PC, bleibt in der Cloud.", "Absent de ce PC, reste dans le cloud.", "Non su questo PC, resta nel cloud.", "Não fica neste PC, fica na nuvem."]),
    ("Gezgin'de görünür ama yer kaplamaz; açınca iner.", ["Shown in Explorer without using space; downloads when opened.", "Im Explorer sichtbar, ohne Speicher zu belegen; wird beim Öffnen geladen.", "Visible dans l'Explorateur sans occuper d'espace ; téléchargé à l'ouverture.", "Visibile in Esplora file senza occupare spazio; si scarica all'apertura.", "Aparece no Explorador sem ocupar espaço; baixa ao abrir."]),
    ("Bu bilgisayarda da durur, internet olmadan açılır.", ["Kept on this PC too, opens offline.", "Auch auf diesem PC, öffnet offline.", "Aussi sur ce PC, s'ouvre hors ligne.", "Anche su questo PC, si apre offline.", "Também neste PC, abre offline."]),
    ("Simge durumuna küçült", ["Minimize", "Minimieren", "Réduire", "Riduci a icona", "Minimizar"]),
    ("Ekranı kapla", ["Maximize", "Maximieren", "Agrandir", "Ingrandisci", "Maximizar"]),
    ("Önceki boyut", ["Restore", "Wiederherstellen", "Restaurer", "Ripristina", "Restaurar"]),
    ("Tepsiye gizle", ["Hide to tray", "In den Infobereich", "Masquer dans la zone de notification", "Nascondi nell'area di notifica", "Ocultar na bandeja"]),
    ("Ayarlar", ["Settings", "Einstellungen", "Paramètres", "Impostazioni", "Definições"]),
    ("Bağlı değil", ["Not connected", "Nicht verbunden", "Non connecté", "Non connesso", "Não ligado"]),
    ("Hesap ekle", ["Add account", "Konto hinzufügen", "Ajouter un compte", "Aggiungi account", "Adicionar conta"]),
    ("OneDrive İş", ["OneDrive Work", "OneDrive Arbeit", "OneDrive Pro", "OneDrive Lavoro", "OneDrive Trabalho"]),
    ("{used} / {total} kullanılıyor", ["{used} of {total} used", "{used} von {total} belegt", "{used} sur {total} utilisés", "{used} di {total} in uso", "{used} de {total} usados"]),
    ("{n} klasör eşitlemede", ["{n} folders syncing", "{n} Ordner werden synchronisiert", "{n} dossiers synchronisés", "{n} cartelle in sincronizzazione", "{n} pastas a sincronizar"]),
    ("Sınır: ↑ {up} · ↓ {down}", ["Limit: ↑ {up} · ↓ {down}", "Limit: ↑ {up} · ↓ {down}", "Limite : ↑ {up} · ↓ {down}", "Limite: ↑ {up} · ↓ {down}", "Limite: ↑ {up} · ↓ {down}"]),
    ("Bu hesap: ↑ {up} · ↓ {down}", ["This account: ↑ {up} · ↓ {down}", "Dieses Konto: ↑ {up} · ↓ {down}", "Ce compte : ↑ {up} · ↓ {down}", "Questo account: ↑ {up} · ↓ {down}", "Esta conta: ↑ {up} · ↓ {down}"]),
    ("Şimdi eşitle", ["Sync now", "Jetzt synchronisieren", "Synchroniser", "Sincronizza ora", "Sincronizar agora"]),
    ("Bağlantı hızı", ["Connection speed", "Verbindungsgeschwindigkeit", "Vitesse de connexion", "Velocità di connessione", "Velocidade da ligação"]),
    ("Gönderme", ["Upload", "Hochladen", "Envoi", "Caricamento", "Envio"]),
    ("Alma", ["Download", "Herunterladen", "Réception", "Scaricamento", "Receção"]),
    ("Etkinlik", ["Activity", "Aktivität", "Activité", "Attività", "Atividade"]),
    ("Henüz bir şey yok.", ["Nothing yet.", "Noch nichts.", "Rien pour l'instant.", "Ancora niente.", "Ainda nada."]),
    ("/sn", ["/s", "/s", "/s", "/s", "/s"]),
    ("2 dk önce", ["2 min ago", "vor 2 Min.", "il y a 2 min", "2 min fa", "há 2 min"]),
    ("şimdi", ["now", "jetzt", "maintenant", "ora", "agora"]),
    ("Eşitleme", ["Sync", "Synchronisierung", "Synchronisation", "Sincronizzazione", "Sincronização"]),
    ("Eşitleme aralığı", ["Sync interval", "Synchronisierungsintervall", "Intervalle de synchronisation", "Intervallo di sincronizzazione", "Intervalo de sincronização"]),
    ("CloudTide'in her hesapta değişiklikleri ne sıklıkla denetlediği.", ["How often CloudTide checks each account for changes.", "Wie oft CloudTide jedes Konto auf Änderungen prüft.", "Fréquence à laquelle CloudTide vérifie les changements de chaque compte.", "Ogni quanto CloudTide controlla le modifiche di ogni account.", "Com que frequência o CloudTide verifica alterações em cada conta."]),
    ("{n} dk", ["{n} min", "{n} Min.", "{n} min", "{n} min", "{n} min"]),
    ("Oturum açılınca başlat", ["Start at sign-in", "Bei Anmeldung starten", "Démarrer à l'ouverture de session", "Avvia all'accesso", "Iniciar ao iniciar sessão"]),
    ("CloudTide, bu bilgisayarda oturum açtığınızda başlar; dosyalarınız eşitlenmiş kalır.", ["CloudTide starts when you sign in to this computer, so your files stay in sync.", "CloudTide startet bei der Anmeldung an diesem Computer, damit Ihre Dateien synchron bleiben.", "CloudTide démarre à l'ouverture de session pour garder vos fichiers synchronisés.", "CloudTide si avvia quando accedi a questo computer, così i file restano sincronizzati.", "O CloudTide inicia quando entra neste computador, mantendo os ficheiros sincronizados."]),
    ("Simge durumunda başlat", ["Start minimized", "Minimiert starten", "Démarrer réduit", "Avvia ridotto a icona", "Iniciar minimizado"]),
    ("Windows ile başladığında pencere açılmaz; CloudTide tepside çalışır.", ["When started with Windows, no window opens; CloudTide runs in the tray.", "Beim Start mit Windows öffnet sich kein Fenster; CloudTide läuft im Infobereich.", "Au démarrage avec Windows, aucune fenêtre ne s'ouvre ; CloudTide tourne dans la zone de notification.", "All'avvio con Windows non si apre alcuna finestra; CloudTide resta nell'area di notifica.", "Ao iniciar com o Windows, nenhuma janela abre; o CloudTide fica na área de notificação."]),
    ("Toplam hız sınırı", ["Overall speed limit", "Gesamtes Geschwindigkeitslimit", "Limite de vitesse globale", "Limite di velocità totale", "Limite de velocidade total"]),
    ("Tüm hesaplar birlikte. Her hesabın kendi sınırı, hesabın Ayarlar sekmesindedir.", ["All accounts together. Each account's own limit is in its Settings tab.", "Alle Konten zusammen. Das Limit eines einzelnen Kontos steht in dessen Einstellungen.", "Tous les comptes ensemble. La limite propre à chaque compte se trouve dans son onglet Paramètres.", "Tutti gli account insieme. Il limite di ogni account è nella sua scheda Impostazioni.", "Todas as contas juntas. O limite de cada conta está no separador Definições dessa conta."]),
    ("Gönderme sınırı", ["Upload limit", "Upload-Limit", "Limite d'envoi", "Limite di caricamento", "Limite de envio"]),
    ("Değişiklik süren aktarıma hemen uygulanır.", ["Applies to running transfers at once.", "Gilt sofort auch für laufende Übertragungen.", "S'applique immédiatement aux transferts en cours.", "Si applica subito ai trasferimenti in corso.", "Aplica-se de imediato às transferências em curso."]),
    ("Alma sınırı", ["Download limit", "Download-Limit", "Limite de réception", "Limite di scaricamento", "Limite de receção"]),
    ("İndirmeler için.", ["For downloads.", "Für Downloads.", "Pour les téléchargements.", "Per gli scaricamenti.", "Para transferências."]),
    ("Yalnızca bu hesap için; Ayarlar'daki toplam sınır da geçerlidir.", ["For this account only; the overall limit in Settings still applies.", "Nur für dieses Konto; das Gesamtlimit in den Einstellungen gilt weiterhin.", "Pour ce compte seulement ; la limite globale des Paramètres s'applique aussi.", "Solo per questo account; vale anche il limite totale nelle Impostazioni.", "Apenas para esta conta; o limite total nas Definições continua a aplicar-se."]),
    ("Yalnızca bu hesap için.", ["For this account only.", "Nur für dieses Konto.", "Pour ce compte seulement.", "Solo per questo account.", "Apenas para esta conta."]),
    ("Zamanlama", ["Schedule", "Zeitplan", "Planning", "Pianificazione", "Horário"]),
    ("Yalnızca belirli saatlerde eşitle", ["Sync only at certain hours", "Nur zu bestimmten Zeiten synchronisieren", "Synchroniser seulement à certaines heures", "Sincronizza solo in certi orari", "Sincronizar só em certas horas"]),
    ("Saat dışında aktarımlar duraklar, saat gelince kaldığı yerden sürer.", ["Outside these hours transfers pause and resume where they stopped.", "Außerhalb dieser Zeiten pausieren Übertragungen und setzen später dort fort.", "Hors de ces heures, les transferts se mettent en pause puis reprennent où ils s'étaient arrêtés.", "Fuori orario i trasferimenti si fermano e riprendono da dove si erano interrotti.", "Fora destas horas as transferências param e retomam onde ficaram."]),
    ("Her zaman", ["Always", "Immer", "Toujours", "Sempre", "Sempre"]),
    ("Geceleri (22–07)", ["Nights (22–07)", "Nachts (22–07)", "La nuit (22–07)", "Di notte (22–07)", "À noite (22–07)"]),
    ("Mesai dışında", ["Outside work hours", "Außerhalb der Arbeitszeit", "Hors heures de bureau", "Fuori orario di lavoro", "Fora do horário de trabalho"]),
    ("Yalnızca hafta sonu", ["Weekends only", "Nur am Wochenende", "Week-end seulement", "Solo nel fine settimana", "Só ao fim de semana"]),
    ("Haftada {n} / 168 saat serbest", ["{n} of 168 hours a week allowed", "{n} von 168 Stunden pro Woche erlaubt", "{n} heures sur 168 par semaine autorisées", "{n} ore su 168 a settimana consentite", "{n} de 168 horas por semana permitidas"]),
    ("Dolu saatlerde eşitleme serbest. Sürükleyerek boyayın; gün veya saat başlığına tıklayınca tüm satır / sütun değişir. Turuncu çerçeve şu anki saat.", ["Syncing is allowed in filled hours. Drag to paint; click a day or hour heading to switch a whole row or column. The orange frame is the current hour.", "In gefüllten Stunden ist Synchronisierung erlaubt. Zum Malen ziehen; ein Klick auf Tag oder Stunde ändert die ganze Zeile oder Spalte. Der orange Rahmen ist die aktuelle Stunde.", "La synchronisation est permise aux heures remplies. Glissez pour peindre ; cliquez sur un jour ou une heure pour changer toute la ligne ou colonne. Le cadre orange est l'heure actuelle.", "La sincronizzazione è consentita nelle ore piene. Trascina per colorare; clic su giorno o ora per cambiare tutta la riga o colonna. Il riquadro arancione è l'ora attuale.", "A sincronização é permitida nas horas preenchidas. Arraste para pintar; clique num dia ou hora para mudar a linha ou coluna. O quadro laranja é a hora atual."]),
    ("hiç (tablo boş)", ["never (the table is empty)", "nie (Tabelle ist leer)", "jamais (tableau vide)", "mai (tabella vuota)", "nunca (tabela vazia)"]),
    ("Görünüm", ["Appearance", "Darstellung", "Apparence", "Aspetto", "Aparência"]),
    ("Tema", ["Theme", "Design", "Thème", "Tema", "Tema"]),
    ("Açık", ["Light", "Hell", "Clair", "Chiaro", "Claro"]),
    ("Siyah", ["Black", "Schwarz", "Noir", "Nero", "Preto"]),
    ("Dil", ["Language", "Sprache", "Langue", "Lingua", "Idioma"]),
    ("Uygulamanın dili.", ["The app's language.", "Sprache der App.", "Langue de l'application.", "Lingua dell'app.", "Idioma da aplicação."]),
    ("Ayar dosyası: {path}", ["Settings file: {path}", "Einstellungsdatei: {path}", "Fichier de paramètres : {path}", "File delle impostazioni: {path}", "Ficheiro de definições: {path}"]),
    ("Sınırsız", ["Unlimited", "Unbegrenzt", "Illimité", "Illimitato", "Ilimitado"]),
    ("sınırsız", ["unlimited", "unbegrenzt", "illimité", "illimitato", "ilimitado"]),
    ("Manuel…", ["Custom…", "Manuell…", "Personnalisé…", "Manuale…", "Manual…"]),
    ("Geçerli bir sayı girin", ["Enter a valid number", "Geben Sie eine gültige Zahl ein", "Saisissez un nombre valide", "Inserisci un numero valido", "Introduza um número válido"]),
    ("Kapalı", ["Off", "Aus", "Désactivé", "Spento", "Desligado"]),
    ("Online", ["Online", "Online", "En ligne", "Online", "Online"]),
    ("Lokal", ["Local", "Lokal", "Local", "Locale", "Local"]),
    ("Daralt", ["Collapse", "Einklappen", "Replier", "Comprimi", "Recolher"]),
    ("Genişlet", ["Expand", "Ausklappen", "Déplier", "Espandi", "Expandir"]),
    ("kısmen", ["partly", "teilweise", "en partie", "in parte", "em parte"]),
    ("Yükleniyor…", ["Loading…", "Wird geladen…", "Chargement…", "Caricamento…", "A carregar…"]),
    ("Alt klasör yok", ["No subfolders", "Keine Unterordner", "Aucun sous-dossier", "Nessuna sottocartella", "Sem subpastas"]),
    ("Kök klasördeki dosyalar", ["Files in the root folder", "Dateien im Stammordner", "Fichiers à la racine", "File nella cartella principale", "Ficheiros na pasta raiz"]),
    ("{n} ayrı ayarlı", ["{n} set separately", "{n} einzeln eingestellt", "{n} réglés à part", "{n} impostati a parte", "{n} definidos à parte"]),
    ("Tümünü seç", ["Select all", "Alle auswählen", "Tout sélectionner", "Seleziona tutto", "Selecionar tudo"]),
    ("Seçimi temizle", ["Clear selection", "Auswahl aufheben", "Effacer la sélection", "Annulla selezione", "Limpar seleção"]),
    ("Shift ile aralık, Ctrl ile tek tek seçin; seçili bir dosyanın ayarını değiştirmek hepsini değiştirir.", ["Shift selects a range, Ctrl single files; changing one selected file changes them all.", "Shift wählt einen Bereich, Strg einzelne Dateien; eine Änderung an einer ausgewählten Datei gilt für alle.", "Maj sélectionne une plage, Ctrl des fichiers isolés ; modifier un fichier sélectionné les modifie tous.", "Maiusc seleziona un intervallo, Ctrl singoli file; cambiare un file selezionato li cambia tutti.", "Shift seleciona um intervalo, Ctrl ficheiros soltos; alterar um ficheiro selecionado altera todos."]),
    ("{n} dosya seçili", ["{n} files selected", "{n} Dateien ausgewählt", "{n} fichiers sélectionnés", "{n} file selezionati", "{n} ficheiros selecionados"]),
    ("Online: dosyalar Gezgin'de görünür ama yer kaplamaz, açınca iner (CloudTide tepside açık olmalı). Lokal: her şey bu bilgisayarda da durur.", ["Online: files show in Explorer but take no space and download when opened (CloudTide must be running in the tray). Local: everything is also kept on this computer.", "Online: Dateien erscheinen im Explorer, belegen aber keinen Platz und werden beim Öffnen geladen (CloudTide muss im Infobereich laufen). Lokal: alles liegt auch auf diesem Computer.", "En ligne : les fichiers apparaissent dans l'Explorateur sans prendre de place et se téléchargent à l'ouverture (CloudTide doit tourner). Local : tout est aussi gardé sur cet ordinateur.", "Online: i file compaiono in Esplora risorse ma non occupano spazio e si scaricano all'apertura (CloudTide deve essere attivo). Locale: tutto resta anche su questo computer.", "Online: os ficheiros aparecem no Explorador mas não ocupam espaço e transferem-se ao abrir (o CloudTide tem de estar ativo). Local: tudo fica também neste computador."]),
    ("Kişisel Microsoft hesabınızla oturum açın; CloudTide klasörlerinizi listeler.", ["Sign in with your personal Microsoft account; CloudTide lists your folders.", "Melden Sie sich mit Ihrem persönlichen Microsoft-Konto an; CloudTide listet Ihre Ordner auf.", "Connectez-vous avec votre compte Microsoft personnel ; CloudTide affiche vos dossiers.", "Accedi con il tuo account Microsoft personale; CloudTide elenca le tue cartelle.", "Inicie sessão com a sua conta Microsoft pessoal; o CloudTide lista as suas pastas."]),
    ("İş veya okul hesabınızla oturum açın. Şirketiniz uygulama onayını kısıtladıysa BT yöneticinizin onayı gerekebilir.", ["Sign in with your work or school account. If your company restricts app consent, your IT admin may need to approve it.", "Melden Sie sich mit Ihrem Geschäfts- oder Schulkonto an. Schränkt Ihr Unternehmen App-Zustimmungen ein, muss Ihre IT zustimmen.", "Connectez-vous avec votre compte professionnel ou scolaire. Si votre entreprise restreint le consentement des applications, votre service informatique devra l'approuver.", "Accedi con l'account di lavoro o scuola. Se l'azienda limita il consenso alle app, potrebbe servire l'approvazione dell'IT.", "Inicie sessão com a conta de trabalho ou escola. Se a empresa restringir o consentimento de apps, o administrador de TI poderá ter de aprovar."]),
    ("Apple ID'nizle oturum açın; Apple güvenilir aygıtlarınıza bir doğrulama kodu gönderir.", ["Sign in with your Apple ID; Apple sends a verification code to your trusted devices.", "Melden Sie sich mit Ihrer Apple-ID an; Apple sendet einen Bestätigungscode an Ihre vertrauenswürdigen Geräte.", "Connectez-vous avec votre identifiant Apple ; Apple envoie un code à vos appareils de confiance.", "Accedi con il tuo ID Apple; Apple invia un codice ai tuoi dispositivi attendibili.", "Inicie sessão com o seu ID Apple; a Apple envia um código para os seus dispositivos de confiança."]),
    ("Oturum aç", ["Sign in", "Anmelden", "Se connecter", "Accedi", "Iniciar sessão"]),
    ("Genel", ["General", "Allgemein", "Général", "Generale", "Geral"]),
    ("Klasörler", ["Folders", "Ordner", "Dossiers", "Cartelle", "Pastas"]),
    ("Yeniden dene", ["Try again", "Erneut versuchen", "Réessayer", "Riprova", "Tentar de novo"]),
    ("Klasörler yükleniyor…", ["Loading folders…", "Ordner werden geladen…", "Chargement des dossiers…", "Caricamento cartelle…", "A carregar pastas…"]),
    ("Depolama", ["Storage", "Speicher", "Stockage", "Spazio", "Armazenamento"]),
    ("Bu bilgisayardaki klasör", ["Folder on this computer", "Ordner auf diesem Computer", "Dossier sur cet ordinateur", "Cartella su questo computer", "Pasta neste computador"]),
    ("Konum", ["Location", "Speicherort", "Emplacement", "Percorso", "Localização"]),
    ("Klasörü değiştirirseniz sonraki eşitleme yeni klasörü doldurur. Eski klasör olduğu gibi kalır.", ["If you change the folder, the next sync fills the new one. The old folder stays as it is.", "Wenn Sie den Ordner ändern, füllt die nächste Synchronisierung den neuen. Der alte bleibt unverändert.", "Si vous changez de dossier, la prochaine synchronisation remplit le nouveau. L'ancien reste tel quel.", "Se cambi cartella, la prossima sincronizzazione riempie quella nuova. La vecchia resta com'è.", "Se mudar a pasta, a próxima sincronização preenche a nova. A antiga fica como está."]),
    ("Aç", ["Open", "Öffnen", "Ouvrir", "Apri", "Abrir"]),
    ("Değiştir…", ["Change…", "Ändern…", "Modifier…", "Cambia…", "Alterar…"]),
    ("Hız sınırı", ["Speed limit", "Geschwindigkeitslimit", "Limite de vitesse", "Limite di velocità", "Limite de velocidade"]),
    ("Hesap", ["Account", "Konto", "Compte", "Account", "Conta"]),
    ("Yeniden oturum aç", ["Sign in again", "Erneut anmelden", "Se reconnecter", "Accedi di nuovo", "Iniciar sessão de novo"]),
    ("CloudTide bu hesaba bağlanamadığında kullanın, örneğin parolanızı değiştirdikten sonra.", ["Use this when CloudTide cannot reach this account, for example after you changed your password.", "Verwenden Sie dies, wenn CloudTide das Konto nicht erreicht, etwa nach einer Passwortänderung.", "À utiliser quand CloudTide n'accède plus au compte, par exemple après un changement de mot de passe.", "Usalo quando CloudTide non riesce a collegarsi all'account, ad esempio dopo aver cambiato la password.", "Use quando o CloudTide não consegue ligar à conta, por exemplo após mudar a palavra-passe."]),
    ("Oturumu kapat", ["Sign out", "Abmelden", "Se déconnecter", "Esci", "Terminar sessão"]),
    ("Oturumu kapat…", ["Sign out…", "Abmelden…", "Se déconnecter…", "Esci…", "Terminar sessão…"]),
    ("CloudTide bu hesabı eşitlemeyi bırakır. Bu bilgisayardaki klasöre dokunulmaz.", ["CloudTide stops syncing this account. The folder on this computer is left alone.", "CloudTide synchronisiert dieses Konto nicht mehr. Der Ordner auf diesem Computer bleibt unberührt.", "CloudTide arrête de synchroniser ce compte. Le dossier sur cet ordinateur n'est pas touché.", "CloudTide smette di sincronizzare questo account. La cartella su questo computer non viene toccata.", "O CloudTide deixa de sincronizar esta conta. A pasta neste computador não é alterada."]),
    ("CloudTide {name} hesabını eşitlemeyi bırakır. Bu bilgisayardaki klasör ve dosyalar olduğu gibi kalır.", ["CloudTide stops syncing {name}. The folder and files on this computer stay as they are.", "CloudTide synchronisiert {name} nicht mehr. Ordner und Dateien auf diesem Computer bleiben erhalten.", "CloudTide arrête de synchroniser {name}. Le dossier et les fichiers sur cet ordinateur restent en place.", "CloudTide smette di sincronizzare {name}. Cartella e file su questo computer restano come sono.", "O CloudTide deixa de sincronizar {name}. A pasta e os ficheiros neste computador ficam como estão."]),
    ("Eşitleme başlatıldı", ["Sync started", "Synchronisierung gestartet", "Synchronisation lancée", "Sincronizzazione avviata", "Sincronização iniciada"]),
    ("Eşitleme açık", ["Sync on", "Synchronisierung an", "Synchronisation active", "Sincronizzazione attiva", "Sincronização ativa"]),
    ("Duraklatıldı", ["Paused", "Pausiert", "En pause", "In pausa", "Em pausa"]),
    ("Eşitleme saatleri dışında", ["Outside sync hours", "Außerhalb der Synchronisierungszeiten", "Hors des heures de synchronisation", "Fuori dagli orari di sincronizzazione", "Fora do horário de sincronização"]),
    ("Kahve şart değil: GitHub'da projeye bir yıldız vermeniz de daha çok kişiye ulaşmasını sağlar.", ["No coffee needed: a star on GitHub also helps the project reach more people.", "Kaffee muss nicht sein: Ein Stern auf GitHub hilft dem Projekt auch, mehr Menschen zu erreichen.", "Pas besoin de café : une étoile sur GitHub aide aussi le projet à toucher plus de monde.", "Non serve un caffè: anche una stella su GitHub aiuta il progetto a raggiungere più persone.", "Não precisa de café: uma estrela no GitHub também ajuda o projeto a chegar a mais pessoas."]),
    ("GitHub'da yıldız ver", ["Star on GitHub", "Auf GitHub einen Stern geben", "Mettre une étoile sur GitHub", "Metti una stella su GitHub", "Dar uma estrela no GitHub"]),
    ("Bir hata mı buldunuz, bir fikriniz ya da sorunuz mu var? GitHub'a yazın:", ["Found a bug, have an idea or a question? Write to us on GitHub:", "Einen Fehler gefunden, eine Idee oder Frage? Schreiben Sie auf GitHub:", "Un bug, une idée ou une question ? Écrivez-nous sur GitHub :", "Trovato un bug, hai un'idea o una domanda? Scrivi su GitHub:", "Encontrou um erro, tem uma ideia ou dúvida? Escreva no GitHub:"]),
    ("Hata bildir", ["Report a bug", "Fehler melden", "Signaler un bug", "Segnala un bug", "Relatar um erro"]),
    ("İstek / öneri", ["Feature request", "Wunsch / Vorschlag", "Demande / idée", "Richiesta / idea", "Pedido / sugestão"]),
    ("Soru sor", ["Ask a question", "Frage stellen", "Poser une question", "Fai una domanda", "Fazer uma pergunta"]),
    ("1 dk'dan az", ["under 1 min", "unter 1 Min.", "moins d'1 min", "meno di 1 min", "menos de 1 min"]),
    ("{n} gün", ["{n} d", "{n} T.", "{n} j", "{n} g", "{n} d"]),
    ("{n} sa", ["{n} h", "{n} Std.", "{n} h", "{n} h", "{n} h"]),
    ("Eşitleniyor", ["Syncing", "Wird synchronisiert", "Synchronisation", "Sincronizzazione", "A sincronizar"]),
    ("Bu saat eşitleme tablosunda kapalı. Sonraki başlangıç: {t}.", ["This hour is off in the sync schedule. Next start: {t}.", "Diese Stunde ist im Zeitplan aus. Nächster Start: {t}.", "Cette heure est désactivée dans le planning. Prochain départ : {t}.", "Quest'ora è esclusa dalla pianificazione. Prossimo avvio: {t}.", "Esta hora está desligada no horário. Próximo início: {t}."]),
    ("Bu hesapta veri gönderilmiyor veya alınmıyor.", ["No data is sent or received for this account.", "Für dieses Konto werden keine Daten übertragen.", "Aucune donnée n'est envoyée ni reçue pour ce compte.", "Nessun dato viene inviato o ricevuto per questo account.", "Nenhuns dados são enviados ou recebidos nesta conta."]),
    ("Hiçbir hesapta veri gönderilmiyor veya alınmıyor.", ["No data is sent or received for any account.", "Für kein Konto werden Daten übertragen.", "Aucune donnée n'est envoyée ni reçue pour aucun compte.", "Nessun dato viene inviato o ricevuto per alcun account.", "Nenhuns dados são enviados ou recebidos em nenhuma conta."]),
    ("Her şey eşitlendi. Değişiklikler aralıklarla denetleniyor.", ["Everything is in sync. Changes are checked at intervals.", "Alles ist synchron. Änderungen werden regelmäßig geprüft.", "Tout est synchronisé. Les changements sont vérifiés à intervalles.", "Tutto è sincronizzato. Le modifiche vengono controllate a intervalli.", "Tudo sincronizado. As alterações são verificadas periodicamente."]),
    ("Sürdür", ["Resume", "Fortsetzen", "Reprendre", "Riprendi", "Retomar"]),
    ("iPhone, iPad veya Mac'inize gelen 6 haneli kodu girin.", ["Enter the 6-digit code sent to your iPhone, iPad or Mac.", "Geben Sie den 6-stelligen Code ein, der an Ihr iPhone, iPad oder Ihren Mac gesendet wurde.", "Saisissez le code à 6 chiffres reçu sur votre iPhone, iPad ou Mac.", "Inserisci il codice a 6 cifre ricevuto su iPhone, iPad o Mac.", "Introduza o código de 6 dígitos enviado para o iPhone, iPad ou Mac."]),
    ("Doğrula", ["Verify", "Bestätigen", "Vérifier", "Verifica", "Verificar"]),
    ("Kod kabul edildi. iPhone'da iCloud verilerine web'den erişim onayı bekleniyor (en çok 5 dakika)…", ["Code accepted. Waiting for approval of web access to iCloud data on your iPhone (up to 5 minutes)…", "Code akzeptiert. Warte auf die Freigabe des Webzugriffs auf iCloud-Daten am iPhone (bis zu 5 Minuten)…", "Code accepté. En attente de l'autorisation d'accès web aux données iCloud sur l'iPhone (5 minutes au plus)…", "Codice accettato. In attesa dell'approvazione dell'accesso web ai dati iCloud sull'iPhone (fino a 5 minuti)…", "Código aceite. A aguardar a aprovação do acesso web aos dados iCloud no iPhone (até 5 minutos)…"]),
    ("Oturum açıldı ✓", ["Signed in ✓", "Angemeldet ✓", "Connecté ✓", "Accesso eseguito ✓", "Sessão iniciada ✓"]),
    ("Parola", ["Password", "Passwort", "Mot de passe", "Password", "Palavra-passe"]),
    ("Parolanız yalnızca Apple'ın doğrulaması için kullanılır ve saklanmaz. Gelişmiş Veri Koruması açıksa iPhone'da Ayarlar › Apple ID › iCloud › \"iCloud Verilerine Web'den Eriş\" açık olmalı.", ["Your password is used only for Apple's check and is not stored. If Advanced Data Protection is on, turn on Settings › Apple ID › iCloud › \"Access iCloud Data on the Web\" on your iPhone.", "Ihr Passwort dient nur der Prüfung durch Apple und wird nicht gespeichert. Ist der erweiterte Datenschutz aktiv, muss am iPhone Einstellungen › Apple-ID › iCloud › „Auf iCloud-Daten im Web zugreifen“ an sein.", "Votre mot de passe sert uniquement à la vérification d'Apple et n'est pas conservé. Si la protection avancée des données est activée, activez Réglages › Identifiant Apple › iCloud › « Accéder aux données iCloud sur le web » sur l'iPhone.", "La password serve solo alla verifica di Apple e non viene salvata. Se la Protezione avanzata dei dati è attiva, attiva Impostazioni › ID Apple › iCloud › «Accedi ai dati di iCloud sul web» sull'iPhone.", "A palavra-passe serve apenas para a verificação da Apple e não é guardada. Se a Proteção Avançada de Dados estiver ativa, ative Definições › ID Apple › iCloud › \"Aceder aos dados do iCloud na web\" no iPhone."]),
    ("Apple ID ve parolayı girin.", ["Enter your Apple ID and password.", "Geben Sie Apple-ID und Passwort ein.", "Saisissez votre identifiant Apple et votre mot de passe.", "Inserisci ID Apple e password.", "Introduza o ID Apple e a palavra-passe."]),
    ("Apple'dan yanıt bekleniyor. iPhone'da bir onay çıkarsa izin verin (en çok 5 dakika)…", ["Waiting for Apple. If your iPhone asks for approval, allow it (up to 5 minutes)…", "Warte auf Apple. Wenn das iPhone um Freigabe bittet, erlauben Sie es (bis zu 5 Minuten)…", "En attente d'Apple. Si l'iPhone demande une autorisation, acceptez-la (5 minutes au plus)…", "In attesa di Apple. Se l'iPhone chiede l'approvazione, consentila (fino a 5 minuti)…", "A aguardar a Apple. Se o iPhone pedir aprovação, permita (até 5 minutos)…"]),
    ("Microsoft ile bağlantı kuruluyor…", ["Connecting to Microsoft…", "Verbindung zu Microsoft wird hergestellt…", "Connexion à Microsoft…", "Connessione a Microsoft…", "A ligar à Microsoft…"]),
    ("Tarayıcıda Microsoft oturum açma sayfası açıldı.", ["Microsoft's sign-in page opened in your browser.", "Die Microsoft-Anmeldeseite wurde im Browser geöffnet.", "La page de connexion Microsoft s'est ouverte dans votre navigateur.", "La pagina di accesso Microsoft si è aperta nel browser.", "A página de início de sessão da Microsoft abriu no navegador."]),
    ("Hesabınızı seçip oturum açın; bitince bu pencere kendiliğinden ilerler.", ["Pick your account and sign in; this window moves on by itself when done.", "Wählen Sie Ihr Konto und melden Sie sich an; danach geht dieses Fenster von selbst weiter.", "Choisissez votre compte et connectez-vous ; cette fenêtre avancera toute seule.", "Scegli l'account e accedi; poi questa finestra prosegue da sola.", "Escolha a conta e inicie sessão; depois esta janela avança sozinha."]),
    ("Sayfa açılmadıysa bağlantıyı kopyalayıp tarayıcıya yapıştırın:", ["If the page did not open, copy the link and paste it into your browser:", "Falls sich die Seite nicht geöffnet hat, kopieren Sie den Link in Ihren Browser:", "Si la page ne s'est pas ouverte, copiez le lien dans votre navigateur :", "Se la pagina non si è aperta, copia il link nel browser:", "Se a página não abriu, copie a ligação para o navegador:"]),
    ("Bağlantıyı kopyala", ["Copy link", "Link kopieren", "Copier le lien", "Copia link", "Copiar ligação"]),
    ("Microsoft ile oturum aç", ["Sign in with Microsoft", "Mit Microsoft anmelden", "Se connecter avec Microsoft", "Accedi con Microsoft", "Iniciar sessão com a Microsoft"]),
    ("Vazgeç", ["Cancel", "Abbrechen", "Annuler", "Annulla", "Cancelar"]),
    ("Kapat", ["Close", "Schließen", "Fermer", "Chiudi", "Fechar"]),
    ("Oturum aç: {name}", ["Sign in: {name}", "Anmelden: {name}", "Connexion : {name}", "Accedi: {name}", "Iniciar sessão: {name}"]),
    ("CloudTide'e hoş geldin", ["Welcome to CloudTide", "Willkommen bei CloudTide", "Bienvenue dans CloudTide", "Benvenuto in CloudTide", "Bem-vindo ao CloudTide"]),
    ("Hangi hesabı ekleyelim?", ["Which account do you want to add?", "Welches Konto möchten Sie hinzufügen?", "Quel compte voulez-vous ajouter ?", "Quale account vuoi aggiungere?", "Que conta quer adicionar?"]),
    ("Eşitlenecek klasörler", ["Folders to sync", "Zu synchronisierende Ordner", "Dossiers à synchroniser", "Cartelle da sincronizzare", "Pastas a sincronizar"]),
    ("Her şey hazır", ["All set", "Alles bereit", "Tout est prêt", "Tutto pronto", "Tudo pronto"]),
    ("CloudTide, OneDrive ve iCloud Drive'ı bu bilgisayardaki klasörlerle eşitler. Eşitleme istediğiniz an duraklatılabilir; hız sınırı ve eşitleme saatlerini Ayarlar'dan belirlersiniz.", ["CloudTide syncs OneDrive and iCloud Drive with folders on this computer. You can pause syncing at any moment; speed limits and sync hours are in Settings.", "CloudTide synchronisiert OneDrive und iCloud Drive mit Ordnern auf diesem Computer. Die Synchronisierung lässt sich jederzeit pausieren; Limits und Zeiten legen Sie in den Einstellungen fest.", "CloudTide synchronise OneDrive et iCloud Drive avec des dossiers de cet ordinateur. Vous pouvez mettre en pause à tout moment ; limites et horaires se règlent dans les Paramètres.", "CloudTide sincronizza OneDrive e iCloud Drive con cartelle su questo computer. Puoi mettere in pausa in qualsiasi momento; limiti e orari si impostano nelle Impostazioni.", "O CloudTide sincroniza o OneDrive e o iCloud Drive com pastas neste computador. Pode pausar a qualquer momento; limites e horários estão nas Definições."]),
    ("Drive klasörü", ["Drive folder", "Laufwerksordner", "Dossier principal", "Cartella principale", "Pasta principal"]),
    ("Hesapların klasörleri bunun altına oluşturulur.", ["Each account's folder is created inside it.", "Die Ordner der Konten werden darin angelegt.", "Le dossier de chaque compte y est créé.", "Le cartelle degli account vengono create qui dentro.", "As pastas das contas são criadas dentro dela."]),
    ("Kişisel Microsoft hesabı ile", ["With a personal Microsoft account", "Mit einem persönlichen Microsoft-Konto", "Avec un compte Microsoft personnel", "Con un account Microsoft personale", "Com uma conta Microsoft pessoal"]),
    ("İş veya okul hesabı ile (Microsoft 365)", ["With a work or school account (Microsoft 365)", "Mit einem Geschäfts- oder Schulkonto (Microsoft 365)", "Avec un compte professionnel ou scolaire (Microsoft 365)", "Con un account di lavoro o scuola (Microsoft 365)", "Com uma conta de trabalho ou escola (Microsoft 365)"]),
    ("Apple ID ile", ["With an Apple ID", "Mit einer Apple-ID", "Avec un identifiant Apple", "Con un ID Apple", "Com um ID Apple"]),
    ("Oturum açık ✓", ["Signed in ✓", "Angemeldet ✓", "Connecté ✓", "Accesso eseguito ✓", "Sessão iniciada ✓"]),
    ("İleri ile klasör seçimine geçin.", ["Go on to choose folders with Next.", "Mit Weiter geht es zur Ordnerauswahl.", "Passez au choix des dossiers avec Suivant.", "Prosegui alla scelta delle cartelle con Avanti.", "Avance para a escolha de pastas com Seguinte."]),
    ("{name} klasörü", ["{name} folder", "{name}-Ordner", "Dossier {name}", "Cartella {name}", "Pasta {name}"]),
    ("Bu bilgisayarda dosyaların duracağı yer.", ["Where the files are kept on this computer.", "Wo die Dateien auf diesem Computer liegen.", "Où les fichiers sont gardés sur cet ordinateur.", "Dove i file restano su questo computer.", "Onde os ficheiros ficam neste computador."]),
    ("Tümünü aç", ["Turn all on", "Alle einschalten", "Tout activer", "Attiva tutto", "Ligar tudo"]),
    ("Tümünü kapat", ["Turn all off", "Alle ausschalten", "Tout désactiver", "Disattiva tutto", "Desligar tudo"]),
    ("Eşitlenecek klasör", ["Folders to sync", "Zu synchronisierende Ordner", "Dossiers à synchroniser", "Cartelle da sincronizzare", "Pastas a sincronizar"]),
    ("Bitir'e bastığınızda seçimler kaydedilir ve açık klasörler hemen eşitlenmeye başlar. Silinen dosyalar her iki tarafta da geri dönüşüm kutusuna gider.", ["When you press Finish, your choices are saved and the chosen folders start syncing at once. Deleted files go to the recycle bin on both sides.", "Mit Fertig werden die Einstellungen gespeichert und die gewählten Ordner sofort synchronisiert. Gelöschte Dateien landen auf beiden Seiten im Papierkorb.", "Avec Terminer, vos choix sont enregistrés et les dossiers choisis commencent à se synchroniser. Les fichiers supprimés vont à la corbeille des deux côtés.", "Con Fine le scelte vengono salvate e le cartelle scelte iniziano subito a sincronizzarsi. I file eliminati finiscono nel cestino su entrambi i lati.", "Ao premir Concluir, as escolhas são guardadas e as pastas escolhidas começam logo a sincronizar. Os ficheiros apagados vão para a reciclagem dos dois lados."]),
    ("İleri", ["Next", "Weiter", "Suivant", "Avanti", "Seguinte"]),
    ("Bitir", ["Finish", "Fertig", "Terminer", "Fine", "Concluir"]),
    ("{x} içindeki değişiklikler alınıyor", ["Getting changes from {x}", "Änderungen von {x} werden abgerufen", "Récupération des changements de {x}", "Recupero delle modifiche da {x}", "A obter alterações de {x}"]),
    ("Yerel klasör taranıyor", ["Scanning the local folder", "Lokaler Ordner wird durchsucht", "Analyse du dossier local", "Analisi della cartella locale", "A analisar a pasta local"]),
    ("Gönderiliyor: {p}", ["Uploading: {p}", "Wird hochgeladen: {p}", "Envoi : {p}", "Caricamento: {p}", "A enviar: {p}"]),
    ("İndiriliyor: {p}", ["Downloading: {p}", "Wird heruntergeladen: {p}", "Téléchargement : {p}", "Scaricamento: {p}", "A transferir: {p}"]),
    ("İndirildi: {p}", ["Downloaded: {p}", "Heruntergeladen: {p}", "Téléchargé : {p}", "Scaricato: {p}", "Transferido: {p}"]),
    ("Gönderildi: {p}", ["Uploaded: {p}", "Hochgeladen: {p}", "Envoyé : {p}", "Caricato: {p}", "Enviado: {p}"]),
    ("Bu bilgisayardan silindi (geri dönüşüm kutusunda): {p}", ["Deleted from this computer (in the recycle bin): {p}", "Von diesem Computer gelöscht (im Papierkorb): {p}", "Supprimé de cet ordinateur (dans la corbeille) : {p}", "Eliminato da questo computer (nel cestino): {p}", "Apagado deste computador (na reciclagem): {p}"]),
    ("{x} içinden silindi (çöp kutusunda): {p}", ["Deleted from {x} (in its trash): {p}", "Aus {x} gelöscht (im Papierkorb): {p}", "Supprimé de {x} (dans sa corbeille) : {p}", "Eliminato da {x} (nel cestino): {p}", "Apagado de {x} (no lixo): {p}"]),
    ("Online olarak eklendi: {p}", ["Added as online: {p}", "Als online hinzugefügt: {p}", "Ajouté en ligne : {p}", "Aggiunto come online: {p}", "Adicionado como online: {p}"]),
    ("Yer açıldı (online): {p}", ["Space freed (online): {p}", "Speicher freigegeben (online): {p}", "Espace libéré (en ligne) : {p}", "Spazio liberato (online): {p}", "Espaço libertado (online): {p}"]),
    ("Çakışma: iki tarafta da değişmiş, ikisi de korundu → {p}", ["Conflict: changed on both sides, both kept → {p}", "Konflikt: auf beiden Seiten geändert, beide behalten → {p}", "Conflit : modifié des deux côtés, les deux conservés → {p}", "Conflitto: modificato su entrambi i lati, tenuti entrambi → {p}", "Conflito: alterado dos dois lados, ambos mantidos → {p}"]),
    ("eşitleme bitti ({x})", ["sync finished ({x})", "Synchronisierung fertig ({x})", "synchronisation terminée ({x})", "sincronizzazione finita ({x})", "sincronização concluída ({x})"]),
    ("{n} indirildi", ["{n} downloaded", "{n} heruntergeladen", "{n} téléchargés", "{n} scaricati", "{n} transferidos"]),
    ("{n} gönderildi", ["{n} uploaded", "{n} hochgeladen", "{n} envoyés", "{n} caricati", "{n} enviados"]),
    ("{n} silindi", ["{n} deleted", "{n} gelöscht", "{n} supprimés", "{n} eliminati", "{n} apagados"]),
    ("{n} çakışma", ["{n} conflicts", "{n} Konflikte", "{n} conflits", "{n} conflitti", "{n} conflitos"]),
    ("{n} hata", ["{n} errors", "{n} Fehler", "{n} erreurs", "{n} errori", "{n} erros"]),
    ("eşitleme yapılamadı: {e}", ["sync failed: {e}", "Synchronisierung fehlgeschlagen: {e}", "échec de la synchronisation : {e}", "sincronizzazione non riuscita: {e}", "falha na sincronização: {e}"]),
    ("HATA {e}", ["ERROR {e}", "FEHLER {e}", "ERREUR {e}", "ERRORE {e}", "ERRO {e}"]),
    ("CloudTide başlatıldı", ["CloudTide started", "CloudTide gestartet", "CloudTide démarré", "CloudTide avviato", "CloudTide iniciado"]),
    ("Eşitleme elle duraklatıldı", ["Sync paused by hand", "Synchronisierung manuell pausiert", "Synchronisation mise en pause manuellement", "Sincronizzazione messa in pausa manualmente", "Sincronização pausada manualmente"]),
    ("Eşitleme elle sürdürüldü", ["Sync resumed by hand", "Synchronisierung manuell fortgesetzt", "Synchronisation reprise manuellement", "Sincronizzazione ripresa manualmente", "Sincronização retomada manualmente"]),
    ("Eşitleme saatleri dışında: duraklatıldı", ["Outside sync hours: paused", "Außerhalb der Zeiten: pausiert", "Hors des heures : en pause", "Fuori orario: in pausa", "Fora do horário: em pausa"]),
    ("Eşitleme saatleri başladı: sürdürüldü", ["Sync hours started: resumed", "Synchronisierungszeit begonnen: fortgesetzt", "Heures de synchronisation : reprise", "Orario iniziato: ripresa", "Horário começou: retomada"]),
    ("oturum açıldı", ["signed in", "angemeldet", "connecté", "accesso eseguito", "sessão iniciada"]),
    ("Oturum açıldı", ["Signed in", "Angemeldet", "Connecté", "Accesso eseguito", "Sessão iniciada"]),
    ("Oturum kapatıldı; yerel klasöre dokunulmadı", ["Signed out; the local folder was left alone", "Abgemeldet; lokaler Ordner unverändert", "Déconnecté ; le dossier local n'a pas été touché", "Disconnesso; la cartella locale non è stata toccata", "Sessão terminada; a pasta local não foi alterada"]),
    ("Hız sınırı kaldırıldı", ["Speed limit removed", "Geschwindigkeitslimit entfernt", "Limite de vitesse supprimée", "Limite di velocità rimosso", "Limite de velocidade removido"]),
    ("Hız sınırı: {n} MB/sn", ["Speed limit: {n} MB/s", "Geschwindigkeitslimit: {n} MB/s", "Limite de vitesse : {n} Mo/s", "Limite di velocità: {n} MB/s", "Limite de velocidade: {n} MB/s"]),
    ("{span} kaldı", ["{span} left", "Noch {span}", "{span} restantes", "{span} rimanenti", "Faltam {span}"]),
    ("{n} dakika", ["{n} minutes", "{n} Minuten", "{n} minutes", "{n} minuti", "{n} minutos"]),
    ("Süre hesaplanıyor…", ["Working out the time…", "Zeit wird berechnet…", "Calcul du temps…", "Calcolo del tempo…", "A calcular o tempo…"]),
    ("{n} dosya, {b}", ["{n} files, {b}", "{n} Dateien, {b}", "{n} fichiers, {b}", "{n} file, {b}", "{n} ficheiros, {b}"]),
    ("Yaklaşık {t} biter.", ["Done around {t}.", "Fertig gegen {t}.", "Fini vers {t}.", "Finisce verso le {t}.", "Termina por volta das {t}."]),
    ("Eşitlendi", ["In sync", "Synchron", "Synchronisé", "Sincronizzato", "Sincronizado"]),
    ("İndirildi", ["Downloaded", "Heruntergeladen", "Téléchargé", "Scaricato", "Transferido"]),
    ("Gönderildi", ["Uploaded", "Hochgeladen", "Envoyé", "Caricato", "Enviado"]),
    ("Son dosyalar", ["Recent files", "Letzte Dateien", "Fichiers récents", "File recenti", "Ficheiros recentes"]),
    ("Tümünü gör", ["See all", "Alle anzeigen", "Tout voir", "Vedi tutto", "Ver tudo"]),
    ("Bağla", ["Connect", "Verbinden", "Connecter", "Collega", "Ligar"]),
    ("Duraklat", ["Pause", "Pausieren", "Pause", "Pausa", "Pausar"]),
    ("Geniş pencere", ["Wide window", "Breites Fenster", "Grande fenêtre", "Finestra larga", "Janela larga"]),
    ("Küçük panel", ["Small panel", "Kleines Panel", "Petit panneau", "Pannello piccolo", "Painel pequeno"]),
    ("Siyah veya açık renkli arayüz.", ["Black or light interface.", "Schwarze oder helle Oberfläche.", "Interface noire ou claire.", "Interfaccia nera o chiara.", "Interface preta ou clara."]),
    ("Yüzde {n} tamamlandı", ["{n} percent done", "{n} Prozent erledigt", "{n} pour cent terminé", "{n} percento completato", "{n} por cento concluído"]),
    ("Eşitlenecek hesap yok. Başlamak için bir hesap bağlayın.", ["No account to sync. Connect one to start.", "Kein Konto zum Synchronisieren. Verbinden Sie eines, um zu beginnen.", "Aucun compte à synchroniser. Connectez-en un pour commencer.", "Nessun account da sincronizzare. Collegane uno per iniziare.", "Nenhuma conta para sincronizar. Ligue uma para começar."]),
];
