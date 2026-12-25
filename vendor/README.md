# Patched crates

`gpui_platform_windows` is version 0.3.0 from crates.io with changes in `src/direct_write.rs`, each marked `Sakura:`.

- Fallback fonts are looked up among the bundled fonts too, not only the installed ones. Without this Cherry's
  Chinese, Japanese and Korean fonts are ignored.
- Fonts built into the program are used where they are instead of being copied into memory (about 20 MB less).

`gpui_renderer_wgpu` is version 0.3.0 from crates.io, which draws on Linux, without its benchmarks and with changes marked
`Sakura:`.

- `src/cosmic_text_system.rs`: variable fonts are drawn in the weight asked for. Without this all of Onest is regular.
  Regular text in a variable font is drawn in regular, not in the font's default weight, which can be thinner.
  Bundled fonts without Latin letters are accepted. Without this Cherry's Chinese, Japanese and Korean fonts are ignored.
- `src/window_frame.rs` is new: it cuts the window's rounded corners and draws its outline and shadow (`src/frame.rs`).

When upgrading GPUI, check whether these are still needed and apply them to the new version.
