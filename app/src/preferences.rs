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
use rustnote_core::theme::{Appearance, DEFAULT_THEME, Theme};
use std::path::PathBuf;

pub struct Preferences {
    settings: Settings,
    path: PathBuf,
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

    pub fn style(&self) -> EditorStyle {
        let theme = Theme::for_setting(&self.settings.theme, self.appearance).unwrap_or_default();
        EditorStyle {
            palette: Palette::from(&theme),
            font_size: px(f32::from(self.settings.font_size.points())),
        }
    }

    pub fn problems(&self) -> Vec<String> {
        let theme_problem = Theme::for_setting(&self.settings.theme, self.appearance)
            .is_none()
            .then(|| {
                format!(
                    "unknown theme {:?}, using {DEFAULT_THEME}",
                    self.settings.theme
                )
            });
        self.load_problem
            .iter()
            .cloned()
            .chain(theme_problem)
            .chain(self.apply_problems.iter().cloned())
            .collect()
    }
}

pub fn init(path: PathBuf, hotkey_sender: Sender<()>, cx: &mut App) {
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
        load_problem,
        apply_problems: Vec::new(),
        hotkey_sender,
        hotkey: None,
        appearance: appearance_of(cx.window_appearance()),
    });
    apply(cx);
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
    settings
        .save(&preferences.path)
        .map_err(|error| format!("could not save settings.json: {error}"))?;
    let preferences = cx.global_mut::<Preferences>();
    preferences.settings = settings;
    preferences.load_problem = None;
    apply(cx);
    match cx.global::<Preferences>().apply_problems.first() {
        Some(problem) => Err(problem.clone()),
        None => Ok(()),
    }
}

fn apply(cx: &mut App) {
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
