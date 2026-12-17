---
name: Moru
description: A read-only Mac file viewer; the file owns the window and the chrome is a paper layer over it.
colors:
  indigo-segment: "#2F4B7C"
  indigo-segment-dark: "#4A68A6"
  indigo: "#2F4B7C"
  indigo-dark: "#6D8ECE"
  paper: "#F7F6F2"
  paper-dark: "#171615"
  ink: "#1C1B1A"
  ink-dark: "#ECE9E4"
  lattice: "#5E5248"
  lattice-dark: "#A69A8E"
  well: "#EEEDE8"
  well-dark: "#22201E"
  rule: "rgba(94, 82, 72, 0.22)"
  rule-dark: "rgba(166, 154, 142, 0.24)"
typography:
  prompt:
    fontFamily: "-apple-system (SF Pro)"
    fontSize: "15px"
    fontWeight: 400
  status:
    fontFamily: "-apple-system (SF Pro)"
    fontSize: "12px"
    fontWeight: 400
  figures:
    fontFamily: "-apple-system (SF Pro), monospaced digits"
    fontSize: "12px"
    fontWeight: 400
    fontFeature: "tnum"
  hex:
    fontFamily: "ui-monospace (SF Mono)"
    fontSize: "12px"
    fontWeight: 400
  reading:
    fontFamily: "-apple-system (SF Pro)"
    fontSize: "15px"
    fontWeight: 400
    lineHeight: 1.65
  reading-heading:
    fontFamily: "-apple-system (SF Pro)"
    fontSize: "2em"
    fontWeight: 700
    lineHeight: 1.25
  reading-code:
    fontFamily: "ui-monospace, Menlo, monospace"
    fontSize: "13px"
    fontWeight: 400
rounded:
  code: "6px"
spacing:
  chip-gap: "7px"
  pager-gap: "6px"
  bar-inset: "16px"
  tab-bar: "32px"
  info-gap: "16px"
  text-inset-x: "28px"
  text-inset-y: "20px"
  footer: "32px"
components:
  segment-selected:
    backgroundColor: "{colors.indigo-segment}"
    textColor: "#FFFFFF"
  status-dot:
    textColor: "{colors.indigo}"
    size: "6px"
  footer-status-row:
    backgroundColor: "{colors.paper}"
    typography: "{typography.status}"
    height: "{spacing.footer}"
    padding: "0 16px"
  tab-bar:
    backgroundColor: "{colors.paper}"
    height: "{spacing.tab-bar}"
  toolbar-icon:
    textColor: "secondaryLabelColor"
  empty-mark:
    textColor: "{colors.lattice}"
    size: "54px"
  reading-code-block:
    backgroundColor: "{colors.well}"
    typography: "{typography.reading-code}"
    rounded: "{rounded.code}"
    padding: "12px 16px"
---

# Design System: Moru

## Overview

**Creative North Star: "창호지 (Paper Window)"**

Moru shows a file the way light shows through 창호지, the paper of a Korean lattice window. The file fills the whole window edge to edge and scrolls under the title bar; the chrome is a thin paper layer over it, not a stack of opaque grey bars around a boxed content area. The window ground is one warm paper tone in light mode and lacquer in dark mode, and the reading surfaces use that same ground, so chrome and content read as one sheet.

Everything else is native AppKit: the system title bar with the file's proxy icon, a native segmented control, SF Symbols, system label colours, system fonts. The voice is quiet and exact. One colour, indigo, carries meaning in the chrome and appears in exactly two places. Lines are hairlines; there are no boxes and no shadows. Motion is short fades only.

**Key Characteristics:**
- Paper ground (`paper`) behind chrome and content alike; follows system light/dark.
- One indigo, in the chrome only on the selected view segment and the footer status dot.
- Two full-width hairlines: under the tab bar and above the footer. Nothing else is boxed.
- Monochrome toolbar icons; numbers in tabular figures; hex in SF Mono.
- The file fades up 160 ms on open, views cross-fade 120 ms, Reduce Motion makes both instant.

