//! Updating a copy that was unpacked into a folder of the user's, such as `~/.local` (Linux). Others are left to what put
//! them there: a package manager, Flatpak, or the user.
use flate2::read::GzDecoder;
use std::convert::Infallible;
use std::io::Read;
use std::os::unix::{fs::OpenOptionsExt, process::CommandExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Asks a start to wait for the copy it replaces.
const UPDATED: &str = "--updated";
/// Both are in one folder, and replaced together.
const PROGRAMS: [&str; 2] = ["sakura-sign-in", "sakura"];
/// How long the old copy gets to save and close.
const PATIENCE: Duration = Duration::from_secs(30);

/// Whether this copy is laid out as `packaging/linux/pack.sh` packs it, in a folder that can be written to.
pub fn installed() -> bool {
    std::env::current_exe().is_ok_and(|exe| std::env::var_os("FLATPAK_ID").is_none() && ours(&exe))
}
fn ours(exe: &Path) -> bool {
    let Some(bin) = exe.parent().filter(|b| b.ends_with("bin")) else { return false };
    let entry = bin.with_file_name("share").join("applications/tools.inane.sakura.desktop");
    // Only a new file tells for sure whether a folder can be written to.
    let trial = bin.join(format!(".sakura-{}.try", std::process::id()));
    let writable = || std::fs::File::create(&trial).and_then(|_| std::fs::remove_file(&trial)).is_ok();
    exe.ends_with("sakura") && PROGRAMS.iter().all(|p| bin.join(p).is_file()) && entry.is_file() && writable()
}

/// Puts the packed version in this one's place, and has this process go on as that. `last` is done just before.
/// A new process would end with this one: desktops start programs as systemd services, which end as a whole.
pub fn update(packed: &Path, last: impl FnOnce()) -> Result<Infallible, String> {
    // Asked for first: once replaced, the system gives this copy's file another name.
    let exe = std::env::current_exe().map_err(|e| format!("The update could not be installed. ({e})"))?;
    replace(packed, exe.parent().unwrap_or(Path::new("/")))?;
    last();
    let e = std::process::Command::new(&exe).arg(UPDATED).exec();
    Err(format!("The new version is installed, but could not be started. ({e})"))
}
fn replace(packed: &Path, bin: &Path) -> Result<(), String> {
    let cant = |e: std::io::Error| format!("The update could not be installed. ({e})");
    let fresh = PROGRAMS.map(|p| bin.join(format!(".{p}.new")));
    let done = unpack(packed, &fresh).and_then(|()| {
        // In place of the old ones only when both are here in full. Running copies keep the files they were started from.
        fresh.iter().zip(PROGRAMS).try_for_each(|(from, to)| std::fs::rename(from, bin.join(to)))
    });
    if done.is_err() {
        fresh.iter().for_each(|f| _ = std::fs::remove_file(f));
    }
    done.map_err(cant)
}
/// Takes only the programs out of the pack, to where it is told. Names in the pack never say where something goes.
fn unpack(packed: &Path, to: &[PathBuf; 2]) -> std::io::Result<()> {
    let mut found = [false; 2];
    let mut pack = tar::Archive::new(GzDecoder::new(std::fs::File::open(packed)?));
    for entry in pack.entries()? {
        let mut entry = entry?;
        let path = entry.path()?.into_owned();
        let Some(i) = PROGRAMS.iter().position(|p| path.ends_with(Path::new("bin").join(p))) else { continue };
        if !entry.header().entry_type().is_file() {
            continue;
        }
        let size = entry.size();
        _ = std::fs::remove_file(&to[i]);
        let mut file = std::fs::File::options().write(true).create_new(true).mode(0o755).open(&to[i])?;
        let got = std::io::copy(&mut entry.by_ref().take(size), &mut file)?;
        file.sync_all()?;
        found[i] = got == size && size > 0;
    }
    if found == [true; 2] { Ok(()) } else { Err(std::io::Error::other("a program is missing in it")) }
}

/// The place of the only copy that runs. After an update, the old one may still be closing.
pub fn claim() -> Option<crate::instance::Door> {
    let started = Instant::now();
    loop {
        let door = crate::instance::claim();
        if door.is_some() || std::env::args().nth(1).as_deref() != Some(UPDATED) || started.elapsed() > PATIENCE {
            return door;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{Compression, write::GzEncoder};
    use std::os::unix::fs::PermissionsExt;

    fn pack(at: &Path, files: &[(&str, &str)]) {
        let mut pack = tar::Builder::new(GzEncoder::new(std::fs::File::create(at).unwrap(), Compression::fast()));
        for (name, text) in files {
            let mut head = tar::Header::new_gnu();
            head.set_size(text.len() as u64);
            head.set_mode(0o600);
            pack.append_data(&mut head, format!("Sakura-3.0.1-linux-x86_64/{name}"), text.as_bytes()).unwrap();
        }
        pack.into_inner().unwrap().finish().unwrap();
    }

    #[test]
    fn a_pack_replaces_both_programs_or_neither() {
        let root = std::env::temp_dir().join(format!("sakura-setup-{}", std::process::id()));
        let (bin, packed) = (root.join("bin"), root.join("setup.tar.gz"));
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::create_dir_all(root.join("share/applications")).unwrap();
        let read = |p: &str| std::fs::read_to_string(bin.join(p)).unwrap();
        for p in PROGRAMS {
            std::fs::write(bin.join(p), "old").unwrap();
        }
        assert!(!ours(&bin.join("sakura")), "not unpacked from a release");
        std::fs::write(root.join("share/applications/tools.inane.sakura.desktop"), "mine").unwrap();
        assert!(ours(&bin.join("sakura")));

        pack(&packed, &[("bin/sakura", "new")]);
        assert!(replace(&packed, &bin).is_err());
        assert_eq!((read("sakura").as_str(), read("sakura-sign-in").as_str()), ("old", "old"));

        pack(&packed, &[("bin/sakura", "new"), ("bin/sakura-sign-in", "new too"), ("bin/other", "x"), ("share/applications/tools.inane.sakura.desktop", "theirs")]);
        replace(&packed, &bin).unwrap();
        assert_eq!((read("sakura").as_str(), read("sakura-sign-in").as_str()), ("new", "new too"));
        assert_eq!(std::fs::metadata(bin.join("sakura")).unwrap().permissions().mode() & 0o777, 0o755);
        assert_eq!(std::fs::read_dir(&bin).unwrap().count(), 2, "nothing else is left there");
        // The menu entry may have been changed to say where the program is.
        assert_eq!(std::fs::read_to_string(root.join("share/applications/tools.inane.sakura.desktop")).unwrap(), "mine");
        std::fs::remove_dir_all(root).unwrap();
    }
}
