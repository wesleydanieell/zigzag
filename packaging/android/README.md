# Experimental Android Studio port

Base: upstream ZigZag 0.1.15 (d5dbea5). This branch reuses the existing
Studio and Rust embroidery engine. It is not a separate Android editor.

## Build on Linux

Install the Android SDK (platform 36 and build-tools 36.0.0), NDK
29.0.14206865, Java/keytool, Python 3 and the Rust ARM64 target:

```sh
rustup target add aarch64-linux-android
export ANDROID_SDK_ROOT="$HOME/Android/Sdk"
export CARGO_TARGET_DIR="$HOME/.cache/zigzag-android-target"
packaging/android/build-apk.sh
"$ANDROID_SDK_ROOT/platform-tools/adb" install -r "$CARGO_TARGET_DIR/android-apk/zigzag-android-debug.apk"
```

The APK uses an isolated experimental package ID, NativeActivity, OpenGL
ES, the upstream compact layout and app-private storage. No internet,
Bluetooth or broad storage permission is requested.

## Current scope

- Core and Studio cross-compilation for ARM64.
- NativeActivity entry point and debug APK packaging.
- Java StudioActivity window bridge forwards real system bar/cutout insets
  to the Rust layout, including edge-to-edge Android 15/16.
- Android toolbar with a consolidated menu, direct Undo/Redo, larger tool
  targets, scrollable rail and larger playback controls.
- Existing touch pinch/pan logic and default compact UI.
- Desktop-only agent programs, updater and quit capability disabled.
- Native file picking is explicitly unavailable until a Storage Access
  Framework adapter is implemented; import/export is not yet usable through
  the Android UI.
- Accessibility bridge, clipboard, stylus-specific input, hardware keyboard,
  pause/resume and activity recreation need device validation.
- The standalone Android package builds the shared Studio as a cdylib.
  Unused desktop entry points still produce Android build warnings.
- APK is a debug build, not tuned for size or performance.

## Next checkpoints

1. Initial install/launch on Redmi Pad 2 passed; user confirmed drawing
   is usable. Android 16 landscape screenshot confirms the top (70 px)
   and bottom (36 px) safe areas and restored test document. Validate
   portrait, split screen, pause/resume, touch flyouts and pen ergonomics.
2. Add native Android file picker and export using content URIs, not raw paths.
3. Test PES and DST parity with desktop on representative designs.
4. Adapt pen/palm rejection, keyboard/IME, touch targets and side panels.
5. Evaluate WGPU/Vulkan, performance and Android accessibility integration.
6. Add repeatable regression tests before proposing upstream changes.

## Tablet workspace (2026-11-30)

Android now starts with an icon-only right dock and an unobstructed canvas.
Tap an icon to open or close a floating panel, or use its existing header
menu to dock, detach and group it. A panel flyout remains open while editing
the canvas and is constrained to the canvas rather than the system bars.
Layers and Sequence have distinct rail icons on Android. The chrome is
40/34 points (top/bottom), with 38/40-point tool/panel rails and smaller
glyphs. New installations start at 100% UI scale; existing explicit scale
preferences are retained. The old experimental panels.json is not overwritten;
the tablet layout is saved separately as panels-tablet.json, retaining
non-layout options on migration. Reset Panels restores the tablet default.

No embroidery model, tools, stitch settings or export formats were removed.
Desktop layouts are unchanged by default. Agent/platform integrations and
native file picking are still pending. Validate portrait and split screen,
multiple detached windows, stylus interactions and all panel drag paths.

## Touch, pen and compact controls (2026-11-30)

Settings > General > Touch & Pen (Toque e caneta) saves per-user options:
pen-only canvas editing, optional one-finger pan, two-finger pan,
pinch zoom, palm rejection while the precision pointer is down, and
remappable two-/three-finger taps (Undo/Redo by default). Touch may still
operate normal UI controls in pen mode. Recognize a tap only if all
contacts lift quickly (320 ms), stay within movement tolerance (12 egui
points), and are not canceled. Navigation and shortcuts are mutually
exclusive; cancel provisional edits and suppress the emulated release.
Actual OS palm cancellation remains honored regardless of the optional
extra rejection setting.

