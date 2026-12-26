# Cherry 3: notes for Claude

Cherry 2 (the Electron app, usually checked out at `../cherry`) rebuilt in native Rust with GPUI. It was called Sakura until
3.0.0: the repository, the view `Sakura`, the `SAKURA_…` variables for testing and the font "Sakura Hangul" still are.
Everything a user or the system sees says Cherry (`dev.muimi.cherry`) and muimi (muimi.dev). The accounts on GitHub and X are
still called inane.
Read `docs/STATUS.md` first.

- `crates/engine` has no interface code: YouTube Music client and parsers (`client`, `parse`), the
  player-script solver (`player_js`), stream lookup (`streams`), audio (`audio`, `resample`) and
  saved files (`store`). `cargo run -p engine --example live -- search TEXT` talks to the real service.
- `src/live.rs` joins the two. The interface only reads and changes `Sakura`'s state; `settle` sees
  what that calls for and starts it. `mock.rs` is the library both the live app and the made-up data fill.
- `src/os.rs` is everything around the window: media panel, tray, taskbar buttons (`taskbar.rs`), Discord,
  Last.fm and update checks. `sync_os` compares what each was last told with what is playing now.
- Music videos: the sound player keeps the time and plays the video's own sound file. `engine::video::Screen`
  fetches the picture (`mp4`, `download`), decodes it with Windows' Media Foundation (`video_windows`) or Linux' GStreamer (`decode_linux`) and
  follows that clock. `src/video.rs` picks song or video (`media_of`), and draws the picture, captions and controls.
- `src/frame.rs` is the window's frame on Linux (KDE's buttons, corners, shadow). GPUI's window has room for the shadow around
  ours there, `frame::room()`: put what goes by measured bounds or the mouse in `beside` (`shell.rs`).
- `src/setup.rs` installs and updates on Windows, `src/setup_linux.rs` updates on Linux. A release build is also the installer and shows
  its icon (`packaging/setup.ico`); installing takes that icon out of the copy. It must never install to `Programs\Cherry`: Cherry 2 is there.
- `src/bring_over.rs` imports from Cherry 2, whose files `engine::electron` reads. `SAKURA_ELECTRON` points it at another profile.
  Files of a release candidate (folder `sakura`) are moved at the first start (`store::take_over`).
- `src/release.rs` has Cherry's version codenames and city photos. The codename follows from the version in
  `Cargo.toml`, so a release only changes that number. It must match Cherry's own table.
- Debug builds take `SAKURA_DISCORD` (a pipe path), so tests don't reach your own Discord.
- With `SAKURA_SHOW` set, and in tests, the app shows made-up data unless it has `live=1` or `live=guest`
  (no sign-in). A step such as `8s:expanded=art` waits first, and `log=NOTE` prints what
  plays. Point `SAKURA_DATA` elsewhere when testing, so your own session is left alone, and add `vol=0`.
- Try the sign-in helper only unseen: `SAKURA_FAKE_SIGN_IN=page|bad|good cherry --sign-in` (debug builds)
  never shows its window. A visible one invites a real login into a test.
- On Linux the sign-in helper is the program `cherry-sign-in` (`src/sign_in/main.rs`), so that Cherry never links WebKit.
  `window.rs` there is the window on every system. `src/desktop.rs` asks the desktop about animations.
- Never log the cookie, never write it unencrypted, and never forge YouTube's proof-of-origin tokens.
- Long pages are built only near the screen (`lazy`, `rows_near`), and web pictures come from
  `covers.rs`, which keeps a bounded amount. Don't load pictures through GPUI's own URL loader.

- Building on Linux needs the packages in `packaging/linux/build-packages.txt`.
- `cargo build`, `cargo test`, `cargo clippy`, `cargo fmt`. Rust is pinned in `rust-toolchain.toml`.
- One view, `Sakura` (`src/app.rs`: state, playback clock, navigation, keys). `shell.rs` lays out the
  window; `chrome/`, `views/` and `overlays/` are `impl Sakura` blocks that return elements.
- `theme.rs` holds Cherry's colour tokens; `t()` is the palette of the frame being built.
- `u(n)` is Cherry's CSS pixel as rems, so the app zoom scales everything. Copy sizes from Cherry's
  classes rather than judging by eye.
- Icons come from `src/glyphs.rs`. After using a new icon name run
  `python tools/make_fonts.py ../cherry`, or debug builds panic.
- `python tools/bench.py` measures what a frame costs in heavy states (release build), and `pages` what opening one costs. Release builds leave out the
  made-up library's pictures: add `--features made-up` to measure one or take its picture.
- GPUI rounds every length to the screen's pixels, so rows left out of a long list are measured with `drawn`, not `u`.
- Movement goes through `motion.rs`, which stops it when Windows' "Animation effects" are off. Use `waited` for delays.
- Lists scroll through `scroll_area`, which eases the mouse wheel (`wheel` in `shell.rs`). GPUI's own `overflow_y_scroll` jumps.
- Lyrics fade at the list's edges by painting letters in slices (`Fade` in `sung.rs`), so all text in that list is a `Sung`.
  The queue fades the same way: what is seen of its rows is a `Fading` (`fading.rs`), what is clicked is not.
- GPUI's `opacity` fades each element by itself, so layers show through each other. Move large things in whole, like the
  expanded player (`big_player`), instead of fading them.
- `crates/engine/build.rs` makes the Japanese dictionary, with only the fields `romaji.rs` reads.
- Check changes with `tools/shot.py` and look at the result. Screenshots go in `logs/` (ignored).
- Popups are `deferred`, `.occlude()`, and close on `on_mouse_down_out`.
- Two elements in the same place of the tree must not share an id: GPUI then loses clicks on one (the search's
  backdrop once shared one with its button).
- Songs and playlists are carried out of their lists by `carry.rs`: what takes them adds a `goal_spot` and lights up with `over`.
- Drags are followed on the window (`drag_tracker` in `shell.rs`), because elements on top of the root
  block its own listeners. Row reordering is in `reorder.rs`: wrap rows in `movable`, use `act_row` for
  their clicks, and stop left presses on buttons inside them.
