# Mando — design reference (adapted)

Source: user-supplied "Resend — black velvet with violet neon" reference.
Adapted on purpose: **only colors, spacing, radii and numbers are taken
from it.** No downloaded fonts (system stack substitutes Inter/Commit
Mono), no hero/WebGL/marketing components, no weird extra components.
This is a simple remote + setup page; it just needs to look clean.

## Tokens (duplicated in both HTML files — keep in sync)

| Token | Value | Use |
|---|---|---|
| `--bg`, `--bg-inset`, `--surface` | `#000000` | canvas, inputs, panels |
| `--surface-2` | `#0b0e14` | buttons / raised rows |
| `--surface-3` | `#11151c` | hover / pressed |
| `--line` | `#292d30` | every 1px hairline border |
| `--text` | `#f0f0f0` | body text |
| `--strong` | `#ffffff` | headings, button labels |
| `--muted` | `#a1a4a5` | secondary text |
| `--smoke` | `#abafb4` | inactive nav, links |
| `--iron` | `#6e727a` | disabled / decorative only |
| `--accent` | `#9281f7` | violet: focus, links, identifiers |
| `--accent-hover` | `#baa7ff` | violet hover text |
| `--accent-dim` | `rgb(146 129 247 / .16)` | focus ring, tints |
| `--signal` / `--sky` / `--blue-dim` | `#3b9eff` / `#70b8ff` / `rgb(59 158 255/.12)` | selected nav state |
| `--success` | `#3ad389` | connected status only |
| `--danger-text` | `#ff9592` | power zone, delete, armed |
| `--danger-bg` / `--danger-solid` | `rgb(255 100 101/.08)` / `/.18` | danger wash, armed wash |
| `--danger-line` | `#7a3f3d` | danger border (alarm mixed into hairline) |

## Numbers

- Base unit 4px; element gap 16px; panel padding 32px on PC, 12–16px on mobile.
- Radii are two values only: **6px** buttons/inputs/badges/small controls,
  **16px** cards/panels/touchpad/QR. Pills reserved for nothing new.
- Elevation = 1px hairline borders on flat black. No drop shadows
  (focus rings excepted).
- Type (system substitutes): 12px labels, 14px small, 16px body,
  18–24px headings at weight 500–600, tracking −.02em on titles.
  Mono (system mono) only for data: QR, URLs, port/token values.
- Buttons stay **ghost**: transparent/black fill, 1px `--line`,
  white text; hover raises the border to white. Never filled accent.
  Mobile touch targets stay ≥48px (usability wins over the reference).
- Violet marks identifiers/links/focus only — never headings or fills.
  Blue is for the selected tab. Green/red are semantic status/danger.
- No gradients or glows on surfaces; the touchpad is flat black.
- Icons: inline Lucide SVGs (unchanged) for UI. Launcher icons are
  brand SVGs (Simple Icons, CC0) in brand color, resolved server-side
  from the item's icon key, falling back to name/URL detection and
  finally to generic Lucide globe/app-window. No emoji in the UI;
  `config.toml` stores only the icon key (or "" for automatic).
  Users can drop their own `{key}.svg` files into `icons/` next to
  the exe (see `icons/LEEME.md`); those load at startup, appear in
  the setup dropdown and override built-ins with the same key.
  Disney+ has no free brand icon in the sets used, so it uses the
  generic web icon unless the user supplies `icons/disneyplus.svg`.
