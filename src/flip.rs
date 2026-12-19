//! The flip itself, independent of the operating system: take the selection (or
//! the last word), convert it, paste it back and switch the keyboard layout.
//!
//! Each platform implements [`Desktop`] and takes care of saving and restoring
//! the clipboard around [`flip`].

use crate::config::{Config, NoSelection};
use crate::convert::{choose_direction, Direction, Mapping};
use crate::trace;

/// What a flip needs from the operating system. All keys go to the focused app.
pub trait Desktop {
    /// Presses Ctrl+C. Returns the copied text, or `None` if nothing was selected.
    fn copy_selection(&mut self) -> Option<String>;
    /// Presses Shift+Home.
    fn select_to_line_start(&mut self) -> Result<(), String>;
    /// Presses Shift+Right `chars` times.
    fn shrink_selection(&mut self, chars: usize);
    /// Puts `text` on the clipboard and presses Ctrl+V.
    fn paste(&mut self, text: &str) -> Result<(), String>;
    /// The likely direction, judging by the active keyboard layout.
    fn direction_hint(&self) -> Direction;
    /// Activates the layout the text should have been typed with.
    fn switch_layout(&mut self, dir: Direction);
}

/// What is selected in the target app when we are about to paste.
struct Selection {
    /// The selected text.
    text: String,
    /// Byte length of a prefix of `text` that is pasted back unchanged.
    keep: usize,
    /// True if KeyFlip made the selection (no-selection mode). The text is then
    /// always pasted back, even unchanged, so the caret returns to where it was.
    ours: bool,
}

/// Returns `Ok(true)` when something was pasted.
pub fn flip(desktop: &mut impl Desktop, config: &Config, mapping: &Mapping) -> Result<bool, String> {
    let selection = match desktop.copy_selection() {
        Some(text) => Selection { text, keep: 0, ours: false },
        None if config.no_selection == NoSelection::LastWord => match select_last_word(desktop)? {
            Some(selection) => selection,
            None => return Ok(false),
        },
        None => return Ok(false),
    };

    let (prefix, body) = selection.text.split_at(selection.keep);
    let dir = choose_direction(mapping, body, desktop.direction_hint());
    let converted = mapping.convert(body, dir);
    let changed = converted != body;
    trace!(
        "selection: {} chars (keep {} bytes, ours {}), {:?}, changed {}",
        selection.text.chars().count(),
        selection.keep,
        selection.ours,
        dir,
        changed
    );
    if !changed && !selection.ours {
        return Ok(false); // leave the user's selection alone
    }

    desktop.paste(&format!("{prefix}{converted}"))?;
    if changed && config.switch_layout {
        desktop.switch_layout(dir);
    }
    Ok(true)
}

/// The last word of `line` together with any whitespace after it, e.g.
/// `"foo sghl "` -> `"sghl "`. Returns `None` if there is no word.
pub fn trailing_word(line: &str) -> Option<&str> {
    let trimmed = line.trim_end();
    if trimmed.is_empty() {
        return None;
    }
    let start = trimmed
        .char_indices()
        .rev()
        .find(|(_, c)| c.is_whitespace())
        .map_or(0, |(i, c)| i + c.len_utf8());
    Some(&line[start..])
}

