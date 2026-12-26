//! Installing for this user only, without a separate installer (Windows).
//!
//! The program is a single file. Named `…setup….exe` it copies itself to the programs folder, adds shortcuts
//! and an entry under Installed apps, and starts the copy. The same file updates an older copy.
use crate::app::{APP_ID, APP_NAME};
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IPersistFile, STGM_READ};
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use windows::Win32::UI::Shell::{FOLDERID_Desktop, FOLDERID_Programs, IShellLinkW, KNOWN_FOLDER_FLAG, SHGetKnownFolderPath, ShellLink};
use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_ICONQUESTION, MB_OK, MB_SETFOREGROUND, MB_YESNO, MESSAGEBOX_RESULT, MESSAGEBOX_STYLE, MessageBoxW};
use windows::core::{GUID, HSTRING, Interface};

pub const REMOVE: &str = "--uninstall";
/// After `REMOVE`: without asking.
const QUIET: &str = "--quiet";
const PROGRAM: &str = "cherry.exe";
/// The setup file's own icon in it, by name: Explorer shows named icons before numbered ones. The installed copy loses it.
pub const SETUP_ICON: &str = "SETUP";
/// Where Windows looks for installed apps.
const LISTED: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall";
/// How long an open copy gets to save and close.
const PATIENCE: Duration = Duration::from_secs(30);

const PUBLISHER: &str = "muimi";

type Done<T = ()> = Result<T, String>;

/// Everything outside the program's own folder that is touched.
struct Place {
    folder: PathBuf,
    menu: PathBuf,
    desktop: PathBuf,
    key: String,
}
impl Place {
    fn real() -> Option<Place> {
        // For trying it out: everything goes into this folder, and nothing real is touched.
        if let Some(root) = std::env::var_os("SAKURA_INSTALL").map(PathBuf::from).filter(|p| p.is_absolute()) {
            return Some(Place { folder: root.join(APP_NAME), menu: root.join("menu.lnk"), desktop: root.join("desktop.lnk"), key: format!(r"Software\{APP_ID}.try") });
        }
        let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).filter(|p| p.is_absolute())?;
        let folder = local.join("Programs").join(PUBLISHER).join(APP_NAME);
        let program = folder.join(PROGRAM);
        Some(Place {
            // Not right in "Programs": the Electron app is in "cherry" there, which Windows takes for the same name.
            folder,
            menu: link_in(&known(&FOLDERID_Programs)?, &program),
            desktop: link_in(&known(&FOLDERID_Desktop)?, &program),
            key: format!(r"{LISTED}\{APP_ID}"),
        })
    }
    fn program(&self) -> PathBuf {
        self.folder.join(PROGRAM)
    }
}
/// The shortcut to the program in a folder, made or still to be made. The Electron app's has the same name and stays.
fn link_in(folder: &Path, program: &Path) -> PathBuf {
    let (usual, other) = (folder.join(format!("{APP_NAME}.lnk")), folder.join(format!("{APP_NAME} Sakura.lnk")));
    // One file can have two paths: Windows also has short names, such as `RUNNER~1`.
    let same = |p: PathBuf| p.as_os_str().eq_ignore_ascii_case(program) || p.canonicalize().is_ok_and(|p| program.canonicalize().is_ok_and(|q| p == q));
    if other.exists() || usual.exists() && !target(&usual).is_ok_and(same) { other } else { usual }
}
fn known(id: &GUID) -> Option<PathBuf> {
    // SAFETY: the text is copied, then freed once, as the function asks.
    unsafe {
        let text = SHGetKnownFolderPath(id, KNOWN_FOLDER_FLAG(0), None).ok()?;
        let path = text.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(text.0.cast()));
        path
    }
}

/// Whether this copy was put here by the installer, and can be replaced by the next one.
pub fn installed() -> bool {
    let same = |p: PathBuf| p.canonicalize().ok();
    Place::real().and_then(|p| same(p.program())).is_some_and(|p| std::env::current_exe().ok().and_then(same) == Some(p))
}

