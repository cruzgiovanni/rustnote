use gpui::{Pixels, Point};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSMenu, NSMenuItem, NSView};
use objc2_foundation::{NSAttributedString, NSPoint, NSString};
use std::cell::{Cell, RefCell};

const NO_GUESSES_TITLE: &str = "No Guesses Found";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Replace(String),
    LookUp,
    Cut,
    Copy,
    Paste,
    Bold,
    Italic,
}

pub struct MenuContext {
    pub has_selection: bool,
    pub look_up: Option<String>,
    pub guesses: Option<Vec<String>>,
}

enum Entry {
    Item(Command, String, bool),
    Disabled(String),
    Separator,
}

struct Ivars {
    commands: RefCell<Vec<Command>>,
    chosen: Cell<Option<usize>>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "RustnoteContextMenuTarget"]
    #[ivars = Ivars]
    struct MenuTarget;

    impl MenuTarget {
        #[unsafe(method(choose:))]
        fn choose(&self, sender: &NSMenuItem) {
            self.ivars().chosen.set(usize::try_from(sender.tag()).ok());
        }
    }

    unsafe impl NSObjectProtocol for MenuTarget {}
);

pub fn pop_up(view: &NSView, position: Point<Pixels>, context: MenuContext) -> Option<Command> {
    let main_thread = MainThreadMarker::new().expect("context menus open on the main thread");
    let target = MenuTarget::alloc(main_thread).set_ivars(Ivars {
        commands: RefCell::new(Vec::new()),
        chosen: Cell::new(None),
    });
    let target: Retained<MenuTarget> = unsafe { msg_send![super(target), init] };
    let receiver: &AnyObject = &target;
    let menu = NSMenu::new(main_thread);
    menu.setAutoenablesItems(false);
    for entry in entries(context) {
        let item = match entry {
            Entry::Separator => NSMenuItem::separatorItem(main_thread),
            Entry::Disabled(title) => {
                let item = menu_item(&title, main_thread);
                item.setEnabled(false);
                item
            }
            Entry::Item(command, title, enabled) => {
                let item = menu_item(&title, main_thread);
                let mut commands = target.ivars().commands.borrow_mut();
                item.setTag(commands.len() as isize);
                commands.push(command);
                unsafe {
                    item.setAction(Some(sel!(choose:)));
                    item.setTarget(Some(receiver));
                }
                item.setEnabled(enabled);
                item
            }
        };
        menu.addItem(&item);
    }
    menu.popUpMenuPositioningItem_atLocation_inView(None, view_point(view, position), Some(view));
    let chosen = target.ivars().chosen.get()?;
    target.ivars().commands.borrow().get(chosen).cloned()
}

pub fn look_up(view: &NSView, word: &str, baseline: Point<Pixels>) {
    let text = NSAttributedString::from_nsstring(&NSString::from_str(word));
    view.showDefinitionForAttributedString_atPoint(Some(&text), view_point(view, baseline));
}

fn entries(context: MenuContext) -> Vec<Entry> {
    let mut entries = Vec::new();
    if let Some(guesses) = context.guesses {
        if guesses.is_empty() {
            entries.push(Entry::Disabled(NO_GUESSES_TITLE.to_owned()));
        }
        entries.extend(
            guesses
                .into_iter()
                .map(|guess| Entry::Item(Command::Replace(guess.clone()), guess, true)),
        );
        entries.push(Entry::Separator);
    }
    if let Some(word) = context.look_up {
        entries.push(Entry::Item(
            Command::LookUp,
            format!("Look Up \u{201C}{word}\u{201D}"),
            true,
        ));
        entries.push(Entry::Separator);
    }
    let has_selection = context.has_selection;
    entries.extend([
        Entry::Item(Command::Cut, "Cut".to_owned(), has_selection),
        Entry::Item(Command::Copy, "Copy".to_owned(), has_selection),
        Entry::Item(Command::Paste, "Paste".to_owned(), true),
        Entry::Separator,
        Entry::Item(Command::Bold, "Bold".to_owned(), true),
        Entry::Item(Command::Italic, "Italic".to_owned(), true),
    ]);
    entries
}

fn menu_item(title: &str, main_thread: MainThreadMarker) -> Retained<NSMenuItem> {
    unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(main_thread),
            &NSString::from_str(title),
            None,
            &NSString::new(),
        )
    }
}

fn view_point(view: &NSView, position: Point<Pixels>) -> NSPoint {
    NSPoint::new(
        f64::from(f32::from(position.x)),
        view.bounds().size.height - f64::from(f32::from(position.y)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn titles(context: MenuContext) -> Vec<String> {
        entries(context)
            .into_iter()
            .map(|entry| match entry {
                Entry::Item(_, title, _) | Entry::Disabled(title) => title,
                Entry::Separator => "-".to_owned(),
            })
            .collect()
    }

    #[test]
    fn misspelled_words_lead_the_menu() {
        let context = MenuContext {
            has_selection: true,
            look_up: Some("teh".to_owned()),
            guesses: Some(vec!["the".to_owned(), "tech".to_owned()]),
        };
        assert_eq!(
            titles(context),
            [
                "the",
                "tech",
                "-",
                "Look Up \u{201C}teh\u{201D}",
                "-",
                "Cut",
                "Copy",
                "Paste",
                "-",
                "Bold",
                "Italic",
            ]
        );
    }

    #[test]
    fn plain_clicks_show_editing_commands() {
        let context = MenuContext {
            has_selection: false,
            look_up: None,
            guesses: Some(Vec::new()),
        };
        assert_eq!(titles(context)[0], NO_GUESSES_TITLE);
        let context = MenuContext {
            has_selection: false,
            look_up: None,
            guesses: None,
        };
        assert_eq!(titles(context)[0], "Cut");
    }
}
