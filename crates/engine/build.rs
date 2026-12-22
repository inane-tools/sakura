//! Makes the Japanese dictionary for romanized lyrics: IPADIC, with only what `romaji.rs` reads of each word.
//! That takes it from 47 MB to a fraction, and it is used straight from the program file, without unpacking.
use lindera_dictionary::assets::{ArchiveLayout, FetchParams, build_embedded_dictionary};
use std::collections::HashMap;
use std::path::PathBuf;

fn main() {
    // The builder reads `metadata.json` here, and leaves its files in `OUT_DIR`. As lindera-ipadic does it.
    let source = FetchParams {
        file_name: "mecab-ipadic-2.7.0-20250920.tar.gz",
        input_dir: "mecab-ipadic-2.7.0-20250920",
        archive_layout: ArchiveLayout::TopDirectory,
        src_subdir: None,
        output_dir: "ipadic",
        dummy_input: "テスト,0,0,-1000,名詞,固有名詞,一般,*,*,*,*,*,*\n",
        download_urls: &["https://Lindera.dev/mecab-ipadic-2.7.0-20250920.tar.gz"],
        sha256: "a7ba9f645ffe7094e56ae1c4a81d100df8fbb1e28bbe1792622e9728e162db3d",
    };
    build_embedded_dictionary(true, source).expect("the Japanese dictionary could not be built");

    let folder = PathBuf::from(std::env::var_os("OUT_DIR").expect("set by cargo")).join("ipadic");
    let read = |name: &str| std::fs::read(folder.join(name)).expect("the dictionary is there");
    let (index, words) = (read("dict.wordsidx"), read("dict.words"));
    let number = |at: usize| u32::from_le_bytes(words[at..at + 4].try_into().expect("four bytes")) as usize;
    // The index says where each word's text starts, so words that read the same can share one.
    let (mut new_index, mut new_words, mut known) = (Vec::with_capacity(index.len()), vec![], HashMap::new());
    for at in index.as_chunks().0.iter().map(|b| u32::from_le_bytes(*b) as usize) {
        let text = std::str::from_utf8(&words[at + 4..at + 4 + number(at)]).expect("the dictionary is text");
        let field = |i: usize| text.split('\0').nth(i).unwrap_or("");
        let kind = field(0);
        // Only told apart for the copula.
        let base = if kind == "助動詞" { field(6) } else { "" };
        let short = [kind, field(1), base, field(7)].join("\0");
        let place = *known.entry(short).or_insert_with_key(|short| {
            let place = new_words.len() as u32;
            new_words.extend((short.len() as u32).to_le_bytes());
            new_words.extend(short.as_bytes());
            place
        });
        new_index.extend(place.to_le_bytes());
    }
    std::fs::write(folder.join("short.wordsidx"), new_index).expect("the dictionary can be written");
    std::fs::write(folder.join("short.words"), new_words).expect("the dictionary can be written");
}
