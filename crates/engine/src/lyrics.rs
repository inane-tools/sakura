//! Lyrics from LRCLIB, for songs YouTube Music has no timed ones of, and the choice between the two.
//! It is only told the title, artist, album and length, never who is asking.
use crate::model::{Line, Lyrics, Stretch, Word};
use crate::romaji::{is_japanese, is_romaji};
use regex_lite::Regex;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::LazyLock;
use std::time::Duration;
use unicode_normalization::UnicodeNormalization;
use ureq::Agent;

/// Lyrics at least this alike are taken for the same song's.
const ALIKE: f32 = 0.5;

macro_rules! pattern {
    ($text:expr) => {{
        static P: LazyLock<Regex> = LazyLock::new(|| Regex::new($text).expect("a fixed pattern"));
        &*P
    }};
}

// ---- Reading .lrc text ----

fn clock(c: &regex_lite::Captures, offset: f32) -> Option<f32> {
    let part = |i: usize| c.get(i).map_or("0", |m| m.as_str());
    let seconds: f32 = part(2).parse().ok()?;
    let whole = part(1).parse::<f32>().ok()? * 60. + seconds + format!("0.{}", part(3)).parse::<f32>().ok()?;
    (seconds < 60.).then(|| (whole + offset).max(0.))
}
fn squeeze(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Word timing from an enhanced line (`<00:12.10>Hello <00:12.60>world <00:13.20>`): each word runs
/// to the next tag, and a last tag with no word after it ends the last one. None unless it starts with a tag.
fn words(body: &str, offset: f32) -> Vec<Word> {
    let tags: Vec<_> = pattern!(r"<(\d+):(\d{2})(?:[.:](\d{1,3}))?>").captures_iter(body).filter_map(|c| Some((c.get(0)?.range(), clock(&c, offset)?))).collect();
    if tags.first().is_none_or(|t| !body[..t.0.start].trim().is_empty()) {
        return vec![];
    }
    let mut out: Vec<Word> = vec![];
    for (i, (range, at)) in tags.iter().enumerate() {
        let raw = &body[range.end..tags.get(i + 1).map_or(body.len(), |t| t.0.start)];
        if let Some(last) = out.last_mut().filter(|w| w.end.is_infinite()) {
            last.end = *at;
        }
        let text = squeeze(raw);
        if !text.is_empty() {
            let space = if raw.ends_with(char::is_whitespace) { " " } else { "" };
            out.push(Word { text: text + space, at: *at, end: f32::INFINITY });
        }
    }
    if let Some(last) = out.last_mut() {
        last.text.truncate(last.text.trim_end().len());
    }
    out
}

pub fn parse_lrc(lrc: &str) -> Option<Lyrics> {
    let offset = pattern!(r"(?i)\[offset:([+-]?\d+)\]").captures(lrc).and_then(|c| c[1].parse::<f32>().ok()).unwrap_or(0.) / 1000.;
    let mut lines: Vec<Line> = vec![];
    for row in lrc.lines() {
        let times: Vec<f32> = pattern!(r"\[(\d+):(\d{2})(?:[.:](\d{1,3}))?\]").captures_iter(row).filter_map(|c| clock(&c, offset)).collect();
        let body = pattern!(r"\[[^\]]*\]").replace_all(row, "");
        let text = squeeze(&pattern!(r"<\d+:\d{2}(?:[.:]\d{1,3})?>").replace_all(&body, ""));
        // Word tags carry absolute times, so they only fit a line sung once.
        let words = if times.len() == 1 { words(&body, offset) } else { vec![] };
        lines.extend(times.into_iter().map(|at| Line { text: text.clone(), at: Some(at), words: words.clone() }));
    }
    lines.sort_by(|a, b| a.at.partial_cmp(&b.at).unwrap_or(std::cmp::Ordering::Equal));
    for i in 0..lines.len() {
        let next = lines.get(i + 1).and_then(|l| l.at);
        if let Some(last) = lines[i].words.last_mut().filter(|w| w.end.is_infinite()) {
            last.end = next.unwrap_or(last.at + 1.).max(last.at);
        }
    }
    lines.iter().any(|l| !l.text.is_empty()).then(|| Lyrics { lines, synced: true, source: "LRCLIB".into() })
}

// ---- Telling whether lyrics are the right song's ----

fn pairs(text: &str) -> HashMap<(char, char), u32> {
    let chars: Vec<char> = squeeze(&text.nfkc().collect::<String>().to_lowercase()).chars().collect();
    let mut counts = HashMap::new();
    for w in chars.windows(2) {
        *counts.entry((w[0], w[1])).or_default() += 1;
    }
    counts
}
/// How many character pairs two texts share, from 0 (unrelated) to 1 (the same).
pub fn similarity(a: &str, b: &str) -> f32 {
    let (a, b) = (pairs(a), pairs(b));
    let total: u32 = a.values().chain(b.values()).sum();
    let shared: u32 = a.iter().map(|(p, n)| *n.min(b.get(p).unwrap_or(&0))).sum();
    if total == 0 { 0. } else { 2. * shared as f32 / total as f32 }
}
fn same_words(a: &Lyrics, b: &Lyrics) -> bool {
    let text = |l: &Lyrics| l.lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>().join("\n");
    similarity(&text(a), &text(b)) >= ALIKE
}

/// The title without what YouTube Music adds and lyrics sites leave out: "(feat. X)", " - Radio Edit".
pub fn base_title(title: &str) -> String {
    let t =
        pattern!(r"(?i)\s*[(\[][^)\]]*\b(feat|ft|with|remaster(ed)?|version|edit|mix|mono|stereo|deluxe|live|bonus|official|video|audio|lyrics?|visuali[sz]er|mv)\b[^)\]]*[)\]]")
            .replace_all(title, "");
    let t = pattern!(r"(?i)\s+-\s+.*\b(remaster(ed)?|version|edit|mix|mono|stereo|live)\b.*$").replace(&t, "");
    if t.trim().is_empty() { title.trim().to_owned() } else { t.trim().to_owned() }
}
fn plain(s: &str) -> String {
    s.nfkc().collect::<String>().to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect()
}
fn same_title(a: &str, b: &str) -> bool {
    plain(a) == plain(b) || plain(&base_title(a)) == plain(&base_title(b))
}

// ---- Asking LRCLIB ----

pub struct Song<'a> {
    pub title: &'a str,
    pub artist: &'a str,
    pub album: &'a str,
    pub seconds: f32,
}

