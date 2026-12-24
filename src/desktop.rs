//! What Linux desktops say about themselves, through the portal that they share.
use std::sync::Once;
use std::sync::atomic::{AtomicBool, Ordering};
use zbus::{OwnedVariant, Variant};

/// The settings that ask for less movement: the shared one, GNOME's and KDE's.
const ASKED: [(&str, &str); 3] =
    [("org.freedesktop.appearance", "reduced-motion"), ("org.gnome.desktop.interface", "enable-animations"), ("org.kde.kdeglobals.KDE", "AnimationDurationFactor")];

/// What one of them says. None if it means nothing here.
fn still(key: &str, value: &Variant) -> Option<bool> {
    match (key, value) {
        // Older portals wrap the value once more.
        (_, Variant::Variant(inner)) => still(key, inner),
        ("reduced-motion", Variant::U32(n)) => Some(*n == 1),
        ("enable-animations", Variant::Bool(on)) => Some(!on),
        ("AnimationDurationFactor", Variant::Str(text)) => text.parse::<f64>().ok().map(|n| n == 0.),
        ("AnimationDurationFactor", Variant::F64(n)) => Some(*n == 0.),
        _ => None,
    }
}

fn name(value: &Variant) -> Option<String> {
    match value {
        Variant::Variant(inner) => name(inner),
        Variant::Str(text) => Some(text.to_string()),
        _ => None,
    }
}

#[zbus::proxy(interface = "org.freedesktop.portal.Settings", default_service = "org.freedesktop.portal.Desktop", default_path = "/org/freedesktop/portal/desktop")]
trait Settings {
    fn read(&self, namespace: &str, key: &str) -> zbus::Result<OwnedVariant>;
    #[zbus(signal)]
    fn setting_changed(&self, namespace: &str, key: &str, value: Variant<'_>) -> zbus::Result<()>;
}

static ICONS: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
/// The name of the icon theme, as far as it is known by now.
pub fn icon_theme() -> String {
    wants_still();
    ICONS.lock().unwrap().clone()
}

static STILL: AtomicBool = AtomicBool::new(false);

/// Whether the desktop's settings turn animations off. It is asked once, and then says so itself.
pub fn wants_still() -> bool {
    static WATCH: Once = Once::new();
    WATCH.call_once(|| {
        // Without a portal nothing is known, and things move.
        std::thread::spawn(|| futures_lite::future::block_on(watch()));
    });
    STILL.load(Ordering::Relaxed)
}
async fn watch() -> zbus::Result<()> {
    use futures_lite::StreamExt;
    let bus = zbus::Connection::session().await?;
    let settings = SettingsProxy::new(&bus).await?;
    let mut changes = settings.receive_setting_changed().await?;
    let mut said = [false; 3];
    for (s, (space, key)) in said.iter_mut().zip(ASKED) {
        *s = settings.read(space, key).await.ok().and_then(|v| still(key, &v)).unwrap_or(false);
    }
    STILL.store(said.contains(&true), Ordering::Relaxed);
    let icons = ("org.gnome.desktop.interface", "icon-theme");
    if let Some(name) = settings.read(icons.0, icons.1).await.ok().and_then(|v| name(&v)) {
        *ICONS.lock().unwrap() = name;
    }
    while let Some(change) = changes.next().await {
        let Ok(c) = change.args() else { continue };
        if (c.namespace, c.key) == icons
            && let Some(name) = name(&c.value)
        {
            *ICONS.lock().unwrap() = name;
        }
        if let Some(i) = ASKED.iter().position(|a| *a == (c.namespace, c.key))
            && let Some(now) = still(c.key, &c.value)
        {
            said[i] = now;
            STILL.store(said.contains(&true), Ordering::Relaxed);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_desktop_asks_in_its_own_way() {
        assert_eq!(still("reduced-motion", &Variant::U32(1)), Some(true));
        assert_eq!(still("reduced-motion", &Variant::U32(0)), Some(false));
        assert_eq!(still("enable-animations", &Variant::Bool(false)), Some(true));
        assert_eq!(still("enable-animations", &Variant::Variant(Box::new(Variant::Bool(true)))), Some(false));
        assert_eq!(still("AnimationDurationFactor", &Variant::from("0")), Some(true));
        assert_eq!(still("AnimationDurationFactor", &Variant::from("0.5")), Some(false));
        assert_eq!(still("AnimationDurationFactor", &Variant::from("fast")), None);
    }
}