/// Selects the word before the cursor (no-selection mode).
///
/// `Ctrl+Shift+Left` is not used because editors treat `,` `;` `[` `'` as word
/// boundaries, while on the Persian layout those keys are letters (`o,fd` is
/// "خوبی"). Instead:
///
/// 1. `Shift+Home` selects from the cursor to the start of the line; copying
///    it tells us exactly what is before the cursor.
/// 2. `Shift+Right` x (length of the text before the last word) shrinks the
///    selection to just the last word; a second copy verifies it.
/// 3. If that didn't work (e.g. in right-to-left text, where arrow keys move
///    visually), select to the line start again and paste the part before the
///    word back unchanged.
///
/// The selection anchor stays at the cursor throughout, so pasting puts the
/// caret back where it was.
fn select_last_word(desktop: &mut impl Desktop) -> Result<Option<Selection>, String> {
    desktop.select_to_line_start()?;
    let Some(line) = desktop.copy_selection() else {
        return Ok(None); // cursor at the start of the line, or not a text field
    };
    let Some(word) = trailing_word(&line).map(str::to_string) else {
        // Only whitespace before the cursor: paste it back to deselect.
        return Ok(Some(Selection { keep: line.len(), text: line, ours: true }));
    };
    let prefix_chars = line.chars().count() - word.chars().count();
    if prefix_chars == 0 {
        return Ok(Some(Selection { text: line, keep: 0, ours: true }));
    }

    desktop.shrink_selection(prefix_chars);
    if desktop.copy_selection().as_deref() == Some(word.as_str()) {
        return Ok(Some(Selection { text: word, keep: 0, ours: true }));
    }

    desktop.select_to_line_start()?;
    match desktop.copy_selection() {
        Some(text) if text.ends_with(&word) => {
            let keep = text.len() - word.len();
            Ok(Some(Selection { text, keep, ours: true }))
        }
        _ => Err("could not select the last word".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trailing_word_cases() {
        assert_eq!(trailing_word("sghl o,fd"), Some("o,fd"));
        assert_eq!(trailing_word("sghl "), Some("sghl "));
        assert_eq!(trailing_word("  ivg\t"), Some("ivg\t"));
        assert_eq!(trailing_word("word"), Some("word"));
        assert_eq!(trailing_word("سلام خوبی"), Some("خوبی"));
        assert_eq!(trailing_word("   "), None);
        assert_eq!(trailing_word(""), None);
    }

    /// A one-line text box, with the clipboard and layout a flip would touch.
    struct FakeBox {
        text: Vec<char>,
        anchor: usize,
        caret: usize,
        layout: Direction,
        /// Shift+Right moves the wrong way, as in right-to-left text.
        rtl: bool,
    }

    impl FakeBox {
        fn new(text: &str, anchor: usize, caret: usize) -> Self {
            FakeBox { text: text.chars().collect(), anchor, caret, layout: Direction::EnToFa, rtl: false }
        }
        fn range(&self) -> std::ops::Range<usize> {
            self.anchor.min(self.caret)..self.anchor.max(self.caret)
        }
        fn run(&mut self, config: &Config) -> (Result<bool, String>, String) {
            let result = flip(self, config, &Mapping::persian_standard());
            (result, self.text.iter().collect())
        }
    }

    impl Desktop for FakeBox {
        fn copy_selection(&mut self) -> Option<String> {
            let range = self.range();
            (!range.is_empty()).then(|| self.text[range].iter().collect())
        }
        fn select_to_line_start(&mut self) -> Result<(), String> {
            self.caret = 0;
            Ok(())
        }
        fn shrink_selection(&mut self, chars: usize) {
            self.caret = if self.rtl { 0 } else { (self.caret + chars).min(self.text.len()) };
        }
        fn paste(&mut self, text: &str) -> Result<(), String> {
            let range = self.range();
            let new: Vec<char> = text.chars().collect();
            self.caret = range.start + new.len();
            self.anchor = self.caret;
            self.text.splice(range, new);
            Ok(())
        }
        fn direction_hint(&self) -> Direction {
            self.layout
        }
        fn switch_layout(&mut self, dir: Direction) {
            self.layout = match dir {
                Direction::EnToFa => Direction::FaToEn,
                Direction::FaToEn => Direction::EnToFa,
            };
        }
    }

    #[test]
    fn flips_a_selection_and_the_layout() {
        let mut b = FakeBox::new("sghl o,fd", 0, 9);
        assert_eq!(b.run(&Config::default()), (Ok(true), "سلام خوبی".into()));
        assert_eq!(b.layout, Direction::FaToEn);
    }

    #[test]
    fn flips_only_the_last_word() {
        let mut b = FakeBox::new("hello sghl world", 10, 10);
        assert_eq!(b.run(&Config::default()), (Ok(true), "hello سلام world".into()));
        assert_eq!(b.caret, 10);
    }

    #[test]
    fn keeps_the_prefix_when_the_selection_cannot_shrink() {
        let mut b = FakeBox::new("سلام اثممخ", 10, 10);
        b.rtl = true;
        assert_eq!(b.run(&Config::default()), (Ok(true), "سلام hello".into()));
    }

    #[test]
    fn respects_the_options() {
        let nothing = Config { no_selection: NoSelection::Nothing, ..Config::default() };
        assert_eq!(FakeBox::new("sghl", 4, 4).run(&nothing), (Ok(false), "sghl".into()));

        let keep_layout = Config { switch_layout: false, ..Config::default() };
        let mut b = FakeBox::new("sghl", 0, 4);
        assert_eq!(b.run(&keep_layout), (Ok(true), "سلام".into()));
        assert_eq!(b.layout, Direction::EnToFa);
    }
}