The Android backend preserves native stylus/eraser/mouse identity; see
vendor/README.md. This initial implementation does not promise hardware
palm detection on every device. Real Smart Pen testing, simultaneous
pen/finger transitions, hover and pen-button bindings still need device
validation. Do not implement camera rotation by rotating the embroidery
document: separate view transform required.

Top chrome offers Fill, Satin, Run, Contour and a menu of all 13 types
for compatible selected objects. Bottom chrome groups playback and
adaptive scrubber, production details and view settings. Desktop chrome
remains unchanged. Portrait/split screen and long translations need
manual validation.

References for gesture design:
- Adobe Illustrator for iPad, Touch shortcuts and gestures:
  https://helpx.adobe.com/illustrator/ipad/get-started/shortcuts-and-gestures/touch-shortcuts-gestures.html
- Affinity Command Controller:
  https://www.affinity.studio/help/workspace-command-controller/
- Android advanced stylus features:
  https://developer.android.com/develop/ui/views/touch-and-input/stylus-input/advanced-stylus-features

Next: floating modifier controller (Shift/Alt/Ctrl with hold/latch);
configurable long press/context action, fast fit gesture, hardware pen
buttons and expanded regression coverage. Prefer native editor commands
over duplicate gesture-only implementations.

Validation: 8 touch tests passed, including remapping, preference
roundtrip, precision-pointer editing, cancellation, and delayed
emulated mouse release. Android ARM64 debug APK built/signed and
installed/launched on Redmi Pad 2; physical palm and multi-touch testing
remains pending.

## Tablet workspace refinements (2026-11-30)

- Main menu uses an icon and the original category/submenu hierarchy.
  Long menus have bounded vertical scrolling, including Object.
- The stitch tools remain in the original title bar by default, with four
  common types, ellipsis for the full picker, and quick properties of the
  primary selected subject. View Options controls visibility and docked/
  floating placement; pull the six-dot grip downward to detach.
- Footer displays playback, progress and available production counts; the
  details popup retains units, speed, dimensions, estimated time, planning
  time and status. No desktop command was removed.
- Floating panels and dock flyouts have a corner resize grip with saved
  dimensions; docked panels use a central resize grip. Layer/sequence
  thumbnails act as reorder handles, leaving the row available to scroll.
  Row-local widget identities prevent duplicate end-command widgets.
- Settings > General > Touch & Pen offers an optional floating Shift/Alt/Ctrl
  controller with latched modifiers for editor interactions (not global
  keyboard shortcuts). Gesture mappings also include duplicate/group/ungroup.
- Device screenshots verify the same-line toolbar, successful detach, and
  clean layer/sequence rendering. Physical stylus and resize/reorder
  ergonomics, narrow windows and all modifier/tool combinations need
  manual validation. Native file access is still pending.

## Attached popups and docking gestures

The default tablet interaction moves a popup by its header without removing
its rail icon. Pull a rail icon into the canvas to detach its panel/tool
group; closing a detached tool group restores its slot. Settings > General
> Touch & Pen > Floating panels > Detach on header drag restores the
alternative header-detaches behavior. Panel popup positions are saved in
panels-tablet.json; tool menu positions are remembered for the session.
The stitch toolbar can also be docked by dragging it back to the title bar.
Verified by ADB screenshots: moving Layers and the Shapes popup retains the
rail icon and leaves the canvas unchanged. 63 dock tests and 8 touch tests
passed; direct tool-icon detachment and physical stylus ergonomics still
need manual validation after the final adjustment.

## Command wheel, stable resizing and extra gestures

