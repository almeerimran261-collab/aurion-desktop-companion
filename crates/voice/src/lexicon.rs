//! Fills gaps in the Kokoro lexicon. Without espeak, a word missing from the
//! lexicon is silently dropped from speech, so missing words are swapped for
//! a known stem ("opened" -> "open") or a known respelling ("PDF" -> "P D F").

use std::collections::HashSet;

/// Brand names and abbreviations the lexicon lacks, spelled with words it has.
pub(crate) const RESPELL: [(&str, &str); 10] = [
    ("microsoft", "micro soft"),
    ("github", "git hub"),
    ("groq", "grok"),
    ("onedrive", "one drive"),
    ("pdf", "P D F"),
    ("pc", "P C"),
    ("uk", "U K"),
    ("url", "U R L"),
    ("ctrl", "control"),
    ("exe", "E X E"),
];

/// A suffix is only removed when at least this many letters stay.
const MIN_STEM_CHARS: usize = 3;

/// Rewrites every word of `text` that is not in `known` (lowercase words):
/// first to a known stem ("opened" -> "open", "entries" -> "entry"), else to a
/// known respelling ("PDF" -> "P D F"); anything else is left as it is.
/// Punctuation, spacing and capitals are kept; a known word's curly
/// apostrophe becomes a straight one, as the lexicon spells it.
pub fn fill_lexicon_gaps(text: &str, known: &HashSet<String>) -> String {
    let mut out = String::with_capacity(text.len());
    for piece in pieces(text) {
        match piece {
            Piece::Other(other) => out.push_str(other),
            Piece::Word(word) => out.push_str(&fill_word(word, known)),
        }
    }
    out
}

/// Words of `text` that are not in `known`, lowercased (for checks and logs).
pub fn unknown_words(text: &str, known: &HashSet<String>) -> Vec<String> {
    pieces(text)
        .into_iter()
        .filter_map(|piece| match piece {
            Piece::Word(word) => Some(lookup_form(word)),
            Piece::Other(_) => None,
        })
        .filter(|word| !known.contains(word))
        .collect()
}

enum Piece<'a> {
    Word(&'a str),
    Other(&'a str),
}

fn is_apostrophe(c: char) -> bool {
    c == '\'' || c == '\u{2019}'
}

/// Splits text into words (letters with apostrophes inside) and everything
/// else, so that joining the pieces gives the text back.
fn pieces(text: &str) -> Vec<Piece<'_>> {
    let mut pieces = Vec::new();
    let mut other_start = 0;
    let mut chars = text.char_indices().peekable();
    while let Some((start, c)) = chars.next() {
        if !c.is_alphabetic() {
            continue;
        }
        let mut end = start + c.len_utf8();
        while let Some(&(i, next)) = chars.peek() {
            if next.is_alphabetic() || is_apostrophe(next) {
                end = i + next.len_utf8();
                chars.next();
            } else {
                break;
            }
        }
        // Apostrophes at the end are quotes, not part of the word.
        let word = text[start..end].trim_end_matches(is_apostrophe);
        if other_start < start {
            pieces.push(Piece::Other(&text[other_start..start]));
        }
        pieces.push(Piece::Word(word));
        other_start = start + word.len();
    }
    if other_start < text.len() {
        pieces.push(Piece::Other(&text[other_start..]));
    }
    pieces
}

/// The word as the lexicon spells it: lowercase, straight apostrophes.
fn lookup_form(word: &str) -> String {
    word.to_lowercase().replace('\u{2019}', "'")
}

fn fill_word(word: &str, known: &HashSet<String>) -> String {
    let lower = lookup_form(word);
    if known.contains(&lower) {
        // Same capitals, but the straight apostrophe the engine's lexicon uses.
        return word.replace('\u{2019}', "'");
    }
    if let Some(stem) = stems(&lower).into_iter().find(|stem| known.contains(stem)) {
        return match_case(word, &stem);
    }
    // "PDF's" is respelled like "PDF" (the 's is dropped, as for stems).
    let base = lower.strip_suffix("'s").unwrap_or(&lower);
    match RESPELL
        .iter()
        .find(|(written, _)| *written == lower || *written == base)
    {
        Some((_, spoken)) => (*spoken).to_string(),
        None => word.to_string(),
    }
}

