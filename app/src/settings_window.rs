use crate::keys::key_name;
use crate::preferences::{self, Preferences};
use block2::RcBlock;
use gpui::{App, AsyncApp, Global, PathPromptOptions, Subscription};
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAlert, NSApplication, NSBox, NSBoxType, NSButton, NSColor, NSControlStateValueOff,
    NSControlStateValueOn, NSEvent, NSEventMask, NSEventModifierFlags, NSFont, NSGridCellPlacement,
    NSGridView, NSImage, NSImageView, NSLayoutAttribute, NSPopUpButton, NSStackView,
    NSTabViewController, NSTabViewControllerTabStyle, NSTabViewItem, NSTextAlignment, NSTextField,
    NSTitlePosition, NSUserInterfaceLayoutOrientation, NSView, NSViewController, NSWindow,
    NSWindowDelegate, NSWindowStyleMask, NSWindowTabbingMode, NSWindowToolbarStyle,
};
use objc2_foundation::{NSArray, NSNotification, NSPoint, NSRect, NSSize, NSString};
use rustnote_core::keymap::{Action, Chord, Keymap};
use rustnote_core::settings::{FontSize, Settings, TrashRetention};
use rustnote_core::theme::{Appearance, Rgb, SYSTEM_THEME, Theme};
use serde_json::Value;
use std::cell::{Cell, RefCell};
use std::fs;
use std::path::PathBuf;
use std::ptr::{self, NonNull};

const WINDOW_TITLE: &str = "Rustnote";
const RECORDING_TITLE: &str = "Type Shortcut";
const SYSTEM_THEME_TITLE: &str = "Automatic";
const LIGHT_THEMES_TITLE: &str = "Light";
const DARK_THEMES_TITLE: &str = "Dark";
const IMPORT_THEME_TITLE: &str = "Import Theme…";
const SHOW_THEMES_TITLE: &str = "Show Themes Folder";
const THEMES_DETAIL: &str = "A theme is a small JSON file with your own colors.";
const SHADOW_TITLE: &str = "Show window shadow";
const SKIP_TRASH_TITLE: &str = "Skip the Trash";
const SKIP_TRASH_DETAIL: &str =
    "Deleted notes are erased right away instead of going to the Trash.";
const RETENTION_DETAIL: &str = "How long deleted notes wait in the Trash before they are erased.";
const SHORTCUTS_DETAIL: &str = "Click a shortcut and type the new keys. Press Esc to cancel.";
const PRIVACY_TITLE: &str = "Private by design";
const PRIVACY_DETAIL: &str = "Rustnote works entirely offline. It never connects to the internet, collects no data and has no analytics or tracking. Your notes are plain files on this Mac and never leave it.";
const UPDATES_TITLE: &str = "Updates";
const UPDATES_DETAIL: &str = "Rustnote never checks for updates by itself, because that would need a connection. If you installed it with Homebrew, run “brew update && brew upgrade rustnote” in Terminal.";
const RELEASES_TITLE: &str = "View Releases";
const RELEASES_URL: &str = "https://github.com/cruzgiovanni/rustnote/releases";
const PANE_WIDTH: f64 = 500.;
const PADDING: f64 = 28.;
const ROW_SPACING: f64 = 14.;
const DETAIL_SPACING: f64 = 4.;
const COLUMN_SPACING: f64 = 10.;
const THEME_ROW_SPACING: f64 = 12.;
const THEME_GROUP_SPACING: f64 = 8.;
const BUTTON_SPACING: f64 = 8.;
const THEME_COLUMN_SPACING: f64 = 24.;
const CONTROL_WIDTH: f64 = 160.;
const DETAIL_WIDTH: f64 = 280.;
const APP_ICON_SIZE: f64 = 64.;
const SWATCH_SIZE: f64 = 20.;
const SWATCH_RADIUS: f64 = 6.;
const SWATCH_SPACING: f64 = 6.;
const SWATCH_BORDER: f64 = 1.;
const FONT_SIZES: [u16; 13] = [9, 10, 11, 12, 13, 14, 16, 18, 20, 24, 28, 32, 36];
const RETENTIONS: [(&str, &str); 6] = [
    ("1h", "1 hour"),
    ("12h", "12 hours"),
    ("1d", "1 day"),
    ("7d", "7 days"),
    ("30d", "30 days"),
    ("never", "Forever"),
];
const SHORTCUTS: [(Action, &str); 9] = [
    (Action::ToggleWindow, "Show or hide Rustnote:"),
    (Action::NewNote, "New note:"),
    (Action::DeleteNote, "Delete note:"),
    (Action::ShowNotes, "All notes:"),
    (Action::ShowTrash, "Trash:"),
    (Action::PreviousNote, "Previous note:"),
    (Action::NextNote, "Next note:"),
    (Action::ExportNote, "Export note:"),
    (Action::OpenSettings, "Settings:"),
];
const APPEARANCE_PANE: isize = 1;
const PANES: [(&str, &str); 4] = [
    ("General", "gearshape"),
    ("Appearance", "paintpalette"),
    ("Shortcuts", "keyboard"),
    ("About", "info.circle"),
];

struct SettingsWindow {
    window: Retained<NSWindow>,
    _controller: Retained<SettingsController>,
    _observer: Subscription,
}

