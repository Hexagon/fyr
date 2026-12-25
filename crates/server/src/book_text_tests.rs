use super::*;
use std::io::Write;
use std::path::PathBuf;

fn q(text: &str) -> SearchQuery {
    SearchQuery::new(text).expect("query")
}

fn temp_file(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("fyr-book-text-{}-{name}", uuid::Uuid::new_v4()))
}

fn markdown_hits(markdown: &str, query: &str) -> Vec<(String, Tier)> {
    let path = temp_file("book.md");
    std::fs::write(&path, markdown).unwrap();
    let found = search_markdown(&path, &q(query), 20).unwrap();
    let _ = std::fs::remove_file(&path);
    found.matches.into_iter().map(|m| (m.result.path, m.tier)).collect()
}

/// `(file name, body)` per chapter; the chapter title is the file name.
fn write_epub(path: &Path, chapters: &[(&str, &str)]) {
    let mut zip = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    let options = zip::write::SimpleFileOptions::default();
    let mut add = |name: &str, text: &str| {
        zip.start_file(name, options).unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    };
    add("META-INF/container.xml", r#"<container><rootfile full-path="OEBPS/content.opf"/></container>"#);
    let items: String = chapters.iter().map(|(name, _)| format!(r#"<item id="{name}" href="{name}"/>"#)).collect();
    let refs: String = chapters.iter().map(|(name, _)| format!(r#"<itemref idref="{name}"/>"#)).collect();
    add("OEBPS/content.opf", &format!("<package><manifest>{items}</manifest><spine>{refs}</spine></package>"));
    for (name, body) in chapters {
        add(
            &format!("OEBPS/{name}"),
            &format!("<html><head><title>{name}</title></head><body>{body}</body></html>"),
        );
    }
    zip.finish().unwrap();
}

fn epub_matches(chapters: &[(&str, &str)], query: &str) -> Vec<BookMatch> {
    let path = temp_file("book.epub");
    write_epub(&path, chapters);
    let found = search_epub(&path, &q(query), 20, &|| false).unwrap();
    let _ = std::fs::remove_file(&path);
    found.matches
}

#[test]
fn oversized_epub_chapters_are_skipped() {
    let huge = format!("<p>needle</p>{}", " ".repeat(crate::library::MAX_EPUB_ENTRY_BYTES as usize));
    let found = epub_matches(&[("huge.xhtml", &huge), ("small.xhtml", "<p>needle</p>")], "needle");
    let paths: Vec<_> = found.iter().map(|m| m.result.path.as_str()).collect();
    assert_eq!(paths, ["small.xhtml"]);
}

#[test]
fn markdown_splits_into_sections_and_passages_with_lines() {
    let sections = markdown_sections(
        "intro\nmore\n\n# Water\nBoil it\nfirst.\n- one\n  still one\n2. two\n| a | b |\n```sh\n# not a heading\nrun\n```\nafter\n",
    );
    let flat: Vec<Vec<(usize, &str)>> =
        sections.iter().map(|s| s.iter().map(|p| (p.line, p.text.as_str())).collect()).collect();
    assert_eq!(
        flat,
        vec![
            vec![(1, "intro more")],
            vec![
                (4, "# Water"),
                (5, "Boil it first."),
                (7, "- one still one"),
                (9, "2. two"),
                (10, "| a | b |"),
                (12, "# not a heading"),
                (13, "run"),
                (15, "after"),
            ],
        ]
    );
}

#[test]
fn markdown_finds_questions_and_other_word_forms() {
    let guide = "# Ice\n\nA glacier is slow.\n\nIt melts from below.\n\n# Fire\n\nMelting lead is dangerous.\n";
    // Both words, spread over the section, beat the section with one of them.
    assert_eq!(
        markdown_hits(guide, "How do glaciers melt?"),
        vec![("#3".to_string(), Tier::AllWords), ("#9".to_string(), Tier::SomeWords)]
    );
    // Two of the three words ("man" is not a filler word), one of them in the
    // heading; the other section has only one.
    assert_eq!(
        markdown_hits("# Vatten\n\nKoka eller filtrera.\n\n# Mat\n\nVattenfilter av sand.\n", "hur filtrerar man vatten?"),
        vec![("#1".to_string(), Tier::SomeWords)]
    );
    assert!(markdown_hits(guide, "volcano").is_empty());
}

#[test]
fn phrases_match_across_lines_accents_and_come_first() {
    let text = "Clean the water well.\n\nBuild a Wàter\nfilter from sand.\n";
    assert_eq!(markdown_hits(text, "water filter")[0], ("#3".to_string(), Tier::Phrase));
    // Part of a word is still found when it is typed as is.
    assert_eq!(markdown_hits("Wasserfälle\n", "serfalle"), vec![("#1".to_string(), Tier::Phrase)]);
}

#[test]
fn looser_matches_stay_away_when_the_query_is_found_often_enough() {
    let text = "water filter\n\nwater filter\n\nwater filter\n\nfilter the water\n\nwater\n";
    let hits = markdown_hits(text, "water filter");
    assert_eq!(hits.len(), 3);
    assert!(hits.iter().all(|(_, tier)| *tier == Tier::Phrase));
}

#[test]
fn headings_with_the_words_come_before_sentences() {
    let text = "Restore the keys from a backup.\n\n# Backup and restore\n\nOpen Settings.\n";
    let hits = markdown_hits(text, "how do I restore a backup?");
    assert_eq!(hits, vec![("#3".to_string(), Tier::AllWords), ("#1".to_string(), Tier::AllWords)]);
}

#[test]
fn passages_with_few_of_the_words_do_not_count() {
    assert!(markdown_hits("The sand is warm.\n", "build water filter sand charcoal").is_empty());
    assert_eq!(
        markdown_hits("A filter of sand and charcoal.\n", "build water filter sand charcoal"),
        vec![("#1".to_string(), Tier::SomeWords)]
    );
}

#[test]
fn epub_gives_one_result_per_chapter_best_first() {
    let found = epub_matches(
        &[
            ("melt.xhtml", "<p>Snow melts.</p>"),
            ("spread.xhtml", "<p>A glacier.</p><p>It is melting.</p>"),
            ("close.xhtml", "<p>Nothing.</p><p>The <i>glacier</i> melted &amp; grew.</p><p>Glaciers melt fast, glaciers melted.</p>"),
        ],
        "why do glaciers melt",
    );
    let paths: Vec<_> = found.iter().map(|m| (m.result.path.as_str(), m.tier, m.words)).collect();
    assert_eq!(
        paths,
        vec![
            ("close.xhtml", Tier::AllWords, 2),
            ("spread.xhtml", Tier::AllWords, 1),
            ("melt.xhtml", Tier::SomeWords, 1),
        ]
    );
    assert_eq!(found[0].result.snippet.as_deref(), Some("The glacier melted & grew."));
    assert_eq!(found[0].result.title, "close.xhtml");
}

#[test]
fn epub_matches_text_and_not_markup() {
    let chapters = [("a.xhtml", r#"<p class="secret">Clean <b>water</b> filter</p>"#)];
    assert!(epub_matches(&chapters, "secret").is_empty());
    assert_eq!(epub_matches(&chapters, "water filter")[0].tier, Tier::Phrase);
}

#[test]
fn epub_search_stops_when_time_is_up() {
    let path = temp_file("slow.epub");
    write_epub(&path, &[("a.xhtml", "<p>water</p>")]);
    let found = search_epub(&path, &q("water"), 5, &|| true).unwrap();
    let _ = std::fs::remove_file(&path);
    assert!(found.partial && found.matches.is_empty());
}

#[test]
fn snippets_show_where_the_words_are_close_together() {
    let matcher = Matcher::new(&q("how do glaciers melt"));
    let filler = "å ".repeat(150);
    let text = format!("Glaciers {filler}when İce of a glacier melts {filler}");
    let snippet = matcher.snippet(&text, Tier::AllWords);
    assert!(snippet.contains("glacier melts"), "{snippet}");
    assert!(snippet.starts_with('…') && snippet.ends_with('…'));

    let matcher = Matcher::new(&q("ålesund"));
    let text = format!("{}İstanbul ÅLESUND café{}", "ä".repeat(100), "ö".repeat(100));
    let snippet = matcher.snippet(&text, Tier::Phrase);
    assert!(snippet.contains("ÅLESUND"), "{snippet}");
    assert_eq!(matcher.snippet("Ålesund", Tier::Phrase), "Ålesund");
}
