# Product

<!-- impeccable:product-schema 1 -->

## Platform

macos

Native macOS app built with AppKit from Rust (objc2 bindings). None of `web`, `ios`, `android` or `adaptive` fits; design follows macOS Human Interface Guidelines and AppKit conventions.

## Users

Two groups who meet in one flow:

- People who quickly look at documents, images and Markdown and want a pleasant, readable preview.
- Developers and power users who open logs, config files, files without an extension and binaries to see what is really inside.

The usual flow starts light (preview) and goes deeper when needed (text, then hex).

## Product Purpose

Moru opens any regular file read-only and shows it as far as it can be shown: a rendered preview, decoded text, or raw bytes. Success is that a user can always see what a file contains, whatever its format, without risk of changing it.

## Positioning

Read-only, so opening a file is always safe, and one window shows any file through preview, text and hex to the last byte. Quick Look shows only known formats; text editors and hex editors can modify files and each covers one view.

## Operating Context

- Files arrive from Finder (Open With, drag to the Dock icon), from the Open panel, or from links inside a Markdown preview.
- Large files: text and hex views read 16 KiB pages, so the window must stay responsive on files of any size.
- Markdown previews render in a web view with JavaScript off and a strict content security policy.

## Capabilities and Constraints

- Views: Preview (Quick Look, or rendered Markdown), Text (UTF-8 or UTF-16 with BOM, paged), Hex (all files, paged).
- Status line shows encoding and file size.
- The app never writes to opened files.
- Editing (new document, edit, save) is out of scope for now. An editor is planned later as its own feature branch; until then the toolbar offers Open only.
- Minimum macOS 11. No new crate dependencies without a strong reason; the `reader` crate uses only the Rust standard library.
- UI is built in code (no Interface Builder files).

## Brand Commitments

- Name: Moru (bundle id `app.moru.viewer`).
- UI text is Korean today.

## Evidence on Hand

- README.md describes the product and its views.
- No logo beyond the system document-and-magnifier symbol on the empty window. No screenshots, testimonials or usage data exist; do not invent them.

## Product Principles

1. Safety first: nothing in the UI suggests or allows editing a file.
2. Always show something: every file opens in some view, down to raw bytes.
3. Light by default, deep on demand: preview first, text and hex one click away.
4. Native, not novel: behave like a well-made Mac app, so the content stays the focus.