fn entry(e: &Value) -> Option<Lyrics> {
    let text = |k: &str| e.get(k).and_then(Value::as_str).unwrap_or_default().trim();
    parse_lrc(text("syncedLyrics")).or_else(|| {
        let lines = text("plainLyrics").lines().map(|l| Line { text: l.to_owned(), ..Default::default() }).collect::<Vec<_>>();
        (!lines.is_empty()).then(|| Lyrics { lines, synced: false, source: "LRCLIB".into() })
    })
}
fn lines_of(l: &Lyrics) -> Vec<String> {
    l.lines.iter().map(|l| l.text.clone()).collect()
}
/// Same artist and length: another edit or a live version would not keep time.
fn same_recording(e: &Value, song: &Song) -> bool {
    let artist = e.get("artistName").and_then(Value::as_str).is_some_and(|a| plain(a).contains(&plain(song.artist)));
    artist && e.get("duration").and_then(Value::as_f64).is_some_and(|d| (d as f32 - song.seconds).abs() <= 2.)
}

/// `get` asks one of LRCLIB's addresses. `reference` gives YouTube Music's own lyrics, asked for only
/// when there is something to compare: a result must have its words, whatever its title says.
fn choose(song: &Song, get: impl Fn(&str, &[(&str, &str)]) -> Option<Value>, reference: impl FnOnce() -> Option<Lyrics>) -> Option<Lyrics> {
    if song.title.is_empty() || song.artist.is_empty() || song.seconds <= 0. {
        return None;
    }
    let length = song.seconds.round().to_string();
    let mut query = vec![("track_name", song.title), ("artist_name", song.artist), ("duration", &length)];
    if !song.album.is_empty() {
        query.push(("album_name", song.album));
    }
    // Japanese lyrics somebody typed in as romaji: good enough only if nobody has the Japanese.
    let mut romaji = None;
    let title = |e: &Value| e.get("trackName").and_then(Value::as_str).unwrap_or_default().to_owned();
    if let Some(e) = get("get", &query)
        && same_title(&title(&e), song.title)
        && same_recording(&e, song)
        && let Some(l) = entry(&e)
    {
        if !is_romaji(&lines_of(&l)) {
            return Some(l);
        }
        romaji = Some(l);
    }
    // The exact lookup misses titles YouTube Music decorates, so search for the plain one.
    let Some(found) = get("search", &[("track_name", &base_title(song.title)), ("artist_name", song.artist)]) else { return romaji };
    let mut found: Vec<_> = found.as_array().into_iter().flatten().filter(|e| same_recording(e, song)).filter_map(|e| Some((title(e), entry(e)?))).collect();
    if let Some(l) = romaji {
        let japanese = |f: &&(String, Lyrics)| f.1.synced >= l.synced && same_title(&f.0, song.title) && is_japanese(&lines_of(&f.1));
        return found.iter().find(japanese).map(|f| f.1.clone()).or(Some(l));
    }
    found.sort_by_key(|f| (!f.1.synced, is_romaji(&lines_of(&f.1))));
    found.truncate(5);
    if found.is_empty() {
        return None;
    }
    let reference = reference();
    found.into_iter().find(|(t, l)| reference.as_ref().map_or_else(|| same_title(t, song.title), |r| same_words(l, r))).map(|f| f.1)
}

