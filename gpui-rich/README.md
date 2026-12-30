# gpui-rich

A rich text document model, layout engine and editor for GPUI Kit, taken from
[gpui-rich 0.1.0-pre.3](https://crates.io/crates/gpui-rich/0.1.0-pre.3) (Apache-2.0 OR MIT)
and kept here on this repo's GPUI Kit 0.12.

Changes from the published crate:

- GPUI Kit 0.12 with its default features (the engine) instead of 0.10 without them.
- The explicit `IntoElement` impls are gone: GPUI Kit 0.12 implements it for every element.
- HTML import: colour, font and size set on a block (`<p style>`, `<td style>`, …) and `<font color>` reach its text.
- HTML export: pictures go out with `src`, which mail readers load, not `data-asset-id`.
- Paste: HTML other programs put on the Linux clipboard (after `text/html\n` in the metadata) pastes formatted.
- HTML import: a table without a `border` (layout tables in mail) draws its lines clear; common named entities (`&middot;`, `&mdash;`, …) decode.
- HTML: a block's last `<br>` ends its line instead of adding one, and empty lines go out as `<p><br></p>`, as browsers and mail readers expect.
