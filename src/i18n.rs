//! Один язык для окна, трея, фоновых запросов и уведомлений.

#[cfg(not(test))]
use std::sync::atomic::{AtomicBool, Ordering};

#[cfg(not(test))]
static RU: AtomicBool = AtomicBool::new(false);

// Параллельные тесты не меняют язык друг другу и не зависят от локали машины.
#[cfg(test)]
thread_local! {
    static RU: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
}

fn russian_locale(locale: &str) -> bool {
    locale.split(['-', '_', '.', '@']).next().is_some_and(|lang| lang.eq_ignore_ascii_case("ru"))
}

pub fn set_language(id: &str) {
    let ru = match id {
        "ru" => true,
        "en" => false,
        _ => !cfg!(test) && sys_locale::get_locale().as_deref().is_some_and(russian_locale),
    };
    #[cfg(not(test))]
    RU.store(ru, Ordering::Relaxed);
    #[cfg(test)]
    RU.set(ru);
}

pub fn is_ru() -> bool {
    #[cfg(not(test))]
    { RU.load(Ordering::Relaxed) }
    #[cfg(test)]
    { RU.get() }
}

pub fn tr(ru: &'static str, en: &'static str) -> &'static str {
    if is_ru() { ru } else { en }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_detects_the_language_not_the_region() {
        for locale in ["ru", "ru-RU", "RU_by.UTF-8", "ru.UTF-8"] {
            assert!(russian_locale(locale), "{locale}");
        }
        for locale in ["en-RU", "uk-UA", "rus", "C", ""] {
            assert!(!russian_locale(locale), "{locale}");
        }
    }

    #[test]
    fn language_changes_without_restart() {
        set_language("en");
        assert!(!is_ru());
        assert_eq!(tr("Язык", "Language"), "Language");
        set_language("ru");
        assert!(is_ru());
        assert_eq!(tr("Язык", "Language"), "Язык");
    }
}
