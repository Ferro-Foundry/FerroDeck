//! Pure-Rust 20-language (19 non-English + English) i18n & RTL table (replaces `I18n.java`).

#![allow(dead_code)]

pub const LANGUAGES: &[(&str, &str, bool, bool)] = &[
    // (code, native_name, is_rtl, default_24h)
    ("en", "English", false, false),
    ("tr", "Türkçe", false, true),
    ("az", "Azərbaycan", false, true),
    ("de", "Deutsch", false, true),
    ("es", "Español", false, true),
    ("fr", "Français", false, true),
    ("it", "Italiano", false, true),
    ("pl", "Polski", false, true),
    ("pt-BR", "Português (Brasil)", false, true),
    ("pt", "Português", false, true),
    ("sv", "Svenska", false, true),
    ("vi", "Tiếng Việt", false, true),
    ("ru", "Русский", false, true),
    ("uk", "Українська", false, true),
    ("he", "עברית", true, true),
    ("ar", "العربية", true, false),
    ("hi", "हिन्दी", false, false),
    ("zh", "中文", false, true),
    ("ja", "日本語", false, true),
    ("ko", "한국어", false, true),
];

pub fn is_rtl(lang: &str) -> bool {
    LANGUAGES
        .iter()
        .find(|(c, _, _, _)| *c == lang)
        .map(|(_, _, rtl, _)| *rtl)
        .unwrap_or(false)
}

pub fn default_24h(lang: &str) -> bool {
    LANGUAGES
        .iter()
        .find(|(c, _, _, _)| *c == lang)
        .map(|(_, _, _, h24)| *h24)
        .unwrap_or(true)
}

pub fn normalize_lang(raw: &str) -> &'static str {
    let low = raw.trim().to_ascii_lowercase();
    let code = if low == "iw" { "he" } else { low.as_str() };
    LANGUAGES
        .iter()
        .find(|(c, _, _, _)| c.to_ascii_lowercase() == code)
        .map(|(c, _, _, _)| *c)
        .unwrap_or("en")
}

/// Core navigation & UI label lookup across the supported language set.
pub fn tr(lang: &str, key: &str) -> &'static str {
    match (lang, key) {
        ("tr", "home") => "ANA SAYFA",
        ("tr", "apps") => "UYGULAMALAR",
        ("tr", "inputs") => "GİRİŞLER",
        ("tr", "widgets") => "ARAÇLAR",
        ("tr", "settings") => "AYARLAR",
        ("es", "home") => "INICIO",
        ("es", "apps") => "APPS",
        ("es", "inputs") => "ENTRADAS",
        ("es", "widgets") => "WIDGETS",
        ("es", "settings") => "AJUSTES",
        ("fr", "home") => "ACCUEIL",
        ("fr", "apps") => "APPS",
        ("fr", "inputs") => "ENTRÉES",
        ("fr", "widgets") => "WIDGETS",
        ("fr", "settings") => "RÉGLAGES",
        ("de", "home") => "START",
        ("de", "apps") => "APPS",
        ("de", "inputs") => "EINGÄNGE",
        ("de", "widgets") => "WIDGETS",
        ("de", "settings") => "EINSTELLUNGEN",
        ("ar", "home") => "الرئيسية",
        ("ar", "apps") => "التطبيقات",
        ("ar", "inputs") => "المدخلات",
        ("ar", "widgets") => "الأدوات",
        ("ar", "settings") => "الإعدادات",
        ("he", "home") => "בית",
        ("he", "apps") => "אפליקציות",
        ("he", "inputs") => "כניסות",
        ("he", "widgets") => "ווידג׳טים",
        ("he", "settings") => "הגדרות",
        ("hi", "home") => "होम",
        ("hi", "apps") => "ऐप्स",
        ("hi", "inputs") => "इनपुट",
        ("hi", "widgets") => "विजेट",
        ("hi", "settings") => "सेटिंग्स",
        ("ru", "home") => "ГЛАВНАЯ",
        ("ru", "apps") => "ПРИЛОЖЕНИЯ",
        ("ru", "inputs") => "ВХОДЫ",
        ("ru", "widgets") => "ВИДЖЕТЫ",
        ("ru", "settings") => "НАСТРОЙКИ",
        ("uk", "home") => "ГОЛОВНА",
        ("uk", "apps") => "ДОДАТКИ",
        ("uk", "inputs") => "ВХОДИ",
        ("uk", "widgets") => "ВІДЖЕТИ",
        ("uk", "settings") => "НАЛАШТУВАННЯ",
        ("ja", "home") => "ホーム",
        ("ja", "apps") => "アプリ",
        ("ja", "inputs") => "入力",
        ("ja", "widgets") => "ウィジェット",
        ("ja", "settings") => "設定",
        ("zh", "home") => "主页",
        ("zh", "apps") => "应用",
        ("zh", "inputs") => "输入源",
        ("zh", "widgets") => "小组件",
        ("zh", "settings") => "设置",
        ("ko", "home") => "홈",
        ("ko", "apps") => "앱",
        ("ko", "inputs") => "입력",
        ("ko", "widgets") => "위젯",
        ("ko", "settings") => "설정",
        ("it", "settings") => "IMPOSTAZIONI",
        ("pt", "settings") | ("pt-BR", "settings") => "DEFINIÇÕES",
        ("pl", "settings") => "USTAWIENIA",
        ("sv", "settings") => "INSTÄLLNINGAR",
        ("vi", "settings") => "CÀI ĐẶT",
        ("az", "settings") => "AYARLAR",
        (_, "home") => "HOME",
        (_, "apps") => "APPS",
        (_, "inputs") => "INPUTS",
        (_, "widgets") => "WIDGETS",
        (_, "settings") => "SETTINGS",
        (_, "control_center") => "CONTROL CENTER",
        (_, "whos_watching") => "WHO'S WATCHING?",
        (_, "sources") => "TV INPUTS & SOURCES",
        (_, _) => "",
    }
}
