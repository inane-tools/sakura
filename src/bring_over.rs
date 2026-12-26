//! Taking over what the Electron app, Cherry 2, kept: settings, pins, folders and sign-ins. Its own files stay as they are.
use crate::app::*;
use crate::link::is_id;
use crate::mock::{self, Folder, Library};
use crate::os::SHORTEST;
use crate::state::*;
use crate::theme::Rgb;
use engine::client::Account;
use engine::electron::{self, Old};
use engine::json::Look;
use engine::model::{Link, Track};
use serde_json::Value;
use std::collections::HashSet;

/// Takes over each setting that is there and makes sense; the rest stay as they are.
fn take_settings(s: &mut Settings, old: &Value) {
    let flag = |to: &mut bool, name: &str| *to = old.at(name).as_bool().unwrap_or(*to);
    let number = |to: &mut f32, name: &str, least: f32, most: f32| {
        if let Some(n) = old.at(name).as_f64() {
            *to = (n as f32).clamp(least, most);
        }
    };
    let one_of = |name: &str, names: &[&str]| names.iter().position(|n| *n == old.text(name));

    if let Some(i) = one_of("theme", &["system", "light", "dark"]) {
        s.theme = [ThemeMode::System, ThemeMode::Light, ThemeMode::Dark][i];
    }
    match old.text("accentSource") {
        "song" => s.accent = None,
        "custom" => s.accent = Rgb::parse(old.text("accentColor")).map(Rgb::to_hex).or(s.accent.take()),
        _ => {}
    }
    flag(&mut s.gradients, "gradientsEnabled");
    flag(&mut s.tinted, "tintedBackground");
    flag(&mut s.compact_sidebar, "compactSidebar");
    if let Some(i) = one_of("sidebarSide", &["left", "right"]) {
        s.sidebar_right = i == 1;
    }
    number(&mut s.sidebar_width, "sidebarWidth", 176., 440.);
    number(&mut s.queue_width, "queueWidth", 260., 440.);
    flag(&mut s.queue_hidden, "queueCollapsed");
    flag(&mut s.window_controls, "windowControls");
    number(&mut s.zoom, "uiZoom", 0.5, 2.);
    let buttons = [
        (button::SHUFFLE, "playerShowShuffle"),
        (button::PREV, "playerShowPrev"),
        (button::NEXT, "playerShowNext"),
        (button::REPEAT, "playerShowRepeat"),
        (button::ADD, "playerShowAddToPlaylist"),
        (button::SLEEP, "playerShowSleepTimer"),
        (button::LYRICS, "playerShowLyrics"),
        (button::QUEUE, "playerShowQueue"),
        (button::VOLUME, "playerShowVolume"),
        (button::MORE, "playerShowMore"),
    ];
    for (i, name) in buttons {
        flag(&mut s.buttons[i], name);
    }
    flag(&mut s.lyrics, "lyricsEnabled");
    flag(&mut s.word_timing, "lyricsWordTiming");
    flag(&mut s.romanized, "lyricsRomanized");
    flag(&mut s.video, "videoPreferred");
    s.video_quality = match old.text("videoQuality") {
        "highest" => u32::MAX,
        "auto" => 0,
        height => height.trim_end_matches('p').parse().ok().filter(|h| (100..=9999).contains(h)).unwrap_or(s.video_quality),
    };
    flag(&mut s.video_lyrics, "videoLyrics");
    flag(&mut s.video_fit, "videoLetterboxing");
    flag(&mut s.auto_hide, "bigPlayerAutoHide");
    flag(&mut s.discord, "discordEnabled");
    s.discord_status = one_of("discordStatusDisplay", &["details", "state", "name"]).unwrap_or(s.discord_status);
    flag(&mut s.now_playing, "lastfmNowPlaying");
    number(&mut s.scrobble, "lastfmScrobblePercent", 1., 100.);
    if let Some(n) = old.at("lastfmMinDurationSeconds").as_f64() {
        // It took any number, and here there are four to choose from.
        let off = |i: &usize| (f64::from(SHORTEST[*i]) - n).abs();
        s.lastfm_min = (0..SHORTEST.len()).min_by(|a, b| off(a).total_cmp(&off(b))).unwrap_or(s.lastfm_min);
    }
    if is_id(old.text("defaultPlaylistBrowseId")) {
        s.save_in = old.text("defaultPlaylistBrowseId").to_owned();
    }
}

