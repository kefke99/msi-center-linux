//! Nederlands of Engels, op dezelfde manier als in de app: `t("Nederlands", "English")`.

use std::sync::atomic::{AtomicBool, Ordering};

static ENGLISH: AtomicBool = AtomicBool::new(false);

pub fn english() -> bool {
    ENGLISH.load(Ordering::Relaxed)
}

pub fn set(en: bool) {
    ENGLISH.store(en, Ordering::Relaxed);
}

/// De app geeft de taal door met --nl of --en; in een terminal telt de taal van het systeem.
pub fn init(args: &mut Vec<String>) {
    let system = ["LC_ALL", "LC_MESSAGES", "LANG"].iter().filter_map(|k| std::env::var(k).ok()).find(|v| !v.is_empty());
    let mut en = !system.is_some_and(|s| s.starts_with("nl"));
    args.retain(|a| match a.as_str() {
        "--en" => { en = true; false }
        "--nl" => { en = false; false }
        _ => true,
    });
    set(en);
}

pub fn flag() -> &'static str {
    if english() { "--en" } else { "--nl" }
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