struct KeyMonitor(Retained<AnyObject>);

impl Drop for KeyMonitor {
    fn drop(&mut self) {
        unsafe { NSEvent::removeMonitor(&self.0) };
    }
}

impl Global for SettingsWindow {}

enum FormRow<'a> {
    Control(&'a str, &'a NSView),
    Detail(&'a str),
}

pub fn owns(window: &NSWindow, cx: &App) -> bool {
    cx.try_global::<SettingsWindow>()
        .is_some_and(|settings| ptr::eq(&*settings.window, window))
}

pub fn open(cx: &mut App) {
    if let Some(existing) = cx.try_global::<SettingsWindow>() {
        existing.window.makeKeyAndOrderFront(None);
        return;
    }
    preferences::reload_themes(cx);
    let window = build(cx);
    window.center();
    window.makeKeyAndOrderFront(None);
}

fn rebuild_after_import(cx: &mut App) {
    if !cx.has_global::<SettingsWindow>() {
        return;
    }
    let old = cx.remove_global::<SettingsWindow>().window;
    let frame = old.frame();
    old.setDelegate(None);
    old.close();
    let window = build(cx);
    if let Some(tabs) = window
        .contentViewController()
        .and_then(|controller| controller.downcast::<NSTabViewController>().ok())
    {
        tabs.setSelectedTabViewItemIndex(APPEARANCE_PANE);
    }
    window.setFrameTopLeftPoint(NSPoint::new(
        frame.origin.x,
        frame.origin.y + frame.size.height,
    ));
    window.makeKeyAndOrderFront(None);
}

