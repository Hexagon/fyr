//! Spelling suggestions for global search ("did you mean").
//!
//! A query word that the library (almost) never uses is compared with every
//! word one typing mistake away: two swapped letters, one letter too many,
//! one missing or one wrong. The form the library uses most wins. Candidates
//! are looked up in the existing indexes one by one, so the cost depends on
//! the length of the word and not on the size of the library, and no word
//! list has to be shipped or stored.

use std::collections::{HashMap, HashSet};

use crate::fulltext::{light_stem, Interrupt};
use crate::search::{contains_at_word_start, fold};

/// Occurrences are counted up to this many per source.
pub const COUNT_CAP: u32 = 1000;
/// Shorter words have too many neighbours for a useful guess.
const MIN_WORD_CHARS: usize = 4;
/// Wrong letters are only corrected in words of at least this length.
const MIN_REPLACE_CHARS: usize = 5;
const MAX_WORD_CHARS: usize = 24;
const MAX_WORDS: usize = 8;
/// Words corrected per query.
const MAX_CORRECTIONS: usize = 3;
/// A word found at most this often may still be a misspelling (articles and
/// redirects contain typos too) ...
const RARE_COUNT: u32 = 3;
/// ... when the alternative is at least this many times more common.
const COMMON_FACTOR: u32 = 50;

/// Something that knows which words the library contains. Words are folded
/// (see [`fold`]). Both methods return `None` when they were interrupted.
pub trait Vocabulary {
    /// Add how many entries use each of `words` to `counts` (same order).
    fn add_counts(&self, words: &[String], counts: &mut [u32], interrupt: &Interrupt) -> Option<()>;
    /// Whether any word starts with `prefix`.
    fn has_prefix(&self, prefix: &str, interrupt: &Interrupt) -> Option<bool>;
}

/// A list of folded titles as a vocabulary.
pub struct TitleWords(pub Vec<String>);

impl Vocabulary for TitleWords {
    fn add_counts(&self, words: &[String], counts: &mut [u32], interrupt: &Interrupt) -> Option<()> {
        add_title_counts(self.0.iter().map(String::as_str), words, counts, interrupt)
    }

    fn has_prefix(&self, prefix: &str, interrupt: &Interrupt) -> Option<bool> {
        title_has_prefix(self.0.iter().map(String::as_str), prefix, interrupt)
    }
}

/// [`Vocabulary::add_counts`] over folded titles.
pub fn add_title_counts<'a>(
    titles: impl Iterator<Item = &'a str>,
    words: &[String],
    counts: &mut [u32],
    interrupt: &Interrupt,
) -> Option<()> {
    let positions: HashMap<&str, usize> = words.iter().enumerate().map(|(i, w)| (w.as_str(), i)).collect();
    for (n, title) in titles.enumerate() {
        if n % 1024 == 0 && interrupt.fired() {
            return None;
        }
        for word in title.split(|c: char| !c.is_alphanumeric()) {
            if let Some(&i) = positions.get(word) {
                counts[i] = counts[i].saturating_add(1);
            }
        }
    }
    Some(())
}

/// [`Vocabulary::has_prefix`] over folded titles.
pub fn title_has_prefix<'a>(
    titles: impl Iterator<Item = &'a str>,
    prefix: &str,
    interrupt: &Interrupt,
) -> Option<bool> {
    for (n, title) in titles.enumerate() {
        if n % 1024 == 0 && interrupt.fired() {
            return None;
        }
        if contains_at_word_start(title, prefix) {
            return Some(true);
        }
    }
    Some(false)
}

