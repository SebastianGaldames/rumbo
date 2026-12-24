//! English and Spanish UI strings, stored as Fluent (`.ftl`) files in
//! `locales/` and built into the binary.

use fluent_bundle::{FluentBundle, FluentResource};
use unic_langid::LanguageIdentifier;

pub use fluent_bundle::{FluentArgs, FluentValue};

const EN: &str = include_str!("../locales/en.ftl");
const ES: &str = include_str!("../locales/es.ftl");

/// A UI language.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    En,
    Es,
}

impl Lang {
    pub const ALL: [Lang; 2] = [Lang::En, Lang::Es];

    /// The system language if it is supported, English otherwise.
    pub fn from_system() -> Self {
        sys_locale::get_locale()
            .and_then(|l| Self::from_code(&l))
            .unwrap_or(Lang::En)
    }

    /// Reads a language tag such as `es`, `es-CL` or `en_US`.
    pub fn from_code(code: &str) -> Option<Self> {
        let primary = code.split(['-', '_']).next()?.to_ascii_lowercase();
        match primary.as_str() {
            "en" => Some(Lang::En),
            "es" => Some(Lang::Es),
            _ => None,
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::Es => "es",
        }
    }

    /// The other supported language, for a quick toggle.
    pub fn other(self) -> Self {
        match self {
            Lang::En => Lang::Es,
            Lang::Es => Lang::En,
        }
    }

    fn source(self) -> &'static str {
        match self {
            Lang::En => EN,
            Lang::Es => ES,
        }
    }
}

/// Formats UI strings in one language. Switch with [`I18n::set_lang`].
pub struct I18n {
    lang: Lang,
    bundle: FluentBundle<FluentResource>,
}

impl I18n {
    pub fn new(lang: Lang) -> Self {
        Self {
            lang,
            bundle: bundle(lang),
        }
    }

    pub fn lang(&self) -> Lang {
        self.lang
    }

    pub fn set_lang(&mut self, lang: Lang) {
        if lang != self.lang {
            *self = Self::new(lang);
        }
    }

    /// A message without arguments. Unknown ids come back as the id itself.
    pub fn t(&self, id: &str) -> String {
        self.format(id, None)
    }

    /// A message with arguments, e.g. `[("count", 3.into())]`.
    pub fn t_args<'a>(
        &self,
        id: &str,
        args: impl IntoIterator<Item = (&'a str, FluentValue<'a>)>,
    ) -> String {
        let mut fluent_args = FluentArgs::new();
        for (name, value) in args {
            fluent_args.set(name, value);
        }
        self.format(id, Some(&fluent_args))
    }

    /// How long ago a Unix timestamp was, e.g. "3 h ago" / "hace 3 h".
    pub fn ago(&self, timestamp: u64) -> String {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(timestamp, |d| d.as_secs());
        self.ago_at(timestamp, now)
    }

    /// Like [`I18n::ago`], with an explicit current time.
    pub fn ago_at(&self, timestamp: u64, now: u64) -> String {
        let s = now.saturating_sub(timestamp);
        let (n, id) = match s {
            0..60 => return self.t("time-just-now"),
            60..3_600 => (s / 60, "time-minutes"),
            3_600..86_400 => (s / 3_600, "time-hours"),
            86_400..2_592_000 => (s / 86_400, "time-days"),
            2_592_000..31_536_000 => (s / 2_592_000, "time-months"),
            _ => (s / 31_536_000, "time-years"),
        };
        self.t_args(id, [("n", n.into())])
    }

    /// A date and time as `2026-12-18 14:05` in UTC offset `offset_minutes`.
    pub fn date(&self, timestamp: u64, offset_minutes: i32) -> String {
        format_date(timestamp, offset_minutes)
    }

    fn format(&self, id: &str, args: Option<&FluentArgs>) -> String {
        let Some(pattern) = self.bundle.get_message(id).and_then(|m| m.value()) else {
            return id.to_string();
        };
        let mut errors = Vec::new();
        self.bundle
            .format_pattern(pattern, args, &mut errors)
            .into_owned()
    }
}

/// `2026-12-18 14:05` for a Unix timestamp shifted by `offset_minutes`.
pub fn format_date(timestamp: u64, offset_minutes: i32) -> String {
    let secs = timestamp as i64 + i64::from(offset_minutes) * 60;
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    // Days to civil date (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}",
        rem / 3_600,
        rem % 3_600 / 60
    )
}

