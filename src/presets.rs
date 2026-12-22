// One-click search platform suggestions shown on /setup.
// (name, icon key, url_template with {q}, results_in_mobile)
// Only services with a working web search route belong here: Disney+,
// HBO Max, Hulu and Paramount+ 404 (or land on a marketing page), so
// they are launcher-only presets (PRESETS) or gone.
pub const SEARCH_PRESETS: &[(&str, &str, &str, bool)] = &[
    // Directos primero: {slug} lleva al canal en directo con solo el nombre.
    (
        "YouTube (directo)",
        "youtube",
        "https://www.youtube.com/@{slug}/live",
        false,
    ),
    (
        "Twitch (directo)",
        "twitch",
        "https://www.twitch.tv/{slug}",
        false,
    ),
    ("Kick (directo)", "kick", "https://kick.com/{slug}", false),
    // Búsquedas: {q} lleva a la página de resultados del servicio.
    (
        "YouTube",
        "youtube",
        "https://www.youtube.com/results?search_query={q}",
        true,
    ),
    (
        "Prime Video",
        "amazon-prime-video",
        "https://www.primevideo.com/search/ref=atv_nb_sr?phrase={q}",
        false,
    ),
    (
        "Netflix",
        "netflix",
        "https://www.netflix.com/search?q={q}",
        false,
    ),
    (
        "Apple TV",
        "appletv",
        "https://tv.apple.com/search?term={q}",
        false,
    ),
    (
        "Movistar+",
        "movistar",
        "https://www.movistarplus.es/buscador?q={q}",
        false,
    ),
    (
        "RTVE",
        "rtve",
        "https://www.rtve.es/play/buscador/?query={q}",
        false,
    ),
    (
        "3Cat",
        "3cat",
        "https://www.3cat.cat/3cat/cercador/?cerca={q}",
        false,
    ),
    (
        "Atresplayer",
        "antena3",
        "https://www.atresplayer.com/buscador?q={q}",
        false,
    ),
    (
        "Twitch (buscar)",
        "twitch",
        "https://www.twitch.tv/search?term={q}",
        false,
    ),
    (
        "Spotify",
        "spotify",
        "https://open.spotify.com/search/{q}",
        false,
    ),
    (
        "Google",
        "google",
        "https://www.google.com/search?q={q}",
        false,
    ),
];

// One-click launcher suggestions shown only on the PC setup page.
// (name, icon key, kind, value) — mostly URLs, which work on any PC.
// Icon keys name a file in icons/; "" means automatic (by name/URL).
pub const PRESETS: &[(&str, &str, &str, &str)] = &[
    ("YouTube", "youtube", "url", "https://www.youtube.com"),
    ("Google", "google", "url", "https://www.google.com"),
    ("Netflix", "netflix", "url", "https://www.netflix.com"),
    ("Spotify", "spotify", "url", "https://open.spotify.com"),
    ("Twitch", "twitch", "url", "https://www.twitch.tv"),
    (
        "Disney+",
        "disney-plus",
        "url",
        "https://www.disneyplus.com",
    ),
    (
        "Prime Video",
        "amazon-prime-video",
        "url",
        "https://www.primevideo.com",
    ),
    // Max was rebranded back to HBO Max; www.max.com is only a marketing
    // page, so the player URL is the single entry. Hulu (US-only, now
    // folded into Disney+) and Paramount+ (closed in Spain) are gone.
    ("HBO Max", "hbomax", "url", "https://play.hbomax.com"),
    ("Apple TV", "appletv", "url", "https://tv.apple.com"),
    (
        "Movistar+",
        "movistar",
        "url",
        "https://www.movistarplus.es",
    ),
    ("RTVE", "rtve", "url", "https://www.rtve.es/play/"),
    ("3Cat", "3cat", "url", "https://www.3cat.cat"),
    (
        "Atresplayer",
        "antena3",
        "url",
        "https://www.atresplayer.com",
    ),
    ("Kick", "kick", "url", "https://kick.com"),
    ("ChatGPT", "chatgpt", "url", "https://chatgpt.com"),
    ("VLC", "vlc", "cmd", "vlc.exe"),
    ("Steam", "steam", "url", "steam://open/main"),
    ("Discord", "discord", "url", "https://discord.com/app"),
];
