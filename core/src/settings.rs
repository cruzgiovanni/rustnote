use crate::files::write_atomically;
use crate::keymap::{Keymap, KeymapError};
use crate::theme::{Appearance, DARK_THEME, DEFAULT_THEME, SYSTEM_THEME};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::time::Duration;

pub const SETTINGS_FILE: &str = "settings.json";
const BROKEN_SETTINGS_FILE: &str = "settings.broken.json";

const HOURS_PER_DAY: u32 = 24;
const SECONDS_PER_HOUR: u64 = 3_600;
const MAX_RETENTION_HOURS: u32 = 3_650 * HOURS_PER_DAY;
const FOREVER: &str = "never";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrashRetention {
    Forever,
    Hours(u32),
}

impl TrashRetention {
    pub fn duration(self) -> Option<Duration> {
        match self {
            Self::Forever => None,
            Self::Hours(hours) => Some(Duration::from_secs(u64::from(hours) * SECONDS_PER_HOUR)),
        }
    }
}

impl Default for TrashRetention {
    fn default() -> Self {
        Self::Hours(HOURS_PER_DAY)
    }
}

impl FromStr for TrashRetention {
    type Err = SettingsError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let normalized = text.trim().to_ascii_lowercase();
        let invalid = || SettingsError::InvalidRetention(text.to_owned());
        if normalized == FOREVER {
            return Ok(Self::Forever);
        }
        let (amount, hours_per_unit) = if let Some(amount) = normalized.strip_suffix('h') {
            (amount, 1)
        } else if let Some(amount) = normalized.strip_suffix('d') {
            (amount, HOURS_PER_DAY)
        } else {
            return Err(invalid());
        };
        let amount: u32 = amount.parse().map_err(|_| invalid())?;
        amount
            .checked_mul(hours_per_unit)
            .filter(|hours| (1..=MAX_RETENTION_HOURS).contains(hours))
            .map(Self::Hours)
            .ok_or_else(invalid)
    }
}

impl fmt::Display for TrashRetention {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Forever => f.write_str(FOREVER),
            Self::Hours(hours) if hours % HOURS_PER_DAY == 0 => {
                write!(f, "{}d", hours / HOURS_PER_DAY)
            }
            Self::Hours(hours) => write!(f, "{hours}h"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FontSize(u16);

impl FontSize {
    pub const MIN: u16 = 9;
    pub const MAX: u16 = 36;
    const DEFAULT: u16 = 14;

    pub fn new(points: u16) -> Option<Self> {
        (Self::MIN..=Self::MAX)
            .contains(&points)
            .then_some(Self(points))
    }

    pub fn points(self) -> u16 {
        self.0
    }
}

impl Default for FontSize {
    fn default() -> Self {
        Self(Self::DEFAULT)
    }
}

#[derive(Debug)]
pub enum SettingsError {
    Io(io::Error),
    InvalidJson(String),
    EmptyTheme(&'static str),
    InvalidFontSize(u16),
    InvalidRetention(String),
    Keymap(KeymapError),
}

impl fmt::Display for SettingsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "could not read settings: {error}"),
            Self::InvalidJson(reason) => write!(f, "invalid settings: {reason}"),
            Self::EmptyTheme(key) => write!(f, "{key} cannot be empty"),
            Self::InvalidFontSize(points) => write!(
                f,
                "font_size {points} is out of range, use {} to {}",
                FontSize::MIN,
                FontSize::MAX
            ),
            Self::InvalidRetention(text) => write!(
                f,
                "trash_retention {text:?} is invalid, use hours like \"1h\", days like \"7d\" or \"{FOREVER}\""
            ),
            Self::Keymap(error) => write!(f, "keymap: {error}"),
        }
    }
}

impl std::error::Error for SettingsError {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    pub theme: String,
    pub light_theme: String,
    pub dark_theme: String,
    pub window_shadow: bool,
    pub font_size: FontSize,
    pub trash_retention: TrashRetention,
    pub delete_immediately: bool,
    pub keymap: Keymap,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
struct SettingsFile {
    theme: String,
    light_theme: String,
    dark_theme: String,
    window_shadow: bool,
    font_size: u16,
    trash_retention: String,
    delete_immediately: bool,
    keymap: Map<String, Value>,
}

impl Default for SettingsFile {
    fn default() -> Self {
        Self::from(&Settings::default())
    }
}

impl From<&Settings> for SettingsFile {
    fn from(settings: &Settings) -> Self {
        Self {
            theme: settings.theme.clone(),
            light_theme: settings.light_theme.clone(),
            dark_theme: settings.dark_theme.clone(),
            window_shadow: settings.window_shadow,
            font_size: settings.font_size.points(),
            trash_retention: settings.trash_retention.to_string(),
            delete_immediately: settings.delete_immediately,
            keymap: settings.keymap.overrides(),
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: SYSTEM_THEME.to_owned(),
            light_theme: DEFAULT_THEME.to_owned(),
            dark_theme: DARK_THEME.to_owned(),
            window_shadow: true,
            font_size: FontSize::default(),
            trash_retention: TrashRetention::default(),
            delete_immediately: false,
            keymap: Keymap::default(),
        }
    }
}

impl Settings {
    pub fn path_in(root: &Path) -> PathBuf {
        root.join(SETTINGS_FILE)
    }

