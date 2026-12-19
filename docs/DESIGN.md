# Desktop UI design rules

These rules cover the desktop app in `apps/desktop`: the console window and the
overlay drawn on top of a remote session. The website and the mobile companion
follow the same spirit but are not covered here.

The tokens live at the top of `apps/desktop/src/styles.css`. Accent, surface
and corner presets are applied at runtime by `apps/desktop/src/theme.ts`.

## Principles

1. One action stands out per screen. On a device page that is **Connect**.
2. Hierarchy comes from size, weight and text color. Boxes, shadows and color
   are not used to rank content.
3. Color carries meaning. The accent marks selection and the primary action.
   Green, amber and red describe state. Everything else is neutral.
4. Surfaces in the console are opaque. Only layers drawn over remote video may
   be translucent.
5. Motion confirms that something changed. It does not decorate.
6. Labels are plain nouns. Settings do not carry slogans.

## Color

| Role | Tokens |
|---|---|
| Surfaces | `--bg-main`, `--bg-sidebar`, `--bg-surface`, `--bg-subtle`, `--bg-hover`, `--bg-active` |
| Lines | `--border`, `--border-strong` |
| Text | `--text-1` (primary), `--text-2` (secondary), `--text-3` (meta, disabled) |
| Accent | `--accent`, `--accent-soft`, `--accent-border`, `--accent-fg` |
| State | `--green` (online, success), `--amber` (degraded, reconnecting), `--danger` (errors, destructive actions) |
| State tints | `--green-soft`, `--amber-soft`, `--danger-soft` and the matching `-border` tokens |
| Over video | `--glass-bg`, `--glass-sub-bg`, `--glass-border`, `--topbar-bg` |

- The link type (LAN, P2P, Tailscale, relay) is information, not a state. It
  is shown in neutral text.
- Literal colors are allowed only for text and controls drawn over a photo or
  video, the platform's window controls, the custom-color swatch and the logo.

## Type

| Token | Size | Use |
|---|---|---|
| `--fs-xs` | 11px | Badges, meta lines, captions |
| `--fs-sm` | 12px | Secondary lines and descriptions |
| `--fs-md` | 13px | Body text and controls (default) |
| `--fs-lg` | 15px | Page, drawer and dialog titles |
| `--fs-xl` | 20px | The Connect action |

- `--fs-display` (32px) is reserved for the pairing PIN. Text inside SVG
  diagrams uses the diagram's own units.
- Two weights: `--fw-regular` (400) and `--fw-strong` (600). Microsoft YaHei on
  Windows has no medium weight, so 500 renders as 400 there anyway.
- Monospace (`--mono`, `.fd-mono`) is for IP addresses, ports, versions, codes
  and keys. It is never mixed with Chinese text.
- No letter-spacing, except the PIN.

## Spacing

Even pixel values up to 16, then multiples of 4:
`0 2 4 6 8 10 12 14 16 20 24 28 32 40 48 56 64`. 1px is allowed for hairline
offsets.

## Corners

- Use `--radius-sm`, `--radius-control`, `--radius-tile`, `--radius-card` and
  `--radius-modal`. They follow the corner setting (square, 6px, 12px).
- Full pills are only for switches, sliders, progress bars and scrollbars.
- Circles are only for status dots and color swatches.
- Buttons, tags, chips and segmented controls are rounded rectangles.

## Elevation

- Cards, buttons and tags have no shadow. A 1px `--border` separates them.
- `--shadow-sm`: the selected segment and the switch knob.
- `--shadow-pop`: menus, popovers, toasts and tooltips.
- `--shadow-modal`: dialogs and drawers.
- No inset highlights, glows or text shadows. Text over a photo may use one
  small shadow to stay legible.

## Translucency

`backdrop-filter` is used only by the remote-session overlay (top bar, control
center, its menus and tooltips), always as `blur(16px)` without saturation.

## Motion

| Token | Duration | Use |
|---|---|---|
| `--dur-fast` | 120ms | Hover and color changes |
| `--dur` | 160ms | State changes, menus |
| `--dur-slow` | 240ms | Drawers, dialogs, sliding indicators |

- Animate opacity, color and position only.
- No hover lift, no press scale, no pulsing or glowing decoration.
- Spinners, progress bars and loading placeholders may loop.

## Checking a change

Run `npm run audit:style` in `apps/desktop`. It prints counts of literal colors,
font sizes and weights, off-scale spacing, pill radii, shadows, blur and
motion. A change should not raise any of them. Counts at the time these rules
were adopted:

| Measure | Before (v0.3.14) | After |
|---|---|---|
| Literal colors in rules | 95 | 30 |
| Font sizes (stylesheet / inline) | 15 / 8 | 6 / 4 |
| Font weights (stylesheet / inline) | 11 / 3 | 2 / 2 |
| Spacing values off the scale | 14 | 0 |
| Pill or circle radii | 54 | 27 |
| `backdrop-filter` | 11 | 4 |
| Box shadows | 43 | 24 |
| Inset highlights | 25 | 0 |
| Hover lift or press scale | 28 | 0 |
| Letter-spacing | 10 | 1 |
| Monospace uses | 61 | 20 |

The remaining literal colors are the exceptions listed under Color. The
remaining pills and circles are switches, sliders, progress bars, scrollbars,
status dots and swatches.
