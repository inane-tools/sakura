<img src="assets/brand/logo.png" alt="Sakura's icon" width="128">

# Sakura

[Cherry](https://github.com/inane-tools/cherry), the desktop YouTube Music client, rebuilt in native Rust with
[GPUI](https://www.gpui.rs/). It looks and works like Cherry, without a browser running behind it, so it
uses about a third of the memory.

![Sakura's home page](https://inane.tools/screenshot-compact.webp)

<sub>Taken in Cherry. Sakura looks the same.</sub>

> ### 🌸 This is an early test version
> Expect bugs and missing pieces. For everyday listening, use [Cherry](https://github.com/inane-tools/cherry).
> Both can be installed side by side, and Sakura will become Cherry once it is ready. Sakura runs on Windows and, newly, on Linux.

> ### ⚠️ Disclaimer
> Sakura is an unofficial client and is **not affiliated with, endorsed by, or associated with YouTube, Google
> or YouTube Music**. All trademarks and content belong to their respective owners. You need your **own YouTube
> account**, and you are responsible for how you use it and for any consequences, including any effect on your
> account. The software is provided **as is**, without warranty of any kind.

## Try it

**Windows**, 64-bit: download the newest `setup.exe` from
[Releases](https://github.com/inane-tools/sakura/releases) and open it. It is not signed, so Windows may warn about an
unknown publisher. Sakura installs for your user only, offers new versions itself, and is removed under Installed apps.

**Linux**, 64-bit, new and tried on few computers. Two files to choose from, in the same place:

- `.flatpak` brings what it needs: `flatpak install --user ./Sakura-*-x86_64.flatpak`. New versions are installed the same way.
- `.tar.gz` uses your system's libraries (see [Build it](#build-it)) and offers new versions itself. Unpack it and run its
  `install.sh`, which installs for your user only, in `~/.local`.

## Memory use

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/memory-dark.svg">
  <img src="docs/images/memory-light.svg" alt="Private memory in MB, Cherry and Sakura: home 201 and 69, large playlist 203 and 75, song playing 269 and 91, lyrics with romaji 429 and 93, 1080p music video 482 and 194, paused afterwards 345 and 115">
</picture>

Measured on one Windows 11 computer on 19 December 2026, with both windows the same size. Each number is the middle of
three short runs.

## Known problems

- Some songs may stop early or not play. YouTube limits clients without its own playback token, and Sakura
  does not imitate one.
- Settings and sign-ins are not carried over from Cherry.
- Linux is new and has been tried on few computers. macOS is untested.
- The visualizer and developer tools are left out.

[docs/STATUS.md](docs/STATUS.md) has the full list of what works, what has hardly been tested and what is missing.

## Report a problem

[Open an issue](https://github.com/inane-tools/sakura/issues) with what you did, what happened, and the song or
playlist if it matters. The error log in the account menu often helps. Read it through before posting, and never
post the files from Sakura's data folder: one of them holds your sign-in, encrypted.

## Build it

```bash
cargo run --release
```

`rust-toolchain.toml` picks the Rust version.

On Linux, first install the libraries it is built with. `packaging/linux/build-packages.txt` has their names on Ubuntu:

```bash
sudo apt install $(cat packaging/linux/build-packages.txt)
```

It runs on Wayland and X11 and needs a graphics driver with Vulkan. The sign-in window needs WebKitGTK 4.1 and GStreamer's good plugins (`webkit2gtk-4.1` and
`gst-plugins-good` on Arch). Music videos and some songs need GStreamer's H.264 and AAC decoders (`gst-libav`), and staying
signed in needs a keyring, such as GNOME's or KDE's. `packaging/linux/pack.sh` packs a release build, and
`packaging/linux/flatpak.sh` makes a Flatpak of it.

`SAKURA_SHOW` opens the app with a made-up library in a given state, for example
`SAKURA_SHOW="page=settings;theme=light;size=1280x850"`. `src/show.rs` lists every key.

- `tools/shot.py OUT name="page=library" …`: screenshots of those states (Windows).
- `tools/make_cjk.py PATH_TO_CHERRY`: rebuilds the Japanese, Korean and Chinese fonts.
- `tools/make_fonts.py PATH_TO_CHERRY`: rebuilds the icon table. Run it after using a new icon.
- `tools/make_mock.py`: regenerates the made-up library and its covers.

## Licence

[MIT](LICENSE). Fonts and libraries have their own licences, in [assets/licences.txt](assets/licences.txt).
The city photos come from Wikimedia Commons and are credited in [src/release.rs](src/release.rs).
