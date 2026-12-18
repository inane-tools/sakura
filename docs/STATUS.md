# Status

3.0.0, in progress: Cherry's interface on a native Rust engine, with no browser running.

## Works, checked against the real service without an account

Home (filters, endless scroll), explore, moods, artists, albums, playlists of any length, search,
playback with seeking, song radio, synced lyrics, credits, cover colours, and settings and queue
surviving a restart.

The sign-in window also completes a real login. Its steps (sites, never secrets) are in `sign-in.log`
in the data folder.

## Written, but not yet tried with a real account

Choosing and switching channels, the library, the profile page, and
creating, editing, deleting, filling and saving playlists.

## Missing compared with Cherry

- Media keys and the system's media panel, Discord, Last.fm, the tray, update checks
- Music videos, playlist cover upload, romanized and word-timed lyrics, the visualizer
- Liking songs, adding a closed playlist or album to the queue, saving albums to the library
- Importing from Cherry 1.x ("Migrate" does nothing)
- Linux and macOS: untried. The sign-in is only remembered on Windows; Linux has no sign-in window.

Some songs may stop early or fail: YouTube limits clients without its own playback token, and
Sakura does not imitate one.

## Memory

Optimised build on Windows, signed out: about 100 MB on Home and 125 MB while playing.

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
2. Media keys, then Discord, Last.fm and the tray.
3. Linux and macOS.