fn picture(url: &str) -> String {
    if crate::covers::is_web(url) { url.to_owned() } else { String::new() }
}
/// The largest of an entry's pictures.
fn largest(of: &Value) -> String {
    let all = of.list("thumbnails").iter();
    picture(all.max_by_key(|t| t.at("width").as_u64().unwrap_or(0)).map_or("", |t| t.text("url")))
}
fn person(a: &Value) -> Link {
    Link { name: a.text("name").to_owned(), id: Some(a.text("browseId").to_owned()).filter(|i| is_id(i)) }
}

impl Library {
    /// Adds a pin or recent playlist to what is known, and returns its `kind:id`.
    fn take_pin(&mut self, pin: &Value) -> Option<String> {
        let kind = if pin.text("kind").is_empty() { "playlist" } else { pin.text("kind") };
        let id = pin.text("browseId");
        let id = if kind == "song" { id.strip_prefix("song:").unwrap_or(id) } else { id };
        if !is_id(id) {
            return None;
        }
        let (id, title, art) = (id.to_owned(), pin.text("title").to_owned(), picture(pin.text("thumbnail")));
        let key = format!("{kind}:{id}");
        match kind {
            "playlist" if self.playlist(&id).is_none() => self.playlists.put(mock::Playlist { id, title, art, kind: "playlist".into(), ..Default::default() }),
            "album" if self.album(&id).is_none() => {
                let artist = pin.list("album.artists").first().map(|a| self.know_artist(&person(a))).unwrap_or_default();
                self.albums.put(mock::Album { id, title, artist, art, year: pin.text("album.year").to_owned(), ..Default::default() });
            }
            "artist" if self.artist(&id).is_none() => self.artists.put(mock::Artist { id, name: title, art, ..Default::default() }),
            "song" if self.track(&id).is_none() => {
                let t = pin.at("track");
                let album = Some(Link { name: t.text("album.name").to_owned(), id: Some(t.text("album.browseId").to_owned()).filter(|i| is_id(i)) });
                let large = largest(t);
                self.put_track(Track {
                    id,
                    title,
                    artists: t.list("artists").iter().map(person).collect(),
                    album: album.filter(|a| a.id.is_some()),
                    seconds: t.at("durationSeconds").as_f64().unwrap_or(0.) as f32,
                    art: if large.is_empty() { art } else { large },
                    video: t.at("isMusicVideo").as_bool().unwrap_or(false),
                    ..Default::default()
                });
            }
            "playlist" | "album" | "artist" | "song" => {}
            _ => return None,
        }
        Some(key)
    }
    /// The pins of the channel that was in use. Those here already stay first.
    fn take_pins(&mut self, old: &Value) {
        let channel = Some(old.text("channelPageId")).filter(|c| !c.is_empty()).unwrap_or("personal");
        // Not by path: the name could have a dot in it.
        let own = old.at("pinnedPlaylistsByChannel").get(format!("channel:{channel}")).and_then(Value::as_array);
        for pin in own.map_or_else(|| old.list("pinnedPlaylists"), Vec::as_slice) {
            if let Some(key) = self.take_pin(pin).filter(|k| !self.pins.contains(k)) {
                self.pins.push(key);
            }
        }
    }
    /// Its folders and order. A playlist already in a folder here stays in it.
    fn take_folders(&mut self, old: &Value) {
        let mut placed: HashSet<String> = self.folders.iter().flat_map(|f| f.playlists.clone()).collect();
        let mut new = vec![];
        for f in old.list("playlistFolders") {
            let (id, name) = (f.text("id"), f.text("name"));
            if id.is_empty() || name.is_empty() || self.folder(id).is_some() {
                continue;
            }
            let playlists = f.list("playlistIds").iter().filter_map(Value::as_str).filter(|p| is_id(p) && placed.insert((*p).to_owned())).map(str::to_owned).collect();
            new.push(id.to_owned());
            self.folders.push(Folder { id: id.to_owned(), name: name.to_owned(), playlists });
        }
        let known = |id: &str| self.sidebar.is_empty() || self.sidebar.iter().any(|s| s == id) || new.iter().any(|n| n == id);
        let ordered = old.list("sidebarOrder").iter().filter_map(Value::as_str).filter(|id| known(id)).map(str::to_owned);
        let missing: Vec<String> = new.iter().filter(|n| !old.list("sidebarOrder").iter().any(|o| o.as_str() == Some(n))).cloned().collect();
        let all: Vec<String> = missing.into_iter().chain(ordered).chain(self.sidebar.iter().cloned()).collect();
        let mut seen = HashSet::new();
        self.sidebar = all.into_iter().filter(|id| !placed.contains(id) && seen.insert(id.clone())).collect();
    }
}