fn build(cx: &mut App) -> Retained<NSWindow> {
    let main_thread = MainThreadMarker::new().expect("GPUI runs actions on the main thread");
    let initial = Choices::current(cx);
    let themes: Vec<Retained<NSButton>> = initial
        .theme_titles()
        .iter()
        .enumerate()
        .map(|(index, title)| {
            let radio = unsafe {
                NSButton::radioButtonWithTitle_target_action(
                    &NSString::from_str(title),
                    None,
                    None,
                    main_thread,
                )
            };
            radio.setTag(index as isize);
            radio
        })
        .collect();
    let import_theme = push_button(IMPORT_THEME_TITLE, main_thread);
    let show_themes = push_button(SHOW_THEMES_TITLE, main_thread);
    let light_theme = popup(main_thread);
    let dark_theme = popup(main_thread);
    let shadow = unsafe {
        NSButton::checkboxWithTitle_target_action(
            &NSString::from_str(SHADOW_TITLE),
            None,
            None,
            main_thread,
        )
    };
    let font_size = popup(main_thread);
    let retention = popup(main_thread);
    let skip_trash = unsafe {
        NSButton::checkboxWithTitle_target_action(
            &NSString::from_str(SKIP_TRASH_TITLE),
            None,
            None,
            main_thread,
        )
    };
    let shortcut_buttons: Vec<Retained<NSButton>> = (0..SHORTCUTS.len())
        .map(|index| {
            let button = push_button("", main_thread);
            button.setTag(index as isize);
            button
        })
        .collect();

    let releases = push_button(RELEASES_TITLE, main_thread);

    let theme_rows = initial.themes.clone();
    let controller = SettingsController::new(
        Ivars {
            cx: cx.to_async(),
            choices: RefCell::new(initial),
            themes: themes.clone(),
            light_theme: light_theme.clone(),
            dark_theme: dark_theme.clone(),
            shadow: shadow.clone(),
            font_size: font_size.clone(),
            retention: retention.clone(),
            skip_trash: skip_trash.clone(),
            shortcut_buttons: shortcut_buttons.clone(),
            recording: Cell::new(None),
            monitor: RefCell::new(None),
        },
        main_thread,
    );
    let target: &AnyObject = &controller;
    unsafe {
        for radio in &themes {
            radio.setTarget(Some(target));
            radio.setAction(Some(sel!(themeChanged:)));
        }
        light_theme.setTarget(Some(target));
        light_theme.setAction(Some(sel!(lightThemeChanged:)));
        dark_theme.setTarget(Some(target));
        dark_theme.setAction(Some(sel!(darkThemeChanged:)));
        import_theme.setTarget(Some(target));
        import_theme.setAction(Some(sel!(importTheme:)));
        show_themes.setTarget(Some(target));
        show_themes.setAction(Some(sel!(showThemes:)));
        shadow.setTarget(Some(target));
        shadow.setAction(Some(sel!(shadowChanged:)));
        font_size.setTarget(Some(target));
        font_size.setAction(Some(sel!(fontSizeChanged:)));
        retention.setTarget(Some(target));
        retention.setAction(Some(sel!(retentionChanged:)));
        skip_trash.setTarget(Some(target));
        skip_trash.setAction(Some(sel!(skipTrashChanged:)));
        releases.setTarget(Some(target));
        releases.setAction(Some(sel!(openReleases:)));
        for button in &shortcut_buttons {
            button.setTarget(Some(target));
            button.setAction(Some(sel!(recordShortcut:)));
        }
    }
    controller.install_key_monitor();
    controller.refresh(cx);

    let popups: [&NSView; 2] = [&font_size, &retention];
    for control in popups
        .into_iter()
        .chain(shortcut_buttons.iter().map(as_view))
    {
        control
            .widthAnchor()
            .constraintGreaterThanOrEqualToConstant(CONTROL_WIDTH)
            .setActive(true);
    }

    let general = form(
        &[
            FormRow::Control("Font size:", &font_size),
            FormRow::Control("Deleted notes:", &skip_trash),
            FormRow::Detail(SKIP_TRASH_DETAIL),
            FormRow::Control("Keep in Trash:", &retention),
            FormRow::Detail(RETENTION_DETAIL),
        ],
        main_thread,
    );
    let automatic = form(
        &[
            FormRow::Control("Light Mode:", &light_theme),
            FormRow::Control("Dark Mode:", &dark_theme),
        ],
        main_thread,
    );
    let theme_list = theme_list(&theme_rows, &themes, &automatic, main_thread);
    let theme_buttons = stack(
        &[&import_theme, &show_themes],
        NSUserInterfaceLayoutOrientation::Horizontal,
        BUTTON_SPACING,
        main_thread,
    );
    let themes_detail = detail(THEMES_DETAIL, main_thread);
    let appearance = stack(
        &[&theme_list, &theme_buttons, &themes_detail, &shadow],
        NSUserInterfaceLayoutOrientation::Vertical,
        2. * ROW_SPACING,
        main_thread,
    );
    appearance.setAlignment(NSLayoutAttribute::Leading);
    appearance.setCustomSpacing_afterView(BUTTON_SPACING, &theme_buttons);
    let shortcut_rows: Vec<FormRow<'_>> = SHORTCUTS
        .iter()
        .zip(&shortcut_buttons)
        .map(|((_, title), button)| FormRow::Control(title, as_view(button)))
        .collect();
    let shortcut_form = form(&shortcut_rows, main_thread);
    let shortcut_help = detail(SHORTCUTS_DETAIL, main_thread);
    let shortcuts = stack(
        &[&shortcut_form, &shortcut_help],
        NSUserInterfaceLayoutOrientation::Vertical,
        ROW_SPACING + DETAIL_SPACING,
        main_thread,
    );
    shortcuts.setAlignment(NSLayoutAttribute::CenterX);

    let tabs = NSTabViewController::new(main_thread);
    tabs.setTabStyle(NSTabViewControllerTabStyle::Toolbar);
    tabs.setCanPropagateSelectedChildViewControllerTitle(false);
    tabs.setTitle(Some(&NSString::from_str(WINDOW_TITLE)));
    let about = about(&releases, main_thread);
    let contents: [Retained<NSView>; 4] = [
        Retained::into_super(general),
        Retained::into_super(appearance),
        Retained::into_super(shortcuts),
        Retained::into_super(about),
    ];
    for ((title, symbol), content) in PANES.into_iter().zip(contents) {
        let item = NSTabViewItem::tabViewItemWithViewController(&Pane::new(content, main_thread));
        let title = NSString::from_str(title);
        let image = NSImage::imageWithSystemSymbolName_accessibilityDescription(
            &NSString::from_str(symbol),
            Some(&title),
        );
        item.setLabel(&title);
        item.setImage(image.as_deref());
        tabs.addTabViewItem(&item);
    }

    let window = NSWindow::windowWithContentViewController(&tabs);
    window.setStyleMask(NSWindowStyleMask::Titled | NSWindowStyleMask::Closable);
    window.setToolbarStyle(NSWindowToolbarStyle::Preference);
    window.setTitle(&NSString::from_str(WINDOW_TITLE));
    unsafe { window.setReleasedWhenClosed(false) };
    window.setTabbingMode(NSWindowTabbingMode::Disallowed);
    window.setDelegate(Some(ProtocolObject::from_ref(&*controller)));
    let observer = cx.observe_global::<Preferences>({
        let controller = controller.clone();
        move |cx| controller.refresh(cx)
    });
    cx.set_global(SettingsWindow {
        window: window.clone(),
        _controller: controller,
        _observer: observer,
    });
    window
}

fn push_button(title: &str, main_thread: MainThreadMarker) -> Retained<NSButton> {
    unsafe {
        NSButton::buttonWithTitle_target_action(&NSString::from_str(title), None, None, main_thread)
    }
}

