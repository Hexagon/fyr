//! Text search inside Markdown and EPUB books, shared by the search box in
//! the reader (`library::search_book`) and the global search.
//!
//! The query as typed comes first. When a book has few places with exactly
//! that, passages with the same words in other forms follow, and then passages
//! with only some of the words: the same steps, and the same word rules, as
//! for ZIM article text (see [`crate::fulltext::relaxed_terms`]). Books are
//! read on every search; there is no index.

use crate::fulltext::RelaxedTerm;
use crate::library::{collect_epub_spine_items, extract_xml_attr, extract_xml_text_content, read_zip_entry};
use crate::search::{contains_at_word_start, contains_words, fold, SearchQuery, RELAX_BELOW_HITS};
use std::cmp::Reverse;
use std::path::Path;
use types::SearchResult;

/// Characters of context either side of a match in a snippet.
const SNIPPET_CONTEXT: usize = 70;
/// Matched words at most this far apart (characters) count as one place when
/// choosing what a snippet shows.
const SNIPPET_SPAN: usize = 100;
/// Characters of a Markdown passage used as the result title.
const MARKDOWN_TITLE_CHARS: usize = 80;

/// How well a passage, together with the rest of its section or chapter,
/// matches; worst first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Tier {
    /// At least half of the meaningful words, in any form.
    SomeWords,
    /// Every meaningful word, in any form.
    AllWords,
    /// The query as typed.
    Phrase,
}

#[derive(Debug, Clone)]
pub struct BookMatch {
    pub result: SearchResult,
    pub tier: Tier,
    /// How many of the query's words the passage itself has (the others are
    /// elsewhere in its section or chapter, or missing).
    pub words: usize,
    /// Whether the passage is a Markdown heading, which says more about what
    /// the section answers than a sentence does.
    heading: bool,
}

#[derive(Debug, Default)]
pub struct BookMatches {
    /// Best first.
    pub matches: Vec<BookMatch>,
    /// `true` when `expired` stopped the search before the end of the book.
    pub partial: bool,
}

/// Search a Markdown file. Results point at a line (`#<line>`).
pub fn search_markdown(path: &Path, query: &SearchQuery, limit: usize) -> Result<BookMatches, String> {
    let content = std::fs::read_to_string(path).map_err(|e| format!("cannot read markdown: {}", e))?;
    let matcher = Matcher::new(query);
    let mut out = BookMatches::default();
    for section in markdown_sections(&content) {
        if phrase_count(&out.matches) >= limit {
            break;
        }
        let texts: Vec<&str> = section.iter().map(|passage| passage.text.as_str()).collect();
        for found in matcher.search_section(&texts, wants_relaxed(&out.matches)) {
            let passage = &section[found.passage];
            out.matches.push(BookMatch {
                result: SearchResult {
                    path: format!("#{}", passage.line),
                    title: passage.text.chars().take(MARKDOWN_TITLE_CHARS).collect(),
                    snippet: Some(matcher.snippet(&passage.text, found.tier)),
                },
                tier: found.tier,
                words: found.words,
                heading: passage.heading,
            });
        }
    }
    out.matches = best_matches(out.matches, limit);
    Ok(out)
}

/// Search an EPUB. Each chapter (spine document) gives at most one result.
/// `expired` is checked between chapters.
pub fn search_epub(
    path: &Path,
    query: &SearchQuery,
    limit: usize,
    expired: &dyn Fn() -> bool,
) -> Result<BookMatches, String> {
    let file = std::fs::File::open(path).map_err(|e| format!("cannot open EPUB: {}", e))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| format!("invalid EPUB zip: {}", e))?;

    let container_xml = read_zip_entry(&mut archive, "META-INF/container.xml")?;
    let opf_path = extract_xml_attr(&container_xml, "full-path").ok_or_else(|| "cannot find OPF path".to_string())?;
    let opf_dir = Path::new(&opf_path).parent().unwrap_or(Path::new(""));
    let opf_content = read_zip_entry(&mut archive, &opf_path)?;

    let matcher = Matcher::new(query);
    let mut out = BookMatches::default();
    for item_path in collect_epub_spine_items(&opf_content) {
        if phrase_count(&out.matches) >= limit {
            break;
        }
        if expired() {
            out.partial = true;
            break;
        }
        let full_path = opf_dir.join(&item_path).to_string_lossy().replace('\\', "/");
        let Ok(html) = read_zip_entry(&mut archive, &full_path) else {
            continue;
        };
        let blocks = crate::ai::retrieval::html_to_text_blocks(&html, 1);
        let texts: Vec<&str> = blocks.iter().map(String::as_str).collect();
        let found = matcher.search_section(&texts, wants_relaxed(&out.matches));
        let Some(best) = found.into_iter().max_by_key(|f| (f.tier, f.words, Reverse(f.passage))) else {
            continue;
        };
        out.matches.push(BookMatch {
            result: SearchResult {
                title: extract_xml_text_content(&html, "title").unwrap_or_else(|| item_path.clone()),
                path: item_path,
                snippet: Some(matcher.snippet(texts[best.passage], best.tier)),
            },
            tier: best.tier,
            words: best.words,
            heading: false,
        });
    }
    out.matches = best_matches(out.matches, limit);
    Ok(out)
}