## Colors

A warm neutral paper-and-ink palette with a single deep indigo accent. Every colour is a light/dark pair resolved at draw time (`dynamic()` in window.rs, `prefers-color-scheme` in the Markdown stylesheet).

### Primary
- **쪽빛 Indigo, Segment** (`indigo-segment` / `indigo-segment-dark`): the selected segment's bezel in the view switcher. The dark variant is lighter than the light one but kept deep enough for the white segment label to clear 4.5:1.
- **쪽빛 Indigo** (`indigo` / `indigo-dark`): the 6 pt status dot in the footer. Inside a rendered Markdown document it also colours links and, at 28% mix, the text selection.

### Neutral
- **Paper** (`paper` / `paper-dark`): window background, text/hex view background, Markdown page background. The single ground of the app.
- **Ink** (`ink` / `ink-dark`): body text in rendered Markdown. Native views use `textColor`.
- **Lattice Brown** (`lattice` / `lattice-dark`): the empty window's mark; in Markdown, quiet text (blockquotes, table headers) as `--quiet`.
- **Lattice Rule** (`rule` / `rule-dark`): 1 px rules in Markdown (under h1/h2, table rows, blockquote edge, hr).
- **Well** (`well` / `well-dark`): inline code and code-block fill in Markdown.
- Native chrome text (status label, size, prompt, toolbar icon) uses `secondaryLabelColor`; chrome hairlines use the system separator (`NSBox` separator).

### Named Rules
**The Two Places Rule.** In the app chrome, indigo appears only on the selected view segment and the footer status dot. Buttons, icons, hairlines, labels and the pager never take it. Its rarity is what marks "this is the view you are in".

**The One Ground Rule.** Chrome and content share `paper`. No surface gets its own fill to separate it from its neighbour; hairlines do that.

## Typography

**UI Font:** SF Pro (system font)
**Figures:** SF Pro with monospaced digits (`monospacedDigitSystemFont`)
**Mono Font:** SF Mono (`monospacedSystemFont`, `ui-monospace` in Markdown)

**Character:** Entirely system type, so Moru reads like the OS around it. Hierarchy comes from size and colour, not from weight or extra faces.

