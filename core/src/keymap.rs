use serde_json::{Map, Value};
use std::fmt;
use std::str::FromStr;

const NAMED_KEYS: [&str; 26] = [
    "space",
    "enter",
    "tab",
    "escape",
    "backspace",
    "delete",
    "up",
    "down",
    "left",
    "right",
    "home",
    "end",
    "pageup",
    "pagedown",
    "f1",
    "f2",
    "f3",
    "f4",
    "f5",
    "f6",
    "f7",
    "f8",
    "f9",
    "f10",
    "f11",
    "f12",
];
const PUNCTUATION_KEYS: &str = "[];',./\\-=`";
const RESERVED_CHORDS: [&str; 18] = [
    "cmd-a",
    "cmd-b",
    "cmd-i",
    "cmd-f",
    "cmd-g",
    "shift-cmd-g",
    "cmd-c",
    "cmd-v",
    "cmd-x",
    "cmd-z",
    "shift-cmd-z",
    "cmd-q",
    "cmd-h",
    "cmd-m",
    "cmd-tab",
    "cmd-space",
    "cmd-=",
    "cmd--",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Action {
    NewNote,
    DeleteNote,
    PreviousNote,
    NextNote,
    ShowNotes,
    ShowTrash,
    ExportNote,
    OpenSettings,
    ToggleWindow,
}

impl Action {
    pub const ALL: [Self; 9] = [
        Self::NewNote,
        Self::DeleteNote,
        Self::PreviousNote,
        Self::NextNote,
        Self::ShowNotes,
        Self::ShowTrash,
        Self::ExportNote,
        Self::OpenSettings,
        Self::ToggleWindow,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::NewNote => "new_note",
            Self::DeleteNote => "delete_note",
            Self::PreviousNote => "previous_note",
            Self::NextNote => "next_note",
            Self::ShowNotes => "show_notes",
            Self::ShowTrash => "show_trash",
            Self::ExportNote => "export_note",
            Self::OpenSettings => "open_settings",
            Self::ToggleWindow => "toggle_window",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|action| action.name() == name)
    }

    pub fn is_global(self) -> bool {
        self == Self::ToggleWindow
    }

    pub fn default_chord(self) -> Chord {
        let text = match self {
            Self::NewNote => "cmd-n",
            Self::DeleteNote => "cmd-d",
            Self::PreviousNote => "cmd-[",
            Self::NextNote => "cmd-]",
            Self::ShowNotes => "cmd-o",
            Self::ShowTrash => "shift-cmd-t",
            Self::ExportNote => "cmd-e",
            Self::OpenSettings => "cmd-,",
            Self::ToggleWindow => "alt-s",
        };
        text.parse().expect("default chords must be valid")
    }
}

impl fmt::Display for Action {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Modifiers {
    pub control: bool,
    pub option: bool,
    pub shift: bool,
    pub command: bool,
}

impl Modifiers {
    fn slot(&mut self, name: &str) -> Option<&mut bool> {
        match name {
            "ctrl" | "control" => Some(&mut self.control),
            "alt" | "opt" | "option" => Some(&mut self.option),
            "shift" => Some(&mut self.shift),
            "cmd" | "command" => Some(&mut self.command),
            _ => None,
        }
    }

    fn in_display_order(self) -> [(bool, &'static str, &'static str); 4] {
        [
            (self.control, "ctrl", "⌃"),
            (self.option, "alt", "⌥"),
            (self.shift, "shift", "⇧"),
            (self.command, "cmd", "⌘"),
        ]
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChordError {
    MissingKey,
    UnknownKey(String),
    UnknownModifier(String),
    RepeatedModifier(String),
    MissingModifier,
}

impl fmt::Display for ChordError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingKey => f.write_str("missing key after the modifiers"),
            Self::UnknownKey(key) => write!(f, "unknown key {key:?}"),
            Self::UnknownModifier(name) => {
                write!(f, "unknown modifier {name:?}, use cmd, ctrl, alt or shift")
            }
            Self::RepeatedModifier(name) => write!(f, "modifier {name:?} appears twice"),
            Self::MissingModifier => {
                f.write_str("needs cmd, ctrl or alt, otherwise it would swallow normal typing")
            }
        }
    }
}

impl std::error::Error for ChordError {}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Chord {
    modifiers: Modifiers,
    key: String,
}

impl Chord {
    pub fn modifiers(&self) -> Modifiers {
        self.modifiers
    }

