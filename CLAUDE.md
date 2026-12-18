# Sakura: notes for Claude

A 1:1 GPUI recreation of Cherry's interface (the Electron app, usually checked out at `../cherry`).
Mock data only for now. Read `docs/STATUS.md` first.

- `cargo build`, `cargo test`, `cargo clippy`, `cargo fmt`. Rust is pinned in `rust-toolchain.toml`.
- One view, `Sakura` (`src/app.rs`: state, playback clock, navigation, keys). `shell.rs` lays out the
  window; `chrome/`, `views/` and `overlays/` are `impl Sakura` blocks that return elements.
- `theme.rs` holds Cherry's colour tokens; `t()` is the palette of the frame being built.
- `u(n)` is Cherry's CSS pixel as rems, so the app zoom scales everything. Copy sizes from Cherry's
  classes rather than judging by eye.
- Icons come from `src/glyphs.rs`. After using a new icon name run
  `python tools/make_fonts.py ../cherry`, or debug builds panic.
- Check changes with `tools/shot.py` and look at the result. Screenshots go in `logs/` (ignored).
- Popups are `deferred`, `.occlude()`, and close on `on_mouse_down_out`.
- Drags are followed on the window (`drag_tracker` in `shell.rs`), because elements on top of the root
  block its own listeners. Row reordering is in `reorder.rs`: wrap rows in `movable`, use `act_row` for
  their clicks, and stop left presses on buttons inside them.
