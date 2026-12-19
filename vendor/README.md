# Patched crates

`gpui_platform_windows` is version 0.3.0 from crates.io with changes in `src/direct_write.rs`, each marked `Sakura:`.

- Fallback fonts are looked up among the bundled fonts too, not only the installed ones. Without this Cherry's
  Chinese, Japanese and Korean fonts are ignored.
- Fonts built into the program are used where they are instead of being copied into memory (about 20 MB less).

When upgrading GPUI, check whether these are still needed and apply them to the new version.
