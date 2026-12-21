use crate::files::write_atomically;
use serde::Deserialize;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub const DEFAULT_THEME: &str = "papel";
pub const DARK_THEME: &str = "grafite";
pub const SYSTEM_THEME: &str = "system";

const THEMES_DIR: &str = "themes";
const THEME_EXTENSION: &str = "json";
const FILE_NAME_MAX_CHARS: usize = 60;
const BUILTIN_SOURCES: [&str; 6] = [
    include_str!("../themes/papel.json"),
    include_str!("../themes/areia.json"),
    include_str!("../themes/aquarela.json"),
    include_str!("../themes/grafite.json"),
    include_str!("../themes/noite.json"),
    include_str!("../themes/brasa.json"),
];

#[derive(Debug, PartialEq, Eq)]
pub enum ThemeError {
    InvalidJson(String),
    InvalidColor(String),
    EmptyName,
    NameTaken(String),
    File(String),
}

impl fmt::Display for ThemeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidJson(reason) => write!(f, "invalid theme: {reason}"),
            Self::InvalidColor(color) => {
                write!(f, "invalid color {color:?}, expected #RRGGBB")
            }
            Self::EmptyName => f.write_str("the theme needs a name"),
            Self::NameTaken(name) => write!(f, "there is already a theme named {name:?}"),
            Self::File(reason) => write!(f, "could not use the theme file: {reason}"),
        }
    }
}

impl std::error::Error for ThemeError {}

impl From<io::Error> for ThemeError {
    fn from(error: io::Error) -> Self {
        Self::File(error.to_string())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Appearance {
    Light,
    Dark,
}

impl Appearance {
    pub fn default_theme(self) -> &'static str {
        match self {
            Self::Light => DEFAULT_THEME,
            Self::Dark => DARK_THEME,
        }
    }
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
        let mut theme: Self = serde_json::from_str(json)
            .map_err(|error| ThemeError::InvalidJson(error.to_string()))?;
        theme.name = theme.name.trim().to_owned();
        if theme.name.is_empty() {
            return Err(ThemeError::EmptyName);
        }
        Ok(theme)
    }