fn form(rows: &[FormRow<'_>], main_thread: MainThreadMarker) -> Retained<NSGridView> {
    let views: Vec<Retained<NSArray<NSView>>> = rows
        .iter()
        .map(|row| match row {
            FormRow::Control(title, control) => {
                let label = NSTextField::labelWithString(&NSString::from_str(title), main_thread);
                pair(&label, control)
            }
            FormRow::Detail(text) => {
                let spacer = NSTextField::labelWithString(&NSString::new(), main_thread);
                pair(&spacer, &detail(text, main_thread))
            }
        })
        .collect();
    let grid = NSGridView::gridViewWithViews(&NSArray::from_retained_slice(&views), main_thread);
    grid.setRowSpacing(DETAIL_SPACING);
    grid.setColumnSpacing(COLUMN_SPACING);
    grid.columnAtIndex(0)
        .setXPlacement(NSGridCellPlacement::Trailing);
    for (index, row) in rows.iter().enumerate().skip(1) {
        if matches!(row, FormRow::Control(..)) {
            grid.rowAtIndex(index as isize)
                .setTopPadding(ROW_SPACING - DETAIL_SPACING);
        }
    }
    grid
}

fn theme_list(
    themes: &[Theme],
    radios: &[Retained<NSButton>],
    automatic: &NSView,
    main_thread: MainThreadMarker,
) -> Retained<NSGridView> {
    let mut rows = vec![pair(&radios[0], automatic)];
    let mut group_starts = Vec::new();
    for (index, theme) in themes.iter().enumerate() {
        let appearance = theme.appearance();
        if index == 0 || themes[index - 1].appearance() != appearance {
            let title = match appearance {
                Appearance::Light => LIGHT_THEMES_TITLE,
                Appearance::Dark => DARK_THEMES_TITLE,
            };
            let spacer = NSTextField::labelWithString(&NSString::new(), main_thread);
            group_starts.push(rows.len());
            rows.push(pair(&group_heading(title, main_thread), &spacer));
        }
        rows.push(pair(&radios[index + 1], &swatches(theme, main_thread)));
    }
    let grid = NSGridView::gridViewWithViews(&NSArray::from_retained_slice(&rows), main_thread);
    grid.setRowSpacing(THEME_ROW_SPACING);
    grid.setColumnSpacing(THEME_COLUMN_SPACING);
    for row in group_starts {
        grid.rowAtIndex(row as isize)
            .setTopPadding(THEME_GROUP_SPACING);
    }
    grid
}

fn group_heading(title: &str, main_thread: MainThreadMarker) -> Retained<NSTextField> {
    let label = NSTextField::labelWithString(&NSString::from_str(title), main_thread);
    label.setFont(Some(&NSFont::boldSystemFontOfSize(
        NSFont::smallSystemFontSize(),
    )));
    label.setTextColor(Some(&NSColor::secondaryLabelColor()));
    label
}

fn swatches(theme: &Theme, main_thread: MainThreadMarker) -> Retained<NSStackView> {
    let colors = [
        ("Background", theme.background),
        ("Text", theme.text),
        ("Heading 1", theme.h1),
        ("Heading 2", theme.h2),
        ("Heading 3", theme.h3),
        ("Secondary text", theme.muted),
        ("Selection", theme.selection),
        ("Math results", theme.result),
    ];
    let views: Vec<Retained<NSBox>> = colors
        .into_iter()
        .map(|(name, color)| swatch(name, color, main_thread))
        .collect();
    let views: Vec<&NSView> = views.iter().map(|view| -> &NSView { view }).collect();
    stack(
        &views,
        NSUserInterfaceLayoutOrientation::Horizontal,
        SWATCH_SPACING,
        main_thread,
    )
}

fn swatch(name: &str, color: Rgb, main_thread: MainThreadMarker) -> Retained<NSBox> {
    let swatch = NSBox::new(main_thread);
    swatch.setBoxType(NSBoxType::Custom);
    swatch.setTitlePosition(NSTitlePosition::NoTitle);
    swatch.setFillColor(&ns_color(color));
    swatch.setBorderColor(&NSColor::separatorColor());
    swatch.setBorderWidth(SWATCH_BORDER);
    swatch.setCornerRadius(SWATCH_RADIUS);
    swatch.setToolTip(Some(&NSString::from_str(&format!(
        "{name}  {}",
        color.to_hex()
    ))));
    for anchor in [swatch.widthAnchor(), swatch.heightAnchor()] {
        anchor
            .constraintEqualToConstant(SWATCH_SIZE)
            .setActive(true);
    }
    swatch
}

fn ns_color(Rgb(red, green, blue): Rgb) -> Retained<NSColor> {
    let channel = |value: u8| f64::from(value) / 255.;
    NSColor::colorWithSRGBRed_green_blue_alpha(channel(red), channel(green), channel(blue), 1.)
}

fn about(releases: &NSButton, main_thread: MainThreadMarker) -> Retained<NSStackView> {
    let image = NSApplication::sharedApplication(main_thread)
        .applicationIconImage()
        .expect("every app has an icon");
    let icon = NSImageView::imageViewWithImage(&image, main_thread);
    for anchor in [icon.widthAnchor(), icon.heightAnchor()] {
        anchor
            .constraintEqualToConstant(APP_ICON_SIZE)
            .setActive(true);
    }
    let name = heading(WINDOW_TITLE, main_thread);
    let version = centered_detail(
        &format!("Version {}", env!("CARGO_PKG_VERSION")),
        main_thread,
    );
    let privacy_title = heading(PRIVACY_TITLE, main_thread);
    let privacy = centered_detail(PRIVACY_DETAIL, main_thread);
    let updates_title = heading(UPDATES_TITLE, main_thread);
    let updates = centered_detail(UPDATES_DETAIL, main_thread);
    let about = stack(
        &[
            &icon,
            &name,
            &version,
            &privacy_title,
            &privacy,
            &updates_title,
            &updates,
            releases,
        ],
        NSUserInterfaceLayoutOrientation::Vertical,
        DETAIL_SPACING,
        main_thread,
    );
    about.setAlignment(NSLayoutAttribute::CenterX);
    for section_end in [&*version, &*privacy, &*updates] {
        about.setCustomSpacing_afterView(ROW_SPACING, section_end);
    }
    about
}

fn heading(text: &str, main_thread: MainThreadMarker) -> Retained<NSTextField> {
    let label = NSTextField::labelWithString(&NSString::from_str(text), main_thread);
    label.setFont(Some(
        &NSFont::boldSystemFontOfSize(NSFont::systemFontSize()),
    ));
    label
}

fn centered_detail(text: &str, main_thread: MainThreadMarker) -> Retained<NSTextField> {
    let label = detail(text, main_thread);
    label.setAlignment(NSTextAlignment::Center);
    label
}

fn detail(text: &str, main_thread: MainThreadMarker) -> Retained<NSTextField> {
    let label = NSTextField::wrappingLabelWithString(&NSString::from_str(text), main_thread);
    label.setFont(Some(&NSFont::systemFontOfSize(
        NSFont::smallSystemFontSize(),
    )));
    label.setTextColor(Some(&NSColor::secondaryLabelColor()));
    label.setPreferredMaxLayoutWidth(DETAIL_WIDTH);
    label
}

fn stack(
    views: &[&NSView],
    orientation: NSUserInterfaceLayoutOrientation,
    spacing: f64,
    main_thread: MainThreadMarker,
) -> Retained<NSStackView> {
    let stack = NSStackView::stackViewWithViews(&NSArray::from_slice(views), main_thread);
    stack.setOrientation(orientation);
    stack.setSpacing(spacing);
    stack
}

define_class!(
    #[unsafe(super(NSViewController))]
    #[thread_kind = MainThreadOnly]
    #[name = "RustnoteSettingsPane"]
    #[ivars = Retained<NSView>]
    struct Pane;

    impl Pane {
        #[unsafe(method(loadView))]
        fn load_view(&self) {
            let content = self.ivars();
            let size = content.fittingSize();
            let width = PANE_WIDTH.max(size.width + 2. * PADDING);
            let pane_size = NSSize::new(width, size.height + 2. * PADDING);
            content.setFrameOrigin(NSPoint::new(((width - size.width) / 2.).round(), PADDING));
            content.setFrameSize(size);
            let view = NSView::initWithFrame(
                NSView::alloc(self.mtm()),
                NSRect::new(NSPoint::new(0., 0.), pane_size),
            );
            view.addSubview(content);
            self.setView(&view);
            self.setPreferredContentSize(pane_size);
        }
    }
);

impl Pane {
    fn new(content: Retained<NSView>, main_thread: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(main_thread).set_ivars(content);
        unsafe { msg_send![super(this), init] }
    }
}

struct Choices {
    themes: Vec<Theme>,
    light_themes: Vec<String>,
    dark_themes: Vec<String>,
    font_sizes: Vec<u16>,
    retentions: Vec<(TrashRetention, String)>,
}

impl Choices {
    fn current(cx: &App) -> Self {
        let preferences = cx.global::<Preferences>();
        let themes = preferences.themes().themes().cloned().collect();
        Self::new(preferences.settings(), themes)
    }

    fn new(settings: &Settings, mut themes: Vec<Theme>) -> Self {
        let mut font_sizes = FONT_SIZES.to_vec();
        let current_size = settings.font_size.points();
        if !font_sizes.contains(&current_size) {
            font_sizes.push(current_size);
            font_sizes.sort_unstable();
        }
        let mut retentions: Vec<(TrashRetention, String)> = RETENTIONS
            .iter()
            .map(|(value, title)| {
                let retention = value.parse().expect("preset retentions are valid");
                (retention, (*title).to_owned())
            })
            .collect();
        if !retentions
            .iter()
            .any(|(retention, _)| *retention == settings.trash_retention)
        {
            retentions.push((
                settings.trash_retention,
                settings.trash_retention.to_string(),
            ));
        }
        themes.sort_by_key(|theme| theme.appearance() == Appearance::Dark);
        let names = |appearance: Appearance, chosen: &str| {
            themes
                .iter()
                .filter(|theme| theme.appearance() == appearance || theme.name == chosen)
                .map(|theme| theme.name.clone())
                .collect()
        };
        Self {
            light_themes: names(Appearance::Light, &settings.light_theme),
            dark_themes: names(Appearance::Dark, &settings.dark_theme),
            themes,
            font_sizes,
            retentions,
        }
    }

    fn theme_names(&self) -> impl Iterator<Item = &str> {
        std::iter::once(SYSTEM_THEME).chain(self.themes.iter().map(|theme| theme.name.as_str()))
    }

    fn theme_titles(&self) -> Vec<String> {
        self.theme_names()
            .map(|name| match name {
                SYSTEM_THEME => SYSTEM_THEME_TITLE.to_owned(),
                name => capitalized(name),
            })
            .collect()
    }

    fn font_size_titles(&self) -> Vec<String> {
        self.font_sizes
            .iter()
            .map(|size| format!("{size} pt"))
            .collect()
    }

    fn retention_titles(&self) -> Vec<String> {
        self.retentions
            .iter()
            .map(|(_, title)| title.clone())
            .collect()
    }

    fn theme_index(&self, settings: &Settings) -> Option<usize> {
        self.theme_names().position(|name| name == settings.theme)
    }

    fn font_size_index(&self, settings: &Settings) -> Option<usize> {
        self.font_sizes
            .iter()
            .position(|&size| size == settings.font_size.points())
    }

    fn retention_index(&self, settings: &Settings) -> Option<usize> {
        self.retentions
            .iter()
            .position(|(retention, _)| *retention == settings.trash_retention)
    }
}

struct Ivars {
    cx: AsyncApp,
    choices: RefCell<Choices>,
    themes: Vec<Retained<NSButton>>,
    light_theme: Retained<NSPopUpButton>,
    dark_theme: Retained<NSPopUpButton>,
    shadow: Retained<NSButton>,
    font_size: Retained<NSPopUpButton>,
    retention: Retained<NSPopUpButton>,
    skip_trash: Retained<NSButton>,
    shortcut_buttons: Vec<Retained<NSButton>>,
    recording: Cell<Option<usize>>,
    monitor: RefCell<Option<KeyMonitor>>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "RustnoteSettingsController"]
    #[ivars = Ivars]
    struct SettingsController;

    impl SettingsController {
        #[unsafe(method(themeChanged:))]
        fn theme_changed(&self, sender: &NSButton) {
            let name = usize::try_from(sender.tag())
                .ok()
                .and_then(|index| {
                    let choices = self.ivars().choices.borrow();
                    choices.theme_names().nth(index).map(str::to_owned)
                });
            if let Some(name) = name {
                self.change(sender, move |settings| settings.theme = name);
            }
        }

        #[unsafe(method(lightThemeChanged:))]
        fn light_theme_changed(&self, sender: &NSPopUpButton) {
            if let Some(name) = self.chosen(sender, |choices, index| choices.light_themes.get(index).cloned()) {
                self.change(sender, move |settings| settings.light_theme = name);
            }
        }

        #[unsafe(method(darkThemeChanged:))]
        fn dark_theme_changed(&self, sender: &NSPopUpButton) {
            if let Some(name) = self.chosen(sender, |choices, index| choices.dark_themes.get(index).cloned()) {
                self.change(sender, move |settings| settings.dark_theme = name);
            }
        }

        #[unsafe(method(shadowChanged:))]
        fn shadow_changed(&self, sender: &NSButton) {
            let shown = sender.state() == NSControlStateValueOn;
            self.change(sender, move |settings| settings.window_shadow = shown);
        }

        #[unsafe(method(fontSizeChanged:))]
        fn font_size_changed(&self, sender: &NSPopUpButton) {
            let points = self.chosen(sender, |choices, index| choices.font_sizes.get(index).copied());
            if let Some(size) = points.and_then(FontSize::new) {
                self.change(sender, move |settings| settings.font_size = size);
            }
        }

        #[unsafe(method(retentionChanged:))]
        fn retention_changed(&self, sender: &NSPopUpButton) {
            let retention = self.chosen(sender, |choices, index| {
                choices.retentions.get(index).map(|(retention, _)| *retention)
            });
            if let Some(retention) = retention {
                self.change(sender, move |settings| settings.trash_retention = retention);
            }
        }

        #[unsafe(method(skipTrashChanged:))]
        fn skip_trash_changed(&self, sender: &NSButton) {
            let skip = sender.state() == NSControlStateValueOn;
            self.change(sender, move |settings| settings.delete_immediately = skip);
        }

        #[unsafe(method(importTheme:))]
        fn import_theme(&self, sender: &NSButton) {
            self.choose_theme_file(sender.retain());
        }

        #[unsafe(method(showThemes:))]
        fn show_themes(&self, sender: &NSButton) {
            let shown = self.ivars().cx.update(|cx| {
                let dir = cx.global::<Preferences>().themes().dir().to_owned();
                fs::create_dir_all(&dir).map(|()| cx.open_with_system(&dir))
            });
            if let Err(error) = shown {
                self.alert(sender, &format!("could not create the themes folder: {error}"));
            }
        }

        #[unsafe(method(openReleases:))]
        fn open_releases(&self, _: &NSButton) {
            self.ivars().cx.update(|cx| cx.open_url(RELEASES_URL));
        }

        #[unsafe(method(recordShortcut:))]
        fn record_shortcut(&self, sender: &NSButton) {
            self.finish_recording();
            let index = sender.tag() as usize;
            self.ivars().recording.set(Some(index));
            sender.setTitle(&NSString::from_str(RECORDING_TITLE));
        }
    }

    unsafe impl NSObjectProtocol for SettingsController {}

    unsafe impl NSWindowDelegate for SettingsController {
        #[unsafe(method(windowWillClose:))]
        fn window_will_close(&self, _: &NSNotification) {
            self.ivars()
                .cx
                .spawn(async |cx| {
                    cx.update(|cx| {
                        cx.remove_global::<SettingsWindow>();
                    });
                })
                .detach();
        }
    }
);

