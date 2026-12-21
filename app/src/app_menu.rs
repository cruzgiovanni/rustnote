use crate::editor;
use crate::note_list::{DeleteImmediately, PutBack};
use crate::settings_window;
use crate::workspace::{
    DeleteNote, EmptyTrash, ExportNote, Find, FindNext, FindPrevious, MakeTextBigger,
    MakeTextSmaller, NewNote, NextNote, PreviousNote, ShowNotes, ShowTrash, TogglePin,
};
use gpui::{
    App, InvalidKeystrokeError, KeyBinding, Menu, MenuItem, OsAction, SystemMenuType, actions,
};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSApplication, NSWindow};
use rustnote_core::keymap::{Action, Keymap};

actions!(
    app,
    [
        Quit,
        Hide,
        HideOthers,
        ShowAll,
        Minimize,
        Zoom,
        CloseWindow,
        OpenSettings
    ]
);

pub fn key_bindings() -> Vec<KeyBinding> {
    vec![
        KeyBinding::new("cmd-q", Quit, None),
        KeyBinding::new("cmd-h", Hide, None),
        KeyBinding::new("alt-cmd-h", HideOthers, None),
        KeyBinding::new("cmd-m", Minimize, None),
        KeyBinding::new("cmd-w", CloseWindow, None),
    ]
}

pub fn key_bindings_from(
    keymap: &Keymap,
    cx: &App,
) -> Result<Vec<KeyBinding>, InvalidKeystrokeError> {
    let chord = keymap.chord(Action::OpenSettings).to_string();
    Ok(vec![KeyBinding::load(
        &chord,
        Box::new(OpenSettings),
        None,
        false,
        None,
        cx,
    )?])
}

pub fn register_handlers(cx: &mut App) {
    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.on_action(|_: &Hide, cx| cx.hide());
    cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
    cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
    cx.on_action(|_: &Minimize, _| {
        if let Some(window) = key_window() {
            window.performMiniaturize(None);
        }
    });
    cx.on_action(|_: &Zoom, _| {
        if let Some(window) = key_window() {
            window.performZoom(None);
        }
    });
    cx.on_action(|_: &CloseWindow, cx| match key_window() {
        Some(window) if settings_window::owns(&window, cx) => window.performClose(None),
        _ => cx.hide(),
    });
    cx.on_action(|_: &OpenSettings, cx| settings_window::open(cx));
}

pub fn toggle_app(cx: &mut App) {
    if application().isActive() {
        cx.hide();
    } else {
        cx.activate(true);
    }
}

pub fn menus() -> Vec<Menu> {
    vec![
        Menu::new("Rustnote").items([
            MenuItem::action("Settings…", OpenSettings),
            MenuItem::separator(),
            MenuItem::os_submenu("Services", SystemMenuType::Services),
            MenuItem::separator(),
            MenuItem::action("Hide Rustnote", Hide),
            MenuItem::action("Hide Others", HideOthers),
            MenuItem::action("Show All", ShowAll),
            MenuItem::separator(),
            MenuItem::action("Quit Rustnote", Quit),
        ]),
        Menu::new("File").items([
            MenuItem::action("New Note", NewNote),
            MenuItem::action("Show All Notes", ShowNotes),
            MenuItem::action("Pin or Unpin Note", TogglePin),
            MenuItem::separator(),
            MenuItem::action("Show Trash", ShowTrash),
            MenuItem::action("Put Back", PutBack),
            MenuItem::action("Delete Immediately…", DeleteImmediately),
            MenuItem::action("Empty Trash…", EmptyTrash),
            MenuItem::separator(),
            MenuItem::action("Previous Note", PreviousNote),
            MenuItem::action("Next Note", NextNote),
            MenuItem::separator(),
            MenuItem::action("Export…", ExportNote),
            MenuItem::action("Delete Note", DeleteNote),
            MenuItem::separator(),
            MenuItem::action("Close Window", CloseWindow),
        ]),
        Menu::new("Edit").items([
            MenuItem::os_action("Undo", editor::Undo, OsAction::Undo),
            MenuItem::os_action("Redo", editor::Redo, OsAction::Redo),
            MenuItem::separator(),
            MenuItem::os_action("Cut", editor::Cut, OsAction::Cut),
            MenuItem::os_action("Copy", editor::Copy, OsAction::Copy),
            MenuItem::os_action("Paste", editor::Paste, OsAction::Paste),
            MenuItem::os_action("Select All", editor::SelectAll, OsAction::SelectAll),
            MenuItem::separator(),
            MenuItem::submenu(Menu::new("Find").items([
                MenuItem::action("Find…", Find),
                MenuItem::action("Find Next", FindNext),
                MenuItem::action("Find Previous", FindPrevious),
            ])),
        ]),
        Menu::new("Format").items([
            MenuItem::action("Bold", editor::ToggleBold),
            MenuItem::action("Italic", editor::ToggleItalic),
        ]),
        Menu::new("View").items([
            MenuItem::action("Make Text Bigger", MakeTextBigger),
            MenuItem::action("Make Text Smaller", MakeTextSmaller),
        ]),
        Menu::new("Window").items([
            MenuItem::action("Minimize", Minimize),
            MenuItem::action("Zoom", Zoom),
        ]),
    ]
}

fn application() -> Retained<NSApplication> {
    let main_thread = MainThreadMarker::new().expect("GPUI runs actions on the main thread");
    NSApplication::sharedApplication(main_thread)
}

fn key_window() -> Option<Retained<NSWindow>> {
    application().keyWindow()
}
