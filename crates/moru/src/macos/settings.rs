//! Viewer settings, stored in the user's defaults.
use super::strings::Language;
use objc2::rc::Retained;
use objc2_app_kit::{NSAppearance, NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSApplication};
use objc2_foundation::{NSArray, NSBundle, NSGlobalDomain, NSLocale, NSString, NSUserDefaults};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum LanguageChoice {
    System,
    Korean,
    English,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Theme {
    System,
    Light,
    Dark,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Settings {
    pub language: LanguageChoice,
    pub theme: Theme,
    pub markdown_preview: bool,
    pub text_font_size: f64,
    pub allow_remote_images: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: LanguageChoice::System,
            theme: Theme::System,
            markdown_preview: false,
            text_font_size: 15.0,
            allow_remote_images: true,
        }
    }
}

pub(super) const MIN_FONT_SIZE: f64 = 10.0;
pub(super) const MAX_FONT_SIZE: f64 = 30.0;

const LANGUAGE: &str = "language";
const THEME: &str = "theme";
const MARKDOWN_MODE: &str = "markdownInitialMode";
const FONT_SIZE: &str = "textFontSize";
const REMOTE_IMAGES: &str = "allowRemoteImages";
const APPLE_LANGUAGES: &str = "AppleLanguages";

/// Unknown or missing values fall back to the defaults, so a damaged store never breaks launch.
fn from_stored(
    language: Option<&str>,
    theme: Option<&str>,
    markdown_mode: Option<&str>,
    font: Option<&str>,
    remote: Option<bool>,
) -> Settings {
    let default = Settings::default();
    Settings {
        language: match language {
            Some("korean") => LanguageChoice::Korean,
            Some("english") => LanguageChoice::English,
            _ => default.language,
        },
        theme: match theme {
            Some("light") => Theme::Light,
            Some("dark") => Theme::Dark,
            _ => default.theme,
        },
        markdown_preview: markdown_mode == Some("preview"),
        text_font_size: font
            .and_then(|size| size.trim().parse::<f64>().ok())
            .map_or(default.text_font_size, |size| {
                size.clamp(MIN_FONT_SIZE, MAX_FONT_SIZE)
            }),
        allow_remote_images: remote.unwrap_or(default.allow_remote_images),
    }
}

fn key(name: &str) -> Retained<NSString> {
    NSString::from_str(name)
}

pub(super) fn load() -> Settings {
    let defaults = NSUserDefaults::standardUserDefaults();
    let present = |name| defaults.objectForKey(&key(name)).is_some();
    let text = |name| defaults.stringForKey(&key(name)).map(|s| s.to_string());
    from_stored(
        text(LANGUAGE).as_deref(),
        text(THEME).as_deref(),
        text(MARKDOWN_MODE).as_deref(),
        text(FONT_SIZE).as_deref(),
        present(REMOTE_IMAGES).then(|| defaults.boolForKey(&key(REMOTE_IMAGES))),
    )
}

pub(super) fn save(settings: &Settings) {
    let defaults = NSUserDefaults::standardUserDefaults();
    let set_text = |name, value: &str| {
        // NSString is a property-list object, as NSUserDefaults requires.
        unsafe { defaults.setObject_forKey(Some(&NSString::from_str(value)), &key(name)) };
    };
    set_text(
        LANGUAGE,
        match settings.language {
            LanguageChoice::System => "system",
            LanguageChoice::Korean => "korean",
            LanguageChoice::English => "english",
        },
    );
    set_text(
        THEME,
        match settings.theme {
            Theme::System => "system",
            Theme::Light => "light",
            Theme::Dark => "dark",
        },
    );
    set_text(
        MARKDOWN_MODE,
        if settings.markdown_preview {
            "preview"
        } else {
            "text"
        },
    );
    defaults.setInteger_forKey(settings.text_font_size as isize, &key(FONT_SIZE));
    defaults.setBool_forKey(settings.allow_remote_images, &key(REMOTE_IMAGES));
}

/// The app-level `AppleLanguages` value to write when the language setting changes from
/// `old` to `new` (`Some(None)` removes it), or `None` to leave it alone — it may hold a
/// per-app language chosen in macOS System Settings.
fn language_override(old: LanguageChoice, new: LanguageChoice) -> Option<Option<&'static str>> {
    (old != new).then_some(match new {
        LanguageChoice::System => None,
        LanguageChoice::Korean => Some("ko"),
        LanguageChoice::English => Some("en"),
    })
}

