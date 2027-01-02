//! Özgün metinde eşleşen kelimeleri ve içinde geçtikleri cümleleri bulur.
//!
//! Hangi sayfaların eşleştiğini FTS5 söyler; buradaki kod o sayfalarda vurgulanacak
//! yerleri arar. Konumlar özgün metnin bayt konumlarıdır, yalnızca sonuçta UTF-16'ya çevrilir.

use std::ops::Range;

use serde::Serialize;

use crate::extract::{Page, Place};
use crate::normalize::{Term, is_combining_mark, normalize};

/// Bir parçanın en çok kaç karakter olacağı. Daha uzun cümlenin yalnızca eşleşme çevresi alınır.
const MAX_CHARS: usize = 300;
/// Cümle kısaltılınca eşleşmeden önce bırakılan karakter sayısı.
const CONTEXT_CHARS: usize = 80;
/// Kopyalanacak cümle ve paragrafın üst sınırı. Aşılırsa kesilen uca `…` konur.
const MAX_QUOTE_CHARS: usize = 5000;

/// `start` ve `end`, `Snippet::text` içinde UTF-16 birimi cinsindendir; JavaScript
/// metinleri böyle sayar.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Highlight {
    pub start: usize,
    pub end: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Snippet {
    pub text: String,
    pub highlights: Vec<Highlight>,
    pub place: Place,
    /// Metin OCR ile okundu; harf hatası olabilir.
    pub scanned: bool,
}

/// `preview` yanıtındaki parça: ekrandaki kısa metne ek olarak kopyalanacak metinler.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewSnippet {
    /// `flatten`: `snippet`in alanları JSON'da ayrı nesne olmadan bu nesneye yazılır.
    #[serde(flatten)]
    pub snippet: Snippet,
    /// Kesilmemiş cümle, boşlukları sadeleştirilmiş.
    pub sentence: String,
    /// Paragrafın tamamı; yalnızca paragraflı belgelerde (docx, UDF).
    pub paragraph_text: Option<String>,
}

/// Terimlerin metinde geçtiği yerler, baştan sona ve çakışmadan. Ön ek eşleşmesinde
/// kelimenin tamamı, tam ifadede bütün kelimeler tek aralıktır.
pub fn find_matches(text: &str, terms: &[Term]) -> Vec<Range<usize>> {
    let words = split_words(text);
    let mut matches = Vec::new();

    for term in terms {
        match term {
            Term::Prefix(variants) => {
                for word in &words {
                    if variants.iter().any(|v| word.text.starts_with(v.as_str())) {
                        matches.push(word.range.clone());
                    }
                }
            }
            Term::Phrase(phrase) if !phrase.is_empty() => {
                // windows(3): yan yana her üç kelimeye sırayla bakar.
                for window in words.windows(phrase.len()) {
                    if window.iter().map(|word| &word.text).eq(phrase) {
                        let last = &window[window.len() - 1];
                        matches.push(window[0].range.start..last.range.end);
                    }
                }
            }
            Term::Phrase(_) => {}
        }
    }

    // İki terim aynı kelimeyi bulabilir ("kira" ve "kiracı"); çakışanlar birleşir.
    matches.sort_by_key(|range| (range.start, range.end));
    let mut merged: Vec<Range<usize>> = Vec::new();
    for range in matches {
        match merged.last_mut() {
            Some(last) if range.start < last.end => last.end = last.end.max(range.end),
            _ => merged.push(range),
        }
    }
    merged
}

struct Word {
    /// Sadeleştirilmiş hâli.
    text: String,
    /// Özgün metindeki yeri.
    range: Range<usize>,
}

