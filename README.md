<img src="assets/brand/logo.png" alt="Cherry's icon" width="128">

# Cherry

A desktop YouTube Music client in native Rust, made with [GPUI](https://www.gpui.rs/) by [muimi](https://muimi.dev).
Cherry 3 looks and works like [Cherry 2](https://github.com/inane-tools/cherry), the Electron app it replaces, without a
browser running behind it, so it uses about a third of the memory. While it was being built it was called Sakura, which
this repository and parts of the code still are.

![Cherry's home page](docs/images/screenshot.webp)

<sub>Taken in Cherry 2. Cherry 3 looks the same.</sub>

> ### ⚠️ Disclaimer
> Cherry is an unofficial client and is **not affiliated with, endorsed by, or associated with YouTube, Google
> or YouTube Music**. All trademarks and content belong to their respective owners. You need your **own YouTube
> account**, and you are responsible for how you use it and for any consequences, including any effect on your
> account. The software is provided **as is**, without warranty of any kind.

## Install

**Windows**, 64-bit: download the newest `setup.exe` from
[Releases](https://github.com/inane-tools/sakura/releases) and open it. It is not signed, so Windows may warn about an
unknown publisher. Cherry installs for your user only, offers new versions itself, and is removed under Installed apps.

**Linux**, 64-bit, new and tried on few computers. Two files to choose from, in the same place:

- `.flatpak` brings what it needs: `flatpak install --user ./Cherry-*-x86_64.flatpak`. New versions are installed the same way.
- `.tar.gz` uses your system's libraries (see [Build it](#build-it)) and offers new versions itself. Unpack it and run its
  `install.sh`, which installs for your user only, in `~/.local`.

### Coming from Cherry 2

Cherry 3 is installed beside Cherry 2 and doesn't change it. On Windows its shortcut is called "Cherry Sakura" where Cherry 2
already has one called "Cherry". Choose **Import** on the sign-in screen, or later in
Settings → Data & Cache, to bring over your settings, pins, folders and recent playlists. On Windows your YouTube sign-in
and Last.fm connection come along; on Linux, sign in again. Once everything is there you can uninstall Cherry 2.

Settings of a test version called Sakura are taken over by themselves, except in the Flatpak.

## Memory use

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/memory-dark.svg">
  <img src="docs/images/memory-light.svg" alt="Private memory in MB, Cherry 2 and Cherry 3: home 201 and 69, large playlist 203 and 75, song playing 269 and 91, lyrics with romaji 429 and 93, 1080p music video 482 and 194, paused afterwards 345 and 115">
</picture>

Measured on one Windows 11 computer on 19 December 2026, with both windows the same size. Each number is the middle of
three short runs.

## Known problems

- Some songs may stop early or not play. YouTube limits clients without its own playback token, and Cherry
  does not imitate one.
- Linux is new and has been tried on few computers. macOS is untested.
- Cherry 2's visualizer and developer tools are left out.

[docs/STATUS.md](docs/STATUS.md) has the full list of what works, what has hardly been tested and what is missing.

## Report a problem

[Open an issue](https://github.com/inane-tools/sakura/issues) with what you did, what happened, and the song or
playlist if it matters. An error log often helps: turn on Error logging in Settings → Experimental, let it happen
again, and open the log from the account menu. Read it through before posting, and never
post the files from Cherry's data folder: one of them holds your sign-in, encrypted.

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