/// Possible stems of a lowercase word, most likely first.
fn stems(word: &str) -> Vec<String> {
    let mut stems = Vec::new();
    if let Some(base) = word.strip_suffix("'s") {
        stems.push(base.to_string());
    } else if let Some(base) = word
        .strip_suffix("ies")
        .or_else(|| word.strip_suffix("ied"))
    {
        stems.push(format!("{base}y"));
    } else if let Some(base) = word.strip_suffix("ing").or_else(|| word.strip_suffix("ed")) {
        stems.push(base.to_string());
        stems.push(format!("{base}e"));
        stems.extend(undouble(base));
    } else if let Some(base) = word.strip_suffix("es") {
        stems.push(base.to_string());
        stems.push(format!("{base}e"));
    } else if let Some(base) = word.strip_suffix('s') {
        if !base.ends_with('s') {
            stems.push(base.to_string());
        }
    }
    stems.retain(|stem| stem.chars().count() >= MIN_STEM_CHARS);
    stems
}

/// "stopp" -> "stop": a doubled final consonant written before -ed or -ing.
fn undouble(base: &str) -> Option<String> {
    let mut chars = base.chars().rev();
    let last = chars.next()?;
    let before = chars.next()?;
    let vowel = matches!(last, 'a' | 'e' | 'i' | 'o' | 'u');
    (last == before && !vowel).then(|| base[..base.len() - last.len_utf8()].to_string())
}

