# App icon

`app-icon.svg` is the 1024 square master: full-bleed brand gradient, the white hex/keyhole mark
and its drop shadow. `app-icon-512.png` is the rounded export that `src/lib.rs` hands to Rune as
the desktop window, taskbar and Dock icon.

Android reads its icons from `android/res`:

- `mipmap-*dpi/ic_launcher*.png` — legacy (API < 26) square and round launcher icons.
- `mipmap-anydpi-v26/ic_launcher*.xml` — the adaptive icon.
- `drawable/ic_launcher_background.xml` — the gradient and glows as vectors, so the background
  needs no bitmap; keep its stops in sync with the SVG.
- `drawable-*dpi/ic_launcher_foreground.png` / `..._monochrome.png` — the mark at 90% of the
  canvas, with and without its shadow, so the hex stays inside the 66dp safe circle.

The PNGs are exports, not hand edits. Change the SVG, then re-export the 512 desktop image and
the Android densities: 48/72/96/144/192 for the legacy icons (mdpi–xxxhdpi) and 108/162/216/324/432
for the adaptive foreground and monochrome layers.