/// Installs or removes if this start is for that. `true` if there is nothing more to do.
pub fn run() -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    let name = exe.file_stem().unwrap_or_default().to_string_lossy().to_lowercase();
    let done = if std::env::args().nth(1).as_deref() == Some(REMOVE) {
        // Only an installed copy removes anything.
        if !installed() {
            return true;
        }
        let question = format!("Remove {APP_NAME}?\n\nYour settings and sign-in stay on this computer.");
        let quiet = std::env::args().nth(2).as_deref() == Some(QUIET);
        if !quiet && say(&question, MB_YESNO | MB_ICONQUESTION) != MESSAGEBOX_RESULT(6) {
            return true;
        }
        Place::real().ok_or("The programs folder was not found.".to_owned()).and_then(|p| {
            remove(&p, close_open_copies)?;
            vanish(&p)
        })
    } else if name.contains("setup") {
        Place::real().ok_or("The programs folder was not found.".to_owned()).and_then(|p| {
            install(&p, &exe, close_open_copies)?;
            if std::env::var_os("SAKURA_INSTALL").is_none() {
                remove_before();
            }
            std::process::Command::new(p.program()).spawn().map(drop).map_err(|e| format!("The installed copy could not be started. ({e})"))
        })
    } else {
        return false;
    };
    if let Err(why) = done {
        say(&why, MB_OK | MB_ICONERROR);
    }
    true
}
fn say(text: &str, look: MESSAGEBOX_STYLE) -> MESSAGEBOX_RESULT {
    // SAFETY: both texts outlive the call.
    unsafe { MessageBoxW(None, &HSTRING::from(text), &HSTRING::from(APP_NAME), look | MB_SETFOREGROUND) }
}
fn close_open_copies() {
    crate::instance::knock(crate::instance::QUIT);
}

/// Takes away an installed release candidate, which was called Sakura. Its settings are taken over at the first start.
/// Whatever can't be removed stays, as the new one works all the same.
fn remove_before() {
    if let Some(old) = engine::store::before() {
        crate::instance::close_before(&old);
    }
    let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).filter(|p| p.is_absolute()) else { return };
    let folder = local.join("Programs").join("Sakura");
    if free(&folder.join("sakura.exe"), || {}, Duration::from_secs(10)).is_err() {
        return;
    }
    _ = std::fs::remove_dir(&folder);
    for place in [&FOLDERID_Programs, &FOLDERID_Desktop] {
        _ = known(place).map(|p| std::fs::remove_file(p.join("Sakura.lnk")));
    }
    _ = windows_registry::CURRENT_USER.remove_tree(format!(r"{LISTED}\tools.inane.sakura"));
}

/// Takes the setup file's icon out of a copy of it, so that the program's own is shown.
fn drop_setup_icon(file: &Path) -> windows::core::Result<()> {
    use windows::Win32::System::LibraryLoader::{BeginUpdateResourceW, EndUpdateResourceW, UpdateResourceW};
    use windows::Win32::UI::WindowsAndMessaging::RT_GROUP_ICON;
    // SAFETY: plain calls with texts that outlive them. The update is ended once.
    unsafe {
        let update = BeginUpdateResourceW(&HSTRING::from(file), false)?;
        let dropped = UpdateResourceW(update, RT_GROUP_ICON, &HSTRING::from(SETUP_ICON), 0x0409, None, 0);
        EndUpdateResourceW(update, dropped.is_err())?;
        dropped
    }
}