The optional command controller is now a radial Shift / Alt / Ctrl wheel
(see Affinity's Command Controller documentation linked above). Tap a
sector to latch/unlatch, hold it for a temporary modifier, or slide from
the center toward the sector and release outside the ring to latch it.
Tap the center to clear; hold the center for 450 ms before moving to
reposition. Position is saved relative to the canvas, not absolute device
pixels. It has its own native contact route, so pressing it does not
claim the canvas's emulated pointer. Locks combine; focus loss cancels
a temporary hold. Existing modifier consumers in selection, shapes,
pen, curvature, lasso, build tools, measure and eyedropper are reused.
Virtual modifiers do not synthesize global keyboard shortcuts.

Floating resize captures the initial rendered rectangle and clamps the
moving edges. The opposite top corner is fixed. Right-attached popups
resize from bottom-left; other floating windows from bottom-right.
The previous incremental anchor drift is removed.

Touch & Pen settings now include fast inward pinch to fit (opt-in),
long press context menu or mapped action, and independent primary /
secondary pen button mappings (disabled by default; hover only and
only when the Android driver reports a stylus button event). A rapid
pinch must shrink to half its original spread, without large translation
or cancellation; no change to document geometry. The canceled-palm /
new-pen-same-frame regression preserves the new pen press.

Tests: 64 dock, 10 touch and 3 wheel tests passed. Device checks:
right-side Layers resize kept the opposite corner fixed; wheel displayed,
latched Shift via tap and unlocked via outward swipe. Actual simultaneous
finger+Smart Pen, button events, long press in pen mode, fast pinch,
rotation, accessibility and portrait/split-screen need further validation.
The native Android file picker / safe document persistence and export,
view-only rotation and complete feature parity remain open; do not claim
that they are implemented by this iteration.

## Native file workflow and contextual delete

The contextual task bar now has Delete beside Duplicate, using the same
undoable editor action (the button is now Android-only). Verified on the tablet:
deleting the sun in examples/badge.svg removed it and Undo restored it.

Android File > Open, Place, Save As and single-file Export now use Storage
Access Framework, with no broad storage permission. The Java FileBridge
uses provider content URIs and persistable grants, imports to a per-URI
private snapshot, and validates extensions. Rust keeps using the core
document/format writers; output is staged before publishing, and a failed
publish does not replace the last private snapshot or mark the edit saved.
Opening a different tab while a picker is pending cannot redirect a Save
As or export. The provider's actual destination write is not guaranteed
atomic; slow providers may block the Rust event loop on publish. Recent
files refer to private snapshots; external changes and grant revocation
need further workflow testing. EXP export remains blocked until a folder
grant can preserve its accompanying INF file.

Redmi Pad 2 smoke test: canceled Save As, opened badge.svg from Downloads,
saved a separate editable SVG, and exported PES and DST to Downloads.
Both files matched the desktop CLI output from the saved SVG byte for
byte (3265 planned stitches, four colors, three trims). This is one
design, not a blanket format or machine validation. Physical sewing,
provider failure/restart, Place/raster import, and other formats need
further tests. The original untitled document was left untouched.

## Quick thread palette and paired EXP export

The optional floating palette is available from View Options and the
bottom status strip. It uses the design's distinct threads or the existing
chart/user palette, with horizontal scrolling. A swatch applies to the
current subjects as a single undoable edit; with no selection it sets the
next drawing's color instead. The drawing thread and normalized palette
placement are stored in the workspace layout. The palette is compact
when the design contains few colors. Nine thread tests and the layout
round-trip passed; palette rendering and recoloring were seen on the
Redmi Pad 2. Final grip movement and physical stylus interactions need
additional device testing.

EXP now uses ACTION_OPEN_DOCUMENT_TREE. Both files are encoded in a
private cache directory first, then created in the selected provider
folder with a common unused basename. It does not truncate an existing
pair, and attempts to remove only newly created documents on failure.
Providers do not guarantee an atomic two-document transaction. This
supersedes the previous EXP export restriction; the Android build passed,
but paired export still needs a completed device/provider round-trip.

The agent help click regression selected the wrong identically named
menu; the test now locates the actual link by accessibility role and
passes in isolation. The two existing text-fit failures are not fixed
by widening all form labels: that introduces clipping in lettering.
View-only rotation remains pending; its implementation must audit all
canvas transforms, hit tests, bounds and overlays.

## Status details and local Pen undo

The tablet status details use a non-menu popover with inline unit and
playback speed choices, keeping it open while either changes. Unit
changes use the original display-unit command; playback presets do not
change the machine stitch estimate. The popover scrolls on short windows.
A UI test clicks successive units and playback speed without reopening it.

An Undo-mapped touch shortcut now removes the last draft anchor while
the Pen tool is drawing an unfinished path. This shares Backspace's
implementation; the document history is untouched until the path is
finished. Other mappings remain unchanged. Tests cover three successive
two-finger taps with finger and pen-only input. Device verification of
physical simultaneous contacts remains pending.

The document form's longer Narrow satin and Preview on labels have
localized width overrides; the French Sewing label is shortened.
The translation fit audit reports all failing locales rather than
stopping at the first. All four fit tests passed.

## Platform isolation and upstream contribution

The Android APK is built by the standalone package in this directory.
The root Cargo.toml and Cargo.lock are identical to upstream 0.1.15.
Only the Android package resolves the locally patched Winit; desktop and
CLI builds use the unmodified registry crate. The engine remains the
root zigzag library, and the studio source is shared. The packaging
manifest mirrors the studio dependency versions and must be kept in sync
when upstream updates them; the build script checks the package version.

Android-specific stitch chrome and playback details live in
src/studio/tablet_chrome.rs, compiled on Android or in its UI tests.
Platform-only features remain behind platform::TABLET_WORKSPACE or
target-specific compilation. Desktop ignores tablet layout preferences,
and writes the original preference keys. Delete on the contextual bar is
Android-only. Shared fixes such as unique row identities and translated
label sizing are deliberately independent of the mobile layout.

For review, use the separate feat/android-bootstrap branch based on
upstream/main. Its initial proposal uses ordinary registry Winit,
NativeActivity, private settings, safe-area insets, and a developer APK.
It deliberately excludes the experimental interface, modified Winit,
gestures and SAF. Subsequent contributions can introduce the file bridge
and touch features separately after feedback. Do not merge the entire
experimental branch as a single PR.

The current full Android build was installed and launched on Redmi Pad 2.
Desktop regression tests use the original root dependency lock; physical
stylus tests, other desktop operating systems, view rotation and further
separation of dock/touch policy remain open.

### Further platform isolation

The Android contact recognizer now lives in src/studio/touch/tablet.rs;
non-Android builds use the pre-existing touch navigation implementation.
The first accepted pan applies the entire movement since both fingers
landed, rather than dropping the small movements while a potential tap
is being recognized. Adding/removing a contact rebases the centroid.
Focus loss discards pending gestures rather than replaying stale input.
The 12 touch tests pass, including the new pan regression.

### View rotation implementation boundary

Do not apply a document/object rotation to implement a camera gesture.
A future camera angle must be transient view state, independent of the
document, plan, undo history and exported machine bytes. The current
view maps design coordinates to screen points with uniform scale and
translation. An angle requires the same forward/inverse transform in:

- CPU cached stitch meshes (cache origin/style and moved-block affine);
- GPU stitch uniforms in both renderers (compose camera and object affine);
- hoop/background images, rulers and grid, and isolation/sewing masks;
- selection handle geometry, hit testing and marquee, shape/pen/node tools;
- pan/zoom/fit around an anchored finger centroid, with a reset to zero.

The current viewport is still axis aligned. Do not enable a rotation
gesture before those consumers are coherent and tested; a rotated
rendering alone would make selection/resize inaccurate. Keep the gesture
and controls Android-specific, and the zero-angle desktop path unchanged.