impl SettingsController {
    fn new(ivars: Ivars, main_thread: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(main_thread).set_ivars(ivars);
        unsafe { msg_send![super(this), init] }
    }

    fn choose_theme_file(&self, sender: Retained<NSButton>) {
        let controller = self.retain();
        self.ivars()
            .cx
            .spawn(async move |cx| {
                let answer = cx.update(|cx| {
                    cx.prompt_for_paths(PathPromptOptions {
                        files: true,
                        directories: false,
                        multiple: false,
                        prompt: Some("Import".into()),
                    })
                });
                let chosen: Result<Option<PathBuf>, String> = match answer.await {
                    Ok(Ok(paths)) => Ok(paths.and_then(|paths| paths.into_iter().next())),
                    Ok(Err(error)) => Err(format!("could not show the open panel: {error:#}")),
                    Err(_) => Err("the open panel closed unexpectedly".to_owned()),
                };
                let imported = match chosen {
                    Ok(Some(path)) => cx.update(|cx| preferences::import_theme(&path, cx)),
                    Ok(None) => return,
                    Err(message) => Err(message),
                };
                match imported {
                    Ok(()) => cx.update(rebuild_after_import),
                    Err(message) => controller.alert(&sender, &message),
                }
            })
            .detach();
    }

    fn chosen<T>(
        &self,
        sender: &NSPopUpButton,
        pick: impl FnOnce(&Choices, usize) -> Option<T>,
    ) -> Option<T> {
        let index = selected(sender)?;
        pick(&self.ivars().choices.borrow(), index)
    }

