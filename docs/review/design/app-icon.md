# 34.5 — The app icon: the Anel

The Dock, Finder, the `.dmg` and the Windows installer still showed October's seven-cell honeycomb
(18.44): 33.20 applied the Anel ([identity.md](identity.md) §3) only to the menu bar. Every icon in
`src-tauri/icons/` is now drawn from the approved sources in
[identity/img/logo/anel/](identity/img/logo/anel/), not redrawn.

| File | From |
|---|---|
| `icon.svg` | `anel/icon.svg` placed on Apple's grid: its 1024 squircle inset to 824/1024 (`translate(100 100) scale(0.8046875)`), as the old icon was. No drawing changed |
| `icon.icns` | 16, 16@2x, 32 and 32@2x from `anel/icon-small.svg` (the optical cut, mark at 70%), on the same grid; 128 to 512@2x from `icon.svg`. Built with `iconutil` |
| `icon.ico` | 16, 24, 32 from the small cut; 48, 64, 256 from `icon.svg`; PNG entries |
| `32x32.png`, `Square30x30Logo.png` | the small cut |
| `128x128.png`, `128x128@2x.png`, `icon.png`, the other `Square*Logo.png`, `StoreLogo.png` | `icon.svg` |
| `AppIcon.icon` | layers `Assets/body.svg` and `Assets/lit.svg` = `anel/body.svg` and `anel/lit.svg` (already framed on the 1024 canvas as the mark sits in `anel/icon.svg`); background gradient `#34322f` → `#141312`; the body solid `#e9e5db` and the sixth wall `#f7b33c`, the middles of `icon.svg`'s two gradients. Glass, specular, shadows, translucency and the tinted specializations are unchanged; the groups are renamed Body and Sixth wall |
| `Assets.car` | compiled from `AppIcon.icon` on this Mac by Xcode's `actool` (Xcode 27.3, `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer`, the flags of 740e6b5f's workflow); `assetutil --info` lists `AppIcon` |

The PNGs were rendered headless by Chromium (Playwright from `node_modules`), each SVG drawn at its
target size, on a transparent background. The 16 and 32 pt slots of the `.icns` (16, 32 and 64 px) take
the small cut, following identity §3's "32 px and below use the small cut". Liquid Glass has one drawing
for every size, so its 16 and 32 px renditions are the full mark.

To change the icon again: edit the sources in `identity/img/logo/anel/`, wrap `icon.svg` and
`icon-small.svg` as above, render the sizes in the table, `iconutil -c icns` the iconset, rebuild the
`.ico`, copy `body.svg`/`lit.svg` into `AppIcon.icon/Assets/`, and run
`xcrun actool src-tauri/icons/AppIcon.icon --compile <out> --app-icon AppIcon --include-all-app-icons --enable-on-demand-resources NO --development-region en --target-device mac --minimum-deployment-target 12.0 --platform macosx --output-partial-info-plist <out>/p.plist`.
`bun tauri icon` alone would not apply the small cut.

## Pictures

Lossless WebP, true pixels plus the small sizes at ×4, on a dark and a light ground. `-before-` is
`main` at b00e335f, `-after-` this branch.

- `icon.icns` at 16, 32, 64, 128 and 512: [before dark](app-icon/icns-before-dark.webp) →
  [after](app-icon/icns-after-dark.webp) · [before light](app-icon/icns-before-light.webp) →
  [after](app-icon/icns-after-light.webp)
- `AppIcon.icon` as `actool` flattens it (the `AppIcon.icns` it writes beside `Assets.car`; `assetutil`
  does not export the `.car`'s renditions) at 16, 32, 128 and 256:
  [before dark](app-icon/glass-before-dark.webp) → [after](app-icon/glass-after-dark.webp) ·
  [before light](app-icon/glass-before-light.webp) → [after](app-icon/glass-after-light.webp)
- `icon.ico` at 16, 24, 32, 48 and 256: [before dark](app-icon/ico-before-dark.webp) →
  [after](app-icon/ico-after-dark.webp) · [before light](app-icon/ico-before-light.webp) →
  [after](app-icon/ico-after-light.webp)

Not checked here: the Dock, Finder and Launchpad on macOS 26 in the Default, Dark, Clear and Tinted
styles, which only the installed app shows (the human, after v0.39.1). macOS caches app icons, so
the Dock may keep the old one for a while after the update; restarting the Dock (`killall Dock`) or
logging out usually refreshes it (not verified here).
