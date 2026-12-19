//! Pure text conversion between "typed with the English layout" and
//! "typed with the Persian layout", plus direction detection.
//!
//! Nothing in this module touches Win32, so it can be unit-tested anywhere.
//!
//! A [`Mapping`] is a pair of per-key character tables built from
//! `(english_char, persian_char)` pairs: pressing a key with the English layout
//! produces `english_char`, pressing the same key with the Persian layout
//! produces `persian_char`. The pairs come either from the layouts installed on
//! the machine (see `layouts.rs`) or from the static tables in this file.

use std::collections::HashMap;

/// Which way a piece of text should be converted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    /// The text was typed with the English layout but meant to be Persian.
    EnToFa,
    /// The text was typed with the Persian layout but meant to be English.
    FaToEn,
}

/// Bidirectional per-key character mapping.
#[derive(Clone, Debug, Default)]
pub struct Mapping {
    en_to_fa: HashMap<char, char>,
    fa_to_en: HashMap<char, char>,
}

impl Mapping {
    /// Builds a mapping from `(english, persian)` pairs.
    ///
    /// Identity pairs (`'.'` -> `'.'`) are ignored, because unmapped characters
    /// pass through unchanged anyway. When two keys produce the same character,
    /// the first pair wins, which keeps both tables consistent.
    pub fn from_pairs<I>(pairs: I) -> Self
    where
        I: IntoIterator<Item = (char, char)>,
    {
        let mut m = Mapping::default();
        for (en, fa) in pairs {
            m.insert(en, fa);
        }
        m
    }

    /// Inserts one key pair unless either side is already taken.
    pub fn insert(&mut self, en: char, fa: char) {
        if en == fa || self.en_to_fa.contains_key(&en) || self.fa_to_en.contains_key(&fa) {
            return;
        }
        self.en_to_fa.insert(en, fa);
        self.fa_to_en.insert(fa, en);
    }

    /// Adds a one-way Persian -> English entry (used for characters such as
    /// Persian digits, or letters that only exist on the *other* Persian layout).
    /// Existing entries are never overwritten.
    pub fn insert_fa_alias(&mut self, fa: char, en: char) {
        self.fa_to_en.entry(fa).or_insert(en);
    }

    /// Fills gaps in the Persian -> English table from another mapping, so text
    /// typed on a different Persian layout variant still converts.
    pub fn add_fa_fallback(&mut self, other: &Mapping) {
        for (&fa, &en) in &other.fa_to_en {
            self.insert_fa_alias(fa, en);
        }
    }

    /// Completes a mapping built from the installed layouts, so that text typed
    /// on either Persian layout can be converted back.
    pub fn with_fallbacks(mut self) -> Self {
        self.add_fa_fallback(&Mapping::persian_standard());
        self.add_fa_fallback(&Mapping::persian_legacy());
        self.with_common_aliases()
    }

    /// Adds the aliases every mapping should have: Persian and Arabic-Indic
    /// digits convert to ASCII digits when going Persian -> English.
    pub fn with_common_aliases(mut self) -> Self {
        for (i, en) in ('0'..='9').enumerate() {
            let i = i as u32;
            if let Some(fa) = char::from_u32(0x06F0 + i) {
                self.insert_fa_alias(fa, en); // ۰..۹
            }
            if let Some(ar) = char::from_u32(0x0660 + i) {
                self.insert_fa_alias(ar, en); // ٠..٩
            }
        }
        self
    }

    /// Number of bidirectional key pairs.
    pub fn len(&self) -> usize {
        self.en_to_fa.len()
    }

    /// The static US-English <-> Persian (Standard, ISIRI 9147) table.
    pub fn persian_standard() -> Self {
        Mapping::from_pairs(PERSIAN_STANDARD.iter().copied())
            .with_fallback_from(PERSIAN_LEGACY)
            .with_common_aliases()
    }

    /// The static US-English <-> Persian (legacy) table.
    pub fn persian_legacy() -> Self {
        Mapping::from_pairs(PERSIAN_LEGACY.iter().copied())
            .with_fallback_from(PERSIAN_STANDARD)
            .with_common_aliases()
    }

    fn with_fallback_from(mut self, pairs: &[(char, char)]) -> Self {
        self.add_fa_fallback(&Mapping::from_pairs(pairs.iter().copied()));
        self
    }

    /// Maps a single character; unmapped characters are returned unchanged.
    pub fn map_char(&self, c: char, dir: Direction) -> char {
        let table = match dir {
            Direction::EnToFa => &self.en_to_fa,
            Direction::FaToEn => &self.fa_to_en,
        };
        table.get(&c).copied().unwrap_or(c)
    }

