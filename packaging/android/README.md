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
- The Cargo example shares the desktop binary source to produce a cdylib;
  Cargo emits a duplicate-target-path warning. Other unused desktop entry
  points produce warnings in the Android build.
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