    pub fn key(&self) -> &str {
        &self.key
    }

    pub fn symbols(&self) -> String {
        let mut symbols: String = self
            .modifiers
            .in_display_order()
            .into_iter()
            .filter_map(|(active, _, symbol)| active.then_some(symbol))
            .collect();
        symbols.push_str(&key_symbol(&self.key));
        symbols
    }
}

impl FromStr for Chord {
    type Err = ChordError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let normalized = text.trim().to_ascii_lowercase();
        let (modifier_names, key) = split_key(&normalized);
        if key.is_empty() {
            return Err(ChordError::MissingKey);
        }
        if !is_known_key(key) {
            return Err(ChordError::UnknownKey(key.to_owned()));
        }
        let mut modifiers = Modifiers::default();
        let names = match modifier_names {
            "" => None,
            names => Some(names.split('-')),
        };
        for name in names.into_iter().flatten() {
            let slot = modifiers
                .slot(name)
                .ok_or_else(|| ChordError::UnknownModifier(name.to_owned()))?;
            if *slot {
                return Err(ChordError::RepeatedModifier(name.to_owned()));
            }
            *slot = true;
        }
        if !(modifiers.command || modifiers.control || modifiers.option) {
            return Err(ChordError::MissingModifier);
        }
        Ok(Self {
            modifiers,
            key: key.to_owned(),
        })
    }
}

impl fmt::Display for Chord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (active, name, _) in self.modifiers.in_display_order() {
            if active {
                write!(f, "{name}-")?;
            }
        }
        f.write_str(&self.key)
    }
}

fn split_key(text: &str) -> (&str, &str) {
    if let Some(modifiers) = text.strip_suffix("--") {
        return (modifiers, "-");
    }
    if text == "-" {
        return ("", "-");
    }
    text.rsplit_once('-').unwrap_or(("", text))
}

fn is_known_key(key: &str) -> bool {
    let mut chars = key.chars();
    match (chars.next(), chars.next()) {
        (Some(only), None) => {
            only.is_ascii_lowercase() || only.is_ascii_digit() || PUNCTUATION_KEYS.contains(only)
        }
        _ => NAMED_KEYS.contains(&key),
    }
}

fn key_symbol(key: &str) -> String {
    let symbol = match key {
        "space" => "Space",
        "enter" => "↩",
        "tab" => "⇥",
        "escape" => "⎋",
        "backspace" => "⌫",
        "delete" => "⌦",
        "up" => "↑",
        "down" => "↓",
        "left" => "←",
        "right" => "→",
        "home" => "↖",
        "end" => "↘",
        "pageup" => "⇞",
        "pagedown" => "⇟",
        other => return other.to_ascii_uppercase(),
    };
    symbol.to_owned()
}

fn is_reserved(chord: &Chord) -> bool {
    RESERVED_CHORDS
        .iter()
        .filter_map(|reserved| reserved.parse::<Chord>().ok())
        .any(|reserved| &reserved == chord)
}

#[derive(Debug, PartialEq, Eq)]
pub enum KeymapError {
    InvalidJson(String),
    NotAString(String),
    UnknownAction(String),
    InvalidChord {
        action: Action,
        chord: String,
        reason: ChordError,
    },
    Reserved {
        action: Action,
        chord: Chord,
    },
    Conflict {
        first: Action,
        second: Action,
        chord: Chord,
    },
}

impl fmt::Display for KeymapError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidJson(reason) => write!(f, "invalid keymap: {reason}"),
            Self::NotAString(name) => {
                write!(f, "{name}: the shortcut must be a string like \"cmd-n\"")
            }
            Self::UnknownAction(name) => {
                let known: Vec<&str> = Action::ALL.iter().map(|action| action.name()).collect();
                write!(
                    f,
                    "unknown action {name:?}, expected one of {}",
                    known.join(", ")
                )
            }
            Self::InvalidChord {
                action,
                chord,
                reason,
            } => write!(f, "{action}: {chord:?} {reason}"),
            Self::Reserved { action, chord } => {
                write!(f, "{action}: {chord} is reserved by macOS or text editing")
            }
            Self::Conflict {
                first,
                second,
                chord,
            } => write!(f, "{first} and {second} are both bound to {chord}"),
        }
    }
}

