# Android contribution review: regression audit

2026-11-30. Experimental base 1c43a5b; bootstrap base e84f2ef.
This is a targeted review, not a completed audit or a release approval.

## Reproducible validation

Run from the repository root:
```sh
cargo test --locked --features gui-gl --bin zigzag-studio
packaging/android/build-apk.sh
```
The desktop manifest and lockfile must remain identical to the upstream
base for the Android-only bootstrap. Android has its own manifest and
lockfile. Neither the native Winit patch nor the experimental tablet UX
belongs in the bootstrap proposal.

## Targeted fault injection

The original code passed 13 selected tests. Seven deliberate faults
were then introduced together in a detached, disposable worktree and
compiled successfully. Each corresponding test was run separately,
and all seven failed with a test failure (not a compilation failure).

| Fault | Test |
| --- | --- |
| Ignore user zoom in safe-area conversion | insets_respect_density_zoom_and_all_four_edges |
| Reverse horizontal movement of left resize edge | tablet_resize_corners_follow_pointer_without_anchor_drift |
| Advance pan reference before accepting a gesture | tablet_pan_keeps_movement_before_tap_threshold |
| Dispatch global Undo for draft Pen paths | tablet_two_finger_undo_removes_only_the_last_draft_pen_point |
| Replace local snapshot before provider success | failed_publication_keeps_the_last_private_snapshot |
| Ignore latched modifiers | held_and_locked_are_independent |
| Close details on internal click | tablet_details_controls_keep_popover_open |

This is a small targeted mutation sample, not a general mutation score.
The mutated worktree was removed. No faults were committed.

Added tests for physical-pixel inset conversion at arbitrary scale,
invalid scales, negative/cleared insets, original desktop capability
defaults, and partial encoding failure (provider must not be invoked).

## Remaining review gates

- Bootstrap: standalone manifest duplicates dependency declarations.
  Check version and feature drift when upstream changes. Verify actual
  lifecycle, rotation, IME, split-screen, accessibility and pause/resume.
- Native input: only two Winit source files differ from the published
  0.30.13 crate, but the vendored crate is a maintenance burden. Prefer
  a small upstreamable backend change or a pinned patch, after discussion.
  Native Android event delivery, simultaneous physical stylus/wheel
  contact and hardware button mappings need device tests.
- Storage: the staged-write tests cover local snapshots, not atomic
  provider writes. A failing ContentResolver stream can partially write
  the destination. Need tests for revoked grants, external edits,
  duplicate/reopened URIs, process recreation and slow providers.
  Paired EXP/INF rollback is best effort and not transactional.
- Panels: geometry tests exercise the resize math but cannot prove
  correct egui event routing in every dock/flyout state. Add actual
  pointer-drag tests for both sides, detachment, reattachment, rotation
  and small viewports. Verify widget identity stability across reorders.
- Desktop: Linux test suite is green on the preceding isolated revision.
  Windows, macOS and iOS runtime behavior has not been verified.
  Shared changes should be independently justified and reviewed.
- Camera rotation: not implemented; do not use document rotation as a
  substitute. Preserve renderer, selection, hit-test and export parity.
- Full contribution review: separate bootstrap, SAF, native input and
  workspace ergonomics. Keep PR #57 a draft pending author feedback.
  No description change or demonstration publication without approval.

## Evidence for a later demonstration

Use public sample designs only. Record selection/undo, floating panels,
thread palette, command controller, native import and PES export.
Label it as the experimental branch, not the minimal bootstrap PR.
PES and DST matched desktop bytes for one sample; sewing-machine
operation and general format parity have not been established.