    pub fn appearance(&self) -> Appearance {
        let is_dark =
            self.background.contrast(Rgb(255, 255, 255)) > self.background.contrast(Rgb(0, 0, 0));
        match is_dark {
            true => Appearance::Dark,
            false => Appearance::Light,
        }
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
}

impl Default for Theme {
    fn default() -> Self {
        Self::builtin_by_name(DEFAULT_THEME).expect("default theme must be embedded")
    }
}

struct CustomTheme {
    theme: Theme,
    path: PathBuf,
}

pub struct ThemeLibrary {
    dir: PathBuf,
    builtin: Vec<Theme>,
    custom: Vec<CustomTheme>,
    problems: Vec<String>,
}

impl ThemeLibrary {
    pub fn open(root: &Path) -> Self {
        let mut library = Self {
            dir: root.join(THEMES_DIR),
            builtin: Theme::builtin(),
            custom: Vec::new(),
            problems: Vec::new(),
        };
        library.reload();
        library
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn problems(&self) -> &[String] {
        &self.problems
    }

    pub fn themes(&self) -> impl Iterator<Item = &Theme> {
        self.builtin
            .iter()
            .chain(self.custom.iter().map(|custom| &custom.theme))
    }

    pub fn get(&self, name: &str) -> Option<&Theme> {
        self.themes().find(|theme| theme.name == name)
    }

    pub fn reload(&mut self) {
        self.custom.clear();
        self.problems.clear();
        let paths = match theme_files(&self.dir) {
            Ok(paths) => paths,
            Err(error) => {
                self.problems
                    .push(format!("could not read the themes folder: {error}"));
                return;
            }
        };
        for path in paths {
            match self.read(&path) {
                Ok(theme) => self.custom.push(CustomTheme { theme, path }),
                Err(error) => self.problems.push(format!(
                    "{}: {error}",
                    path.file_name().unwrap_or_default().to_string_lossy()
                )),
            }
        }
    }

    pub fn import(&mut self, source: &Path) -> Result<Theme, ThemeError> {
        let json = fs::read_to_string(source)?;
        let theme = Theme::from_json(&json)?;
        let taken = || ThemeError::NameTaken(theme.name.clone());
        if self.is_reserved(&theme.name) {
            return Err(taken());
        }
        let same_name = self
            .custom
            .iter()
            .find(|custom| custom.theme.name == theme.name);
        let target = match same_name {
            Some(custom) => custom.path.clone(),
            None => self.dir.join(file_name(&theme.name)),
        };
        if same_name.is_none() && target.try_exists()? {
            return Err(taken());
        }
        fs::create_dir_all(&self.dir)?;
        write_atomically(&target, |writer| writer.write_all(json.as_bytes()))?;
        self.reload();
        Ok(theme)
    }

    fn read(&self, path: &Path) -> Result<Theme, ThemeError> {
        let theme = Theme::from_json(&fs::read_to_string(path)?)?;
        match self.is_reserved(&theme.name) || self.get(&theme.name).is_some() {
            true => Err(ThemeError::NameTaken(theme.name)),
            false => Ok(theme),
        }
    }

    fn is_reserved(&self, name: &str) -> bool {
        name == SYSTEM_THEME || self.builtin.iter().any(|theme| theme.name == name)
    }
}

fn theme_files(dir: &Path) -> io::Result<Vec<PathBuf>> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut paths = Vec::new();
    for entry in entries {
        let path = entry?.path();
        if path
            .extension()
            .is_some_and(|extension| extension == THEME_EXTENSION)
        {
            paths.push(path);
        }
    }
    paths.sort();
    Ok(paths)
}

fn file_name(name: &str) -> String {
    let stem: String = name
        .chars()
        .map(|character| match character {
            ' ' | '-' | '_' => character,
            _ if character.is_alphanumeric() => character,
            _ => '-',
        })
        .take(FILE_NAME_MAX_CHARS)
        .collect();
    format!("{stem}.{THEME_EXTENSION}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn theme_json(name: &str, background: &str) -> String {
        format!(
            r##"{{ "name": {name:?}, "background": {background:?}, "text": "#111111", "h1": "#222222",
            "h2": "#333333", "h3": "#444444", "muted": "#555555", "cursor": "#111111",
            "selection": "#CCCCCC", "result": "#666666" }}"##
        )
    }

    fn names(library: &ThemeLibrary) -> Vec<&str> {
        library
            .themes()
            .skip(BUILTIN_SOURCES.len())
            .map(|theme| theme.name.as_str())
            .collect()
    }

    #[test]
    fn imported_themes_join_the_library_and_survive_a_restart() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("download.json");
        let mut library = ThemeLibrary::open(root.path());
        assert!(names(&library).is_empty());
        assert!(library.problems().is_empty());

        fs::write(&source, theme_json(" Mar / Sol ", "#FFFFFF")).unwrap();
        let imported = library.import(&source).unwrap();
        assert_eq!(imported.name, "Mar / Sol");
        assert_eq!(imported.appearance(), Appearance::Light);
        assert!(library.dir().join("Mar - Sol.json").is_file());

        fs::write(&source, theme_json("Mar / Sol", "#000000")).unwrap();
        library.import(&source).unwrap();
        let reopened = ThemeLibrary::open(root.path());
        assert_eq!(names(&reopened), ["Mar / Sol"]);
        let updated = reopened.get("Mar / Sol").unwrap();
        assert_eq!(updated.appearance(), Appearance::Dark);
    }

    #[test]
    fn a_theme_cannot_take_an_existing_name_or_file() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("download.json");
        let mut library = ThemeLibrary::open(root.path());
        for name in [DEFAULT_THEME, SYSTEM_THEME] {
            fs::write(&source, theme_json(name, "#FFFFFF")).unwrap();
            let error = library.import(&source).unwrap_err();
            assert_eq!(error, ThemeError::NameTaken(name.to_owned()));
        }
        fs::write(&source, theme_json("a/b", "#FFFFFF")).unwrap();
        library.import(&source).unwrap();
        fs::write(&source, theme_json("a:b", "#FFFFFF")).unwrap();
        assert!(matches!(
            library.import(&source),
            Err(ThemeError::NameTaken(_))
        ));
        assert_eq!(names(&library), ["a/b"]);
    }

    #[test]
    fn broken_theme_files_are_reported_and_the_rest_still_load() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join(THEMES_DIR);
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("a.json"), "{").unwrap();
        fs::write(dir.join("b.json"), theme_json("mar", "#FFFFFF")).unwrap();
        fs::write(dir.join("c.json"), theme_json("mar", "#000000")).unwrap();
        fs::write(dir.join("notes.txt"), "not a theme").unwrap();
        let library = ThemeLibrary::open(root.path());
        assert_eq!(names(&library), ["mar"]);
        assert_eq!(library.problems().len(), 2, "{:?}", library.problems());
        assert!(library.problems()[0].starts_with("a.json: invalid theme"));
        assert!(library.problems()[1].starts_with("c.json: there is already"));
    }

    #[test]
    fn builtin_themes_are_split_into_light_and_dark() {
        let of = |appearance: Appearance| -> Vec<String> {
            Theme::builtin()
                .into_iter()
                .filter(|theme| theme.appearance() == appearance)
                .map(|theme| theme.name)
                .collect()
        };
        assert_eq!(of(Appearance::Light), ["papel", "areia", "aquarela"]);
        assert_eq!(of(Appearance::Dark), ["grafite", "noite", "brasa"]);
        for appearance in [Appearance::Light, Appearance::Dark] {
            let theme = Theme::builtin_by_name(appearance.default_theme()).unwrap();
            assert_eq!(theme.appearance(), appearance);
        }
    }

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
    fn the_default_dark_theme_is_darker_than_the_light_one() {
        let light = Theme::builtin_by_name(DEFAULT_THEME).unwrap();
        let dark = Theme::builtin_by_name(DARK_THEME).unwrap();
        assert!(dark.background.contrast(Rgb(0, 0, 0)) < light.background.contrast(Rgb(0, 0, 0)));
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