/// `display` with its misspelled words corrected, or `None` when every word
/// is known, no better word exists or time ran out first.
pub fn suggest(display: &str, vocabularies: &[Box<dyn Vocabulary + '_>], interrupt: &Interrupt) -> Option<String> {
    if vocabularies.is_empty() {
        return None;
    }
    let all: Vec<&str> = display.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let last = *all.last()?;
    let mut words: Vec<&str> = Vec::new();
    for word in all {
        let chars = word.chars().count();
        if (MIN_WORD_CHARS..=MAX_WORD_CHARS).contains(&chars)
            && word.chars().all(char::is_alphabetic)
            && !crate::ai::retrieval::is_stop_word(&word.to_lowercase())
            && !words.contains(&word)
            && words.len() < MAX_WORDS
        {
            words.push(word);
        }
    }
    if words.is_empty() {
        return None;
    }

    let folded: Vec<String> = words.iter().map(|w| fold(w)).collect();
    let mut counts = vec![0u32; folded.len()];
    for vocabulary in vocabularies {
        vocabulary.add_counts(&folded, &mut counts, interrupt)?;
    }

    let mut corrections: Vec<(&str, String)> = Vec::new();
    for ((word, folded), count) in words.iter().zip(&folded).zip(&counts) {
        if *count > RARE_COUNT || corrections.len() >= MAX_CORRECTIONS {
            continue;
        }
        if *count == 0 {
            // Still being typed ("glaci"), or a known word with an ending
            // the library does not happen to use.
            let (stem, stripped) = light_stem(folded);
            let prefix = if *word == last { Some(folded.as_str()) } else { stripped.then_some(stem) };
            if let Some(prefix) = prefix {
                let mut known = false;
                for vocabulary in vocabularies {
                    known |= vocabulary.has_prefix(prefix, interrupt)?;
                }
                if known {
                    continue;
                }
            }
        }
        if let Some(better) = correct(word, folded, *count, vocabularies, interrupt) {
            corrections.push((word, better));
        }
    }
    if corrections.is_empty() {
        return None;
    }
    Some(replace_words(display, &corrections))
}

/// The most used word one mistake away from `word`.
fn correct(
    word: &str,
    folded: &str,
    count: u32,
    vocabularies: &[Box<dyn Vocabulary + '_>],
    interrupt: &Interrupt,
) -> Option<String> {
    let candidates = edits(&word.to_lowercase(), folded);
    let keys: Vec<String> = candidates.iter().map(|c| c.folded.clone()).collect();
    let mut counts = vec![0u32; keys.len()];
    for vocabulary in vocabularies {
        // Candidates are ordered by likelihood: when time runs out, the ones
        // counted so far still give a usable answer.
        if vocabulary.add_counts(&keys, &mut counts, interrupt).is_none() {
            break;
        }
    }
    let needed = (count * COMMON_FACTOR).max(1);
    let mut best: Option<(u32, &Edit)> = None;
    for (candidate, found) in candidates.iter().zip(counts) {
        let score = found.min(COUNT_CAP) * candidate.weight;
        if found >= needed && best.map_or(true, |(top, _)| score > top) {
            best = Some((score, candidate));
        }
    }
    let better = &best?.1.display;
    let capitalised = word.chars().next().is_some_and(char::is_uppercase);
    let mut chars = better.chars();
    Some(match chars.next() {
        Some(first) if capitalised => first.to_uppercase().chain(chars).collect(),
        _ => better.clone(),
    })
}

struct Edit {
    /// The corrected word, keeping accents the user typed.
    display: String,
    folded: String,
    /// How likely this kind of mistake is.
    weight: u32,
}

/// Every word one mistake away from `word` (lowercase), most likely kinds of
/// mistakes first. The first letter is almost always right, so it is only
/// ever swapped with the second.
fn edits(word: &str, folded: &str) -> Vec<Edit> {
    let chars: Vec<char> = word.chars().collect();
    let mut seen: HashSet<String> = HashSet::from([folded.to_string()]);
    let mut out: Vec<Edit> = Vec::new();
    let mut add = |chars: Vec<char>, weight: u32| {
        let display: String = chars.into_iter().collect();
        let folded = fold(&display);
        if seen.insert(folded.clone()) {
            out.push(Edit { display, folded, weight });
        }
    };
    for i in 0..chars.len().saturating_sub(1) {
        let mut edited = chars.clone();
        edited.swap(i, i + 1);
        add(edited, 4);
    }
    for i in 1..chars.len() {
        let mut edited = chars.clone();
        edited.remove(i);
        add(edited, 2);
    }
    for i in 1..=chars.len() {
        for letter in 'a'..='z' {
            let mut edited = chars.clone();
            edited.insert(i, letter);
            add(edited, 2);
        }
    }
    if chars.len() >= MIN_REPLACE_CHARS {
        for i in 1..chars.len() {
            for letter in 'a'..='z' {
                let mut edited = chars.clone();
                edited[i] = letter;
                add(edited, 1);
            }
        }
    }
    out
}

/// Replace whole words in `text`, leaving everything else as typed.
fn replace_words(text: &str, corrections: &[(&str, String)]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut word = String::new();
    let flush = |word: &mut String, out: &mut String| {
        match corrections.iter().find(|(from, _)| from == word) {
            Some((_, to)) => out.push_str(to),
            None => out.push_str(word),
        }
        word.clear();
    };
    for ch in text.chars() {
        if ch.is_alphanumeric() {
            word.push(ch);
        } else {
            flush(&mut word, &mut out);
            out.push(ch);
        }
    }
    flush(&mut word, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn library(titles: &[(&str, usize)]) -> Vec<Box<dyn Vocabulary>> {
        let titles: Vec<String> = titles
            .iter()
            .flat_map(|(title, times)| std::iter::repeat_n(fold(title), *times))
            .collect();
        vec![Box::new(TitleWords(titles))]
    }

    fn soon() -> Interrupt {
        Interrupt::at(Instant::now() + Duration::from_secs(10))
    }

    fn check(query: &str, titles: &[(&str, usize)]) -> Option<String> {
        suggest(query, &library(titles), &soon())
    }

    #[test]
    fn corrects_each_kind_of_single_mistake() {
        let titles = [("Climate change", 5), ("Glacier", 2)];
        for typo in ["glaicer", "glaccier", "glacer", "glacuer"] {
            assert_eq!(check(typo, &titles).as_deref(), Some("glacier"), "{typo}");
        }
        assert_eq!(check("climte chnage?", &titles).as_deref(), Some("climate change?"));
    }

    #[test]
    fn known_short_and_unfinished_words_are_left_alone() {
        let titles = [("Climate change", 5), ("Melting glacier", 2)];
        assert_eq!(check("climate change", &titles), None);
        assert_eq!(check("glaci", &titles), None, "still typing");
        assert_eq!(check("glaciers climate", &titles), None, "known word, other ending");
        assert_eq!(check("ice", &titles), None);
        assert_eq!(check("photosynthesis", &titles), None, "nothing close");
        assert_eq!(check("Q42x covid19", &titles), None);
    }

    #[test]
    fn a_typo_inside_the_library_does_not_hide_the_common_word() {
        let titles = [("Climate chnage", 1), ("Climate change", 60)];
        assert_eq!(check("climate chnage", &titles).as_deref(), Some("climate change"));
        // Two real words of similar use are both fine.
        let titles = [("Casual", 20), ("Causal", 2)];
        assert_eq!(check("causal", &titles), None);
    }

    #[test]
    fn accents_and_capitals_survive_the_correction() {
        assert_eq!(check("växthusefekt", &[("Växthuseffekt", 1)]).as_deref(), Some("växthuseffekt"));
        assert_eq!(check("Stokholm", &[("Stockholm", 1)]).as_deref(), Some("Stockholm"));
    }

    #[test]
    fn running_out_of_time_gives_no_suggestion() {
        let expired = Interrupt::at(Instant::now());
        assert_eq!(suggest("glacer", &library(&[("Glacier", 2)]), &expired), None);
        assert_eq!(suggest("glacer", &[], &soon()), None);
    }
}
