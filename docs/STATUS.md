# Status

3.0.0, written 2026-12-26 and not released yet: Cherry's interface on a native Rust engine, with no browser running. The release
candidates were called Sakura.

It will be released in `inane-tools/cherry`, before Cherry 2.5.0 and not marked as the latest release: Cherry 2's updater needs that mark
on one of its own.

## Works, checked against the real service without an account

Home (filters, endless scroll), explore, moods, artists, albums, playlists of any length, search,
playback with seeking, song radio, credits, cover colours, and settings and queue surviving a restart.
Adding an album or playlist to the queue without opening it first.

Timed lyrics from YouTube, then from LRCLIB, then plain ones, with romaji for Japanese (read on the device) below it or in its place. Japanese lyrics win over ones
somebody typed in as romaji. Songs YouTube has greyed out are left out of lists, as in Cherry.

On Windows: media keys and the system's media panel, the taskbar preview buttons, the tray icon, the
window title, the taskbar button's list of pinned and recent playlists, and the update check. A second start
hands over to the window that is open.

Links to songs and playlists pasted into the search. A default playlist for "Add to playlist". An error log
(account menu, or the warning in the title bar), kept in memory only. Settings → Experimental → Error logging turns it on, along with
`session.log` and `sign-in.log`. It is off for new users; release candidates had it on, and their setting is kept.

"HE" AAC sound, through Windows' own decoder (`sound_windows.rs`). About half of the well-known music videos
offer guests nothing else.

Installing (`src/setup.rs`): the program file installs itself when its name contains "setup", for this user
only, and is removed under Installed apps. `SAKURA_INSTALL=<folder>` tries it without touching anything real.

The program is `cherry`, its data folder too, and its id `dev.muimi.cherry`. It installs to `Programs\muimi\Cherry`, as Cherry 2 is in
`Programs\cherry`. Its installer removes an installed release candidate. Where a `Cherry.lnk` opens another program, its own shortcut is `Cherry Sakura.lnk`.
Pictures are shrunk to the exact pixels they cover (`src/covers.rs`), as GPUI has no mipmaps.
Cherry's fonts for Japanese, Korean and Chinese, through a patched Windows crate (`vendor/README.md`).
Movement with Cherry's timings (`src/motion.rs`): hovers, menus, dialogs, folders, switches and both players.
Not possible in GPUI, so left out: menus growing by 2% as they open, and truly blurred text shadows.
Music videos in the expanded player (Windows): up to 1080p, the quality menu, fit or fill, controls that
step aside, lyrics over the picture, and switching between song and video at the same position. Collapsed,
only the sound plays.

The sign-in window. It opens Google's form directly and closes as soon as YouTube accepts the session, on
whatever page that happens. Its steps and their times (sites, never secrets) are in `sign-in.log` in the data
folder.

Importing from Cherry 2 (`src/bring_over.rs`): settings, pins, folders, recent playlists, and on Windows the YouTube and Last.fm sign-ins.

Briefly tried with an account: signing in, the library in the sidebar, and opening a very long playlist.

## Written, but hardly tried with an account

Last.fm (connecting, now playing, scrobbles kept until sent), tested only for what counts as a play.
Discord, tested only against a stand-in for its local pipe. Word-by-word lyrics, tested only with
made-up timing, because few songs have it. Finding the separate video of an album song: YouTube does not
name one to guests, so that answer's format is taken from Cherry's tests, and switching was tested with a
pair supplied by hand.

Playlist cover upload, tested only against a stand-in server. YouTube may take a while to show a new cover.

Updating from inside the app: downloading and checking the file is tested. It looks
for `Cherry-X.Y.Z-setup.exe` (Linux: see below) in the releases of `inane-tools/cherry`, asked for by the
repository's number so that renaming the account is safe; without it, Download opens the page.
Candidates are tagged like `v3.0-rc1`, are `3.0.0-rc1` in `Cargo.toml` and are marked as pre-releases. Only candidates
are offered other candidates; finished versions are offered to everyone. Cherry 2's releases are in
the same place, and its updater needs one of them marked as the latest. Release candidates look in
`inane-tools/sakura` for files called Sakura, so for them Download opens a release's page there.

Choosing and switching channels, the profile page, and creating, editing, deleting, filling and saving playlists.

## Missing compared with Cherry

- Left out on purpose: the visualizer, the developer tools and importing from Cherry 1.x
- Importing sign-ins from Cherry 2 on Linux: its key is in the keyring under a name that depends on the desktop
- Linux: see below. macOS: untried, without music videos, and the sign-in is not remembered.

Some songs may stop early or fail: YouTube limits clients without its own playback token, and
Cherry does not imitate one. Measured 2026-12-20: signed in, 28 of 28 songs were served whole. Signed out, or with a
sign-in Google no longer takes (YouTube does not say so), one file per song was: itag 18 from the Music app.