    /// Converts `text` in the given direction. Spaces, line breaks and any
    /// character the source table doesn't know pass through unchanged.
    pub fn convert(&self, text: &str, dir: Direction) -> String {
        text.chars().map(|c| self.map_char(c, dir)).collect()
    }

    /// True if `c` is a key in the source table of `dir`.
    pub fn is_mapped(&self, c: char, dir: Direction) -> bool {
        match dir {
            Direction::EnToFa => self.en_to_fa.contains_key(&c),
            Direction::FaToEn => self.fa_to_en.contains_key(&c),
        }
    }

    /// Iterates over the bidirectional `(english, persian)` pairs.
    #[cfg(test)]
    pub fn pairs(&self) -> impl Iterator<Item = (char, char)> + '_ {
        self.en_to_fa.iter().map(|(&en, &fa)| (en, fa))
    }
}

/// True for letters of the Arabic script (Persian letters and diacritics).
pub fn is_persian_letter(c: char) -> bool {
    let cp = c as u32;
    let in_arabic_block = matches!(
        cp,
        0x0600..=0x06FF   // Arabic
        | 0x0750..=0x077F // Arabic Supplement
        | 0x08A0..=0x08FF // Arabic Extended-A
        | 0xFB50..=0xFDFF // Arabic Presentation Forms-A
        | 0xFE70..=0xFEFF // Arabic Presentation Forms-B
    );
    in_arabic_block && c.is_alphabetic()
}

/// True for Latin letters.
pub fn is_latin_letter(c: char) -> bool {
    c.is_ascii_alphabetic()
        || (c.is_alphabetic() && matches!(c as u32, 0x00C0..=0x024F | 0x1E00..=0x1EFF))
}

/// Majority heuristic: decides which way to convert `text`.
///
/// * More Latin letters than Persian letters -> [`Direction::EnToFa`].
/// * More Persian letters -> [`Direction::FaToEn`].
/// * A tie (including text with no letters at all) -> `None`; the caller decides,
///   e.g. from the keyboard layout that is currently active.
pub fn detect_direction(text: &str) -> Option<Direction> {
    let (mut latin, mut persian) = (0usize, 0usize);
    for c in text.chars() {
        if is_latin_letter(c) {
            latin += 1;
        } else if is_persian_letter(c) {
            persian += 1;
        }
    }
    match latin.cmp(&persian) {
        std::cmp::Ordering::Greater => Some(Direction::EnToFa),
        std::cmp::Ordering::Less => Some(Direction::FaToEn),
        std::cmp::Ordering::Equal => None,
    }
}

/// Picks a direction for `text`: the letter-majority heuristic first, then
/// whichever table can convert more of its characters, then `fallback`.
pub fn choose_direction(mapping: &Mapping, text: &str, fallback: Direction) -> Direction {
    if let Some(dir) = detect_direction(text) {
        return dir;
    }
    let count = |dir| text.chars().filter(|&c| mapping.is_mapped(c, dir)).count();
    let (en, fa) = (count(Direction::EnToFa), count(Direction::FaToEn));
    if en > fa {
        Direction::EnToFa
    } else if fa > en {
        Direction::FaToEn
    } else {
        fallback
    }
}

// ---------------------------------------------------------------------------
// Static tables (US-English key -> Persian key).
//
// Extracted from the layout DLLs that ship with Windows (kbdfar.dll for
// "Persian (Standard)", KBDFA.DLL for "Persian"). Digit keys are left out on
// purpose: numbers typed on the wrong layout are kept as they are.
// Identity pairs and keys whose shifted character duplicates another key are
// omitted too, so each table is a bijection.
// ---------------------------------------------------------------------------

const ZWNJ: char = '\u{200C}';
const ZWJ: char = '\u{200D}';

