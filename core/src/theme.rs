use serde::Deserialize;
use std::fmt;

pub const DEFAULT_THEME: &str = "papel";
pub const DARK_THEME: &str = "grafite";
pub const SYSTEM_THEME: &str = "system";

const BUILTIN_SOURCES: [&str; 4] = [
    include_str!("../themes/papel.json"),
    include_str!("../themes/grafite.json"),
    include_str!("../themes/areia.json"),
    include_str!("../themes/noite.json"),
];

#[derive(Debug, PartialEq, Eq)]
pub enum ThemeError {
    InvalidJson(String),
    InvalidColor(String),
    EmptyName,
}

impl fmt::Display for ThemeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidJson(reason) => write!(f, "invalid theme: {reason}"),
            Self::InvalidColor(color) => {
                write!(f, "invalid color {color:?}, expected #RRGGBB")
            }
            Self::EmptyName => f.write_str("the theme needs a name"),
        }
    }
}

impl std::error::Error for ThemeError {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Appearance {
    Light,
    Dark,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    pub fn parse(text: &str) -> Result<Self, ThemeError> {
        let invalid = || ThemeError::InvalidColor(text.to_owned());
        let digits = text
            .strip_prefix('#')
            .filter(|digits| digits.len() == 6 && digits.bytes().all(|b| b.is_ascii_hexdigit()))
            .ok_or_else(invalid)?;
        let value = u32::from_str_radix(digits, 16).map_err(|_| invalid())?;
        let [_, red, green, blue] = value.to_be_bytes();
        Ok(Self(red, green, blue))
    }

    pub fn to_hex(self) -> String {
        format!("#{:02X}{:02X}{:02X}", self.0, self.1, self.2)
    }

    pub fn contrast(self, other: Self) -> f64 {
        let (first, second) = (self.luminance(), other.luminance());
        (first.max(second) + 0.05) / (first.min(second) + 0.05)
    }

    fn luminance(self) -> f64 {
        let linearize = |channel: u8| {
            let value = f64::from(channel) / 255.0;
            if value <= 0.03928 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linearize(self.0) + 0.7152 * linearize(self.1) + 0.0722 * linearize(self.2)
    }
}

impl TryFrom<String> for Rgb {
    type Error = ThemeError;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        Self::parse(&text)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Theme {
    pub name: String,
    pub background: Rgb,
    pub text: Rgb,
    pub h1: Rgb,
    pub h2: Rgb,
    pub h3: Rgb,
    pub muted: Rgb,
    pub cursor: Rgb,
    pub selection: Rgb,
    pub result: Rgb,
}

impl Theme {
    pub fn from_json(json: &str) -> Result<Self, ThemeError> {
        let theme: Self = serde_json::from_str(json)
            .map_err(|error| ThemeError::InvalidJson(error.to_string()))?;
        if theme.name.trim().is_empty() {
            return Err(ThemeError::EmptyName);
        }
        Ok(theme)
    }

    pub fn builtin() -> Vec<Self> {
        BUILTIN_SOURCES
            .iter()
            .map(|source| Self::from_json(source).expect("embedded theme must be valid"))
            .collect()
    }

    pub fn builtin_by_name(name: &str) -> Option<Self> {
        Self::builtin().into_iter().find(|theme| theme.name == name)
    }

    pub fn for_setting(name: &str, appearance: Appearance) -> Option<Self> {
        let name = match (name, appearance) {
            (SYSTEM_THEME, Appearance::Light) => DEFAULT_THEME,
            (SYSTEM_THEME, Appearance::Dark) => DARK_THEME,
            (name, _) => name,
        };
        Self::builtin_by_name(name)
    }
}

impl Default for Theme {
    fn default() -> Self {
        Self::builtin_by_name(DEFAULT_THEME).expect("default theme must be embedded")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIN_TEXT_CONTRAST: f64 = 7.0;
    const MIN_ACCENT_CONTRAST: f64 = 4.5;
    const MIN_MUTED_CONTRAST: f64 = 3.0;

    #[test]
    fn parses_hex_colors() {
        assert_eq!(Rgb::parse("#FBFBFA"), Ok(Rgb(0xFB, 0xFB, 0xFA)));
        assert_eq!(Rgb::parse("#fbfbfa").unwrap().to_hex(), "#FBFBFA");
        for invalid in ["FBFBFA", "#FFF", "#GGGGGG", "#FBFBFA00", "", "rgb(1,2,3)"] {
            assert!(Rgb::parse(invalid).is_err(), "{invalid:?} should fail");
        }
    }

    #[test]
    fn builtin_themes_load_with_unique_names() {
        let themes = Theme::builtin();
        let mut names: Vec<_> = themes.iter().map(|theme| theme.name.as_str()).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), BUILTIN_SOURCES.len());
        assert_eq!(Theme::default().name, DEFAULT_THEME);
    }

    #[test]
    fn system_theme_follows_the_appearance() {
        let light = Theme::for_setting(SYSTEM_THEME, Appearance::Light).unwrap();
        let dark = Theme::for_setting(SYSTEM_THEME, Appearance::Dark).unwrap();
        assert_eq!(light.name, DEFAULT_THEME);
        assert_eq!(dark.name, DARK_THEME);
        assert!(dark.background.contrast(Rgb(0, 0, 0)) < light.background.contrast(Rgb(0, 0, 0)));
        let fixed = Theme::for_setting("areia", Appearance::Dark).unwrap();
        assert_eq!(fixed.name, "areia");
        assert!(Theme::for_setting("nope", Appearance::Light).is_none());
    }

    #[test]
    fn builtin_themes_are_readable_and_distinguish_headings() {
        for theme in Theme::builtin() {
            let background = theme.background;
            assert!(
                theme.text.contrast(background) >= MIN_TEXT_CONTRAST,
                "{}",
                theme.name
            );
            for accent in [theme.h1, theme.h2, theme.h3, theme.result] {
                assert!(
                    accent.contrast(background) >= MIN_ACCENT_CONTRAST,
                    "{}",
                    theme.name
                );
            }
            assert!(
                theme.muted.contrast(background) >= MIN_MUTED_CONTRAST,
                "{}",
                theme.name
            );
            assert_ne!(theme.h1, theme.h2, "{}", theme.name);
            assert_ne!(theme.h2, theme.h3, "{}", theme.name);
        }
    }

    #[test]
    fn missing_field_is_rejected() {
        let result = Theme::from_json(r#"{ "name": "x" }"#);
        assert!(matches!(result, Err(ThemeError::InvalidJson(_))));
    }

    #[test]
    fn misspelled_field_is_rejected() {
        let source = BUILTIN_SOURCES[0].replace("\"h1\"", "\"hh1\"");
        assert!(matches!(
            Theme::from_json(&source),
            Err(ThemeError::InvalidJson(_))
        ));
    }

    #[test]
    fn malformed_color_reports_the_expected_format() {
        let source = BUILTIN_SOURCES[0].replace("#37352F", "37352F");
        let error = Theme::from_json(&source).unwrap_err();
        assert!(error.to_string().contains("#RRGGBB"), "{error}");
    }

    #[test]
    fn blank_name_is_rejected() {
        let source = BUILTIN_SOURCES[0].replace("\"papel\"", "\"  \"");
        assert_eq!(Theme::from_json(&source), Err(ThemeError::EmptyName));
    }
}