    fn refresh(&self, cx: &App) {
        let ivars = self.ivars();
        let settings = cx.global::<Preferences>().settings();
        let choices = Choices::current(cx);
        let theme = choices.theme_index(settings);
        for (index, radio) in ivars.themes.iter().enumerate() {
            radio.setState(state(theme == Some(index)));
        }
        let automatic = settings.theme == SYSTEM_THEME;
        for (popup, names, chosen) in [
            (
                &ivars.light_theme,
                &choices.light_themes,
                &settings.light_theme,
            ),
            (
                &ivars.dark_theme,
                &choices.dark_themes,
                &settings.dark_theme,
            ),
        ] {
            let titles: Vec<String> = names.iter().map(|name| capitalized(name)).collect();
            fill(popup, &titles, names.iter().position(|name| name == chosen));
            popup.setEnabled(automatic);
        }
        ivars.shadow.setState(state(settings.window_shadow));
        fill(
            &ivars.font_size,
            &choices.font_size_titles(),
            choices.font_size_index(settings),
        );
        fill(
            &ivars.retention,
            &choices.retention_titles(),
            choices.retention_index(settings),
        );
        ivars.retention.setEnabled(!settings.delete_immediately);
        ivars
            .skip_trash
            .setState(state(settings.delete_immediately));
        if ivars.recording.get().is_none() {
            show_chords(&ivars.shortcut_buttons, &settings.keymap);
        }
        *ivars.choices.borrow_mut() = choices;
    }