/// Metni `parse_query` ile aynı kurala göre kelimelere ayırır.
fn split_words(text: &str) -> Vec<Word> {
    let simplified = normalize(text);
    let mut words: Vec<Word> = Vec::new();
    let mut inside = false;

    // `normalize` karakter sayısını koruduğu için iki metin yan yana yürünebilir.
    for ((start, original), simple) in text.char_indices().zip(simplified.chars()) {
        let end = start + original.len_utf8();
        let mark = is_combining_mark(original);
        if !mark && !simple.is_alphanumeric() {
            inside = false;
            continue;
        }
        match words.last_mut() {
            Some(word) if inside => {
                // Birleşen işaret kelimenin metnine girmez ama vurgusuna girer.
                if !mark {
                    word.text.push(simple);
                }
                word.range.end = end;
            }
            _ if !mark => {
                inside = true;
                words.push(Word {
                    text: simple.to_string(),
                    range: start..end,
                });
            }
            _ => {} // kelime dışında kalmış işaret
        }
    }
    words
}

/// Eşleşmelerin geçtiği cümleler, en çok `limit` tane. Aynı cümledekiler tek parçada toplanır.
/// `scanned`: sayfa OCR ile mi okundu?
pub fn snippets(
    page: &Page,
    matches: &[Range<usize>],
    scanned: bool,
    limit: usize,
) -> Vec<Snippet> {
    cut(page, matches, scanned, limit)
        .into_iter()
        .map(|(snippet, _)| snippet)
        .collect()
}

/// `snippets` ile aynı parçalar, kopyalanacak cümle ve paragrafla.
pub fn preview_snippets(
    page: &Page,
    matches: &[Range<usize>],
    scanned: bool,
    limit: usize,
) -> Vec<PreviewSnippet> {
    let text = page.text.as_str();
    cut(page, matches, scanned, limit)
        .into_iter()
        .map(|(snippet, first)| {
            // Ekrandaki sınırdan bağımsız: bir karakter fazlasına bakmak, sığmayanı belli eder.
            let sentence = sentence_bounds(text, &first, 0, MAX_QUOTE_CHARS + 1);
            let is_paragraph = matches!(page.place, Place::Paragraph { .. });
            PreviewSnippet {
                snippet,
                sentence: quote(text, sentence, &first),
                paragraph_text: is_paragraph.then(|| quote(text, 0..text.len(), &first)),
            }
        })
        .collect()
}

/// `range` aralığının alıntı metni: tek satır, art arda boşluk yok. Sınırdan uzunsa
/// eşleşmeyi içeren bölümü alınır.
fn quote(text: &str, range: Range<usize>, found: &Range<usize>) -> String {
    let (start, end) = if text[range.clone()].chars().count() > MAX_QUOTE_CHARS {
        window(
            text,
            range.clone(),
            found,
            MAX_QUOTE_CHARS,
            MAX_QUOTE_CHARS / 2,
        )
    } else {
        (range.start, range.end)
    };
    let words: Vec<&str> = text[start..end].split_whitespace().collect();
    let before = if start > range.start { "…" } else { "" };
    let after = if end < range.end { "…" } else { "" };
    format!("{before}{}{after}", words.join(" "))
}

/// Parçalar ve her birinin ilk eşleşmesinin yeri.
fn cut(
    page: &Page,
    matches: &[Range<usize>],
    scanned: bool,
    limit: usize,
) -> Vec<(Snippet, Range<usize>)> {
    let text = page.text.as_str();
    let mut result = Vec::new();
    let mut rest = matches;
    let mut previous_end = 0;

    while let Some(first) = rest.first() {
        if result.len() == limit {
            break;
        }
        let range = sentence_around(text, first, previous_end);
        // İlk eşleşme her zaman alınır ki döngü ilerlesin; ötekiler tümüyle sığıyorsa.
        let fitting = rest.iter().take_while(|m| m.end <= range.end).count();
        let (inside, after) = rest.split_at(fitting.max(1));

        let snippet = Snippet {
            // PDF'te satır sonları cümlenin ortasına düşer. Bir karakter yerine bir
            // karakter konduğu için vurgu konumları kaymaz.
            text: text[range.clone()].replace(['\n', '\r', '\t'], " "),
            highlights: inside
                .iter()
                .map(|m| Highlight {
                    start: utf16_len(&text[range.start..m.start]),
                    end: utf16_len(&text[range.start..m.end.min(range.end)]),
                })
                .collect(),
            place: page.place.clone(),
            scanned,
        };
        result.push((snippet, first.clone()));
        previous_end = range.end;
        rest = after;
    }
    result
}

fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

/// Eşleşmenin içinde geçtiği cümle, ekrana sığacak kadarı.
fn sentence_around(text: &str, found: &Range<usize>, floor: usize) -> Range<usize> {
    let mut range = sentence_bounds(text, found, floor, MAX_CHARS);
    if text[range.clone()].chars().count() > MAX_CHARS {
        let (start, end) = window(text, range, found, MAX_CHARS, CONTEXT_CHARS);
        range = start..end;
    }

    // Baştaki ve sondaki boşluklar atılır; eşleşmenin kendisi boşlukla başlamaz, bitmez.
    let sentence = &text[range.clone()];
    let start = range.start + sentence.len() - sentence.trim_start().len();
    let end = range.end - (sentence.len() - sentence.trim_end().len());
    start..end
}

/// Cümlenin sınırları; eşleşmeden geriye ve ileriye en çok `reach` karakter bakılır.
/// `floor` öncesine gitmez: orası önceki parçadadır.
fn sentence_bounds(text: &str, found: &Range<usize>, floor: usize, reach: usize) -> Range<usize> {
    let mut start = found.start;
    for (i, _) in text[floor..found.start].char_indices().rev().take(reach) {
        if is_sentence_break(text, floor + i) {
            break;
        }
        start = floor + i;
    }
    let mut end = found.end;
    for (i, c) in text[found.end..].char_indices().take(reach) {
        if is_sentence_break(text, found.end + i) {
            break;
        }
        end = found.end + i + c.len_utf8();
    }
    start..end
}

/// Uzun metinden, eşleşmeyi içeren `size` karakterlik bir pencere keser; eşleşmeden önce
/// en çok `context` karakter bırakır.
fn window(
    text: &str,
    sentence: Range<usize>,
    found: &Range<usize>,
    size: usize,
    context: usize,
) -> (usize, usize) {
    let mut start = text[sentence.start..found.start]
        .char_indices()
        .rev()
        .take(context)
        .last()
        .map_or(found.start, |(i, _)| sentence.start + i);
    // Pencere kelimenin ortasından başlamasın.
    if start > sentence.start
        && let Some(space) = text[start..found.start].find(char::is_whitespace)
    {
        start += space;
    }

    let mut end = text[start..sentence.end]
        .char_indices()
        .nth(size)
        .map_or(sentence.end, |(i, _)| start + i);
    // Kelimenin ortasında da bitmesin.
    if end < sentence.end
        && end > found.end
        && let Some(space) = text[found.end..end].rfind(char::is_whitespace)
    {
        end = found.end + space;
    }
    (start, end)
}