fn phrase_count(matches: &[BookMatch]) -> usize {
    matches.iter().filter(|m| m.tier == Tier::Phrase).count()
}

fn wants_relaxed(matches: &[BookMatch]) -> bool {
    phrase_count(matches) < RELAX_BELOW_HITS
}

/// Best matches first, in reading order when equally good. A heading counts
/// as one more word, except for the query as typed. A looser tier is
/// only kept when the better ones gave fewer than [`RELAX_BELOW_HITS`].
fn best_matches(mut matches: Vec<BookMatch>, limit: usize) -> Vec<BookMatch> {
    matches.sort_by_key(|m| Reverse((m.tier, m.words + usize::from(m.heading && m.tier < Tier::Phrase))));
    let mut keep = 0;
    for tier in [Tier::Phrase, Tier::AllWords, Tier::SomeWords] {
        if keep >= RELAX_BELOW_HITS {
            break;
        }
        keep = matches.partition_point(|m| m.tier >= tier);
    }
    matches.truncate(keep.min(limit));
    matches
}

// ---------------------------------------------------------------------------
// Matching (pure)
// ---------------------------------------------------------------------------

struct Matcher {
    /// The query as typed, folded.
    phrase: String,
    /// The query's meaningful words.
    terms: Vec<RelaxedTerm>,
}

/// A matching passage: its index in the section, and how it matched.
#[derive(Debug, PartialEq)]
struct Found {
    passage: usize,
    tier: Tier,
    words: usize,
}

impl Matcher {
    fn new(query: &SearchQuery) -> Self {
        let focus = query.focus.as_deref().unwrap_or(query);
        Self {
            phrase: query.folded.clone(),
            terms: crate::fulltext::relaxed_terms(&focus.display),
        }
    }

    /// Matching passages of one section (or chapter), in order. When its
    /// words are spread over several passages, the one with most of them
    /// stands for the section.
    fn search_section(&self, passages: &[&str], relaxed: bool) -> Vec<Found> {
        let total = self.terms.len();
        let mut found = Vec::new();
        let mut in_section = vec![false; total];
        let mut best: Option<(usize, usize)> = None;
        for (passage, text) in passages.iter().enumerate() {
            let folded = fold(text);
            if folded.contains(&self.phrase) {
                found.push(Found { passage, tier: Tier::Phrase, words: total });
                continue;
            }
            if !relaxed {
                continue;
            }
            let mut words = 0;
            for (term, seen) in self.terms.iter().zip(&mut in_section) {
                if contains_term(&folded, term) {
                    words += 1;
                    *seen = true;
                }
            }
            if words == 0 {
                continue;
            }
            if words == total {
                found.push(Found { passage, tier: Tier::AllWords, words });
            }
            if best.map_or(true, |(_, most)| words > most) {
                best = Some((passage, words));
            }
        }
        if let (true, Some((passage, words))) = (found.is_empty(), best) {
            let seen = in_section.iter().filter(|seen| **seen).count();
            if seen == total {
                found.push(Found { passage, tier: Tier::AllWords, words });
            } else if seen * 2 >= total {
                found.push(Found { passage, tier: Tier::SomeWords, words });
            }
        }
        found
    }