/// Waits for a program file to be free, then deletes it. Windows keeps the files of running programs.
fn free(file: &Path, close: impl Fn(), patience: Duration) -> Done {
    let started = Instant::now();
    let mut asked = false;
    loop {
        match std::fs::remove_file(file) {
            Ok(()) => return Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(_) if started.elapsed() < patience => {
                if !std::mem::replace(&mut asked, true) {
                    close();
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            Err(e) => return Err(format!("{APP_NAME} is still open. Quit it and try again. ({e})")),
        }
    }
}

fn install(place: &Place, from: &Path, close: impl Fn()) -> Done {
    let cant = |e: std::io::Error| format!("{APP_NAME} could not be installed. ({e})");
    let program = place.program();
    let update = program.exists();
    std::fs::create_dir_all(&place.folder).map_err(cant)?;
    // Copied in full before the old one goes, so a full disk doesn't leave the user without either.
    let fresh = place.folder.join("cherry.new");
    std::fs::copy(from, &fresh).map_err(cant)?;
    if drop_setup_icon(&fresh).is_err() {
        // Only looks: the program is the same with it. A failure may have left half a file, though.
        std::fs::copy(from, &fresh).map_err(cant)?;
    }
    if let Err(e) = free(&program, close, PATIENCE) {
        _ = std::fs::remove_file(&fresh);
        return Err(e);
    }
    std::fs::rename(&fresh, &program).map_err(cant)?;
    shortcut(&place.menu, &program).map_err(|e| format!("The shortcut could not be made. ({e})"))?;
    // One the user deleted stays deleted.
    if !update {
        _ = shortcut(&place.desktop, &program);
    }
    list(place).map_err(|e| format!("{APP_NAME} could not be added to the installed apps. ({e})"))
}
/// The entry under Installed apps.
fn list(place: &Place) -> windows::core::Result<()> {
    let program = place.program();
    let path = program.display();
    let key = windows_registry::CURRENT_USER.create(&place.key)?;
    key.set_string("DisplayName", APP_NAME)?;
    key.set_string("DisplayVersion", env!("CARGO_PKG_VERSION"))?;
    key.set_string("Publisher", PUBLISHER)?;
    key.set_string("DisplayIcon", format!("{path},0"))?;
    key.set_string("InstallLocation", place.folder.display().to_string())?;
    key.set_string("UninstallString", format!("\"{path}\" {REMOVE}"))?;
    key.set_string("QuietUninstallString", format!("\"{path}\" {REMOVE} {QUIET}"))?;
    key.set_u32("EstimatedSize", std::fs::metadata(&program).map_or(0, |m| (m.len() >> 10) as u32))?;
    key.set_u32("NoModify", 1)?;
    key.set_u32("NoRepair", 1)
}
/// What a shortcut opens.
fn target(file: &Path) -> windows::core::Result<PathBuf> {
    // SAFETY: plain COM calls on this thread, between a matching start and end. The text is read up to its end.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let read = || {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            link.cast::<IPersistFile>()?.Load(&HSTRING::from(file), STGM_READ)?;
            let mut text = [0; 1024];
            link.GetPath(&mut text, std::ptr::null_mut(), 0)?;
            let end = text.iter().position(|c| *c == 0).unwrap_or(text.len());
            Ok(PathBuf::from(OsString::from_wide(&text[..end])))
        };
        let done = read();
        CoUninitialize();
        done
    }
}
fn shortcut(file: &Path, program: &Path) -> windows::core::Result<()> {
    // SAFETY: plain COM calls on this thread, between a matching start and end.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let make = || {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            link.SetPath(&HSTRING::from(program))?;
            if let Some(folder) = program.parent() {
                link.SetWorkingDirectory(&HSTRING::from(folder))?;
            }
            // Makes a pinned shortcut and the running window one taskbar button.
            let values: IPropertyStore = link.cast()?;
            values.SetValue(&PKEY_AppUserModel_ID, &PROPVARIANT::from(APP_ID))?;
            values.Commit()?;
            link.cast::<IPersistFile>()?.Save(&HSTRING::from(file), true)
        };
        let done = make();
        CoUninitialize();
        done
    }
}