## Linux

Begun 2026-12-24. Until then no window could open there, because `gpui_platform` leaves Wayland and X11 out unless asked.

Tried on Ubuntu 24.04 with drawing in software, in Weston (Wayland) and Openbox (X11), with the made-up library: the look
and the bundled fonts, moving, resizing and maximizing the window, one window at a time, a saved sign-in surviving a
restart with GNOME's keyring, and quitting through the media panel's interface (MPRIS). The sign-in window opened Google's form
and handed over made-up cookies.

- First run on a real desktop on 2026-12-24 (CachyOS, KDE on Wayland, Radeon): it opens. Sign-in needed `webkit2gtk-4.1` installed.
- Without `gst-plugins-good` the sign-in page crashed after the email step: WebKit aborts when a page plays sound and
  GStreamer's `autoaudiosink` is missing (seen again on Ubuntu with that plugin hidden). Turning media off in WebKit's
  settings does not prevent it. The app now says so instead of leaving a dead window. A package must require both.
- On that desktop a real sign-in and songs work.
- Closing hung there with a song loaded, until 3.0-rc10: the media panel was told of the song several times a second, and
  souvlaki passes on about one update a second before it ends. In rc10 it could still hang, seen once for minutes with a song playing: the
  close button ends the view before GPUI quits, so nothing prepared for that was done. What it waited for then is not known.
  Since then `leave` (`os.rs`) saves first, waits for neither the media panel nor the tray, and ends the program after 2 seconds at most.
  Windows saves first as well; the rest is only for Linux.
- Not tried yet: KDE's keyring, the rest of the tray
  icon's menu, and settings that turn off animations.
- The desktop's own title bar is used where it insists on one (`framed`). Otherwise `src/frame.rs` has the window's buttons,
  outline, corners and shadow. Which buttons, their sides and their signs (from the icon theme) are the desktop's, and on
  KDE the outline's colour too. They are round and centred in the bar on every desktop, as the user asked: a decoration
  can't be asked for its shapes. On X11 the window has no round corners. Tried in Weston with made-up KDE settings.
  Breeze 5's icon for Close is a filled disc, which looks odd in a circle; Breeze 6's is a plain cross.
- Music videos and "HE" AAC sound go through GStreamer (`crates/engine/src/decode_linux.rs`), with whatever decoders it has.
  Tried with a made-up file each, not yet with YouTube's.
- Font weights were all regular until 2026-12-24: GPUI ignores the weights of variable fonts there (`vendor/README.md`).
- The sign-in window is a program of its own, `cherry-sign-in`, so that Cherry never loads WebKit. Both must be in one folder.
- The saved sign-in is encrypted with a key in the desktop's keyring. Without a keyring it lasts until Cherry is closed.
- With window buttons on the left, the title bar runs on over the sidebar there, as it does over the queue on the right.
  Otherwise the sidebar reaches the window's top, and a press there that moves on moves the window (`press_top` in `shell.rs`).
  The pinned queue does the same where no window buttons are above it.
  The window's buttons move it as well (`hold_window`), as they can fill all of the bar above a compact sidebar.
  Tested only with GPUI's test window, which can't really move.
- Updating from inside the app (`src/setup_linux.rs`): only a copy installed from the release's `.tar.gz` (`packaging/linux/install.sh`),
  replaces its own two programs and goes on as the new one, in the same process: up to 3.0-rc10 it started a new one, which
  systemd ended together with the old. Unpacking and taking over from the closing copy are tried; 3.0-rc9 is the first
  release with that file, so the whole way isn't. Each release needs `Cherry-X.Y.Z-linux-x86_64.tar.gz` from the Linux build beside the installer.
- `packaging/linux/flatpak.sh` packs a Flatpak for GNOME's runtime 51, which has WebKit, GStreamer and the decoders. Tried in Weston:
  it opens, follows KDE's settings, a second start finds the first, and the media panel sees it. Not tried in it: sign-in, sound,
  the tray and Discord. It is a file to install by hand; updates open the release's page.
- Missing: an AppImage, if one is still wanted. It would have to use the system's WebKit and GStreamer.
- On Wayland, a second start hands its activation token to the open window, which then comes to the front (`src/front.rs`;
  seen in KWin 5.27, where it stayed behind without one). Raising it from the tray or the media panel has no token yet, so
  the desktop may only mark it as wanting attention.

## Timed lyrics from YouTube

Measured 2026-12-22, signed out: the phone app's answer (`MusicAndroid`) has a time for each line of some songs for
everybody, but of most songs only for some visitors. The visitor id decides, and always the same way: of 12 ids from the
front page none got them, of 40 made with a request without an id one did, and that one got them for all 7 songs tried.
Cherry sends the id it has and does not look for a luckier one; LRCLIB fills in.

