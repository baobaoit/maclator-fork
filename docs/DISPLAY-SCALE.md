# Displays with a fractional scale

Intel Macs can show a display at a scale that isn't a whole number: 1920x1080 as 1600x900 is 1.2. Programs see that
as `backingScaleFactor`, native and under Maclator alike.

## Problem

AppKit aligns views to pixels. Measured at 1.2 on macOS 26.7.4, for a width of 51.7:

| | `-[NSWindow backingAlignedRect:options:]` |
|---|---|
| x86-64 AppKit | 52 (whole points) |
| arm64 AppKit, JIT or interpreter | 51.667 (whole pixels: 62 / 1.2) |

With the second, `-[NSToolbarView layout]` goes round between heights of 51.667, 52 and 52.5 and never finishes.
Orion hung like that before its first window, with one core at 100%. The translated code is right; it is the arm64
AppKit that doesn't cope with the scale.

## Solution

`gpu/mclscale.m` is a guest shim, loaded with `DYLD_INSERT_LIBRARIES` like the Metal one. It replaces
`backingAlignedRect:options:` of `NSWindow`, `NSView` and `NSScreen`, and `-[NSView centerScanRect:]`. At a
fractional scale they give what the x86-64 AppKit gives; at a whole scale they call the original. The scale itself
stays 1.2, so drawing is as sharp as before.

`scale.rs` adds the shim only if the program is in an app's `Contents` and a display has a fractional scale when it
starts. `maclator --fractional-display` (internal) looks at the displays, in a process of its own: the host's
CoreGraphics must not connect to the window server from the process where the guest's will.
`MACLATOR_SCALE_SHIM=0` turns it off.

Not covered: a display that gets a fractional scale after the app has started, AppKit loaded later with `dlopen`, and
AppKit code that aligns without these methods.

Reporting a scale of 1 also stopped the hang, but then everything would be drawn at a lower resolution.

## Test

By hand, on an Intel Mac with such a display (System Settings, Displays). The results must be the same:

```bash
gpu/build.sh
mkdir -p /tmp/Align.app/Contents/MacOS
clang -fobjc-arc -arch arm64 -arch x86_64 -framework AppKit tests/mac/backing_align.m -o /tmp/Align.app/Contents/MacOS/align
/tmp/Align.app/Contents/MacOS/align > /tmp/native.txt
MACLATOR_GPU_DIR=$PWD/gpu/out maclator /tmp/Align.app/Contents/MacOS/align > /tmp/guest.txt
diff <(sed 's/-0\.000000/0.000000/g' /tmp/native.txt) <(sed 's/-0\.000000/0.000000/g' /tmp/guest.txt)
```
