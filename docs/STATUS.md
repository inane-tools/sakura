# Status

3.0.0, in progress: Cherry's interface on a native Rust engine, with no browser running.

## Works, checked against the real service without an account

Home (filters, endless scroll), explore, moods, artists, albums, playlists of any length, search,
playback with seeking, song radio, credits, cover colours, and settings and queue surviving a restart.
Adding an album or playlist to the queue without opening it first.

Lyrics from LRCLIB, then YouTube, with romaji for Japanese (read on the device).

On Windows: media keys and the system's media panel, the taskbar preview buttons, the tray icon, the
window title, and the update check. An update is only announced: Download opens its page.

The sign-in window also completes a real login. Its steps (sites, never secrets) are in `sign-in.log`
in the data folder.

## Written, but not yet tried with a real account

Last.fm (connecting, now playing, scrobbles kept until sent), tested only for what counts as a play.
Discord, tested only against a stand-in for its local pipe. Word-by-word lyrics, tested only with
made-up timing, because few songs have it.

Choosing and switching channels, the library, the profile page, and
creating, editing, deleting, filling and saving playlists.

## Missing compared with Cherry

- Music videos, playlist cover upload, the visualizer
- The default save playlist, the jump list, and installing updates from inside the app
- Importing from Cherry 1.x ("Migrate" does nothing)
- Linux and macOS: untried. The sign-in is only remembered on Windows; Linux has no sign-in window.

Some songs may stop early or fail: YouTube limits clients without its own playback token, and
Sakura does not imitate one.

## Memory

Optimised build on Windows, signed out: 105 to 125 MB on Home and 120 to 155 MB while playing, higher on
the first run while covers download. The program file is 83 MB; 46 MB of that came with the last round of
features, mostly the Japanese dictionary.

## Differences from Cherry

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
2. Music videos, then playlist cover upload and the visualizer.
3. Linux and macOS.
