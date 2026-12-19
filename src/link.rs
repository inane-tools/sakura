//! YouTube links pasted into the search.

#[derive(Clone, Debug, PartialEq)]
pub enum Link {
    Song(String),
    Playlist(String),
}

/// Ids are letters, digits, `-` and `_`.
pub fn is_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 256 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// What a link to YouTube points at; none for ordinary words.
pub fn parse(text: &str) -> Option<Link> {
    let text = text.trim();
    if text.contains(char::is_whitespace) {
        return None;
    }
    let rest = text.strip_prefix("https://").or_else(|| text.strip_prefix("http://")).unwrap_or(text);
    let rest = rest.split('#').next()?;
    let (place, query) = rest.split_once('?').unwrap_or((rest, ""));
    let (host, path) = place.split_once('/').unwrap_or((place, ""));
    let host = host.to_ascii_lowercase();
    let song = |id: &str| is_id(id).then(|| Link::Song(id.to_owned()));
    let mut parts = path.split('/');
    let first = parts.next().unwrap_or_default();
    match host.as_str() {
        "youtu.be" => return song(first),
        "youtube.com" | "www.youtube.com" | "m.youtube.com" | "music.youtube.com" => {}
        _ => return None,
    }
    if matches!(first, "shorts" | "embed" | "live") {
        return song(parts.next()?);
    }
    let value = |key: &str| query.split('&').find_map(|p| p.split_once('=').filter(|p| p.0 == key)).map(|p| p.1);
    // A song in a playlist is the song.
    if let Some(id) = value("v") {
        return song(id);
    }
    let list = value("list").filter(|l| is_id(l))?;
    Some(Link::Playlist(if list.starts_with("VL") { list.to_owned() } else { format!("VL{list}") }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_every_kind_of_link() {
        for link in [
            "https://music.youtube.com/watch?v=dQw4w9WgXcQ&si=x",
            "youtube.com/watch?list=PL1&v=dQw4w9WgXcQ",
            " https://youtu.be/dQw4w9WgXcQ?t=3 ",
            "https://www.youtube.com/shorts/dQw4w9WgXcQ",
            "http://m.youtube.com/embed/dQw4w9WgXcQ#top",
        ] {
            assert_eq!(parse(link), Some(Link::Song("dQw4w9WgXcQ".into())), "{link}");
        }
        assert_eq!(parse("https://music.youtube.com/playlist?list=PL1-_"), Some(Link::Playlist("VLPL1-_".into())));
        assert_eq!(parse("https://music.youtube.com/playlist?list=VLPL1"), Some(Link::Playlist("VLPL1".into())));
        for other in ["", "never gonna", "youtube.com", "https://example.com/watch?v=abc", "https://youtube.com.example.com/watch?v=a", "youtu.be/", "youtube.com/watch?v=a%20b"] {
            assert_eq!(parse(other), None, "{other}");
        }
    }
}