    fn install_key_monitor(&self) {
        let controller = Weak::new(self);
        let handler = RcBlock::new(move |event: NonNull<NSEvent>| -> *mut NSEvent {
            let event_ref = unsafe { event.as_ref() };
            let consumed = controller
                .load()
                .is_some_and(|controller| controller.handle_key(event_ref));
            if consumed {
                ptr::null_mut()
            } else {
                event.as_ptr()
            }
        });
        let monitor = unsafe {
            NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::KeyDown, &handler)
        };
        *self.ivars().monitor.borrow_mut() = monitor.map(KeyMonitor);
    }

    fn handle_key(&self, event: &NSEvent) -> bool {
        let Some(index) = self.ivars().recording.get() else {
            return false;
        };
        let button = &self.ivars().shortcut_buttons[index];
        let in_this_window = match (event.window(self.mtm()), button.window()) {
            (Some(event_window), Some(button_window)) => event_window == button_window,
            _ => false,
        };
        if !in_this_window {
            self.finish_recording();
            return false;
        }
        let flags = event.modifierFlags();
        let key = key_name(event.keyCode());
        let has_modifiers = flags.intersects(
            NSEventModifierFlags::Command
                | NSEventModifierFlags::Option
                | NSEventModifierFlags::Control
                | NSEventModifierFlags::Shift,
        );
        if key == Some("escape") && !has_modifiers {
            self.finish_recording();
            return true;
        }
        let result = match key {
            Some(key) => self.assign(SHORTCUTS[index].0, &chord_text(flags, key)),
            None => Err("That key cannot be used in a shortcut.".to_owned()),
        };
        self.finish_recording();
        if let Err(message) = result {
            self.alert(button, &message);
        }
        true
    }

    fn assign(&self, action: Action, chord: &str) -> Result<(), String> {
        let chord: Chord = chord.parse().map_err(|error| format!("{chord}: {error}"))?;
        self.ivars().recording.set(None);
        self.ivars().cx.update(|cx| {
            let mut overrides = cx.global::<Preferences>().settings().keymap.overrides();
            overrides.insert(action.name().to_owned(), Value::String(chord.to_string()));
            let keymap = Keymap::from_overrides(&overrides).map_err(|error| error.to_string())?;
            preferences::change(cx, |settings| settings.keymap = keymap)
        })
    }

    fn finish_recording(&self) {
        self.ivars().recording.set(None);
        let keymap = self
            .ivars()
            .cx
            .update(|cx| cx.global::<Preferences>().settings().keymap.clone());
        show_chords(&self.ivars().shortcut_buttons, &keymap);
    }

    fn change(&self, sender: &NSView, edit: impl FnOnce(&mut Settings)) {
        let result = self.ivars().cx.update(|cx| preferences::change(cx, edit));
        if let Err(message) = result {
            self.alert(sender, &message);
        }
    }

    fn alert(&self, sender: &NSView, message: &str) {
        let Some(window) = sender.window() else {
            return;
        };
        let alert = NSAlert::new(self.mtm());
        alert.setMessageText(&NSString::from_str("Could not change this setting"));
        alert.setInformativeText(&NSString::from_str(message));
        alert.beginSheetModalForWindow_completionHandler(&window, None);
    }
}