    pub fn from_json(json: &str) -> Result<Self, SettingsError> {
        let file: SettingsFile = serde_json::from_str(json)
            .map_err(|error| SettingsError::InvalidJson(error.to_string()))?;
        Ok(Self {
            theme: theme_name(&file.theme, "theme")?,
            light_theme: theme_name(&file.light_theme, "light_theme")?,
            dark_theme: theme_name(&file.dark_theme, "dark_theme")?,
            window_shadow: file.window_shadow,
            font_size: FontSize::new(file.font_size)
                .ok_or(SettingsError::InvalidFontSize(file.font_size))?,
            trash_retention: file.trash_retention.parse()?,
            delete_immediately: file.delete_immediately,
            keymap: Keymap::from_overrides(&file.keymap).map_err(SettingsError::Keymap)?,
        })
    }

    pub fn theme_name(&self, appearance: Appearance) -> &str {
        match (self.theme.as_str(), appearance) {
            (SYSTEM_THEME, Appearance::Light) => &self.light_theme,
            (SYSTEM_THEME, Appearance::Dark) => &self.dark_theme,
            (name, _) => name,
        }
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(&SettingsFile::from(self)).expect("settings always serialize")
    }

    pub fn load(path: &Path) -> Result<Self, SettingsError> {
        match fs::read_to_string(path) {
            Ok(json) => Self::from_json(&json),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(SettingsError::Io(error)),
        }
    }