/// US-English <-> Persian (Standard), KLID 00050429.
pub const PERSIAN_STANDARD: &[(char, char)] = &[
    // Unshifted
    ('`', ZWJ),
    ('q', 'ض'), ('w', 'ص'), ('e', 'ث'), ('r', 'ق'), ('t', 'ف'), ('y', 'غ'),
    ('u', 'ع'), ('i', 'ه'), ('o', 'خ'), ('p', 'ح'), ('[', 'ج'), (']', 'چ'),
    ('a', 'ش'), ('s', 'س'), ('d', 'ی'), ('f', 'ب'), ('g', 'ل'), ('h', 'ا'),
    ('j', 'ت'), ('k', 'ن'), ('l', 'م'), (';', 'ک'), ('\'', 'گ'),
    ('z', 'ظ'), ('x', 'ط'), ('c', 'ز'), ('v', 'ر'), ('b', 'ذ'), ('n', 'د'),
    ('m', 'پ'), (',', 'و'),
    // Shifted
    ('@', '٬'), ('#', '٫'), ('%', '٪'), ('^', '×'), ('&', '،'),
    ('(', ')'), (')', '('), ('_', 'ـ'),
    ('Q', '\u{0652}'), ('W', '\u{064C}'), ('E', '\u{064D}'), ('R', '\u{064B}'),
    ('T', '\u{064F}'), ('Y', '\u{0650}'), ('U', '\u{064E}'), ('I', '\u{0651}'),
    ('O', ']'), ('P', '['), ('{', '}'), ('}', '{'),
    ('A', 'ؤ'), ('S', 'ئ'), ('D', 'ي'), ('F', 'إ'), ('G', 'أ'), ('H', 'آ'),
    ('J', 'ة'), ('K', '»'), ('L', '«'), ('"', '؛'),
    ('Z', 'ك'), ('C', 'ژ'), ('V', '\u{0670}'), ('B', ZWNJ), ('N', '\u{0654}'),
    ('M', 'ء'), ('<', '>'), ('>', '<'), ('?', '؟'),
];

