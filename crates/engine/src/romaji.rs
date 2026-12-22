//! Japanese lyrics in Latin letters, word by word.
use lindera::mode::Mode;
use lindera::segmenter::Segmenter;
use lindera_dictionary::LinderaResult;
use lindera_dictionary::dictionary::{
    Dictionary, character_definition::CharacterDefinition, connection_cost_matrix::ConnectionCostMatrix, metadata::Metadata, prefix_dictionary::PrefixDictionary,
    unknown_dictionary::UnknownDictionary,
};
use regex_lite::Regex;
use std::borrow::Cow;
use std::sync::Arc;
use std::sync::LazyLock;
use wana_kana::ConvertJapanese;

fn kana(c: char) -> bool {
    matches!(c, '\u{3040}'..='\u{30ff}')
}
fn japanese(s: &str) -> bool {
    s.chars().any(|c| kana(c) || matches!(c, '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' | '々' | '〆'))
}
/// Lyrics are Japanese when some line has kana: Chinese has none.
pub fn is_japanese(lines: &[String]) -> bool {
    lines.iter().any(|l| l.chars().any(kana))
}
/// Whether lyrics look like Japanese already written in Latin letters: nearly every word can be spelt
/// in kana. Some Spanish or Italian passes too, so this is a reason to look further, not proof.
pub fn is_romaji(lines: &[String]) -> bool {
    static WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?:(?:[kstpgdbc]?(?:[kgnhbpmr]y|sh|ch|ts|[kgsztdnhbpmyrwfj]))?[aeiouāīūēō]|n)+$").expect("a fixed pattern"));
    let (mut words, mut spelt) = (0, 0);
    for word in lines.iter().flat_map(|l| l.split(|c: char| !c.is_alphabetic())).filter(|w| !w.is_empty()) {
        words += 1;
        spelt += usize::from(WORD.is_match(&word.to_lowercase()));
    }
    words >= 10 && spelt * 4 >= words * 3
}

/// One line read aloud.
#[derive(Clone, Debug, PartialEq)]
pub struct Reading {
    /// The line in pieces, each with its romaji (empty for Latin text and punctuation) and whether a
    /// word follows after a space.
    pub pieces: Vec<(String, String, bool)>,
    pub line: String,
}

struct Token {
    text: String,
    /// Part of speech, its detail, dictionary form and reading, as IPADIC writes them.
    kind: String,
    detail: String,
    base: String,
    reading: String,
}

/// Whether a token belongs to the word before it: endings (よかっ|た → yokatta, 帰っ|て → kaette) and
/// suffixes. The copula (だ, です), helper verbs and particles stand alone, as in "ame nara".
fn joins(t: &Token) -> bool {
    match t.kind.as_str() {
        "助動詞" => t.base != "だ" && t.base != "です",
        "動詞" | "形容詞" | "名詞" => t.detail == "接尾",
        "助詞" => t.detail == "接続助詞" && (t.text == "て" || t.text == "で"),
        _ => false,
    }
}
/// A long-vowel mark becomes the vowel before it: ラーメン → raamen.
fn romanize(kana: &str) -> String {
    let mut out = String::new();
    for c in kana.to_romaji().chars() {
        match (c, out.chars().last()) {
            ('-', Some(v @ ('a' | 'e' | 'i' | 'o' | 'u'))) => out.push(v),
            ('-', _) => {}
            _ => out.push(c),
        }
    }
    out
}

fn read(tokens: Vec<Token>) -> Option<Reading> {
    if !tokens.iter().any(|t| japanese(&t.text)) {
        return None;
    }
    let mut groups: Vec<Vec<Token>> = vec![];
    for t in tokens {
        match groups.last_mut() {
            Some(g) if japanese(&t.text) && joins(&t) => g.push(t),
            _ => groups.push(vec![t]),
        }
    }
    let mut pieces: Vec<(String, String, bool)> = groups
        .iter()
        .map(|g| {
            let text: String = g.iter().map(|t| t.text.as_str()).collect();
            // These particles are not read as they are written.
            let particle = match (g.len(), g[0].kind.as_str(), g[0].text.as_str()) {
                (1, "助詞", "は") => "wa",
                (1, "助詞", "へ") => "e",
                (1, "助詞", "を") => "o",
                _ => "",
            };
            let sounds: Option<String> = g
                .iter()
                .map(|t| match t.reading.as_str() {
                    "" | "*" => t.text.chars().all(kana).then(|| t.text.clone()),
                    r => Some(r.to_owned()),
                })
                .collect();
            let romaji = if !japanese(&text) {
                String::new()
            } else if particle.is_empty() {
                sounds.map(|s| romanize(&s)).unwrap_or_default()
            } else {
                particle.to_owned()
            };
            (text, romaji, false)
        })
        .collect();
    for i in 1..pieces.len() {
        let word = !pieces[i].1.is_empty() || pieces[i].0.starts_with(char::is_alphanumeric);
        pieces[i - 1].2 = word && !pieces[i - 1].1.is_empty();
    }
    let mut line = String::new();
    for (text, romaji, _) in &pieces {
        let part = if romaji.is_empty() { text.trim() } else { romaji };
        if part.is_empty() {
            continue;
        }
        if !line.is_empty() && !part.starts_with(['、', '。', '，', '．', ',', '.', '!', '?', '！', '？', '…', ')', '」', '』']) {
            line.push(' ');
        }
        line.push_str(part);
    }
    Some(Reading { pieces, line })
}

