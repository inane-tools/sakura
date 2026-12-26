//! Stamps the build with its date, which About and the sign-in screen show.
use std::time::{SystemTime, UNIX_EPOCH};

/// `2026-12-19 08:30:00Z` from seconds since 1970.
fn utc(secs: i64) -> String {
    let (days, time) = (secs.div_euclid(86400), secs.rem_euclid(86400));
    // Howard Hinnant's days-to-date: years counted from March, so leap days come last.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (day, month) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02}Z", time / 3600, time / 60 % 60, time % 60)
}

fn main() {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    // Set by packagers who want the same file twice.
    let now = std::env::var("SOURCE_DATE_EPOCH").ok().and_then(|s| s.parse().ok()).unwrap_or(now);
    println!("cargo:rustc-env=SAKURA_BUILD_DATE={}", utc(now as i64));
    #[cfg(windows)]
    {
        // What the taskbar, Task Manager and the volume mixer show.
        let mut about = winresource::WindowsResource::new();
        about.set_icon("packaging/cherry.ico").set("FileDescription", "Cherry").set("ProductName", "Cherry").set("CompanyName", "muimi");
        // A release build is also the installer, which has an icon of its own until it is installed: see `SETUP_ICON`.
        if std::env::var("PROFILE").is_ok_and(|p| p == "release") {
            about.set_icon_with_id("packaging/setup.ico", "SETUP");
        }
        about.compile().expect("the icon could not be added");
    }
}
