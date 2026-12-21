use crate::app_menu;
use crate::editor;
use crate::hotkey::GlobalHotkey;
use crate::note_list;
use crate::search_field;
use crate::style::{EditorStyle, Palette};
use crate::workspace;
use async_channel::Sender;
use gpui::{App, Global, WindowAppearance, px};
use rustnote_core::keymap::Action;
use rustnote_core::settings::Settings;
use rustnote_core::theme::{Appearance, SYSTEM_THEME, Theme, ThemeLibrary};
use std::path::{Path, PathBuf};

pub struct Preferences {
    settings: Settings,
    path: PathBuf,
    themes: ThemeLibrary,
    load_problem: Option<String>,
    apply_problems: Vec<String>,
    hotkey_sender: Sender<()>,
    hotkey: Option<GlobalHotkey>,
    appearance: Appearance,
}

impl Global for Preferences {}

impl Preferences {
    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    pub fn themes(&self) -> &ThemeLibrary {
        &self.themes
    }

    fn theme(&self) -> Option<&Theme> {
        self.themes.get(self.settings.theme_name(self.appearance))
    }

    pub fn style(&self) -> EditorStyle {
        let theme = self.theme().unwrap_or_else(|| {
            self.themes
                .get(self.appearance.default_theme())
                .expect("the default themes are built in")
        });
        EditorStyle {
            palette: Palette::from(theme),
            font_size: px(f32::from(self.settings.font_size.points())),
        }
    }

    pub fn problems(&self) -> Vec<String> {
        let theme_problem = self.theme().is_none().then(|| {
            format!(
                "unknown theme {:?}, using {}",
                self.settings.theme_name(self.appearance),
                self.appearance.default_theme()
            )
        });
        self.load_problem
            .iter()
            .cloned()
            .chain(self.themes.problems().iter().cloned())
            .chain(theme_problem)
            .chain(self.apply_problems.iter().cloned())
            .collect()
    }
}

pub fn init(root: &Path, hotkey_sender: Sender<()>, cx: &mut App) {
    let path = Settings::path_in(root);
    let (settings, load_problem) = match Settings::load(&path) {
        Ok(settings) => (settings, None),
        Err(error) => (
            Settings::default(),
            Some(format!("settings.json: {error}. Using the defaults.")),
        ),
    };
    cx.set_global(Preferences {
        settings,
        path,
        themes: ThemeLibrary::open(root),
        load_problem,
        apply_problems: Vec::new(),
        hotkey_sender,
        hotkey: None,
        appearance: appearance_of(cx.window_appearance()),
    });
    apply_keymap(cx);
}

pub fn set_appearance(window_appearance: WindowAppearance, cx: &mut App) {
    let appearance = appearance_of(window_appearance);
    if cx.global::<Preferences>().appearance != appearance {
        cx.global_mut::<Preferences>().appearance = appearance;
    }
}

fn appearance_of(window_appearance: WindowAppearance) -> Appearance {
    match window_appearance {
        WindowAppearance::Light | WindowAppearance::VibrantLight => Appearance::Light,
        WindowAppearance::Dark | WindowAppearance::VibrantDark => Appearance::Dark,
    }
}

pub fn change(cx: &mut App, edit: impl FnOnce(&mut Settings)) -> Result<(), String> {
    let preferences = cx.global::<Preferences>();
    let mut settings = preferences.settings.clone();
    edit(&mut settings);
    if preferences.load_problem.is_some() {
        Settings::set_aside(&preferences.path)
            .map_err(|error| format!("could not set the broken settings.json aside: {error}"))?;
    }
    settings
        .save(&preferences.path)
        .map_err(|error| format!("could not save settings.json: {error}"))?;
    let preferences = cx.global_mut::<Preferences>();
    let keymap_changed = preferences.settings.keymap != settings.keymap;
    preferences.settings = settings;
    preferences.load_problem = None;
    if !keymap_changed {
        return Ok(());
    }
    apply_keymap(cx);
    match cx.global::<Preferences>().apply_problems.first() {
        Some(problem) => Err(problem.clone()),
        None => Ok(()),
    }
}

pub fn reload_themes(cx: &mut App) {
    cx.global_mut::<Preferences>().themes.reload();
}

pub fn import_theme(source: &Path, cx: &mut App) -> Result<(), String> {
    let theme = cx
        .global_mut::<Preferences>()
        .themes
        .import(source)
        .map_err(|error| error.to_string())?;
    change(cx, |settings| {
        let chosen = match (settings.theme.as_str(), theme.appearance()) {
            (SYSTEM_THEME, Appearance::Light) => &mut settings.light_theme,
            (SYSTEM_THEME, Appearance::Dark) => &mut settings.dark_theme,
            _ => &mut settings.theme,
        };
        *chosen = theme.name;
    })
}

fn apply_keymap(cx: &mut App) {
    let mut problems = Vec::new();
    cx.clear_key_bindings();
    cx.bind_keys(app_menu::key_bindings());
    cx.bind_keys(editor::key_bindings());
    cx.bind_keys(note_list::key_bindings());
    cx.bind_keys(search_field::key_bindings());
    let keymap = cx.global::<Preferences>().settings.keymap.clone();
    match workspace::key_bindings(&keymap, cx) {
        Ok(bindings) => cx.bind_keys(bindings),
        Err(error) => problems.push(format!("keymap: {error}")),
    }
    match app_menu::key_bindings_from(&keymap, cx) {
        Ok(bindings) => cx.bind_keys(bindings),
        Err(error) => problems.push(format!("keymap: {error}")),
    }
    cx.set_menus(app_menu::menus());

    let preferences = cx.global_mut::<Preferences>();
    preferences.hotkey = None;
    let chord = keymap.chord(Action::ToggleWindow);
    match GlobalHotkey::register(chord, preferences.hotkey_sender.clone()) {
        Ok(hotkey) => preferences.hotkey = Some(hotkey),
        Err(error) => problems.push(format!("show and hide shortcut: {error}")),
    }
    preferences.apply_problems = problems;
}
