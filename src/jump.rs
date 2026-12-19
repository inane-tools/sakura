//! The taskbar button's right-click list: pinned and recent playlists (Windows).
use crate::covers::addresses;
use crate::instance::OPEN;
use crate::link::is_id;
use engine::client::Client;
use image::imageops::FilterType;
use std::collections::HashSet;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use windows::Win32::Storage::EnhancedStorage::PKEY_Title;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize};
use windows::Win32::UI::Shell::Common::{IObjectArray, IObjectCollection};
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use windows::Win32::UI::Shell::{DestinationList, EnumerableObjectCollection, ICustomDestinationList, IShellLinkW, ShellLink};
use windows::core::{HSTRING, Interface, Result};

/// Windows shows ten or so; more only help after some were removed.
const MOST: usize = 24;
const ICON: u32 = 64;

#[derive(Clone, PartialEq, Default)]
pub struct Shortcut {
    pub id: String,
    pub title: String,
    pub art: String,
}

/// Which of them to show: each once, none the user took off the list, and no more than there is room for.
fn pick(groups: [Vec<Shortcut>; 2], removed: &HashSet<String>, room: usize) -> [Vec<Shortcut>; 2] {
    let (mut seen, mut left) = (removed.clone(), room.min(MOST));
    groups.map(|g| {
        let fits = |s: &Shortcut| {
            let ok = left > 0 && is_id(&s.id) && seen.insert(s.id.clone());
            left -= usize::from(ok);
            ok
        };
        g.into_iter().filter(fits).collect()
    })
}

/// A PNG in an icon file, which Windows has read since Vista.
fn icon_file(png: &[u8]) -> Vec<u8> {
    let mut f = vec![0, 0, 1, 0, 1, 0, ICON as u8, ICON as u8, 0, 0, 1, 0, 32, 0];
    f.extend((png.len() as u32).to_le_bytes());
    f.extend(22_u32.to_le_bytes());
    f.extend(png);
    f
}
/// The playlist's cover as an icon, made once.
fn icon(client: &Client, folder: &Path, art: &str) -> Option<PathBuf> {
    let mut hash = DefaultHasher::new();
    art.hash(&mut hash);
    let file = folder.join(format!("{:016x}.ico", hash.finish()));
    if file.exists() {
        return Some(file);
    }
    if !crate::covers::is_web(art) {
        return None;
    }
    let bytes = addresses(art, 96).iter().find_map(|url| client.bytes(url).ok())?;
    let picture = image::load_from_memory(&bytes).ok()?.resize_to_fill(ICON, ICON, FilterType::CatmullRom).to_rgba8();
    let mut png = std::io::Cursor::new(vec![]);
    picture.write_to(&mut png, image::ImageFormat::Png).ok()?;
    std::fs::create_dir_all(folder).ok()?;
    engine::store::write(&file, &icon_file(png.get_ref())).ok()?;
    Some(file)
}

