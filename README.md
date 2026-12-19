# Sakura

[Cherry](https://github.com/inane-tools/cherry), the desktop YouTube Music client, rebuilt in native
Rust with [GPUI](https://www.gpui.rs/) 0.3. The interface follows Cherry 2.4.2; no browser runs behind it.

**Version 3.0.0 is in progress.** [docs/STATUS.md](docs/STATUS.md) lists what works and what is missing.

## Run it

```bash
cargo run --release
```

`rust-toolchain.toml` picks the Rust version. Only Windows has been tried so far.

`SAKURA_SHOW` opens the app with a made-up library in a given state, for example
`SAKURA_SHOW="page=settings;theme=light;size=1280x850"`. `src/show.rs` lists every key.

## Tools

- `tools/shot.py OUT name="page=library" …`: screenshots of those states (Windows).
- `tools/make_cjk.py PATH_TO_CHERRY`: rebuilds the Japanese, Korean and Chinese fonts.
- `tools/make_fonts.py PATH_TO_CHERRY`: rebuilds the icon table. Run it after using a new icon.
- `tools/make_mock.py`: regenerates the made-up library and its covers.

See [docs/STATUS.md](docs/STATUS.md) for what differs from Cherry and what comes next.
