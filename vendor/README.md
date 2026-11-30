# Vendored crates

## vectorcraft-trace, vectorcraft-geom

From [VectorCraft](https://github.com/storytold/vectorcraft) (the ArtCraft
team), commit `a3b93d585b3458c9296776a32fe6924c748ec3f7` (2026-11-29),
dual-licensed MIT OR Apache-2.0 (license files in each folder).

- `vectorcraft-trace`: Image Trace, used by `src/trace.rs` to turn PNG/JPEG
  logos into stitchable shapes.
- `vectorcraft-geom`: its geometry types.

What differs from upstream:

- The manifests: concrete versions instead of workspace inheritance.
- `vectorcraft-trace/src/raster.rs` decodes and encodes with the `image`
  crate, as ZigZag does everywhere else. Upstream moved to its own
  `craft-image-codecs` (a git dependency on `storytold/craft-libs`, which
  brings in several more decoders). The size limits, the first-frame GIF
  check and the box-filtered downscale there are upstream's; only the
  three functions that call a decoder (`decode`, `decode_to_fit`,
  `encode_png`) and the header probe are ours.
- `vectorcraft-trace/src/opaque.rs` (the outline of an image's opaque
  area; ZigZag doesn't call it, and it needs that codec crate) is left
  out, with its four tests in `src/tests.rs`.
- The trace image-quality harness (`tests/quality`) and the geom property
  tests (`tests/prop_geom.rs`) are left out.

To update: copy `crates/trace/src`, `crates/trace/tests/*.rs` and
`crates/geom/src` from a newer commit, put the three things above back,
and update the hash. Upstream's own tests can be run on the result from a
copy of the two folders outside this workspace (`cargo test --release` in
`vectorcraft-trace`): 376 unit and 11 boundary tests at this commit.

Ported pieces (not vendored) are credited where they live: CIEDE2000 in
`src/formats/mod.rs`, curve fitting and corner cutting in `src/bezier.rs`,
snap targets in `src/studio/snap.rs`.

## winit (Android precision input)

From [winit 0.30.13](https://github.com/rust-windowing/winit), crate
source at commit e9809ef54b18499bb4f2cac945719ecc2a61061b, Apache-2.0
(license in vendor/winit/LICENSE).

The released Android backend flattens stylus, eraser, mouse and finger
contacts to the same Touch representation. The small local change is
confined to src/platform_impl/android/{mod,contact_router}.rs and src/platform/android.rs:
- preserve the precision-pointer identity in bit 63 of the touch ID;
- honor Android FLAG_CANCELED and ToolType::Palm;
- optionally cancel and suppress finger contacts while a precision
  pointer is present. A suppressed contact must lift before re-entering.

The patch is scoped to packaging/android/Cargo.toml; desktop Cargo
resolution uses the original crates.io release. Rebase these Android changes when upgrading winit, or remove
the patch once upstream provides equivalent source/cancellation support.
The full crate source is retained for reproducible offline builds.

The tablet command wheel adds an independent circular contact route to the
same Android-only winit patch. A contact beginning in the visible wheel
is consumed before pointer emulation and can hold a modifier concurrently
with a precision pointer. OS cancellations still take precedence; disabling
the region clears its pending input. Stylus hover button rising edges are
also exposed, separately from active strokes. No non-Android backend is
changed. Retain these contracts when rebasing the local patch.