## Memory

Measured on Windows 11 in a 1600x1063 window, the middle of three runs, next to Cherry 2.4.2 (private memory, MB):

| | Cherry 2 | Cherry 3 |
| --- | --- | --- |
| Home | 201 | 69 |
| Large playlist | 203 | 75 |
| Song playing | 269 | 91 |
| Lyrics with romaji | 429 | 93 |
| 1080p music video | 482 | 194 |
| Paused afterwards | 345 | 115 |

On Linux it reached 560 MB after eight minutes of use (2026-12-24, KDE, Radeon): 380 MB of it was freed memory that glibc kept in
15 pools, held by the few pieces that stay from each answer. `src/memory.rs` now gives it back; not measured there again yet.

The program file is about 78 MB, with the fonts and the Japanese dictionary (only the parts that are read) as the largest parts.

## Differences from Cherry

"Auto" video quality follows the size of the window, not the speed of the connection.

GPUI 0.3 does not offer these, so they are approximated:

- Panels do not blur what is behind them. The expanded player uses pre-blurred covers.
- Letter spacing: headings use "Onest Tight", a copy of Onest with narrower advances.
- The loading spinner is a ring of dots, and the rainbow swatch is drawn from dots.
- At fractional display scales, spacing snaps to whole pixels.

Dragging is different on purpose: queue and sidebar rows move aside live instead of showing a line,
Escape cancels, lists scroll at their edges, and widening the sidebar narrows a pinned queue
instead of unpinning it.

The expanded player is different on purpose too: a solid sheet that slides over the window with its own title bar, under the
one set of window buttons, where
Cherry fades it in. So is the library: playlists with only videos are left out unless "Show YouTube video playlists" is on.
Empty ones stay: YouTube's own page says "No videos" on them, which is written from memory and untested with an account.

Lyrics and the queue are different on purpose too: they fade out at the top and bottom, and romaji fills together with the word above
it, also in songs timed word by word, where Cherry puts it on a plain line below.

Not followed: Windows' "Transparency effects" setting, which makes Cherry's expanded player denser.

## Next

1. Try everything in the second list with an account.
2. Releases: a tag starts the Windows and Linux builds on GitHub. Once both have passed, run "Prepare release" with the tag: it
   puts their files and the notes in the tag's release, or in a draft to publish by hand if there is none. Cloud
   sessions can't push tags; publishing a release on GitHub's page makes one. Never
   publish one built on your own computer, because the program file then contains your folder names.
3. Linux: try the Flatpak with an account.
4. macOS.

## Sign-ins that expire

One sign-in lasted at most 2 h 20 min and the next at most 34 hours, while one in Cherry, which never renews its
cookies, has lasted eight weeks with the same account. The sign-in window is Edge (WebView2). Unlike Cherry's Electron,
it accepts a site's offer to tie the session to a key on this computer that only that browser has ("device-bound
session credentials", on by default in Chrome and Edge since 2026). The app's copy of the cookies then stops working,
and nothing outside that browser can renew it.
`BROWSER_ARGUMENTS` in `src/sign_in.rs` now turns that down, as Electron and Firefox do.

- Proven, without an account (`python tools/bound_session.py`): the old window took such an offer from
  `www.youtube.com`, the new one does not. The window's browser is gone at once afterwards, so it renews nothing.
- Seen with a real account in 3.0-rc3 on 2026-12-21: Google does make the offer, right after the password.
  `sign-in.log` notes it: "Google offers to tie the session to this browser: turned down".
- That sign-in began on 2026-12-21 at 23:40 (UTC+2) and still worked 41 h 13 min later, on 2026-12-23, longer than
  either before it. Strong evidence that this was the cause, but one sign-in, and not yet known to last for weeks.
  Updating doesn't restart the count; signing out does.
- To follow it: turn on Error logging and read `session.log`. Once an hour of use it notes "the sign-in works, 5 h 12 min after signing in", and the same age when it stops working. It
  also names the cookies a sign-in began with.
- The price: a copy of the cookies would work on another computer, as it does with Cherry. They are still only saved
  encrypted for the Windows user.
- Don't ask Google's `RotateCookies` for new ones. Others measured (music-assistant/server#7448) that it does not make a
  session last longer, and that it signs out every other copy; one never renewed lasted 21 days.
- If it still expires: see whether `__Secure-1PSIDTS` was among the first cookies, and whether the log names anything
  renewed before the end.

Earlier, on 2026-12-19: renewed cookies are kept (`Client::renew`), the start page is fetched without the sign-in, and
one refused request no longer counts as an expired session. Right, but not the cause.
