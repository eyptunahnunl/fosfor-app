//! Türkçe sadeleştirme ve sorgu çözümleme.
//!
//! Dizine yazılan metin de sorgu da aynı [`normalize`] işlevinden geçer.
//!
//! Ayrışık (NFD) harfler: bazı PDF'ler "ğ" harfini "g" + birleşen işaret (U+0306) olarak
//! verir. [`normalize`] karakter sayısını korumak zorunda olduğu için işareti olduğu gibi
//! bırakır; temel harf zaten doğru sadeleşir. Metin üzerinde eşleşme arayan kod işaretleri
//! [`is_combining_mark`] ile atlamalıdır. [`parse_query`] ise işaretleri siler, çünkü
//! sorguda konum korumak gerekmez.

/// Metni karakter karakter sadeleştirir. Her girdi karakteri tam bir çıktı karakteri verir,
/// bu yüzden karakter sayısı ve UTF-16 uzunluğu korunur.
///
/// Bayt uzunluğu korunmaz ("ş" 2 bayt, "s" 1 bayt): bayt konumları özgün metne uygulanamaz.
pub fn normalize(text: &str) -> String {
    text.chars().map(normalize_char).collect()
}

fn normalize_char(c: char) -> char {
    // I ailesi küçültmeden önce eşlenir: 'İ'.to_lowercase() iki karakter üretir.
    if matches!(c, 'İ' | 'I' | 'ı') {
        return 'i';
    }
    // to_lowercase() birden çok karakter verebildiği için yineleyici döner.
    // Yalnızca ilkini alarak "bir karakter girer, bir karakter çıkar" kuralını koruruz.
    let lower = c.to_lowercase().next().unwrap_or(c);
    match lower {
        'ş' => 's',
        'ğ' => 'g',
        'ü' | 'û' => 'u',
        'ö' => 'o',
        'ç' => 'c',
        'â' => 'a',
        'î' => 'i',
        other => other,
    }
}

/// Harfin üstüne veya altına eklenen ayrı işaret karakteri mi (NFD metinlerde görülür)?
pub fn is_combining_mark(c: char) -> bool {
    matches!(c, '\u{0300}'..='\u{036F}')
}

/// Sorgunun bir parçası. Parçaların hepsi belgede bulunmalıdır.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Term {
    /// Ön ek araması: varyantlardan biriyle başlayan kelime eşleşir.
    Prefix(Vec<String>),
    /// Tırnak içi: bu kelimeler tam olarak ve bu sırayla geçmelidir.
    Phrase(Vec<String>),
}

/// Kullanıcının yazdığını parçalara ayırır. Kapanmamış tırnaktan sonrası normal kelime
/// sayılır; böylece kullanıcı ifadeyi yazarken de sonuç görür.
pub fn parse_query(query: &str) -> Vec<Term> {
    // Tırnaklardan bölünce tek numaralı parçalar tırnak içinde kalır.
    // Word'den yapıştırılan kıvrık tırnaklar da sayılır.
    let parts: Vec<&str> = query.split(['"', '“', '”']).collect();
    let mut terms = Vec::new();

    for (i, part) in parts.iter().enumerate() {
        // Son parçanın ardından tırnak yoktur, yani tırnak kapanmamıştır.
        let quoted = i % 2 == 1 && i + 1 < parts.len();
        let words = words(part);

        if quoted {
            if !words.is_empty() {
                terms.push(Term::Phrase(words));
            }
        } else {
            for word in words {
                terms.push(Term::Prefix(variants(word)));
            }
        }
    }
    terms
}

/// Sadeleştirir ve harf ya da rakam olmayan her yerden böler.
fn words(text: &str) -> Vec<String> {
    let clean: String = normalize(text)
        .chars()
        .filter(|&c| !is_combining_mark(c))
        .collect();

    clean
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(String::from)
        .collect()
}

