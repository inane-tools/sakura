# Sakura

A native recreation of [Cherry](https://github.com/inane-tools/cherry)'s interface in Rust, with
[GPUI](https://www.gpui.rs/) 0.3. It follows Cherry 2.4.2.

**This is the interface only.** The library, songs, lyrics and covers are made up, "playback" is a
clock, and nothing uses the network, signs in or saves settings.

## Run it

```bash
cargo run
```

`rust-toolchain.toml` picks the Rust version. Only Windows has been tried so far.

`SAKURA_SHOW` opens the app in a given state, for example
`SAKURA_SHOW="page=settings;theme=light;size=1280x850"`. `src/show.rs` lists every key.

## Tools

- `tools/shot.py OUT name="page=library" …`: screenshots of those states (Windows).
- `tools/make_fonts.py PATH_TO_CHERRY`: rebuilds the icon table. Run it after using a new icon.
- `tools/make_mock.py`: regenerates the made-up library and its covers.

See [docs/STATUS.md](docs/STATUS.md) for what differs from Cherry and what comes next.
