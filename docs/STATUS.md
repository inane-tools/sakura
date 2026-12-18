# Status

The whole interface of Cherry 2.4.2 is built on mock data: home, explore, library, search, albums,
artists, playlists, profile, settings, about, the queue and lyrics, the expanded player, menus,
dialogs, the sign-in steps, and the narrow and compact layouts, in light and dark.

Home, Library, Settings, About, the expanded player and the drawer were compared side by side with
Cherry's own renderer showing the same songs. The other screens were built from Cherry's source and
checked by eye in screenshots.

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

1. Replace `mock.rs` and the playback clock in `app.rs` with real data and audio.
2. Save settings.
3. Try Linux and macOS.