impl Sakura {
    /// Reads the Electron app's files, and takes over what is in them.
    pub fn bring_over(&mut self, cx: &mut Cx) {
        let Some(folder) = self.electron.clone().filter(|_| !self.bringing) else { return };
        self.bringing = true;
        self.aside(
            cx,
            move || electron::read(&folder),
            |this, answer, cx| {
                this.bringing = false;
                match answer {
                    Ok(old) => this.take_over(old, cx),
                    Err(e) => this.fail("import", e),
                }
            },
        );
    }
    fn take_over(&mut self, old: Old, cx: &mut Cx) {
        let v = &old.settings;
        take_settings(&mut self.settings, v);
        if let Some(n) = v.at("volume").as_f64() {
            self.volume = n.clamp(0., 1.) as f32;
        }
        self.muted = v.at("muted").as_bool().unwrap_or(self.muted);
        self.shuffle = v.at("shuffle").as_bool().unwrap_or(self.shuffle);
        self.library_sorted = v.text("librarySort") == "alpha";
        match v.text("repeat") {
            "off" => self.repeat = Repeat::Off,
            "all" => self.repeat = Repeat::All,
            "one" => self.repeat = Repeat::One,
            _ => {}
        }
        self.lib.take_pins(v);
        self.lib.take_folders(v);
        self.collapsed.extend(v.list("collapsedFolders").iter().filter_map(Value::as_str).filter(|id| self.lib.folder(id).is_some()).map(str::to_owned));
        for p in v.list("recentPlaylists") {
            if let Some(id) = self.lib.take_pin(p).and_then(|k| k.strip_prefix("playlist:").map(str::to_owned))
                && !self.recent.contains(&id)
            {
                self.recent.push(id);
            }
        }
        self.recent.truncate(8);
        if let Some(login) = old.lastfm {
            self.take_lastfm(login, v.at("lastfmEnabled").as_bool().unwrap_or(false));
        }
        match old.account {
            Some(account) if !self.signed_in() => self.try_account(account, cx),
            _ if self.signed_in() => {
                self.notice("Your settings, pins and folders are here.");
                self.load_library(cx);
            }
            _ => self.notice("Your settings, pins and folders are here. Sign in to go on."),
        }
        // Even if the app closes before anyone has signed in.
        self.save_state(cx);
    }
    /// Signs in with the old session if YouTube still takes it.
    fn try_account(&mut self, account: Account, cx: &mut Cx) {
        self.use_account(account);
        self.gate = Some(Gate::Waiting);
        self.ask(
            cx,
            |c| c.channels(),
            |this, answer, cx| match answer {
                // Cancelled in the meantime.
                _ if this.gate != Some(Gate::Waiting) => {}
                Ok(list) if !list.is_empty() => {
                    this.keep_account(list);
                    this.gate = Some(Gate::Done);
                    Self::gate_later(Gate::Done, None, 1600, cx);
                    this.load_library(cx);
                }
                _ => {
                    this.use_account(Account::default());
                    this.gate = Some(Gate::SignIn);
                    this.notice("Your settings, pins and folders are here, but the old sign-in could not be used. Sign in again.");
                }
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn settings_that_make_sense_are_taken() {
        let mut s = Settings::default();
        let old = json!({
            "theme": "dark", "accentSource": "custom", "accentColor": "#8b5cf6", "sidebarSide": "right", "uiZoom": 9, "sidebarWidth": "wide",
            "playerShowMore": true, "playerShowQueue": false, "videoQuality": "1080p", "discordStatusDisplay": "state", "lastfmMinDurationSeconds": 40,
            "queueCollapsed": 1, "defaultPlaylistBrowseId": "VLPL1", "devToolsEnabled": true,
        });
        take_settings(&mut s, &old);
        assert!(s.theme == ThemeMode::Dark && s.accent.as_deref() == Some("#8b5cf6") && s.sidebar_right);
        assert_eq!((s.zoom, s.sidebar_width, s.queue_hidden), (2., 240., false));
        assert_eq!((s.buttons[button::MORE], s.buttons[button::QUEUE], s.buttons[button::NEXT]), (true, false, true));
        assert_eq!((s.video_quality, s.discord_status, s.lastfm_min, s.save_in.as_str()), (1080, 1, 2, "VLPL1"));
        assert!(!s.error_log);
        let before = s.clone();
        take_settings(&mut s, &json!({}));
        assert!(s == before, "nothing there, nothing changed");
    }

    #[test]
    fn pins_come_from_the_channel_in_use() {
        let mut lib = Library { pins: vec!["playlist:VLmine".into()], ..Default::default() };
        let song = json!({"videoId": "s1", "title": "Song", "artists": [{"name": "One", "browseId": "UC1"}], "thumbnails": [
            {"url": "https://i/small", "width": 60}, {"url": "https://i/large", "width": 500}], "durationSeconds": 200});
        let old = json!({"channelPageId": "7", "pinnedPlaylists": [{"browseId": "VLother", "title": "Other"}], "pinnedPlaylistsByChannel": {"channel:7": [
            {"browseId": "VLa", "title": "A", "thumbnail": "https://i/a"},
            {"kind": "song", "browseId": "song:s1", "title": "Song", "track": song},
            {"kind": "album", "browseId": "MPREb_1", "title": "Album", "album": {"artists": [{"name": "One", "browseId": "UC1"}], "year": "2001"}},
            {"kind": "artist", "browseId": "UC1", "title": "One"},
            {"kind": "odd", "browseId": "x", "title": "X"}, {"browseId": "../x", "title": "Bad"},
            {"browseId": "VLmine", "title": "Mine"}]}});
        lib.take_pins(&old);
        assert_eq!(lib.pins, ["playlist:VLmine", "playlist:VLa", "song:s1", "album:MPREb_1", "artist:UC1"]);
        assert_eq!((lib.playlist("VLa").unwrap().art.as_str(), lib.track("s1").unwrap().art.as_str()), ("https://i/a", "https://i/large"));
        assert_eq!((lib.album("MPREb_1").unwrap().artist.as_str(), lib.track("s1").unwrap().artists[0].as_str()), ("UC1", "UC1"));
    }

    #[test]
    fn folders_keep_their_order_and_place() {
        let ids = |l: &[&str]| l.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        let old = json!({"playlistFolders": [{"id": "f1", "name": "One", "playlistIds": ["VLa", "VLb"]}, {"id": "f2", "name": "Two", "playlistIds": ["VLb"]}],
            "sidebarOrder": ["VLc", "f1", "VLd"]});
        let mut lib = Library::default();
        lib.take_folders(&old);
        assert_eq!(lib.sidebar, ids(&["f2", "VLc", "f1", "VLd"]));
        assert_eq!((lib.folder("f1").unwrap().playlists.clone(), lib.folder("f2").unwrap().playlists.len()), (ids(&["VLa", "VLb"]), 0));
        // A second time changes nothing.
        lib.take_folders(&old);
        assert_eq!((lib.folders.len(), lib.sidebar.len()), (2, 4));
        // With a library loaded, what it doesn't have is left out.
        let mut lib = Library { sidebar: ids(&["VLa", "VLd", "VLe"]), ..Default::default() };
        lib.take_folders(&old);
        assert_eq!(lib.sidebar, ids(&["f2", "f1", "VLd", "VLe"]));
    }
}