/// Gives `replacement` the capitals of `original`: all capitals stay all
/// capitals, a capital first letter stays a capital first letter.
fn match_case(original: &str, replacement: &str) -> String {
    let letters: Vec<char> = original.chars().filter(|c| c.is_alphabetic()).collect();
    if letters.len() > 1 && letters.iter().all(|c| c.is_uppercase()) {
        return replacement.to_uppercase();
    }
    if original.chars().next().is_some_and(char::is_uppercase) {
        let mut chars = replacement.chars();
        return match chars.next() {
            Some(first) => first.to_uppercase().chain(chars).collect(),
            None => String::new(),
        };
    }
    replacement.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known(words: &[&str]) -> HashSet<String> {
        words.iter().map(|w| w.to_string()).collect()
    }

    fn base() -> HashSet<String> {
        known(&[
            "open",
            "launch",
            "app",
            "entry",
            "suggest",
            "detail",
            "question",
            "token",
            "default",
            "character",
            "download",
            "notepad",
            "stop",
            "make",
            "it's",
            "the",
            "file",
            "i",
            "your",
            "micro",
            "soft",
            "git",
            "hub",
            "grok",
            "one",
            "drive",
            "control",
            "p",
            "d",
            "f",
            "c",
            "u",
            "k",
            "r",
            "l",
            "e",
            "x",
            "milo",
        ])
    }

    #[test]
    fn past_tense_falls_back_to_the_stem() {
        assert_eq!(fill_lexicon_gaps("opened", &base()), "open");
        assert_eq!(fill_lexicon_gaps("launched", &base()), "launch");
        assert_eq!(fill_lexicon_gaps("suggested", &base()), "suggest");
    }

    #[test]
    fn plurals_fall_back_to_the_singular() {
        assert_eq!(fill_lexicon_gaps("apps", &base()), "app");
        assert_eq!(fill_lexicon_gaps("entries", &base()), "entry");
        assert_eq!(fill_lexicon_gaps("details", &base()), "detail");
        assert_eq!(fill_lexicon_gaps("questions", &base()), "question");
        assert_eq!(fill_lexicon_gaps("downloads", &base()), "download");
    }

    #[test]
    fn doubled_consonants_and_dropped_e_are_undone() {
        assert_eq!(fill_lexicon_gaps("stopped", &base()), "stop");
        assert_eq!(fill_lexicon_gaps("stopping", &base()), "stop");
        assert_eq!(fill_lexicon_gaps("making", &base()), "make");
    }

    #[test]
    fn possessive_falls_back_to_the_name() {
        assert_eq!(fill_lexicon_gaps("Milo's", &base()), "Milo");
    }

    #[test]
    fn brands_and_abbreviations_are_respelled() {
        let k = base();
        assert_eq!(fill_lexicon_gaps("Microsoft", &k), "micro soft");
        assert_eq!(fill_lexicon_gaps("GitHub", &k), "git hub");
        assert_eq!(fill_lexicon_gaps("Groq", &k), "grok");
        assert_eq!(fill_lexicon_gaps("OneDrive", &k), "one drive");
        assert_eq!(fill_lexicon_gaps("PDF", &k), "P D F");
        assert_eq!(fill_lexicon_gaps("PC", &k), "P C");
        assert_eq!(fill_lexicon_gaps("UK", &k), "U K");
        assert_eq!(fill_lexicon_gaps("URL", &k), "U R L");
        assert_eq!(fill_lexicon_gaps("Ctrl", &k), "control");
        assert_eq!(fill_lexicon_gaps("exe", &k), "E X E");
        assert_eq!(fill_lexicon_gaps("PDF's", &k), "P D F");
        assert_eq!(fill_lexicon_gaps("GitHub\u{2019}s", &k), "git hub");
    }

    #[test]
    fn every_respelling_is_made_of_known_words() {
        for (_, spoken) in RESPELL {
            for word in spoken.split(' ') {
                assert!(
                    base().contains(&word.to_lowercase()),
                    "{word} of {spoken} is not in the fake lexicon"
                );
            }
        }
    }

    #[test]
    fn unknown_nonsense_is_left_alone() {
        assert_eq!(
            fill_lexicon_gaps("Zqxv blorptastic", &base()),
            "Zqxv blorptastic"
        );
    }

    #[test]
    fn known_words_are_untouched() {
        assert_eq!(fill_lexicon_gaps("open the file", &base()), "open the file");
        assert_eq!(fill_lexicon_gaps("It's Notepad", &base()), "It's Notepad");
    }

    #[test]
    fn punctuation_spacing_and_case_are_kept() {
        assert_eq!(
            fill_lexicon_gaps("Opened Notepad.", &base()),
            "Open Notepad."
        );
        assert_eq!(
            fill_lexicon_gaps("I opened  your apps, (entries)!\nDone", &base()),
            "I open  your app, (entry)!\nDone"
        );
        assert_eq!(fill_lexicon_gaps("OPENED", &base()), "OPEN");
        assert_eq!(fill_lexicon_gaps("'opened'", &base()), "'open'");
    }

    #[test]
    fn curly_apostrophes_are_understood() {
        // The engine looks words up with the straight apostrophe the lexicon uses, so a
        // known word reaches it straightened (otherwise "don't" could be dropped).
        assert_eq!(fill_lexicon_gaps("It\u{2019}s", &base()), "It's");
        assert_eq!(fill_lexicon_gaps("Milo\u{2019}s", &base()), "Milo");
        let mut k = base();
        k.insert("don't".into());
        k.insert("won't".into());
        assert_eq!(
            fill_lexicon_gaps("I don\u{2019}t and won\u{2019}t open it.", &k),
            "I don't and won't open it."
        );
    }

    #[test]
    fn numbers_and_empty_text_pass_through() {
        assert_eq!(fill_lexicon_gaps("", &base()), "");
        assert_eq!(fill_lexicon_gaps("42 apps", &base()), "42 app");
    }

    #[test]
    fn unknown_words_lists_what_is_still_missing() {
        assert_eq!(
            unknown_words("I opened Zqxv, the FILE.", &base()),
            vec!["opened".to_string(), "zqxv".to_string()]
        );
    }
}