    /// Excerpt of `text` around the match: the phrase, or the place with the
    /// most different words close together.
    fn snippet(&self, text: &str, tier: Tier) -> String {
        let chars: Vec<char> = text.chars().collect();
        // Folding can change the length of the text, so remember which
        // character each folded byte came from.
        let mut folded = String::with_capacity(text.len());
        let mut origin: Vec<usize> = Vec::with_capacity(text.len());
        for (i, ch) in chars.iter().enumerate() {
            if ch.is_whitespace() || *ch == '_' {
                if !folded.is_empty() && !folded.ends_with(' ') {
                    folded.push(' ');
                }
            } else {
                folded.push_str(&fold(ch.encode_utf8(&mut [0; 4])));
            }
            origin.resize(folded.len(), i);
        }

        let (start, end) = if tier == Tier::Phrase {
            folded
                .find(&self.phrase)
                .map(|at| (origin[at], origin[at + self.phrase.len() - 1] + 1))
                .unwrap_or((0, 0))
        } else {
            let mut places: Vec<(usize, usize, usize)> = Vec::new();
            for (n, term) in self.terms.iter().enumerate() {
                for (at, _) in folded.match_indices(term.text.as_str()) {
                    let starts_word = !folded[..at].chars().next_back().is_some_and(char::is_alphanumeric);
                    let after = &folded[at + term.text.len()..];
                    let ends_word = !after.chars().next().is_some_and(char::is_alphanumeric);
                    if starts_word && (term.prefix || ends_word) {
                        places.push((origin[at], origin[at + term.text.len() - 1] + 1, n));
                    }
                }
            }
            places.sort_unstable();
            let mut best = (0, 0, 0);
            for (i, &(start, ..)) in places.iter().enumerate() {
                let mut words = vec![false; self.terms.len()];
                let mut end = start;
                for &(_, place_end, n) in places[i..].iter().take_while(|p| p.1 <= start + SNIPPET_SPAN) {
                    words[n] = true;
                    end = end.max(place_end);
                }
                let count = words.iter().filter(|w| **w).count();
                if count > best.0 {
                    best = (count, start, end);
                }
            }
            (best.1, best.2)
        };
        excerpt(&chars, start, end)
    }
}

fn contains_term(folded: &str, term: &RelaxedTerm) -> bool {
    if term.prefix {
        contains_at_word_start(folded, &term.text)
    } else {
        contains_words(folded, &term.text)
    }
}

/// `chars[start..end]` with context either side and ellipses where cut.
fn excerpt(chars: &[char], start: usize, end: usize) -> String {
    let from = start.saturating_sub(SNIPPET_CONTEXT);
    let to = (end + SNIPPET_CONTEXT).min(chars.len());
    let mut out = String::new();
    if from > 0 {
        out.push('…');
    }
    out.extend(&chars[from..to]);
    if to < chars.len() {
        out.push('…');
    }
    out
}

// ---------------------------------------------------------------------------
// Markdown passages
// ---------------------------------------------------------------------------

#[derive(Debug, PartialEq)]
struct Passage {
    /// 1-based source line the passage starts on.
    line: usize,
    text: String,
    heading: bool,
}

/// Split Markdown into sections (a heading and what follows it) of passages:
/// headings, paragraphs with their lines joined, list items, table rows and
/// lines of fenced code.
fn markdown_sections(markdown: &str) -> Vec<Vec<Passage>> {
    let mut sections: Vec<Vec<Passage>> = vec![Vec::new()];
    let mut fence: Option<&str> = None;
    // Whether the next line continues the last passage.
    let mut open = false;
    for (index, line) in markdown.lines().enumerate() {
        let text = line.trim();
        let marker = ["```", "~~~"].into_iter().find(|marker| text.starts_with(marker));
        if marker.is_some() && (fence.is_none() || fence == marker) {
            fence = if fence.is_some() { None } else { marker };
            open = false;
            continue;
        }
        if text.is_empty() {
            open = false;
            continue;
        }
        let heading = fence.is_none() && is_heading(text);
        if heading {
            sections.push(Vec::new());
        }
        let Some(section) = sections.last_mut() else {
            continue;
        };
        let starts_new = fence.is_some() || heading || text.starts_with('|') || is_list_item(text);
        match section.last_mut() {
            Some(passage) if open && !starts_new => {
                passage.text.push(' ');
                passage.text.push_str(text);
            }
            _ => section.push(Passage { line: index + 1, text: text.to_string(), heading }),
        }
        open = fence.is_none() && !heading;
    }
    sections.retain(|section| !section.is_empty());
    sections
}

fn is_heading(text: &str) -> bool {
    let rest = text.trim_start_matches('#');
    (1..=6).contains(&(text.len() - rest.len())) && rest.starts_with(' ')
}

fn is_list_item(text: &str) -> bool {
    let rest = text.trim_start_matches(|c: char| c.is_ascii_digit());
    let after = if rest.len() < text.len() {
        rest.strip_prefix(['.', ')'])
    } else {
        text.strip_prefix(['-', '*', '+'])
    };
    after.is_some_and(|after| after.starts_with(' '))
}

#[cfg(test)]
#[path = "book_text_tests.rs"]
mod tests;