fn popup(main_thread: MainThreadMarker) -> Retained<NSPopUpButton> {
    NSPopUpButton::initWithFrame_pullsDown(NSPopUpButton::alloc(main_thread), NSRect::ZERO, false)
}

fn fill(popup: &NSPopUpButton, titles: &[String], selected: Option<usize>) {
    let titles: Vec<Retained<NSString>> = titles
        .iter()
        .map(|title| NSString::from_str(title))
        .collect();
    popup.removeAllItems();
    popup.addItemsWithTitles(&NSArray::from_retained_slice(&titles));
    if let Some(index) = selected {
        popup.selectItemAtIndex(index as isize);
    }
}

fn show_chords(buttons: &[Retained<NSButton>], keymap: &Keymap) {
    for ((action, _), button) in SHORTCUTS.iter().zip(buttons) {
        button.setTitle(&NSString::from_str(&keymap.chord(*action).symbols()));
    }
}

fn pair(first: &NSView, second: &NSView) -> Retained<NSArray<NSView>> {
    NSArray::from_slice(&[first, second])
}

fn state(on: bool) -> isize {
    if on {
        NSControlStateValueOn
    } else {
        NSControlStateValueOff
    }
}

fn as_view(button: &Retained<NSButton>) -> &NSView {
    button
}

fn selected(popup: &NSPopUpButton) -> Option<usize> {
    usize::try_from(popup.indexOfSelectedItem()).ok()
}

fn chord_text(flags: NSEventModifierFlags, key: &str) -> String {
    let mut text = String::new();
    for (flag, name) in [
        (NSEventModifierFlags::Control, "ctrl-"),
        (NSEventModifierFlags::Option, "alt-"),
        (NSEventModifierFlags::Shift, "shift-"),
        (NSEventModifierFlags::Command, "cmd-"),
    ] {
        if flags.contains(flag) {
            text.push_str(name);
        }
    }
    text.push_str(key);
    text
}

fn capitalized(name: &str) -> String {
    let mut chars = name.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choices_include_custom_values_from_settings_json() {
        let settings = Settings::from_json(
            r#"{ "font_size": 15, "trash_retention": "3d", "theme": "areia" }"#,
        )
        .unwrap();
        let choices = Choices::new(&settings, Theme::builtin());
        assert!(choices.font_size_titles().contains(&"15 pt".to_owned()));
        assert!(choices.font_sizes.windows(2).all(|pair| pair[0] < pair[1]));
        let index = choices.retention_index(&settings).unwrap();
        assert_eq!(choices.retention_titles()[index], "3d");
        let theme = choices.theme_index(&settings).unwrap();
        assert_eq!(choices.theme_titles()[theme], "Areia");
    }

    #[test]
    fn default_choices_select_the_presets() {
        let settings = Settings::default();
        let choices = Choices::new(&settings, Theme::builtin());
        assert_eq!(choices.font_sizes, FONT_SIZES);
        let index = choices.retention_index(&settings).unwrap();
        assert_eq!(choices.retention_titles()[index], "1 day");
        assert_eq!(choices.theme_index(&settings), Some(0));
        assert_eq!(choices.theme_titles()[0], SYSTEM_THEME_TITLE);
        assert_eq!(choices.theme_titles()[1], "Papel");
        assert_eq!(choices.light_themes, ["papel", "areia", "aquarela"]);
        assert_eq!(choices.dark_themes, ["grafite", "noite", "brasa"]);
    }

    #[test]
    fn a_mode_lists_its_own_themes_and_the_one_in_use() {
        let settings = Settings {
            light_theme: "noite".to_owned(),
            ..Settings::default()
        };
        let choices = Choices::new(&settings, Theme::builtin());
        assert_eq!(
            choices.light_themes,
            ["papel", "areia", "aquarela", "noite"]
        );
        assert_eq!(choices.theme_titles()[4], "Grafite");
    }

    #[test]
    fn every_configurable_action_has_a_shortcut_row() {
        for action in Action::ALL {
            assert!(
                SHORTCUTS.iter().any(|(shortcut, _)| *shortcut == action),
                "{action}"
            );
        }
    }

    #[test]
    fn recorded_keys_become_chord_text() {
        let flags = NSEventModifierFlags::Command | NSEventModifierFlags::Shift;
        assert_eq!(chord_text(flags, "n"), "shift-cmd-n");
        assert_eq!(chord_text(NSEventModifierFlags::Option, "s"), "alt-s");
        assert!(chord_text(flags, "n").parse::<Chord>().is_ok());
    }
}
