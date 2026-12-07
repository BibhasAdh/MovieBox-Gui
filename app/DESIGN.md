# MovieBox UI design

A dark, cinematic interface: artwork first, large display type, pill-shaped controls.
Apply these rules to every new screen.

## Colour

| Token | Value | Use |
| :--- | :--- | :--- |
| `--bg` | `#0a0909` | Page background |
| `--surface` | `#141313` | Panels, posters while loading |
| `--raised` | `#1d1c1c` | Menus, dialogs |
| `--glass` | `#ffffff12` | Secondary buttons and fields |
| `--line` | `#ffffff1a` | Hairline borders |
| `--text` | `#ffffff` | Headings, primary button fill |
| `--muted` | `#a3a1a1` | Secondary text |
| `--accent` | `#e5484d` | Logo, eyebrow rule. Never for large fills |
| `--star` | `#f5c518` | Rating star, quality badge |

## Type

- **Outfit** (600-700, tight tracking) for titles: hero 56-68px, page 30px, row 22px.
- **Inter** for everything else, 14px.
- **Eyebrow**: 11px, bold, uppercase, 0.12em tracking, above a title.

## Shape and spacing

- Buttons, fields and chips are pills (`999px`). Posters and panels use `12px`.
- Page gutter `--gutter`: `clamp(20px, 3vw, 64px)`.

## Buttons

- **Primary**: white fill, black text. One per view.
- **Secondary**: glass fill with a hairline border.
- **Ghost**: no fill until hover.
- **Round**: 44px circle for icon-only actions.

## Layout

- **Top bar**, over the content: logo, Home, Movies, TV Shows, Live TV, Watch party,
  More (History, Addons, Settings), then search (`Ctrl K`) and round Favorites and
  Downloads buttons.
  Transparent at the top of a page, solid once scrolled.
- **Hero**: full width, text bottom-left (eyebrow, title, rating and year, three-line
  summary, Play, Details, heart), then slide indicators with pause, previous, next.
  Providers only supply portrait posters, so the poster sits sharp on the right over a
  blurred copy of itself.
- **Grid**: below the hero, one grid of posters, most popular first, each with its rating.
- **Details**: poster beside rating, genres, description and credits. Sources are a
  dropdown next to Play. Below: Episodes (series), Cast, Details, and popular titles.
- **Lists and forms** (downloads, settings and so on): a single column under the page title.

## Player

- Top left: breadcrumb pill, **Home** (closes the player) then the title.
- Bottom, over a black gradient:
  1. Title in Outfit.
  2. Seek bar with the time (`0:02 / 1:30:06`) at its right.
  3. Left: round white play/pause, back 10s, forward 10s, volume.
     Right: subtitles, quality badge, audio settings, a divider, fullscreen.
- Controls fade out after 3 seconds of inactivity.