/// US-English <-> Persian (legacy), KLID 00000429.
pub const PERSIAN_LEGACY: &[(char, char)] = &[
    // Unshifted
    ('`', '÷'),
    ('q', 'ض'), ('w', 'ص'), ('e', 'ث'), ('r', 'ق'), ('t', 'ف'), ('y', 'غ'),
    ('u', 'ع'), ('i', 'ه'), ('o', 'خ'), ('p', 'ح'), ('[', 'ج'), (']', 'چ'),
    ('\\', 'پ'),
    ('a', 'ش'), ('s', 'س'), ('d', 'ی'), ('f', 'ب'), ('g', 'ل'), ('h', 'ا'),
    ('j', 'ت'), ('k', 'ن'), ('l', 'م'), (';', 'ک'), ('\'', 'گ'),
    ('z', 'ظ'), ('x', 'ط'), ('c', 'ز'), ('v', 'ر'), ('b', 'ذ'), ('n', 'د'),
    ('m', 'ئ'), (',', 'و'),
    // Shifted
    ('~', '×'), ('(', ')'), (')', '('),
    ('Q', '\u{064B}'), ('W', '\u{064C}'), ('E', '\u{064D}'), ('T', '،'),
    ('Y', '؛'), ('U', ','), ('I', ']'), ('O', '['), ('P', '\\'),
    ('{', '}'), ('}', '{'),
    ('A', '\u{064E}'), ('S', '\u{064F}'), ('D', '\u{0650}'), ('F', '\u{0651}'),
    ('G', 'ۀ'), ('H', 'آ'), ('J', 'ـ'), ('K', '«'), ('L', '»'),
    ('Z', 'ة'), ('X', 'ي'), ('C', 'ژ'), ('V', 'ؤ'), ('B', 'إ'), ('N', 'أ'),
    ('M', 'ء'), ('?', '؟'),
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use Direction::*;

    fn std_map() -> Mapping {
        Mapping::persian_standard()
    }

    #[test]
    fn single_word_en_to_fa() {
        assert_eq!(std_map().convert("sghl", EnToFa), "سلام");
    }

    #[test]
    fn single_word_fa_to_en() {
        assert_eq!(std_map().convert("سلام", FaToEn), "sghl");
    }

    #[test]
    fn sentence_both_directions() {
        let m = std_map();
        assert_eq!(m.convert("sghl o,fd", EnToFa), "سلام خوبی");
        assert_eq!(m.convert("سلام خوبی", FaToEn), "sghl o,fd");
        assert_eq!(m.convert("اثممخ صخقمی", FaToEn), "hello world");
        assert_eq!(m.convert("hello world", EnToFa), "اثممخ صخقمی");
    }

    #[test]
    fn line_breaks_and_spaces_are_kept() {
        let m = std_map();
        assert_eq!(m.convert("sghl\r\no,fd\n\t ", EnToFa), "سلام\r\nخوبی\n\t ");
    }

    #[test]
    fn mixed_text_with_numbers_and_punctuation() {
        let m = std_map();
        // Digits and characters that are the same on both layouts pass through.
        assert_eq!(m.convert("lk 25 shgl. ", EnToFa), "من 25 سالم. ");
        // `?` is a key on its own: it becomes the Persian question mark.
        assert_eq!(m.convert("o,fd?", EnToFa), "خوبی؟");
        // Persian digits become ASCII digits.
        assert_eq!(m.convert("من ۲۵ سالم.", FaToEn), "lk 25 shgl.");
        // Emoji and other scripts are untouched.
        assert_eq!(m.convert("sghl 😀 Ω", EnToFa), "سلام 😀 Ω");
    }

    #[test]
    fn empty_and_whitespace() {
        let m = std_map();
        assert_eq!(m.convert("", EnToFa), "");
        assert_eq!(m.convert("", FaToEn), "");
        assert_eq!(m.convert(" \t\r\n ", EnToFa), " \t\r\n ");
        assert_eq!(detect_direction(""), None);
        assert_eq!(detect_direction("   \n"), None);
    }

    fn assert_round_trip(m: &Mapping) {
        let en: String = m.pairs().map(|(e, _)| e).collect();
        let fa: String = m.pairs().map(|(_, f)| f).collect();
        assert_eq!(m.convert(&m.convert(&en, EnToFa), FaToEn), en);
        assert_eq!(m.convert(&m.convert(&fa, FaToEn), EnToFa), fa);
        let sentence = "sghl o,fd; [] vhi ";
        assert_eq!(m.convert(&m.convert(sentence, EnToFa), FaToEn), sentence);
    }

    #[test]
    fn round_trip_standard() {
        assert_round_trip(&Mapping::persian_standard());
    }

    #[test]
    fn round_trip_legacy() {
        assert_round_trip(&Mapping::persian_legacy());
    }

    fn assert_bijective(table: &[(char, char)]) {
        let en: HashSet<_> = table.iter().map(|p| p.0).collect();
        let fa: HashSet<_> = table.iter().map(|p| p.1).collect();
        assert_eq!(en.len(), table.len(), "duplicate English key");
        assert_eq!(fa.len(), table.len(), "duplicate Persian key");
        assert!(table.iter().all(|(e, f)| e != f), "identity pair");
    }

    #[test]
    fn static_tables_are_bijective() {
        assert_bijective(PERSIAN_STANDARD);
        assert_bijective(PERSIAN_LEGACY);
        assert_eq!(Mapping::persian_standard().len(), PERSIAN_STANDARD.len());
        assert_eq!(Mapping::persian_legacy().len(), PERSIAN_LEGACY.len());
    }

    #[test]
    fn legacy_layout_differences() {
        let m = Mapping::persian_legacy();
        assert_eq!(m.convert("\\", EnToFa), "پ");
        assert_eq!(m.convert("m", EnToFa), "ئ");
        // Text typed with the Standard layout still converts back.
        assert_eq!(m.convert("پ", FaToEn), "\\");
        assert_eq!(Mapping::persian_standard().convert("ۀ", FaToEn), "G");
    }

    #[test]
    fn direction_detection() {
        assert_eq!(detect_direction("sghl o,fd"), Some(EnToFa));
        assert_eq!(detect_direction("سلام خوبی"), Some(FaToEn));
        assert_eq!(detect_direction("اثمم 1234"), Some(FaToEn));
        assert_eq!(detect_direction("ab سلام"), Some(FaToEn));
        assert_eq!(detect_direction("abcd سل"), Some(EnToFa));
        assert_eq!(detect_direction("123 !?"), None);
    }

    #[test]
    fn choose_direction_tie_breaks() {
        let m = std_map();
        // No letters: `[`, `]`, `;` are mapped English keys.
        assert_eq!(choose_direction(&m, "[];", FaToEn), EnToFa);
        // No letters and nothing mapped: fall back.
        assert_eq!(choose_direction(&m, "123", FaToEn), FaToEn);
        assert_eq!(choose_direction(&m, "123", EnToFa), EnToFa);
        // Letters decide when present.
        assert_eq!(choose_direction(&m, "سلام", EnToFa), FaToEn);
    }

    #[test]
    fn dynamic_style_build_skips_conflicts() {
        let m = Mapping::from_pairs([('a', 'ش'), ('b', 'ش'), ('a', 'ذ'), ('.', '.')]);
        assert_eq!(m.len(), 1);
        assert_eq!(m.convert("ab.", EnToFa), "شb.");
        assert_eq!(m.convert("ش", FaToEn), "a");
    }
}