/// The dictionary `build.rs` made, read in place from the program file.
fn dictionary() -> LinderaResult<Dictionary> {
    macro_rules! file {
        ($name:literal) => {
            &include_bytes!(concat!(env!("OUT_DIR"), "/ipadic/", $name))[..]
        };
    }
    let words = PrefixDictionary::load(file!("dict.trie"), file!("dict.valsidx"), file!("dict.vals"), file!("short.wordsidx"), file!("short.words"))?;
    Ok(Dictionary {
        prefix_dictionary: Arc::new(words),
        connection_cost_matrix: Arc::new(ConnectionCostMatrix::load(file!("matrix.mtx"))?),
        character_definition: Arc::new(CharacterDefinition::load(file!("char_def.bin"))?),
        unknown_dictionary: Arc::new(UnknownDictionary::load(file!("unk.bin"))?),
        metadata: Arc::new(Metadata::load(file!("metadata.json"))?),
    })
}

/// Reads each line; none for a line with no Japanese. The dictionary is only open meanwhile.
pub fn read_lines(lines: &[String]) -> Option<Vec<Option<Reading>>> {
    let segmenter = Segmenter::new(Mode::Normal, dictionary().ok()?, None);
    let read = |line: &String| {
        if !japanese(line) {
            return None;
        }
        let tokens = segmenter.segment(Cow::Borrowed(line)).ok()?;
        let token = |mut t: lindera::token::Token| {
            let text = t.surface.to_string();
            let d = t.details();
            let at = |i: usize| d.get(i).map_or(String::new(), |s| (*s).to_owned());
            // As `build.rs` orders them. Words that are not in the dictionary have a `*` for the last two.
            Token { text, kind: at(0), detail: at(1), base: at(2), reading: at(3) }
        };
        read(tokens.into_iter().map(token).collect())
    };
    Some(lines.iter().map(read).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lyric_lines_are_read_word_by_word() {
        let expected = [
            ("雨ならば傘をさしたでしょう", "ame nara ba kasa o sashita deshou"),
            ("駅で友達のことを待つ", "eki de tomodachi no koto o matsu"),
            ("帰ってきた", "kaette kita"),
            ("古い本を探しに行くように", "furui hon o sagashi ni iku you ni"),
            ("私はラーメンへ行った", "watashi wa raamen e itta"),
            ("Melonみたいに、甘い", "Melon mitai ni、 amai"),
        ];
        let lines: Vec<String> = expected.iter().map(|e| e.0.to_owned()).collect();
        let read = read_lines(&lines).unwrap();
        for ((text, romaji), r) in expected.iter().zip(&read) {
            let r = r.as_ref().unwrap();
            assert_eq!(r.line, *romaji, "{text}");
            assert_eq!(r.pieces.iter().map(|p| p.0.as_str()).collect::<String>(), *text);
        }
    }

    #[test]
    fn romaji_is_told_from_other_lyrics() {
        let is = |t: &str| is_romaji(&t.lines().map(str::to_owned).collect::<Vec<_>>());
        assert!(is("Rain - Someone\nAme naraba kasa wo sashita deshou\nEki de tomodachi no koto wo matte iru\nFurui hon wo sagashi ni iku you ni"));
        assert!(!is("If it rains I will open my umbrella by the door\nWaiting at the station for a friend of mine"));
        assert!(!is("雨ならば傘をさしたでしょう"));
        assert!(!is("La la la"));
    }

    #[test]
    fn other_languages_are_left_alone() {
        let lines = |l: &[&str]| l.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        assert!(!is_japanese(&lines(&["你好"])));
        assert!(is_japanese(&lines(&["ok", "すき"])));
        assert_eq!(read_lines(&lines(&["Just English"])), Some(vec![None]));
    }
}
