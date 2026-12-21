use crate::files::write_atomically;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

const STATE_FILE: &str = "state.json";

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    pub pinned: Vec<String>,
    pub last_note: Option<String>,
    pub cursor: usize,
}

impl State {
    pub fn path_in(root: &Path) -> PathBuf {
        root.join(STATE_FILE)
    }

    pub fn load(path: &Path) -> io::Result<Self> {
        match fs::read_to_string(path) {
            Ok(json) => serde_json::from_str(&json)
                .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(error),
        }
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        let json = serde_json::to_string_pretty(self).expect("state always serializes");
        write_atomically(path, |writer| writer.write_all(json.as_bytes()))
    }

    pub fn is_pinned(&self, id: &str) -> bool {
        self.pinned.iter().any(|pinned| pinned == id)
    }

    pub fn set_pinned(&mut self, id: &str, pinned: bool) {
        self.pinned.retain(|existing| existing != id);
        if pinned {
            self.pinned.insert(0, id.to_owned());
        }
    }

    pub fn pinned_first<T>(&self, items: &mut [T], id: impl Fn(&T) -> &str) {
        items.sort_by_key(|item| {
            self.pinned
                .iter()
                .position(|pinned| pinned == id(item))
                .unwrap_or(usize::MAX)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_file_is_a_fresh_state() {
        let root = tempfile::tempdir().expect("a temporary folder");
        let path = State::path_in(root.path());
        assert_eq!(
            State::load(&path).expect("missing state loads"),
            State::default()
        );
    }

    #[test]
    fn saves_and_loads() {
        let root = tempfile::tempdir().expect("a temporary folder");
        let path = State::path_in(root.path());
        let mut state = State {
            last_note: Some("b".to_owned()),
            cursor: 42,
            ..State::default()
        };
        state.set_pinned("a", true);
        state.save(&path).expect("state saves");
        assert_eq!(State::load(&path).expect("state loads"), state);
    }

    #[test]
    fn broken_file_is_an_error() {
        let root = tempfile::tempdir().expect("a temporary folder");
        let path = State::path_in(root.path());
        fs::write(&path, "{").expect("write broken state");
        assert_eq!(
            State::load(&path).expect_err("broken state fails").kind(),
            io::ErrorKind::InvalidData
        );
    }

    #[test]
    fn pinned_notes_come_first_newest_pin_on_top() {
        let mut state = State::default();
        state.set_pinned("c", true);
        state.set_pinned("a", true);
        let mut notes = ["a", "b", "c", "d"];
        state.pinned_first(&mut notes, |note| note);
        assert_eq!(notes, ["a", "c", "b", "d"]);
        state.set_pinned("a", false);
        assert!(!state.is_pinned("a"));
        assert!(state.is_pinned("c"));
    }
}
