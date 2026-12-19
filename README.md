# Sakura

[Cherry](https://github.com/inane-tools/cherry), the desktop YouTube Music client, rebuilt in native Rust with
[GPUI](https://www.gpui.rs/). It looks and works like Cherry, without a browser running behind it, so it
uses about a third of the memory.

> ### 🌸 This is an early test version
> Expect bugs and missing pieces. For everyday listening, use [Cherry](https://github.com/inane-tools/cherry).
> Both can be installed side by side, and Sakura will become Cherry once it is ready.

> ### ⚠️ Disclaimer
> Sakura is an unofficial client and is **not affiliated with, endorsed by, or associated with YouTube, Google
> or YouTube Music**. All trademarks and content belong to their respective owners. You need your **own YouTube
> account**, and you are responsible for how you use it and for any consequences, including any effect on your
> account. The software is provided **as is**, without warranty of any kind.

## Try it

**Windows only for now**, 64-bit. Builds appear under [Releases](https://github.com/inane-tools/sakura/releases);
if there are none yet, build it yourself as shown below. The installer is not signed, so Windows may warn about an
unknown publisher. Sakura installs for your user only and is removed under Installed apps.

## Known problems

- Some songs may stop early or not play. YouTube limits clients without its own playback token, and Sakura
  does not imitate one.
- Settings and sign-ins are not carried over from Cherry.
- Linux and macOS are untested and have no music videos.
- The visualizer and developer tools are left out.

[docs/STATUS.md](docs/STATUS.md) has the full list of what works, what has hardly been tested and what is missing.

## Report a problem

[Open an issue](https://github.com/inane-tools/sakura/issues) with what you did, what happened, and the song or
playlist if it matters. The error log in the account menu often helps. Read it through before posting, and never
post the files from Sakura's data folder: one of them holds your sign-in, encrypted.

## Privacy

Sakura has no tracking and no server of its own. It talks to YouTube and Google, to
[LRCLIB](https://lrclib.net) for lyrics (title, artist, album and length only), to GitHub for updates, and to
Last.fm if you connect it. Discord gets what you play only through the Discord app on your computer. Your sign-in
is stored encrypted by Windows.

## Build it

```bash
cargo run --release
```

`rust-toolchain.toml` picks the Rust version.

`SAKURA_SHOW` opens the app with a made-up library in a given state, for example
`SAKURA_SHOW="page=settings;theme=light;size=1280x850"`. `src/show.rs` lists every key.

- `tools/shot.py OUT name="page=library" …`: screenshots of those states (Windows).
- `tools/make_cjk.py PATH_TO_CHERRY`: rebuilds the Japanese, Korean and Chinese fonts.
- `tools/make_fonts.py PATH_TO_CHERRY`: rebuilds the icon table. Run it after using a new icon.
- `tools/make_mock.py`: regenerates the made-up library and its covers.

## Licence

[MIT](LICENSE). Fonts and libraries have their own licences, in [assets/licences.txt](assets/licences.txt).
The city photos come from Wikimedia Commons and are credited in [src/release.rs](src/release.rs).