impl std::error::Error for KeymapError {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Keymap {
    chords: [Chord; Action::ALL.len()],
}

impl Keymap {
    pub fn from_json(json: &str) -> Result<Self, KeymapError> {
        let overrides: Map<String, Value> = serde_json::from_str(json)
            .map_err(|error| KeymapError::InvalidJson(error.to_string()))?;
        Self::from_overrides(&overrides)
    }

    pub fn from_overrides(overrides: &Map<String, Value>) -> Result<Self, KeymapError> {
        let mut chords = Action::ALL.map(Action::default_chord);
        for (name, value) in overrides {
            let action =
                Action::from_name(name).ok_or_else(|| KeymapError::UnknownAction(name.clone()))?;
            let text = value
                .as_str()
                .ok_or_else(|| KeymapError::NotAString(name.clone()))?;
            chords[action as usize] = text.parse().map_err(|reason| KeymapError::InvalidChord {
                action,
                chord: text.to_owned(),
                reason,
            })?;
        }
        let keymap = Self { chords };
        keymap.validate()?;
        Ok(keymap)
    }

    pub fn chord(&self, action: Action) -> &Chord {
        &self.chords[action as usize]
    }

    pub fn action_for(&self, chord: &Chord) -> Option<Action> {
        self.bindings()
            .find(|(_, bound)| *bound == chord)
            .map(|(action, _)| action)
    }

    pub fn bindings(&self) -> impl Iterator<Item = (Action, &Chord)> {
        Action::ALL.into_iter().zip(&self.chords)
    }

    pub fn overrides(&self) -> Map<String, Value> {
        self.bindings()
            .filter(|(action, chord)| **chord != action.default_chord())
            .map(|(action, chord)| (action.name().to_owned(), Value::String(chord.to_string())))
            .collect()
    }