/// Saves the language choice; AppKit reads the override at the next launch for its own UI.
pub(super) fn save_language(old: LanguageChoice, new: LanguageChoice) {
    let defaults = NSUserDefaults::standardUserDefaults();
    match language_override(old, new) {
        None => {}
        Some(Some(code)) => {
            let languages = NSArray::from_retained_slice(&[NSString::from_str(code)]);
            // An array of strings is a property-list object.
            unsafe { defaults.setObject_forKey(Some(&languages), &key(APPLE_LANGUAGES)) };
        }
        Some(None) => defaults.removeObjectForKey(&key(APPLE_LANGUAGES)),
    }
}

pub(super) fn resolve_language(choice: LanguageChoice, localization: Option<&str>) -> Language {
    match choice {
        LanguageChoice::Korean => Language::Korean,
        LanguageChoice::English => Language::English,
        LanguageChoice::System if localization.is_some_and(|l| l.starts_with("ko")) => {
            Language::Korean
        }
        LanguageChoice::System => Language::English,
    }
}

/// The language AppKit picks for this app: the bundle's best match, or the user's first
/// preferred language when run outside an app bundle (`cargo run`).
pub(super) fn current_localization() -> Option<String> {
    let bundle = NSBundle::mainBundle();
    let languages = if bundle.bundleIdentifier().is_some() {
        bundle.preferredLocalizations()
    } else {
        NSLocale::preferredLanguages()
    };
    languages.firstObject().map(|l| l.to_string())
}

/// The user's first system-wide preferred language, ignoring this app's own override.
pub(super) fn system_language() -> Option<String> {
    // NSGlobalDomain is a framework constant string.
    let global = NSUserDefaults::standardUserDefaults()
        .persistentDomainForName(unsafe { NSGlobalDomain })?;
    let languages = global.objectForKey(&key(APPLE_LANGUAGES))?;
    let languages = languages.downcast::<NSArray>().ok()?;
    let first = languages.firstObject()?.downcast::<NSString>().ok()?;
    Some(first.to_string())
}

pub(super) fn apply_theme(app: &NSApplication, theme: Theme) {
    // Framework constants available since macOS 10.14.
    let name = unsafe {
        match theme {
            Theme::System => None,
            Theme::Light => Some(NSAppearanceNameAqua),
            Theme::Dark => Some(NSAppearanceNameDarkAqua),
        }
    };
    app.setAppearance(name.and_then(NSAppearance::appearanceNamed).as_deref());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_stored_values() {
        assert_eq!(
            from_stored(None, None, None, None, None),
            Settings::default()
        );
        let s = from_stored(
            Some("english"),
            Some("dark"),
            Some("preview"),
            Some("500"),
            Some(false),
        );
        assert_eq!(
            (
                s.language,
                s.theme,
                s.markdown_preview,
                s.text_font_size,
                s.allow_remote_images
            ),
            (LanguageChoice::English, Theme::Dark, true, 30.0, false)
        );
        let bad = from_stored(Some("x"), Some("blue"), Some("?"), Some("3"), None);
        assert_eq!(
            (
                bad.language,
                bad.theme,
                bad.markdown_preview,
                bad.text_font_size,
                bad.allow_remote_images
            ),
            (LanguageChoice::System, Theme::System, false, 10.0, true)
        );
    }

    #[test]
    fn unreadable_font_size_uses_the_default() {
        let size = |text| from_stored(None, None, None, Some(text), None).text_font_size;
        assert_eq!(size("big"), 15.0);
        assert_eq!(size("12"), 12.0);
    }

    #[test]
    fn language_override_changes_only_with_the_language() {
        use LanguageChoice::*;
        assert_eq!(language_override(System, System), None);
        assert_eq!(language_override(English, English), None);
        assert_eq!(language_override(System, English), Some(Some("en")));
        assert_eq!(language_override(English, Korean), Some(Some("ko")));
        assert_eq!(language_override(Korean, System), Some(None));
    }

    #[test]
    fn resolves_system_language_from_localization() {
        assert_eq!(
            resolve_language(LanguageChoice::System, Some("ko")),
            Language::Korean
        );
        assert_eq!(
            resolve_language(LanguageChoice::System, Some("ko-KR")),
            Language::Korean
        );
        assert_eq!(
            resolve_language(LanguageChoice::System, Some("en")),
            Language::English
        );
        assert_eq!(
            resolve_language(LanguageChoice::System, None),
            Language::English
        );
        assert_eq!(
            resolve_language(LanguageChoice::Korean, Some("en")),
            Language::Korean
        );
    }
}