fn bundle(lang: Lang) -> FluentBundle<FluentResource> {
    let id: LanguageIdentifier = lang.code().parse().expect("valid language tag");
    let mut bundle = FluentBundle::new(vec![id]);
    // GPUI draws the Unicode isolation marks Fluent adds around arguments.
    bundle.set_use_isolating(false);
    let resource = FluentResource::try_new(lang.source().to_string())
        .unwrap_or_else(|(_, errors)| panic!("invalid {} strings: {errors:?}", lang.code()));
    bundle
        .add_resource(resource)
        .expect("no duplicate message ids");
    bundle
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(lang: Lang) -> Vec<String> {
        let resource = FluentResource::try_new(lang.source().to_string()).unwrap();
        let mut ids: Vec<String> = resource
            .entries()
            .filter_map(|e| match e {
                fluent_syntax::ast::Entry::Message(m) => Some(m.id.name.to_string()),
                _ => None,
            })
            .collect();
        ids.sort();
        ids
    }

    #[test]
    fn both_languages_have_the_same_messages() {
        let en = ids(Lang::En);
        assert!(!en.is_empty());
        assert_eq!(en, ids(Lang::Es));
    }

    #[test]
    fn every_message_formats_without_errors() {
        for lang in Lang::ALL {
            let i18n = I18n::new(lang);
            for id in ids(lang) {
                let mut args = FluentArgs::new();
                for name in [
                    "count", "n", "push", "pull", "ahead", "behind", "size", "removed", "total",
                    "number", "to", "branches", "commits",
                ] {
                    args.set(name, 2);
                }
                args.set("base", "main");
                args.set("error", "x");
                args.set("when", "x");
                for name in [
                    "path", "name", "file", "from", "summary", "keys", "commit", "current",
                    "target", "remote", "branch", "a", "b", "move", "pick", "author", "tool",
                    "url", "host", "forge", "command", "version", "login", "via", "message", "key",
                    "year", "month", "day", "title", "repo", "site", "editor", "column", "status",
                    "list", "head", "on", "project", "email",
                ] {
                    args.set(name, "x");
                }
                let pattern = i18n.bundle.get_message(&id).unwrap().value().unwrap();
                let mut errors = Vec::new();
                let text = i18n
                    .bundle
                    .format_pattern(pattern, Some(&args), &mut errors);
                assert!(errors.is_empty(), "{lang:?} {id}: {errors:?}");
                assert!(!text.is_empty());
            }
        }
    }

    #[test]
    fn plurals() {
        let en = I18n::new(Lang::En);
        let es = I18n::new(Lang::Es);
        assert_eq!(
            en.t_args("status-changed-files", [("count", 1.into())]),
            "1 changed file"
        );
        assert_eq!(
            en.t_args("status-changed-files", [("count", 4.into())]),
            "4 changed files"
        );
        assert_eq!(
            es.t_args("status-changed-files", [("count", 1.into())]),
            "1 archivo cambiado"
        );
        assert_eq!(
            es.t_args("status-changed-files", [("count", 4.into())]),
            "4 archivos cambiados"
        );
        assert_eq!(
            es.t_args(
                "status-ahead",
                [("count", 2.into()), ("base", "main".into())]
            ),
            "2 commits tuyos que main no tiene"
        );
        assert_eq!(
            en.t_args(
                "status-behind",
                [("count", 1.into()), ("base", "main".into())]
            ),
            "1 commit behind main"
        );
    }

    #[test]
    fn relative_time() {
        let en = I18n::new(Lang::En);
        let es = I18n::new(Lang::Es);
        let now = 100_000_000;
        assert_eq!(en.ago_at(now - 5, now), "just now");
        assert_eq!(es.ago_at(now - 5, now), "recién");
        assert_eq!(en.ago_at(now - 120, now), "2 min ago");
        assert_eq!(es.ago_at(now - 7_200, now), "hace 2 h");
        assert_eq!(es.ago_at(now - 86_400, now), "hace 1 día");
        assert_eq!(es.ago_at(now - 3 * 86_400, now), "hace 3 días");
        assert_eq!(en.ago_at(now - 3 * 86_400, now), "3 d ago");
        assert_eq!(es.ago_at(now - 2_592_000, now), "hace 1 mes");
        assert_eq!(es.ago_at(now - 2 * 31_536_000, now), "hace 2 años");
        assert_eq!(en.ago_at(now + 50, now), "just now");
    }

    #[test]
    fn language_codes_and_switching() {
        assert_eq!(Lang::from_code("es-CL"), Some(Lang::Es));
        assert_eq!(Lang::from_code("en_US"), Some(Lang::En));
        assert_eq!(Lang::from_code("fr"), None);
        let mut i18n = I18n::new(Lang::En);
        assert_eq!(i18n.t("open-folder"), "Open folder");
        i18n.set_lang(Lang::Es);
        assert_eq!(i18n.lang(), Lang::Es);
        assert_eq!(i18n.t("open-folder"), "Abrir carpeta");
        assert_eq!(i18n.t("missing-id"), "missing-id");
    }

    #[test]
    fn dates() {
        assert_eq!(format_date(0, 0), "1970-01-01 00:00");
        assert_eq!(format_date(1_700_000_000, 0), "2023-11-14 22:13");
        assert_eq!(format_date(1_700_000_000, -180), "2023-11-14 19:13");
        assert_eq!(format_date(951_782_400, 0), "2000-02-29 00:00");
    }
}