pub fn lookup(agent: &Agent, song: &Song, reference: impl FnOnce() -> Option<Lyrics>) -> Option<Lyrics> {
    let get = |path: &str, query: &[(&str, &str)]| {
        let request = agent.get(format!("https://lrclib.net/api/{path}")).query_pairs(query.iter().copied()).header("User-Agent", "Cherry");
        let mut answer = request.config().timeout_global(Some(Duration::from_secs(8))).build().call().ok()?;
        answer.body_mut().with_config().limit(8 << 20).read_json().ok()
    };
    choose(song, get, reference)
}

/// Whether YouTube Music's own lyrics need no comparing: they are timed, and not Japanese spelt in Latin letters.
pub fn is_final(own: &Lyrics) -> bool {
    own.synced && !is_romaji(&lines_of(own))
}
/// Timed lyrics from YouTube Music, then timed ones from LRCLIB, then plain ones in the same order.
/// `more` asks LRCLIB, and is given YouTube Music's own to compare with.
pub fn best<E>(own: Result<Option<Lyrics>, E>, more: impl FnOnce(Option<&Lyrics>) -> Option<Lyrics>) -> Result<Option<Lyrics>, E> {
    if let Ok(Some(l)) = &own
        && is_final(l)
    {
        return own;
    }
    let found = more(own.as_ref().ok().and_then(Option::as_ref));
    match own {
        Ok(Some(l)) => {
            // Timed romaji only gives way to the Japanese itself.
            let better = found.filter(|f| f.synced && (!l.synced || is_japanese(&lines_of(f))));
            Ok(better.or(Some(l)))
        }
        Err(e) if found.is_none() => Err(e),
        _ => Ok(found),
    }
}