/// `position` konumundaki karakter iki cümlenin arasındaki boşluk mu?
fn is_sentence_break(text: &str, position: usize) -> bool {
    let (before, after) = text.split_at(position);
    if !after.starts_with(char::is_whitespace) {
        return false;
    }
    // Kapanış tırnağı ve parantez noktadan sonra gelebilir: "Gelmedi." dedi
    let before = before.trim_end_matches(['"', '”', '’', '\'', ')', '»']);
    if before.ends_with(['!', '?', '…']) {
        return true;
    }
    let Some(before) = before.strip_suffix('.') else {
        return false;
    };
    // "Av. Ayşe", "T.C. Ankara", "14. Hukuk Dairesi": kısa kelimeden veya sayıdan sonraki
    // nokta cümle bitirmez. Yanılırsak parça biraz uzun olur, bilgi kaybolmaz.
    let word_length = before
        .chars()
        .rev()
        .take(3)
        .take_while(|c| c.is_alphabetic())
        .count();
    // Büyük harfle başlamayan devam da yeni cümle sayılmaz: "vekili vs. gelmedi"
    let next = after.chars().find(|c| !c.is_whitespace());
    word_length > 2 && !next.is_some_and(char::is_lowercase)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::normalize::parse_query;

    fn page(text: &str) -> Page {
        Page {
            place: Place::Paragraph { number: 4 },
            text: text.to_string(),
        }
    }

    fn run(text: &str, query: &str) -> Vec<Snippet> {
        let matches = find_matches(text, &parse_query(query));
        snippets(&page(text), &matches, false, usize::MAX)
    }

    /// Vurguları arayüzün yaptığı gibi, UTF-16 birimleriyle keser.
    fn highlighted(snippet: &Snippet) -> Vec<String> {
        let units: Vec<u16> = snippet.text.encode_utf16().collect();
        snippet
            .highlights
            .iter()
            .map(|h| String::from_utf16(&units[h.start..h.end]).unwrap())
            .collect()
    }

    #[test]
    fn whole_word_is_highlighted() {
        let found = run("Kira Sözleşmesi ve alacağı.", "sozlesme alacak");
        assert_eq!(found.len(), 1);
        assert_eq!(highlighted(&found[0]), ["Sözleşmesi", "alacağı"]);
        assert_eq!(found[0].place, Place::Paragraph { number: 4 });
    }

    #[test]
    fn positions_are_utf16_with_emoji_and_decomposed_letters() {
        // 📄 UTF-16'da iki birimdir. İkinci kelimede ğ ve sondaki ş işaretleri ayrıdır.
        let text = "📄 İlk alacağı, 📄 alacag\u{306}ıs\u{327} sonra";
        let found = run(text, "alacak");
        assert_eq!(
            highlighted(&found[0]),
            ["alacağı", "alacag\u{306}ıs\u{327}"]
        );
        assert_eq!(found[0].highlights[0], Highlight { start: 7, end: 14 });
    }

    #[test]
    fn phrase_is_one_highlight_and_needs_exact_words() {
        let text = "Kira sözleşmesi, kira bedeli ve kiralık sözleşmesi.";
        assert_eq!(
            highlighted(&run(text, "\"kira sozlesmesi\"")[0]),
            ["Kira sözleşmesi"]
        );
        assert!(run(text, "\"kira sozles\"").is_empty());
    }

    #[test]
    fn overlapping_matches_are_merged() {
        let found = run(
            "Kiracı sözleşmesi geldi.",
            "kira kiraci \"kiraci sozlesmesi\"",
        );
        assert_eq!(highlighted(&found[0]), ["Kiracı sözleşmesi"]);
    }

    #[test]
    fn only_the_matching_sentences_are_returned() {
        let text = "İlk cümle burada. Kira ödendi mi? Ara cümle geldi! Son kira bedeli budur.";
        let found = run(text, "kira");
        let texts: Vec<&str> = found.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(texts, ["Kira ödendi mi?", "Son kira bedeli budur."]);
        assert_eq!(highlighted(&found[1]), ["kira"]);

        let matches = find_matches(text, &parse_query("kira"));
        assert_eq!(snippets(&page(text), &matches, false, 1).len(), 1);
    }

    #[test]
    fn abbreviations_and_numbers_do_not_end_a_sentence() {
        for text in [
            "Davacı vekili Av. Örnek kira bedelini 14. Hukuk Dairesine bildirdi.",
            "Toplam 1.500 TL kira vs. ödendi.",
        ] {
            assert_eq!(run(text, "kira")[0].text, text);
        }
    }

    #[test]
    fn pdf_line_breaks_become_spaces() {
        let found = run("Kiracının\nborcu kira\nbedelidir.", "kira");
        assert_eq!(found[0].text, "Kiracının borcu kira bedelidir.");
        assert_eq!(highlighted(&found[0]), ["Kiracının", "kira"]);
    }

    #[test]
    fn long_text_without_sentences_is_cut_around_the_match() {
        let filler = "şöyle böyle ".repeat(100);
        let text = format!("{filler}kira {filler}kira {filler}");
        let found = run(&text, "kira");
        assert_eq!(found.len(), 2);
        for snippet in &found {
            assert!(snippet.text.chars().count() <= MAX_CHARS);
            assert!(snippet.text.starts_with("şöyle") || snippet.text.starts_with("böyle"));
            assert!(snippet.text.ends_with("şöyle") || snippet.text.ends_with("böyle"));
            assert_eq!(highlighted(snippet), ["kira"]);
        }
    }

    #[test]
    fn a_match_longer_than_the_limit_is_cut() {
        let text = format!("{} kira", "ş".repeat(1000));
        let found = run(&text, "s kira");
        assert!(found[0].text.chars().count() <= MAX_CHARS);
        assert_eq!(highlighted(&found[0]), [found[0].text.clone()]);
        assert_eq!(highlighted(&found[1]), ["kira"]);
    }

    fn preview(text: &str, query: &str) -> Vec<PreviewSnippet> {
        let matches = find_matches(text, &parse_query(query));
        preview_snippets(&page(text), &matches, false, usize::MAX)
    }

    #[test]
    fn a_long_sentence_is_cut_on_screen_but_whole_in_the_quote() {
        let filler = "ve davacının talebi ".repeat(40);
        let long = format!("Mahkeme {filler}kira {filler}reddine karar verdi.");
        let text = format!("Önceki cümle burada. {long} Sonraki cümle burada.");
        let found = preview(&text, "kira");
        assert!(found[0].snippet.text.chars().count() <= MAX_CHARS);
        assert_eq!(found[0].sentence, long);
        assert_eq!(found[0].paragraph_text.as_deref(), Some(text.as_str()));
        // Ekrandaki parça `search` ile aynıdır.
        assert_eq!(found[0].snippet, run(&text, "kira")[0]);
    }

    #[test]
    fn quote_is_a_single_line_and_a_pdf_page_has_no_paragraph() {
        // OCR ve PDF metni: satır sonları, art arda boşluklar, tab.
        let text = "Birinci cümle.\r\nKiracının  borcu\n\n\tkira   bedelidir. \nSon.";
        let mut pdf = page(text);
        pdf.place = Place::Page { number: 2 };
        let matches = find_matches(text, &parse_query("kira"));
        let found = preview_snippets(&pdf, &matches, true, usize::MAX);
        assert_eq!(found[0].sentence, "Kiracının borcu kira bedelidir.");
        // Taramadan okunma bilgisi cümleyle birlikte taşınır.
        assert!(found[0].snippet.scanned);
        assert_eq!(found[0].paragraph_text, None);
        assert_eq!(
            preview(text, "kira")[0].paragraph_text.as_deref(),
            Some("Birinci cümle. Kiracının borcu kira bedelidir. Son.")
        );
    }

    #[test]
    fn a_quote_over_the_limit_is_cut_and_marked() {
        let filler = "şöyle böyle ".repeat(1000);
        let quoted = |text: &str| preview(text, "kira").remove(0);

        // Eşleşme başta: yalnızca son kesilir.
        let found = quoted(&format!("Kira {filler}"));
        assert!(found.sentence.starts_with("Kira şöyle") && found.sentence.ends_with('…'));
        assert!(found.sentence.chars().count() <= MAX_QUOTE_CHARS + 1);
        assert_eq!(found.paragraph_text, Some(found.sentence.clone()));

        // Eşleşme ortada ve sonda: kesilen her uç işaretlenir, eşleşme içeride kalır.
        for (text, ends_cut) in [
            (format!("{filler}kira {filler}"), true),
            (format!("{filler}kira."), false),
        ] {
            let found = quoted(&text);
            for quote in [&found.sentence, found.paragraph_text.as_ref().unwrap()] {
                assert!(quote.starts_with('…') && quote.contains("kira"));
                assert_eq!(quote.ends_with('…'), ends_cut);
                assert!(quote.chars().count() <= MAX_QUOTE_CHARS + 2);
            }
        }
    }

    #[test]
    fn preview_json_matches_the_contract() {
        let json = serde_json::to_value(&preview("Kira ödendi.", "kira")[0]).unwrap();
        assert_eq!(json["text"], "Kira ödendi.");
        assert_eq!(json["scanned"], false);
        assert_eq!(json["sentence"], "Kira ödendi.");
        assert_eq!(json["paragraphText"], "Kira ödendi.");
        assert_eq!(json["place"]["kind"], "paragraph");
        assert_eq!(json["highlights"][0]["end"], 4);
    }
}
