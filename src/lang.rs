//! Taal van de app: Nederlands of Engels. Beide teksten staan naast elkaar op de plek waar ze
//! gebruikt worden: `t("Nederlands", "English")`, of `tf!` met waarden erin.

use std::sync::atomic::{AtomicBool, Ordering};

static ENGLISH: AtomicBool = AtomicBool::new(false);

pub fn english() -> bool {
    ENGLISH.load(Ordering::Relaxed)
}

pub fn set(en: bool) {
    ENGLISH.store(en, Ordering::Relaxed);
}

/// Eigen keuze uit de instellingen, anders de taal van het systeem.
pub fn init() {
    let system = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .filter_map(|k| std::env::var(k).ok())
        .find(|v| !v.is_empty());
    set(is_english(crate::config::get("language").as_deref(), system.as_deref()));
}

fn is_english(chosen: Option<&str>, system: Option<&str>) -> bool {
    match chosen {
        Some("nl") => false,
        Some("en") => true,
        _ => !system.is_some_and(|s| s.starts_with("nl")),
    }
}

pub fn t(nl: &'static str, en: &'static str) -> &'static str {
    if english() { en } else { nl }
}

#[macro_export]
macro_rules! tf {
    ($nl:literal, $en:literal $(, $a:expr)* $(,)?) => {
        if $crate::lang::english() { format!($en $(, $a)*) } else { format!($nl $(, $a)*) }
    };
}

#[cfg(test)]
mod tests {
    use super::is_english;

    #[test]
    fn choice_goes_before_system() {
        assert!(!is_english(None, Some("nl_NL.UTF-8")));
        assert!(is_english(None, Some("de_DE.UTF-8")));
        assert!(is_english(None, None));
        assert!(is_english(Some("en"), Some("nl_NL.UTF-8")));
        assert!(!is_english(Some("nl"), Some("en_US.UTF-8")));
    }
}