    pub fn set_aside(path: &Path) -> io::Result<()> {
        fs::rename(path, path.with_file_name(BROKEN_SETTINGS_FILE))
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        let json = self.to_json();
        write_atomically(path, |writer| writer.write_all(json.as_bytes()))
    }
}

fn theme_name(text: &str, key: &'static str) -> Result<String, SettingsError> {
    let name = text.trim();
    if name.is_empty() {
        return Err(SettingsError::EmptyTheme(key));
    }
    Ok(name.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keymap::Action;

    fn retention(text: &str) -> TrashRetention {
        text.parse()
            .unwrap_or_else(|error| panic!("{text:?}: {error}"))
    }

    #[test]
    fn defaults() {
        let settings = Settings::default();
        assert_eq!(settings.theme, SYSTEM_THEME);
        assert_eq!(settings.light_theme, DEFAULT_THEME);
        assert_eq!(settings.dark_theme, DARK_THEME);
        assert!(settings.window_shadow);
        assert_eq!(settings.font_size.points(), 14);
        assert_eq!(settings.trash_retention, TrashRetention::Hours(24));
        assert!(!settings.delete_immediately);
        assert_eq!(settings.keymap, Keymap::default());
        assert_eq!(Settings::from_json("{}").unwrap(), settings);
    }

    #[test]
    fn retention_accepts_hours_days_and_never() {
        assert_eq!(retention("1h"), TrashRetention::Hours(1));
        assert_eq!(retention(" 12H "), TrashRetention::Hours(12));
        assert_eq!(retention("1d"), TrashRetention::Hours(24));
        assert_eq!(retention("30d"), TrashRetention::Hours(720));
        assert_eq!(retention("never"), TrashRetention::Forever);
        assert_eq!(retention("1h").duration(), Some(Duration::from_secs(3_600)));
        assert_eq!(TrashRetention::Forever.duration(), None);
    }

    #[test]
    fn retention_rejects_nonsense() {
        for invalid in [
            "",
            "0h",
            "0d",
            "h",
            "d",
            "1w",
            "-1d",
            "1.5d",
            "99999d",
            "1ç",
            "4294967295d",
        ] {
            assert!(
                matches!(
                    invalid.parse::<TrashRetention>(),
                    Err(SettingsError::InvalidRetention(_))
                ),
                "{invalid:?}"
            );
        }
    }

    #[test]
    fn retention_prints_in_the_largest_whole_unit() {
        for (hours, text) in [(1, "1h"), (36, "36h"), (48, "2d"), (720, "30d")] {
            assert_eq!(TrashRetention::Hours(hours).to_string(), text);
            assert_eq!(retention(text), TrashRetention::Hours(hours));
        }
        assert_eq!(TrashRetention::Forever.to_string(), "never");
    }

    #[test]
    fn automatic_theme_uses_the_theme_chosen_for_each_appearance() {
        let mut settings =
            Settings::from_json(r#"{ "light_theme": "areia", "dark_theme": "noite" }"#).unwrap();
        assert_eq!(settings.theme_name(Appearance::Light), "areia");
        assert_eq!(settings.theme_name(Appearance::Dark), "noite");
        settings.theme = "papel".to_owned();
        assert_eq!(settings.theme_name(Appearance::Dark), "papel");
    }

    #[test]
    fn font_size_is_bounded() {
        assert!(FontSize::new(FontSize::MIN - 1).is_none());
        assert!(FontSize::new(FontSize::MAX + 1).is_none());
        assert_eq!(
            FontSize::new(FontSize::MIN).map(FontSize::points),
            Some(FontSize::MIN)
        );
        let error = Settings::from_json(r#"{ "font_size": 80 }"#).unwrap_err();
        assert!(matches!(error, SettingsError::InvalidFontSize(80)));
    }

    #[test]
    fn partial_files_keep_the_other_defaults() {
        let settings = Settings::from_json(
            r#"{ "trash_retention": "1h", "keymap": { "new_note": "cmd-shift-n" } }"#,
        )
        .unwrap();
        assert_eq!(settings.trash_retention, TrashRetention::Hours(1));
        assert_eq!(settings.keymap.chord(Action::NewNote).symbols(), "⇧⌘N");
        assert_eq!(settings.theme, SYSTEM_THEME);
    }

    #[test]
    fn mistakes_are_reported_instead_of_ignored() {
        let cases = [
            r#"{ "fontsize": 14 }"#,
            r#"{ "theme": "  " }"#,
            r#"{ "trash_retention": "1 week" }"#,
            r#"{ "dark_theme": "" }"#,
            r#"{ "keymap": { "delete_note": "cmd-c" } }"#,
            r#"{ "font_size": "big" }"#,
        ];
        let messages: Vec<String> = cases
            .iter()
            .map(|json| Settings::from_json(json).unwrap_err().to_string())
            .collect();
        assert!(messages[0].contains("fontsize"), "{}", messages[0]);
        assert_eq!(messages[1], "theme cannot be empty");
        assert!(messages[2].contains("\"1 week\""), "{}", messages[2]);
        assert_eq!(messages[3], "dark_theme cannot be empty");
        assert_eq!(
            messages[4],
            "keymap: delete_note: cmd-c is reserved by macOS or text editing"
        );
        assert!(
            messages[5].starts_with("invalid settings"),
            "{}",
            messages[5]
        );
    }

    #[test]
    fn json_round_trips_and_stores_only_changed_shortcuts() {
        let mut settings =
            Settings::from_json(r#"{ "keymap": { "next_note": "alt-cmd-right" } }"#).unwrap();
        settings.theme = "grafite".to_owned();
        settings.trash_retention = TrashRetention::Forever;
        settings.delete_immediately = true;
        settings.dark_theme = "noite".to_owned();
        settings.window_shadow = false;
        let json = settings.to_json();
        assert_eq!(Settings::from_json(&json).unwrap(), settings);
        assert!(json.contains("next_note"));
        assert!(!json.contains("new_note"));
    }

    #[test]
    fn a_broken_file_is_kept_aside() {
        let root = tempfile::tempdir().unwrap();
        let path = Settings::path_in(root.path());
        fs::write(&path, "{ typo").unwrap();
        Settings::set_aside(&path).unwrap();
        assert_eq!(Settings::load(&path).unwrap(), Settings::default());
        let kept = fs::read_to_string(root.path().join(BROKEN_SETTINGS_FILE)).unwrap();
        assert_eq!(kept, "{ typo");
    }

    #[test]
    fn missing_file_means_defaults_and_save_then_load_matches() {
        let root = tempfile::tempdir().unwrap();
        let path = Settings::path_in(root.path());
        assert_eq!(Settings::load(&path).unwrap(), Settings::default());

        let settings = Settings {
            font_size: FontSize::new(18).unwrap(),
            ..Settings::default()
        };
        settings.save(&path).unwrap();
        assert_eq!(Settings::load(&path).unwrap(), settings);
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);
    }
}