fn link(s: &Shortcut, exe: &Path, icon: Option<&Path>) -> Result<IShellLinkW> {
    let title: String = if s.title.is_empty() { "Playlist".into() } else { s.title.chars().take(128).collect() };
    // SAFETY: plain COM calls on this thread, which has COM running.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(&HSTRING::from(exe))?;
        link.SetArguments(&HSTRING::from(format!("{OPEN}{}", s.id)))?;
        link.SetDescription(&HSTRING::from(format!("Open {title}")))?;
        link.SetIconLocation(&HSTRING::from(icon.unwrap_or(exe)), 0)?;
        let values: IPropertyStore = link.cast()?;
        values.SetValue(&PKEY_Title, &PROPVARIANT::from(title.as_str()))?;
        values.Commit()?;
        Ok(link)
    }
}
/// The playlists that the user took off the list since it was last written.
fn removed(list: &IObjectArray) -> HashSet<String> {
    // SAFETY: as above; the text buffer outlives the call.
    unsafe {
        let each = (0..list.GetCount().unwrap_or(0)).filter_map(|i| {
            let link: IShellLinkW = list.GetAt(i).ok()?;
            let mut text = [0_u16; 1024];
            link.GetArguments(&mut text).ok()?;
            let text = String::from_utf16_lossy(text.split(|c| *c == 0).next()?);
            Some(text.split(OPEN).nth(1)?.split(['"', ' ']).next()?.to_owned())
        });
        each.collect()
    }
}
fn write(app: &str, exe: &Path, groups: [Vec<Shortcut>; 2], icon: impl Fn(&str) -> Option<PathBuf>) -> Result<[usize; 2]> {
    // SAFETY: as above.
    unsafe {
        let list: ICustomDestinationList = CoCreateInstance(&DestinationList, None, CLSCTX_INPROC_SERVER)?;
        list.SetAppID(&HSTRING::from(app))?;
        if groups.iter().all(Vec::is_empty) {
            _ = list.DeleteList(&HSTRING::from(app));
            return Ok([0; 2]);
        }
        let mut room = 0;
        let gone: IObjectArray = list.BeginList(&mut room)?;
        let groups = pick(groups, &removed(&gone), room as usize);
        for (name, group) in ["Pinned playlists", "Recent playlists"].iter().zip(&groups) {
            if group.is_empty() {
                continue;
            }
            let items: IObjectCollection = CoCreateInstance(&EnumerableObjectCollection, None, CLSCTX_INPROC_SERVER)?;
            for s in group {
                items.AddObject(&link(s, exe, icon(&s.art).as_deref())?)?;
            }
            list.AppendCategory(&HSTRING::from(*name), &items)?;
        }
        list.CommitList()?;
        Ok(groups.map(|g| g.len()))
    }
}

/// Writes the list on a thread of its own: pinned playlists, then recent ones. Says why if Windows refuses.
pub fn show(app: &'static str, groups: [Vec<Shortcut>; 2], client: &Client, folder: &Path) -> std::result::Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    with_com(|| write(app, &exe, groups, |art| icon(client, folder, art))).map(drop).map_err(|e| e.to_string())
}
fn with_com<T>(work: impl FnOnce() -> Result<T>) -> Result<T> {
    // SAFETY: paired with the call below on the same thread.
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.ok()?;
    let done = work();
    // SAFETY: as above; everything COM made in `work` is gone.
    unsafe { CoUninitialize() };
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    fn some(ids: &[&str]) -> Vec<Shortcut> {
        ids.iter().map(|i| Shortcut { id: (*i).into(), title: format!("List {i}"), art: String::new() }).collect()
    }
    fn ids(g: &[Vec<Shortcut>; 2]) -> [Vec<&str>; 2] {
        [0, 1].map(|i| g[i].iter().map(|s| s.id.as_str()).collect())
    }

    #[test]
    fn shows_each_playlist_once() {
        let groups = || [some(&["a", "b", "x y"]), some(&["b", "c", "d", "e"])];
        assert_eq!(ids(&pick(groups(), &HashSet::from(["c".to_owned()]), 10)), [vec!["a", "b"], vec!["d", "e"]]);
        assert_eq!(ids(&pick(groups(), &HashSet::new(), 3)), [vec!["a", "b"], vec!["c"]]);
    }

    #[test]
    fn icons_are_readable() {
        let mut png = std::io::Cursor::new(vec![]);
        image::RgbaImage::new(ICON, ICON).write_to(&mut png, image::ImageFormat::Png).unwrap();
        let file = icon_file(png.get_ref());
        assert_eq!(file[..4], [0, 0, 1, 0]);
        assert_eq!(file[22..30], [0x89, b'P', b'N', b'G', 13, 10, 26, 10]);
        assert_eq!(file.len(), 22 + png.get_ref().len());
    }

    /// Written for an app that doesn't exist, so the real list is left alone.
    #[test]
    fn windows_takes_the_list() {
        let exe = std::env::current_exe().unwrap();
        let app = "tools.inane.sakura.test";
        let done = std::thread::spawn(move || {
            let full = with_com(|| write(app, &exe, [some(&["VLa"]), some(&["VLb", "VLc"])], |_| None));
            let empty = with_com(|| write(app, &exe, Default::default(), |_| None));
            (full, empty)
        });
        let (full, empty) = done.join().unwrap();
        assert_eq!((full.unwrap(), empty.unwrap()), ([1, 2], [0, 0]));
    }
}
