// Prints how AppKit aligns rectangles to pixels. On an Intel Mac whose display has a fractional scale, the arm64
// program under Maclator must print the same as the x86-64 one; docs/DISPLAY-SCALE.md says how to run it.
#import <AppKit/AppKit.h>

@interface Flipped : NSView
@end
@implementation Flipped
- (BOOL)isFlipped { return YES; }
@end

static void show(const char *name, NSRect r) { printf("%s %.6f %.6f %.6f %.6f\n", name, r.origin.x, r.origin.y, r.size.width, r.size.height); }

int main(void) {
  @autoreleasepool {
    [NSApplication sharedApplication];
    NSWindow *w = [[NSWindow alloc] initWithContentRect:NSMakeRect(100, 100, 400, 300) styleMask:15 backing:NSBackingStoreBuffered defer:NO];
    NSView *v = [[NSView alloc] initWithFrame:NSMakeRect(10.3, 20.6, 200, 100)];
    Flipped *f = [[Flipped alloc] initWithFrame:NSMakeRect(7.5, 9.25, 200, 100)];
    [w.contentView addSubview:v];
    [w.contentView addSubview:f];
    NSAlignmentOptions options[] = {NSAlignAllEdgesNearest, NSAlignAllEdgesInward, NSAlignAllEdgesOutward,
      NSAlignMinXNearest | NSAlignMinYNearest | NSAlignWidthNearest | NSAlignHeightNearest};
    printf("scale %.6f\n", w.backingScaleFactor);
    for (int i = 0; i < 40; i++) {
      NSRect r = NSMakeRect(i * 0.37 - 3, i * 0.51 - 5, 20 + i * 0.29, 30 + i * 0.45);
      if (i % 8 == 0) r = NSMakeRect(i + 0.5, -i - 0.5, i + 1.5, i + 2.5);
      printf("-- %d\n", i);
      for (int o = 0; o < 4; o++) {
        show("window", [w backingAlignedRect:r options:options[o]]);
        show("screen", [NSScreen.mainScreen backingAlignedRect:r options:options[o]]);
        show("view", [v backingAlignedRect:r options:options[o]]);
        show("flipped", [f backingAlignedRect:r options:options[o]]);
      }
      show("center view", [v centerScanRect:r]);
      show("center flipped", [f centerScanRect:r]);
    }
  }
  return 0;
}
