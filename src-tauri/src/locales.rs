//! Native menu texts, embedded at build time from `src/i18n/locales/*.json`
//! (see `build.rs`): a new language file shows up here with no Rust change.

pub struct Locale {
    /// File name: `en`, `fr`, `sr`…
    pub code: &'static str,
    /// The language's own name, shown in the Language menu.
    pub name: &'static str,
    pub menu: &'static [(&'static str, &'static str)],
}

include!(concat!(env!("OUT_DIR"), "/locales.rs"));

pub const FALLBACK: &str = "en";

pub fn find(code: &str) -> &'static Locale {
    LOCALES
        .iter()
        .find(|l| l.code == code)
        .or_else(|| LOCALES.iter().find(|l| l.code == FALLBACK))
        .expect("the English locale is always embedded")
}

pub fn codes() -> Vec<&'static str> {
    LOCALES.iter().map(|l| l.code).collect()
}

impl Locale {
    /// A menu text, falling back to English, then to the key itself.
    pub fn text(&'static self, key: &'static str) -> &'static str {
        let lookup =
            |locale: &'static Locale| locale.menu.iter().find(|(k, _)| *k == key).map(|(_, v)| *v);
        lookup(self)
            .or_else(|| lookup(find(FALLBACK)))
            .unwrap_or(key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_locale_translates_every_menu_entry() {
        let english = find(FALLBACK);
        assert_eq!(english.code, "en");
        for locale in LOCALES {
            for (key, _) in english.menu {
                assert!(
                    locale.menu.iter().any(|(k, _)| k == key),
                    "{} lacks {key}",
                    locale.code
                );
            }
        }
    }

    #[test]
    fn french_is_embedded() {
        assert_eq!(find("fr").name, "Français");
        assert_eq!(find("fr").text("menu.quit"), "Quitter Furozip");
        assert_eq!(find("xx").code, "en");
    }
}
