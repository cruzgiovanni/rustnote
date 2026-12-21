use objc2_app_kit::NSSpellChecker;
use objc2_foundation::{NSRange, NSString};
use std::ops::Range;
use std::ptr;

const NOT_FOUND: usize = isize::MAX as usize;

pub struct Spelling {
    tag: isize,
}

impl Spelling {
    pub fn new() -> Self {
        Self {
            tag: NSSpellChecker::uniqueSpellDocumentTag(),
        }
    }

    pub fn guesses(&self, text: &str, word: Range<usize>) -> Option<Vec<String>> {
        if !self.is_misspelled(text, &word) {
            return None;
        }
        let range = NSRange::new(utf16_len(&text[..word.start]), utf16_len(&text[word]));
        let guesses = NSSpellChecker::sharedSpellChecker()
            .guessesForWordRange_inString_language_inSpellDocumentWithTag(
                range,
                &NSString::from_str(text),
                None,
                self.tag,
            );
        Some(
            guesses
                .map(|guesses| guesses.iter().map(|guess| guess.to_string()).collect())
                .unwrap_or_default(),
        )
    }

    fn is_misspelled(&self, text: &str, word: &Range<usize>) -> bool {
        let start = utf16_len(&text[..word.start]);
        let found = unsafe {
            NSSpellChecker::sharedSpellChecker()
                .checkSpellingOfString_startingAt_language_wrap_inSpellDocumentWithTag_wordCount(
                    &NSString::from_str(text),
                    start as isize,
                    None,
                    false,
                    self.tag,
                    ptr::null_mut(),
                )
        };
        found.location != NOT_FOUND
            && found.location == start
            && found.length == utf16_len(&text[word.clone()])
    }
}

impl Drop for Spelling {
    fn drop(&mut self) {
        NSSpellChecker::sharedSpellChecker().closeSpellDocumentWithTag(self.tag);
    }
}

fn utf16_len(text: &str) -> usize {
    text.chars().map(char::len_utf16).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf16_lengths_count_surrogate_pairs() {
        assert_eq!(utf16_len("pão"), 3);
        assert_eq!(utf16_len("👍"), 2);
    }
}