/// Takes away all but the program file, which can't delete itself while it runs.
fn remove(place: &Place, close: impl Fn()) -> Done {
    close();
    for file in [&place.menu, &place.desktop, &place.folder.join("cherry.new")] {
        match std::fs::remove_file(file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(format!("{} could not be removed. ({e})", file.display())),
            _ => {}
        }
    }
    windows_registry::CURRENT_USER.remove_tree(&place.key).map_err(|e| format!("The entry in the installed apps could not be removed. ({e})"))
}
/// Deletes the program file a moment after this process ends, and its folder if nothing else is in it.
fn vanish(place: &Place) -> Done {
    use std::os::windows::process::CommandExt;
    const NO_WINDOW: u32 = 0x0800_0000;
    let mut line = OsString::from("/d /c \"(for /l %i in (1,1,30) do @if exist \"");
    line.push(place.program());
    line.push("\" (del /q \"");
    line.push(place.program());
    line.push("\" 2>nul & ping -n 2 127.0.0.1 >nul)) & rmdir \"");
    line.push(&place.folder);
    // The publisher's folder as well, if that was the last program in it.
    line.push("\" & rmdir \"");
    line.push(place.folder.parent().unwrap_or(&place.folder));
    line.push("\"\"");
    let mut shell = std::process::Command::new("cmd.exe");
    shell.raw_arg(line).current_dir(std::env::temp_dir()).creation_flags(NO_WINDOW);
    shell.spawn().map(drop).map_err(|e| format!("The program file could not be removed. ({e})"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Everything goes to a folder and a registry key of the test's own.
    fn try_place(name: &str) -> (PathBuf, Place) {
        let root = std::env::temp_dir().join(format!("cherry setup {name} {}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let place = Place {
            folder: root.join("Programs").join("Try It"),
            menu: root.join("menu.lnk"),
            desktop: root.join("desktop.lnk"),
            key: format!(r"Software\cherry-test-{name}-{}", std::process::id()),
        };
        (root, place)
    }

    #[test]
    fn installs_updates_and_removes() {
        let (root, place) = try_place("all");
        let (one, two) = (root.join("one"), root.join("two"));
        std::fs::write(&one, "one").unwrap();
        std::fs::write(&two, "two!").unwrap();
        install(&place, &one, || {}).unwrap();
        assert_eq!(std::fs::read_to_string(place.program()).unwrap(), "one");
        assert!(place.menu.exists() && place.desktop.exists());
        let entry = |name: &str| windows_registry::CURRENT_USER.open(&place.key).unwrap().get_string(name).unwrap();
        assert_eq!(entry("UninstallString"), format!("\"{}\" --uninstall", place.program().display()));

        // An update leaves a desktop without the shortcut as it is.
        std::fs::remove_file(&place.desktop).unwrap();
        install(&place, &two, || {}).unwrap();
        assert_eq!(std::fs::read_to_string(place.program()).unwrap(), "two!");
        assert!(!place.desktop.exists() && !place.folder.join("cherry.new").exists());

        remove(&place, || {}).unwrap();
        assert!(!place.menu.exists() && windows_registry::CURRENT_USER.open(&place.key).is_err());
        vanish(&place).unwrap();
        let started = Instant::now();
        while place.folder.exists() && started.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(!place.folder.exists(), "the program was left behind");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn another_programs_shortcut_is_left_alone() {
        let (root, _) = try_place("links");
        let (ours, theirs) = (root.join("ours.exe"), root.join("theirs.exe"));
        std::fs::write(&ours, "").unwrap();
        std::fs::write(&theirs, "").unwrap();
        let (usual, other) = (root.join("Cherry.lnk"), root.join("Cherry Sakura.lnk"));
        assert_eq!(link_in(&root, &ours), usual);
        shortcut(&usual, &ours).unwrap();
        assert_eq!(link_in(&root, &ours), usual);
        shortcut(&usual, &theirs).unwrap();
        assert_eq!(link_in(&root, &ours), other);
        // Once made, it is the one to take away, whatever became of the other.
        shortcut(&other, &ours).unwrap();
        std::fs::remove_file(&usual).unwrap();
        assert_eq!(link_in(&root, &ours), other);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn an_open_copy_is_asked_to_close_once() {
        let (root, place) = try_place("open");
        std::fs::create_dir_all(&place.folder).unwrap();
        let cmd = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join(r"System32\ping.exe");
        std::fs::copy(cmd, place.program()).unwrap();
        // A program that runs until it is told to stop.
        let quiet = std::process::Stdio::null;
        let running = std::process::Command::new(place.program()).args(["-n", "60", "127.0.0.1"]).stdout(quiet()).spawn().unwrap();
        let (running, asked) = (std::cell::RefCell::new(running), std::cell::Cell::new(0));
        assert!(free(&place.program(), || {}, Duration::from_millis(200)).is_err(), "a running program was deleted");
        free(&place.program(), || (asked.set(asked.get() + 1), running.borrow_mut().kill().unwrap()).1, Duration::from_secs(10)).unwrap();
        running.borrow_mut().wait().unwrap();
        assert_eq!(asked.get(), 1);
        std::fs::remove_dir_all(root).unwrap();
    }
}