### Hierarchy
- **Window title** (system, bold): the file name in the title bar, with its proxy icon. Provided by AppKit.
- **Prompt** (400, 15px): the empty window's single line, in `secondaryLabelColor`.
- **Status** (400, 12px): file kind or encoding in the footer, `secondaryLabelColor`.
- **Figures** (400, 12px, tabular digits): file size, page input and page total. Any number that sits in chrome uses this.
- **Hex** (400, 12px, SF Mono): the hex view.
- **Text view** (system font at the user's chosen size): decoded text.
- **Reading** (400, 15px/1.65, max 72ch): rendered Markdown body; headings 1.25 line height, h1 at 2em; code 13px mono.

### Named Rules
**The Tabular Figures Rule.** Every number in the chrome (size, page, page total) is set with monospaced digits so it does not jitter as it changes.

## Layout

The window is full-size content: the title bar is transparent while empty and becomes the standard translucent bar once a file is open. The Open icon sits in a trailing title-bar accessory. Each pane starts with a 32px tab bar under the title bar; the file views start below it.

The footer is a 32px row pinned to the bottom, transparent over the paper: kind/encoding with the indigo dot on the left (16px inset), the pager, size and view switcher on the right (16px inset, 16px between groups, 6px inside the pager). The text view's content inset is 28px × 20px; Markdown pages are centred at 72ch with 28px/32px/48px padding.

The empty window holds one mark and one line, centred, 14px apart. Minimum window size 660 × 320; default 860 × 560.

## Elevation & Depth

Flat. There are no shadows anywhere in the app or the Markdown stylesheet. Depth comes only from the system's own title-bar material over scrolled content and from the two hairlines.

### Named Rules
**The Hairline Rule.** Exactly one full-width hairline under the tab bar and one above the footer, both drawn by the app with the system separator box. Do not add boxes, borders or extra rules in the chrome; tabs have no dividers between them.

## Shapes

Native control shapes only (segmented control, push buttons, text field). The one custom radius is 6px on code in rendered Markdown. Rules are 1px; the status dot is a 6 pt filled circle symbol.

## Components

### View Switcher (segmented control)
- Native small `NSSegmentedControl` (11px label), three segments (Preview, Text, Hex / 미리보기, 텍스트, 16진수), at the trailing end of the footer, after the size. One per pane. Preview is left out for plain text files, whose preview would only repeat the text.
- **Selected:** bezel `indigo-segment`, white label. **Unselected:** native.
- **Disabled:** the whole control while the window is empty; single segments when the file cannot be shown that way.

### Tab Bar
- 32px, transparent over paper, hairline at the bottom. Tabs are 96–220px wide: 16px file icon, name (truncated in the middle, " · parent" added when two names match), borderless `xmark` close button.
- **Shown tab:** name in `labelColor` at medium weight, close in `secondaryLabelColor`. **Other tabs:** regular weight `secondaryLabelColor`, close in `tertiaryLabelColor`. No fill, no indigo, no dividers.
- Dragging a tab shows a 2px `labelColor` insertion line in the bar, or a borderless `labelColor` 8% wash over the half or whole pane it will land on. Both are transient and never indigo.

### Toolbar Icon Button
- SF Symbol (`folder` for Open), borderless, tinted `secondaryLabelColor`. The title becomes tooltip and accessibility label.
- Borderless on purpose: a bordered toolbar bezel paints its symbol in the accent colour and ignores the tint.

### Footer Status Row
- 32px, transparent over paper, hairline on top. Left: 6 pt indigo dot, 7px gap, kind or encoding label (status type). Right: pager (native Previous/Next buttons, a 66px page field, "/ N" total) shown only for paged text/hex, then size in tabular figures.

### Empty Window
- `rectangle.split.2x2` lattice symbol at 44 pt, light weight, in a 54px frame, tinted `lattice`; under it one prompt line ("읽을 파일을 선택하세요" / "Choose a file to read"). Nothing else; Open lives in the title bar.

### Rendered Markdown
- Paper page, ink text, indigo links with 0.2em underline offset, lattice rules under h1/h2 and between table rows, `well` code with 6px radius, quiet blockquotes with a 1px left rule, tabular figures in tables.

### Copy
- Korean and English string tables; sentence case, plain verbs ("파일 열기…" / "Open…"), ellipsis for actions that open a panel, typographic quotes and apostrophes ("Can’t open “name”"), sizes as grouped digits plus unit ("3,745바이트" / "3,745 bytes").

## Do's and Don'ts

### Do:
- **Do** keep indigo to the selected segment and the footer status dot in the chrome (The Two Places Rule).
- **Do** use `paper` as the ground for any new view, so content and chrome stay one sheet.
- **Do** use borderless SF Symbol buttons tinted `secondaryLabelColor` for toolbar actions.
- **Do** set chrome numbers in monospaced-digit system type; set raw bytes in SF Mono.
- **Do** fade only: 160 ms reveal, 120 ms view switch, instant under Reduce Motion.
- **Do** add every UI string to both the Korean and English tables.

### Don't:
- **Don't** tint toolbar icons, buttons or hairlines indigo or the system accent.
- **Don't** use a bordered toolbar bezel for icon buttons; it ignores the tint.
- **Don't** mark the shown tab with a fill, an accent line or indigo; weight and label colour do that.
- **Don't** add shadows, cards or boxed panels; separate with the two hairlines only.
- **Don't** add a second mark, button or line to the empty window.