/// Ünsüz yumuşaması: "alacak" yazan "alacağı" kelimesini de bulmalı (ğ sadeleşince g olur).
/// ç → c için ayrı varyant gerekmez, ikisi de zaten "c" olur.
fn variants(word: String) -> Vec<String> {
    let soft = match word.chars().last() {
        Some('k') => 'g',
        Some('t') => 'd',
        Some('p') => 'b',
        _ => return vec![word],
    };
    let mut softened = word.clone();
    softened.pop();
    softened.push(soft);
    vec![word, softened]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prefix(variants: &[&str]) -> Term {
        Term::Prefix(variants.iter().map(|s| s.to_string()).collect())
    }

    fn phrase(words: &[&str]) -> Term {
        Term::Phrase(words.iter().map(|s| s.to_string()).collect())
    }

    #[test]
    fn architecture_example() {
        assert_eq!(normalize("Sözleşmesi"), "sozlesmesi");
        assert!(normalize("Sözleşmesi").starts_with(&normalize("sozlesme")));
    }

    #[test]
    fn four_letters_of_the_i_family() {
        assert_eq!(normalize("İIıi"), "iiii");
    }

    #[test]
    fn turkish_and_circumflex_letters() {
        assert_eq!(normalize("ŞşĞğÜüÖöÇç"), "ssgguuoocc");
        assert_eq!(normalize("ÂâÎîÛû"), "aaiiuu");
    }

    #[test]
    fn digits_punctuation_and_empty_input() {
        assert_eq!(normalize("2026/114, Md. 5!"), "2026/114, md. 5!");
        assert_eq!(normalize(""), "");
    }

    // Vurgulama konumları buna dayanır, bu yüzden var olan her karakter denenir.
    #[test]
    fn every_char_keeps_its_length() {
        for c in '\0'..=char::MAX {
            let out = normalize_char(c);
            assert_eq!(out.len_utf16(), c.len_utf16(), "{c:?} -> {out:?}");
        }
        let text = "İstanbul'da ŞIK 📄 ΟΔΟΣ";
        assert_eq!(normalize(text).chars().count(), text.chars().count());
        assert_eq!(
            normalize(text).encode_utf16().count(),
            text.encode_utf16().count()
        );
    }

    #[test]
    fn decomposed_letters_keep_the_mark_in_text() {
        // g + breve, I + üstteki nokta, i + üstteki nokta
        assert_eq!(
            normalize("G\u{306}I\u{307}i\u{307}"),
            "g\u{306}i\u{307}i\u{307}"
        );
    }

    #[test]
    fn decomposed_letters_in_query_equal_composed_ones() {
        let decomposed = "so\u{308}zles\u{327}me I\u{307}cra dag\u{306}";
        assert_eq!(parse_query(decomposed), parse_query("sözleşme İcra dağ"));
    }

    #[test]
    fn softening_variants() {
        assert_eq!(parse_query("alacak"), [prefix(&["alacak", "alacag"])]);
        assert_eq!(parse_query("KİTAP"), [prefix(&["kitap", "kitab"])]);
        assert_eq!(parse_query("senet"), [prefix(&["senet", "sened"])]);
        assert_eq!(parse_query("ağaç"), [prefix(&["agac"])]);
    }

    #[test]
    fn words_are_split_at_punctuation() {
        assert_eq!(
            parse_query("  Ankara'nın  2026/114 "),
            [
                prefix(&["ankara"]),
                prefix(&["nin"]),
                prefix(&["2026"]),
                prefix(&["114"]),
            ]
        );
    }

    #[test]
    fn quoted_text_is_a_phrase_without_softening() {
        assert_eq!(
            parse_query("dava \"Kira Alacak\" ek"),
            [
                prefix(&["dava"]),
                phrase(&["kira", "alacak"]),
                prefix(&["ek", "eg"]),
            ]
        );
        assert_eq!(parse_query("“kira”"), [phrase(&["kira"])]);
    }

    #[test]
    fn unclosed_quote_is_read_as_plain_words() {
        assert_eq!(
            parse_query("\"kira sozlesme"),
            [prefix(&["kira"]), prefix(&["sozlesme"])]
        );
        assert_eq!(
            parse_query("\"ana\" \"ev"),
            [phrase(&["ana"]), prefix(&["ev"])]
        );
    }

    #[test]
    fn input_without_words_gives_no_terms() {
        for query in [
            "", "   ", "\"", "\"\"", "\"\"\"", "\" . \"", "*-()?:", "\u{306}",
        ] {
            assert_eq!(parse_query(query), [], "sorgu: {query:?}");
        }
    }
}