    fn validate(&self) -> Result<(), KeymapError> {
        if let Some((action, chord)) = self.bindings().find(|(_, chord)| is_reserved(chord)) {
            return Err(KeymapError::Reserved {
                action,
                chord: chord.clone(),
            });
        }
        for (position, (first, chord)) in self.bindings().enumerate() {
            if let Some((second, _)) = self
                .bindings()
                .skip(position + 1)
                .find(|(_, other)| *other == chord)
            {
                return Err(KeymapError::Conflict {
                    first,
                    second,
                    chord: chord.clone(),
                });
            }
        }
        Ok(())
    }
}

impl Default for Keymap {
    fn default() -> Self {
        Self::from_json("{}").expect("default keymap must be valid")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chord(text: &str) -> Chord {
        text.parse()
            .unwrap_or_else(|error| panic!("{text:?}: {error}"))
    }

    #[test]
    fn defaults_match_the_requested_shortcuts() {
        let keymap = Keymap::default();
        assert_eq!(keymap.chord(Action::NewNote).symbols(), "⌘N");
        assert_eq!(keymap.chord(Action::DeleteNote).symbols(), "⌘D");
        assert_eq!(keymap.chord(Action::PreviousNote).symbols(), "⌘[");
        assert_eq!(keymap.chord(Action::NextNote).symbols(), "⌘]");
        assert_eq!(keymap.chord(Action::ExportNote).symbols(), "⌘E");
        assert_eq!(keymap.chord(Action::OpenSettings).symbols(), "⌘,");
        assert_eq!(keymap.chord(Action::ToggleWindow).symbols(), "⌥S");
        assert!(Action::ToggleWindow.is_global());
        assert!(!Action::NewNote.is_global());
    }

    #[test]
    fn chords_parse_in_any_order_and_case_with_aliases() {
        assert_eq!(chord("Cmd-Shift-N"), chord("shift-cmd-n"));
        assert_eq!(chord("option-command-k"), chord("alt-cmd-k"));
        assert_eq!(chord("control-opt-f12"), chord("ctrl-alt-f12"));
        assert_eq!(
            chord("ctrl-shift-alt-cmd-x").to_string(),
            "ctrl-alt-shift-cmd-x"
        );
        assert_eq!(chord("ctrl-shift-alt-cmd-x").symbols(), "⌃⌥⇧⌘X");
        assert_eq!(chord("cmd--").key(), "-");
        assert_eq!(chord("cmd-shift--").to_string(), "shift-cmd--");
        assert_eq!(chord("alt-enter").symbols(), "⌥↩");
        assert!(chord("cmd-left").modifiers().command);
    }

    #[test]
    fn display_round_trips() {
        for (_, bound) in Keymap::default().bindings() {
            assert_eq!(&chord(&bound.to_string()), bound);
        }
        for reserved in RESERVED_CHORDS {
            assert_eq!(chord(reserved).to_string(), reserved);
        }
    }

    #[test]
    fn malformed_chords_explain_the_problem() {
        let cases = [
            ("", ChordError::MissingKey),
            ("cmd-", ChordError::MissingKey),
            ("cmd-ç", ChordError::UnknownKey("ç".into())),
            ("cmd-enterr", ChordError::UnknownKey("enterr".into())),
            ("hyper-n", ChordError::UnknownModifier("hyper".into())),
            ("cmd--n", ChordError::UnknownModifier(String::new())),
            ("cmd-cmd-n", ChordError::RepeatedModifier("cmd".into())),
            ("n", ChordError::MissingModifier),
            ("shift-n", ChordError::MissingModifier),
            ("--", ChordError::MissingModifier),
        ];
        for (text, expected) in cases {
            assert_eq!(text.parse::<Chord>(), Err(expected), "{text:?}");
        }
    }

    #[test]
    fn partial_overrides_keep_the_other_defaults() {
        let keymap = Keymap::from_json(
            r#"{ "new_note": "cmd-shift-n", "toggle_window": "ctrl-alt-space" }"#,
        )
        .unwrap();
        assert_eq!(keymap.chord(Action::NewNote), &chord("shift-cmd-n"));
        assert_eq!(keymap.chord(Action::ToggleWindow), &chord("ctrl-alt-space"));
        assert_eq!(keymap.chord(Action::DeleteNote), &chord("cmd-d"));
        assert_eq!(keymap.action_for(&chord("cmd-]")), Some(Action::NextNote));
        assert_eq!(keymap.action_for(&chord("cmd-n")), None);
    }

    #[test]
    fn conflicts_with_defaults_are_reported() {
        let error = Keymap::from_json(r#"{ "new_note": "cmd-d" }"#).unwrap_err();
        assert_eq!(
            error,
            KeymapError::Conflict {
                first: Action::NewNote,
                second: Action::DeleteNote,
                chord: chord("cmd-d"),
            }
        );
        assert_eq!(
            error.to_string(),
            "new_note and delete_note are both bound to cmd-d"
        );
    }

    #[test]
    fn swapping_two_shortcuts_is_allowed() {
        let keymap =
            Keymap::from_json(r#"{ "previous_note": "cmd-]", "next_note": "cmd-[" }"#).unwrap();
        assert_eq!(keymap.action_for(&chord("cmd-[")), Some(Action::NextNote));
    }

    #[test]
    fn reserved_chords_are_rejected() {
        let error = Keymap::from_json(r#"{ "delete_note": "cmd-c" }"#).unwrap_err();
        assert!(matches!(
            error,
            KeymapError::Reserved {
                action: Action::DeleteNote,
                ..
            }
        ));
        let error = Keymap::from_json(r#"{ "toggle_window": "cmd-space" }"#).unwrap_err();
        assert!(matches!(
            error,
            KeymapError::Reserved {
                action: Action::ToggleWindow,
                ..
            }
        ));
    }

    #[test]
    fn bad_files_are_rejected_with_a_reason() {
        assert!(matches!(
            Keymap::from_json("[]"),
            Err(KeymapError::InvalidJson(_))
        ));
        assert!(matches!(
            Keymap::from_json("{ nope"),
            Err(KeymapError::InvalidJson(_))
        ));
        assert_eq!(
            Keymap::from_json(r#"{ "new_note": 5 }"#),
            Err(KeymapError::NotAString("new_note".into()))
        );
        let error = Keymap::from_json(r#"{ "new_nte": "cmd-n" }"#).unwrap_err();
        assert!(error.to_string().contains("new_note"), "{error}");
        let error = Keymap::from_json(r#"{ "next_note": "n" }"#).unwrap_err();
        assert_eq!(
            error.to_string(),
            "next_note: \"n\" needs cmd, ctrl or alt, otherwise it would swallow normal typing"
        );
    }

    #[test]
    fn overrides_list_only_what_changed() {
        assert!(Keymap::default().overrides().is_empty());
        let keymap =
            Keymap::from_json(r#"{ "new_note": "shift-cmd-n", "next_note": "cmd-]" }"#).unwrap();
        let overrides = keymap.overrides();
        assert_eq!(overrides.len(), 1);
        assert_eq!(overrides["new_note"], "shift-cmd-n");
        assert_eq!(Keymap::from_overrides(&overrides).unwrap(), keymap);
    }
}
