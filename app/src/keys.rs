const KEY_CODES: [(&str, u16); 73] = [
    ("a", 0x00),
    ("s", 0x01),
    ("d", 0x02),
    ("f", 0x03),
    ("h", 0x04),
    ("g", 0x05),
    ("z", 0x06),
    ("x", 0x07),
    ("c", 0x08),
    ("v", 0x09),
    ("b", 0x0B),
    ("q", 0x0C),
    ("w", 0x0D),
    ("e", 0x0E),
    ("r", 0x0F),
    ("y", 0x10),
    ("t", 0x11),
    ("1", 0x12),
    ("2", 0x13),
    ("3", 0x14),
    ("4", 0x15),
    ("6", 0x16),
    ("5", 0x17),
    ("=", 0x18),
    ("9", 0x19),
    ("7", 0x1A),
    ("-", 0x1B),
    ("8", 0x1C),
    ("0", 0x1D),
    ("]", 0x1E),
    ("o", 0x1F),
    ("u", 0x20),
    ("[", 0x21),
    ("i", 0x22),
    ("p", 0x23),
    ("enter", 0x24),
    ("l", 0x25),
    ("j", 0x26),
    ("'", 0x27),
    ("k", 0x28),
    (";", 0x29),
    ("\\", 0x2A),
    (",", 0x2B),
    ("/", 0x2C),
    ("n", 0x2D),
    ("m", 0x2E),
    (".", 0x2F),
    ("tab", 0x30),
    ("space", 0x31),
    ("`", 0x32),
    ("backspace", 0x33),
    ("escape", 0x35),
    ("f5", 0x60),
    ("f6", 0x61),
    ("f7", 0x62),
    ("f3", 0x63),
    ("f8", 0x64),
    ("f9", 0x65),
    ("f11", 0x67),
    ("f10", 0x6D),
    ("f12", 0x6F),
    ("home", 0x73),
    ("pageup", 0x74),
    ("delete", 0x75),
    ("f4", 0x76),
    ("end", 0x77),
    ("f2", 0x78),
    ("pagedown", 0x79),
    ("f1", 0x7A),
    ("left", 0x7B),
    ("right", 0x7C),
    ("down", 0x7D),
    ("up", 0x7E),
];

pub fn key_code(name: &str) -> Option<u16> {
    KEY_CODES
        .iter()
        .find(|(key, _)| *key == name)
        .map(|&(_, code)| code)
}

pub fn key_name(code: u16) -> Option<&'static str> {
    KEY_CODES
        .iter()
        .find(|(_, key_code)| *key_code == code)
        .map(|&(name, _)| name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustnote_core::keymap::Chord;

    #[test]
    fn every_key_a_chord_accepts_has_a_code() {
        let single = ('a'..='z')
            .chain('0'..='9')
            .chain("[];',./\\-=`".chars())
            .map(String::from);
        let named = [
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
        ]
        .map(String::from);
        for key in single.chain(named) {
            let chord: Chord = format!("cmd-{key}").parse().unwrap();
            assert!(key_code(chord.key()).is_some(), "{key}");
        }
    }

    #[test]
    fn names_and_codes_map_one_to_one() {
        for (name, code) in KEY_CODES {
            assert_eq!(key_code(name), Some(code));
            assert_eq!(key_name(code), Some(name));
        }
        assert_eq!(key_name(0x0A), None);
    }
}
