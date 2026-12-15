# macOS display capability probe

Run from a local graphical macOS session with Xcode Command Line Tools. The probe is independent of the FastDesk build and uses no paired-peer credentials.

The macOS CI job runs `bash probes/probe2-mac-displays/run.sh --build-only` to compile and link against the SDK. This step never launches the probe and cannot establish hardware support.

## Read-only inspection

```sh
bash probes/probe2-mac-displays/run.sh
```

The output records online display IDs and layout, the existing screen capture preflight state, and whether the private Core Graphics entry points needed for a virtual display are present. A completed inspection prints `creation=not_tested`. The preflight can report `granted`, `not_granted`, or `unavailable`. The probe does not start a capture or request permissions. [Apple Core Graphics display enumeration](https://developer.apple.com/documentation/coregraphics/cggetonlinedisplaylist) · [Apple screen capture preflight](https://developer.apple.com/documentation/coregraphics/cgpreflightscreencaptureaccess())

## Optional virtual extension

```sh
bash probes/probe2-mac-displays/run.sh --virtual 90
```

This creates one temporary 1280×720 display and holds it for the requested number of seconds after attachment, up to 600. It uses the same private class family inspected by [the encoding probe](../probe1-mac-vt444/probe1.m). Use a local test Mac with its physical displays already online. macOS can apply its own arrangement when a display attaches. The probe compares every preexisting online display to the baseline and releases its virtual display if it observes a layout change. Its only display configuration calls set up and release the display it owns. [Chromium's virtual display test utility](https://chromium.googlesource.com/chromium/src/%2B/1b72286560637710932b4ef43908d0d6a121a432/ui/display/mac/test/virtual_display_util_mac.mm)

1. Run the read-only inspection, then start the optional run. Record the ID in `virtual_ready id=cg:…`. Readiness requires a new online, active, non-mirrored ID with the test dimensions and an unchanged baseline layout. The probe prints the measured refresh rate, which macOS may report as zero.
2. From an already-paired desktop client, connect to this Mac in Physical mode while the probe is holding the screen. Find its 1280×720 entry in the display manager and switch to it, then back. The current macOS host labels non-primary displays by ordinal, so the product may show an external-display label instead of the descriptor name. Match the `cg:<id>` in session diagnostics when available. Verify that the selected screen and video agree using already-visible content or the reported stream dimensions. No permission changes are part of this test. [Apple ScreenCaptureKit display IDs](https://developer.apple.com/documentation/screencapturekit/scdisplay)
3. Disconnect and reconnect the desktop stream while the probe is still running. Confirm the probe display is still listed and selectable. This checks stream reconnect independently of monitor removal. The display belongs to the probe process.
4. Switch to the probe display again, then press Ctrl+C in the probe terminal or let the hold expire. Expect `virtual_release`, `layout=restored`, and `virtual_result=passed`. The restored layout must match the baseline display IDs, primary, geometry, mode dimensions, reported refresh rate, rotation, active state, and mirroring. Observe how FastDesk handles the removed target. If its display list stays stale, record that and reconnect to verify the removed ID is absent and the physical screen works. A second optional run can verify recreation after cleanup. Compare each run to its own reported ID.

The virtual run exits with status 3 when required methods or an active main display are unavailable, or when it cannot install its shutdown handlers. Unsuccessful creation, unexpected display or layout changes, and missing restoration exit with status 1. The probe requires four consecutive matching snapshots after release. If it reports `recovery_failed`, use the baseline and final snapshots to investigate before repeating. A passing probe establishes OS-level virtual display lifecycle. Record the desktop switching and reconnect observations separately.

## Physical privacy

The probe leaves physical privacy untouched. Its `physical_privacy=not_exercised` output and screen capture preflight are separate from the product capability. On the current FastDesk macOS host, [the Core backend](../../crates/host-mac/src/lib.rs) advertises `supports_privacy_screen: false` and `supports_virtual_display: false`. Inspect the read-only streamed capabilities or display controls on an existing session to confirm what the tested build advertises. Do not toggle curtain, display capture, mirroring, or system permissions during this probe. If a future build advertises physical privacy, record it as advertised with behavior untested by this procedure.

```sh
git grep -n -E 'supports_(virtual_display|privacy_screen):' -- crates/host-mac/src/lib.rs
```
