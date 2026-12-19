# Status

3.0.0, in progress: Cherry's interface on a native Rust engine, with no browser running.

## Works, checked against the real service without an account

Home (filters, endless scroll), explore, moods, artists, albums, playlists of any length, search,
playback with seeking, song radio, credits, cover colours, and settings and queue surviving a restart.
Adding an album or playlist to the queue without opening it first.

Lyrics from LRCLIB, then YouTube, with romaji for Japanese (read on the device).

On Windows: media keys and the system's media panel, the taskbar preview buttons, the tray icon, the
window title, the taskbar button's list of pinned and recent playlists, and the update check. A second start
hands over to the window that is open.

Links to songs and playlists pasted into the search. A default playlist for "Add to playlist". An error log
(account menu, or the warning in the title bar), kept in memory only, with a switch in Settings → Data.

"HE" AAC sound, through Windows' own decoder (`sound_windows.rs`). About half of the well-known music videos
offer guests nothing else.

Installing (`src/setup.rs`): the program file installs itself when its name contains "setup", for this user
only, and is removed under Installed apps. `SAKURA_INSTALL=<folder>` tries it without touching anything real.

Called Cherry Sakura for now, to tell it from Cherry; it becomes Cherry later. The name is `APP_NAME`, `build.rs`
and the texts that say it; the program file and its data folder are still `sakura`.
Pictures are shrunk to the exact pixels they cover (`src/covers.rs`), as GPUI has no mipmaps.
Cherry's fonts for Japanese, Korean and Chinese, through a patched Windows crate (`vendor/README.md`).
Movement with Cherry's timings (`src/motion.rs`): hovers, menus, dialogs, folders, switches and both players.
Not possible in GPUI, so left out: menus growing by 2% as they open, and truly blurred text shadows.
Music videos in the expanded player (Windows): up to 1080p, the quality menu, fit or fill, controls that
step aside, lyrics over the picture, and switching between song and video at the same position. Collapsed,
only the sound plays.

The sign-in window. It opens Google's form directly and closes as soon as YouTube accepts the session, on
whatever page that happens. Its steps and their times (sites, never secrets) are in `sign-in.log` in the data
folder. This faster version has only been tried with made-up cookies; the one before it with a real login.

## Written, but not yet tried with a real account

Last.fm (connecting, now playing, scrobbles kept until sent), tested only for what counts as a play.
Discord, tested only against a stand-in for its local pipe. Word-by-word lyrics, tested only with
made-up timing, because few songs have it. Finding the separate video of an album song: YouTube does not
name one to guests, so that answer's format is taken from Cherry's tests, and switching was tested with a
pair supplied by hand.

Playlist cover upload, tested only against a stand-in server. YouTube may take a while to show a new cover.

Updating from inside the app: downloading and checking the file is tested, but no release has one yet. It looks
for `Cherry-Sakura-X.Y.Z-setup.exe` in the releases of `inane-tools/cherry`; without it, Download opens the page.

Choosing and switching channels, the library, the profile page, and
creating, editing, deleting, filling and saving playlists.

## Missing compared with Cherry

- Left out on purpose: the experimental settings (visualizer, developer tools) and importing from Cherry 1.x
- Importing from Cherry 2.x: planned for later
- Linux and macOS: untried, and without music videos. The sign-in is only remembered on Windows; Linux has no sign-in window.

Some songs may stop early or fail: YouTube limits clients without its own playback token, and
Sakura does not imitate one.

## Memory

Optimised build on Windows, signed out: 105 to 125 MB on Home and 120 to 155 MB while playing, higher on
the first run while covers download. The program file is 83 MB; 46 MB of that came with the last round of
features, mostly the Japanese dictionary.

Playing a 1080p video in a 1280x800 window takes about 310 MB and 13% of one processor core. Collapsing
the player brings that down to about 160 MB.

## Differences from Cherry

"Auto" video quality follows the size of the window, not the speed of the connection.

GPUI 0.3 does not offer these, so they are approximated:

- Panels do not blur what is behind them. The expanded player uses pre-blurred covers.
- Letter spacing: headings use "Onest Tight", a copy of Onest with narrower advances.
- Covers do not grow on hover, and CSS transitions are mostly instant.
- The loading spinner is a ring of dots, and the rainbow swatch is drawn from dots.
- Images have no mipmaps, so each cover ships in several sizes.
- At fractional display scales, spacing snaps to whole pixels. Long lists can end a few pixels off.

Dragging is different on purpose: queue and sidebar rows move aside live instead of showing a line,
Escape cancels, lists scroll at their edges, and widening the sidebar narrows a pinned queue
instead of unpinning it.

Not followed: Windows' "Transparency effects" setting, which makes Cherry's expanded player denser.

## Next

1. Try everything in the second list with a real account.
2. Playlist cover upload and the visualizer.
3. Linux and macOS.

## Sign-ins that expire

Reported on 2026-12-19. Renewed cookies were thrown away; now `Client::renew` keeps and saves them, the start page is
fetched without the sign-in, and one refused request no longer counts as an expired session. Not yet confirmed with a
real account over a day or more. If it comes back, read `session.log` in the data folder: it names the request that was
refused and the cookies renewed before it, never their values. The next step would be asking Google's
`RotateCookies` page for new ones, as its web pages do; its format could not be checked without an account.