/// Moves a song's timed lyrics onto its music video. Each line moves as a whole, with the stretch it
/// starts in; those after the video's end are dropped. `None` if nothing is left to show.
pub fn onto_video(lyrics: &Lyrics, stretches: &[Stretch], length: f32) -> Option<Lyrics> {
    let first = stretches.first()?;
    if !lyrics.synced {
        return None;
    }
    let end = if length > 0. { length } else { f32::INFINITY };
    let mut lines: Vec<Line> = lyrics
        .lines
        .iter()
        .filter_map(|l| {
            let at = l.at?;
            // A part the video cut keeps the timing of what came before; an intro delays the first line too.
            let s = stretches.iter().rfind(|s| s.song <= at).unwrap_or(first);
            let shift = s.video - s.song;
            let to = (at + shift).max(0.);
            let words = l.words.iter().map(|w| Word { text: w.text.clone(), at: (w.at + shift).max(0.), end: (w.end + shift).max(0.) }).collect();
            (to < end).then(|| Line { text: l.text.clone(), at: Some(to), words })
        })
        .collect();
    lines.sort_by(|a, b| a.at.unwrap_or(0.).total_cmp(&b.at.unwrap_or(0.)));
    lines.iter().any(|l| !l.text.trim().is_empty()).then(|| Lyrics { lines, synced: true, source: lyrics.source.clone() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn near(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.001
    }

    #[test]
    fn youtubes_timed_lyrics_come_first() {
        let l = |source: &str, synced: bool, text: &str| Lyrics { lines: vec![Line { text: text.into(), at: synced.then_some(1.), words: vec![] }], synced, source: source.into() };
        let pick = |own: Result<Option<Lyrics>, ()>, other: Option<Lyrics>| best(own, |_| other).map(|l| l.map(|l| l.source));
        let (yt, lrc) = (|synced| l("YouTube", synced, "Hello there"), |synced| l("LRCLIB", synced, "Hello there"));
        assert_eq!(best::<()>(Ok(Some(yt(true))), |_| panic!("LRCLIB is not asked")).unwrap().unwrap().source, "YouTube");
        assert_eq!(pick(Ok(Some(yt(false))), Some(lrc(true))), Ok(Some("LRCLIB".into())));
        assert_eq!(pick(Ok(Some(yt(false))), Some(lrc(false))), Ok(Some("YouTube".into())));
        assert_eq!(pick(Ok(None), Some(lrc(false))), Ok(Some("LRCLIB".into())));
        assert_eq!((pick(Ok(None), None), pick(Err(()), None)), (Ok(None), Err(())));
        assert_eq!(pick(Err(()), Some(lrc(true))), Ok(Some("LRCLIB".into())));
        // Japanese typed as romaji looks further, but only for the Japanese.
        let romaji = || l("YouTube", true, "sakura no hana ga saite iru kimi to futari de aruite yuku");
        assert_eq!(pick(Ok(Some(romaji())), Some(l("LRCLIB", true, "桜の花が咲いている"))), Ok(Some("LRCLIB".into())));
        assert_eq!(pick(Ok(Some(romaji())), Some(l("LRCLIB", false, "桜の花が咲いている"))), Ok(Some("YouTube".into())));
        assert_eq!(pick(Ok(Some(romaji())), Some(lrc(true))), Ok(Some("YouTube".into())));
    }

    #[test]
    fn lrc_times_repeats_offsets_and_blank_lines() {
        let l = parse_lrc("[offset:100]\n[00:01.20][00:05.00]Repeated\n[00:03.00]\n[00:99.0]Invalid").unwrap();
        let got: Vec<_> = l.lines.iter().map(|l| (l.text.as_str(), l.at.unwrap())).collect();
        assert_eq!(got.iter().map(|g| g.0).collect::<Vec<_>>(), ["Repeated", "", "Repeated"]);
        assert!(near(got[0].1, 1.3) && near(got[1].1, 3.1) && near(got[2].1, 5.1), "{got:?}");
        assert!(l.synced && parse_lrc("Plain lyrics").is_none());
    }

    #[test]
    fn word_times_end_at_a_closing_tag_or_the_next_line() {
        let l = parse_lrc("[00:10.00]<00:10.00>Hello <00:10.50>big <00:11.00>world <00:12.00>\n[00:13.00]<00:13.00>Again <00:13.50>now\n[00:15.00]Plain [00:20.00]").unwrap();
        let words = |i: usize| l.lines[i].words.iter().map(|w| (w.text.as_str(), w.at, w.end)).collect::<Vec<_>>();
        assert_eq!(l.lines[0].text, "Hello big world");
        assert_eq!(words(0), [("Hello ", 10., 10.5), ("big ", 10.5, 11.), ("world", 11., 12.)]);
        assert_eq!(words(1), [("Again ", 13., 13.5), ("now", 13.5, 15.)]);
        assert_eq!(l.lines.len(), 4);
        assert!(words(2).is_empty());
    }

    #[test]
    fn likeness_and_plain_titles() {
        assert_eq!(similarity("Hello world", "hello  WORLD"), 1.);
        assert!(near(similarity("night", "nacht"), 0.25));
        assert_eq!(similarity("", "x"), 0.);
        for (from, to) in [
            ("Song (feat. Someone)", "Song"),
            ("Song [Remastered 2009]", "Song"),
            ("Song (Official Music Video)", "Song"),
            ("Song - Radio Edit", "Song"),
            ("Song - Remastered 2011", "Song"),
            ("Song (Part II)", "Song (Part II)"),
            ("(Feat. Nobody)", "(Feat. Nobody)"),
        ] {
            assert_eq!(base_title(from), to);
        }
    }

    #[test]
    fn another_version_of_the_song_is_refused() {
        let get = |_: &str, _: &[(&str, &str)]| Some(json!({"trackName": "Song", "artistName": "Artist", "duration": 203, "syncedLyrics": "[00:01]First"}));
        let song = |seconds| Song { title: "Song", artist: "Artist", album: "", seconds };
        assert!(choose(&song(200.), get, || None).is_none());
        assert!(choose(&song(203.), get, || None).unwrap().synced);
    }

    #[test]
    fn search_results_are_checked_against_youtubes_words() {
        let e = |title: &str, d: u32, synced: &str, plain: &str| json!({"trackName": title, "artistName": "Artist", "duration": d, "syncedLyrics": synced, "plainLyrics": plain});
        let get = |path: &str, query: &[(&str, &str)]| {
            if path == "get" {
                return None;
            }
            assert_eq!(query[0].1, "Song");
            Some(json!([e("Song", 260, "[00:01]Other words entirely", ""), e("Song", 201, "", "Hello there"), e("Song (Cover)", 200, "[00:01]Hello there\n[00:03]General", "")]))
        };
        let song = Song { title: "Song (feat. Guest)", artist: "Artist", album: "", seconds: 200. };
        let lyrics = |t: &str| Lyrics { lines: t.lines().map(|l| Line { text: l.into(), ..Default::default() }).collect(), ..Default::default() };
        // Timed lyrics win when their words fit, even under another title.
        assert!(choose(&song, get, || Some(lyrics("Hello there\nGeneral"))).unwrap().synced);
        // Without YouTube's words, only a matching title is trusted.
        assert_eq!(choose(&song, get, || None).unwrap().lines.len(), 1);
        assert!(choose(&song, get, || Some(lyrics("Never heard of it"))).is_none());
    }

    #[test]
    fn japanese_lyrics_beat_the_same_ones_in_romaji() {
        const ROMAJI: &str = "[00:01]Ame naraba kasa wo sashita deshou\n[00:06]Eki de tomodachi no koto wo matte iru";
        let e = |d: u32, synced: &str| json!({"trackName": "Rain", "artistName": "Someone", "duration": d, "syncedLyrics": synced});
        let song = Song { title: "Rain", artist: "Someone", album: "Rain", seconds: 256. };
        let pick = |others: Value| choose(&song, |path, _| Some(if path == "get" { e(256, ROMAJI) } else { others.clone() }), || None).unwrap().lines[0].text.clone();
        assert_eq!(pick(json!([e(256, ROMAJI), e(274, "[00:02]長い雨"), e(256, "[00:01]雨ならば")])), "雨ならば");
        // Another recording would not keep time, so the romaji stays.
        assert!(pick(json!([e(274, "[00:02]長い雨")])).starts_with("Ame"));
        assert!(pick(json!(null)).starts_with("Ame"));
    }

    #[test]
    fn lyrics_follow_the_video() {
        let line = |text: &str, at| Line { text: text.into(), at: Some(at), words: vec![Word { text: text.into(), at, end: at + 1. }] };
        let song = Lyrics { synced: true, source: "LRCLIB".into(), lines: vec![line("Intro", 2.), line("Verse", 10.), line("Cut", 60.), line("Chorus", 90.), line("Outro", 190.)] };
        // A 20 s intro, the song from 5 to 60 s, a skit, then the song from 90 s on.
        let map = [Stretch { song: 5., video: 20. }, Stretch { song: 90., video: 100. }];
        let times = |l: &Lyrics| l.lines.iter().map(|l| (l.at.unwrap(), l.words[0].end)).collect::<Vec<_>>();
        assert_eq!(times(&onto_video(&song, &map, 205.).unwrap()), [(17., 18.), (25., 26.), (75., 76.), (100., 101.), (200., 201.)]);
        assert_eq!(onto_video(&song, &map, 150.).unwrap().lines.len(), 4);
        assert!(onto_video(&song, &[], 205.).is_none());
        assert!(onto_video(&Lyrics { synced: false, ..song }, &map, 205.).is_none());
    }
}
