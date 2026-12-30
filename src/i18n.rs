//! Interface languages. English text is the key; a missing translation falls back to it.
use std::sync::atomic::{AtomicBool, Ordering};

static TURKISH: AtomicBool = AtomicBool::new(false);

/// `code` is the saved choice; empty follows the system.
pub fn set(code: &str) {
    let system = || sys_locale::get_locale().unwrap_or_default();
    let turkish = if code.is_empty() { system().starts_with("tr") } else { code == "tr" };
    TURKISH.store(turkish, Ordering::Relaxed);
}

pub fn is_turkish() -> bool {
    TURKISH.load(Ordering::Relaxed)
}

pub fn tr(text: &'static str) -> &'static str {
    if is_turkish() { turkish(text).unwrap_or(text) } else { text }
}

fn turkish(text: &str) -> Option<&'static str> {
    Some(match text {
        "Home" => "Ana sayfa",
        "Back" => "Geri",
        "Forward" => "İleri",
        "What do you want to play?" => "Ne dinlemek istiyorsun?",
        "Your Library" => "Kitaplığın",
        "Liked Songs" => "Beğenilen Şarkılar",
        "Playlist" => "Çalma listesi",
        "Album" => "Albüm",
        "Artist" => "Sanatçı",
        "Search results" => "Arama sonuçları",
        "Your playlists" => "Çalma listelerin",
        "Recents" => "Son çalınanlar",
        "Welcome back" => "Tekrar hoş geldin",
        "Welcome back, {}" => "Tekrar hoş geldin, {}",
        "Made for you" => "Sana özel",
        "Made for {}" => "{} için hazırlandı",
        "Your top mixes" => "En iyi karışımların",
        "Your top artists" => "En çok dinlediğin sanatçılar",
        "Mix" => "Karışım",
        "{} Mix" => "{} Karışımı",
        "Last 4 weeks" => "Son 4 hafta",
        "Last 6 months" => "Son 6 ay",
        "Last year" => "Son 1 yıl",
        "Scroll left" => "Sola kaydır",
        "Scroll right" => "Sağa kaydır",
        "Your albums" => "Albümlerin",
        "Artists" => "Sanatçılar",
        "Albums" => "Albümler",
        "Albums and singles" => "Albümler ve single'lar",
        "Playlists" => "Çalma listeleri",
        "songs" => "şarkı",
        "Title" => "Başlık",
        "Time" => "Süre",
        "Show more songs" => "Daha fazla şarkı göster",
        "No songs to show" => "Gösterilecek şarkı yok",
        "Play" => "Çal",
        "Pause" => "Duraklat",
        "Next" => "Sonraki",
        "Previous" => "Önceki",
        "Shuffle" => "Karıştır",
        "Repeat" => "Tekrarla",
        "Position" => "Konum",
        "Volume" => "Ses düzeyi",
        "Play this list" => "Bu listeyi çal",
        "Add to queue" => "Sıraya ekle",
        "Go to artist" => "Sanatçıya git",
        "Go to album" => "Albüme git",
        "Save to Liked Songs" => "Beğenilen Şarkılara ekle",
        "Remove from Liked Songs" => "Beğenilen Şarkılardan çıkar",
        "Open in Spotify" => "Spotify'da aç",
        "Queue" => "Sıra",
        "Now playing" => "Şu an çalan",
        "Next up" => "Sıradakiler",
        "The queue is empty" => "Sıra boş",
        "Lyrics" => "Şarkı sözleri",
        "Public profile" => "Herkese açık profil",
        "Settings" => "Ayarlar",
        "General" => "Genel",
        "Language" => "Dil",
        "Show the lyrics button" => "Şarkı sözleri düğmesini göster",
        "From LRCLIB. Spotify's policy does not allow this and could block your app." => {
            "LRCLIB'den gelir. Spotify'ın kuralları izin vermiyor, uygulamanı engelleyebilir."
        }
        "About" => "Hakkında",
        "Client ID in use" => "Kullanılan Client ID",
        "Version" => "Sürüm",
        "Licence" => "Lisans",
        "Play a song to see its lyrics" => "Sözlerini görmek için bir şarkı çal",
        "No lyrics found for this song" => "Bu şarkı için söz bulunamadı",
        "This song is instrumental" => "Bu şarkı enstrümantal",
        "The lyrics could not be loaded" => "Sözler yüklenemedi",
        "Lyrics by LRCLIB" => "Sözler: LRCLIB",
        "Connect to a device" => "Cihaza bağlan",
        "No devices found. Open Spotify on a phone, speaker or computer." => {
            "Cihaz bulunamadı. Spotify'ı bir telefonda, hoparlörde veya bilgisayarda aç."
        }
        "This computer" => "Bu bilgisayar",
        "Account" => "Hesap",
        "Sign out" => "Çıkış yap",
        "Sign in" => "Giriş yap",
        "Dismiss" => "Kapat",
        "Cancel" => "Vazgeç",
        "Try again" => "Yeniden dene",
        "Spotify could not be reached. You are still signed in." => {
            "Spotify'a ulaşılamadı. Oturumun hâlâ açık."
        }
        "Sign in again" => "Yeniden giriş yap",
        "Sign-in was cancelled." => "Giriş iptal edildi.",
        "Sign-in timed out. Try again." => "Giriş süresi doldu. Yeniden dene.",
        "Sort by title" => "Ada göre sırala",
        "Search your library" => "Kitaplığında ara",
        "Nothing found" => "Sonuç yok",
        "Content from Spotify" => "İçerik Spotify'dan",
        "Allow playback here" => "Burada çalmaya izin ver",
        "Retry playback here" => "Oynatıcıyı yeniden dene",
        "Allow new features" => "Yeni özelliklere izin ver",
        "Starting playback on this computer" => "Bu bilgisayardaki oynatıcı açılıyor",
        "Connecting. If a browser window opened, approve access there." => {
            "Bağlanıyor. Tarayıcı açıldıysa oradan izin ver."
        }
        "Rustify uses your own Spotify developer app. Premium is required." => {
            "Rustify kendi Spotify geliştirici uygulamanı kullanır. Premium gerekir."
        }
        "Open the developer dashboard" => "Geliştirici panelini aç",
        "Create an app there and add this redirect URI:" => {
            "Orada bir uygulama oluştur ve şu yönlendirme adresini ekle:"
        }
        "32 letters and digits" => "32 harf ve rakam",
        "Your session has ended. Sign in again." => "Oturumun sona erdi. Yeniden giriş yap.",
        "No active playback device. Wait for playback here to start, or pick another device." => {
            "Etkin bir cihaz yok. Buradaki oynatıcının açılmasını bekle veya başka bir cihaz seç."
        }
        "Allow the new features first, with the button at the top." => {
            "Önce üstteki düğmeyle yeni özelliklere izin ver."
        }
        "Request limit reached. Seconds to wait:" => "İstek sınırına ulaşıldı. Beklenecek saniye:",
        "Network error" => "Bağlantı hatası",
        "Playback needs Spotify Premium." => "Çalmak için Spotify Premium gerekir.",
        "This song could not be played" => "Bu şarkı çalınamadı",
        "The player could not start" => "Oynatıcı açılamadı",
        _ => return None,
    })
}
