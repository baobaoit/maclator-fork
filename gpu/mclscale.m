// Guest shim for displays with a fractional scale, such as 1920x1080 shown as 1600x900 (1.2).
// Why and when it is loaded: docs/DISPLAY-SCALE.md.
//
// The arm64 AppKit aligns rectangles to pixels, which at 1.2 are not whole points, and then a window with a
// toolbar never finishes its layout. The x86-64 AppKit aligns to whole points there; so does this.
// It doesn't link AppKit, so that it doesn't load it into programs that don't use it.
#import <Foundation/Foundation.h>
#import <math.h>
#import <objc/runtime.h>

@interface NSObject (Backing)
- (NSRect)convertRectToBacking:(NSRect)rect;
// NSView
- (NSRect)convertRect:(NSRect)rect toView:(id)view;
- (NSRect)convertRect:(NSRect)rect fromView:(id)view;
@end

static BOOL fractional(id object) {
  CGFloat scale = [object convertRectToBacking:NSMakeRect(0, 0, 1, 1)].size.width;
  return fabs(scale - rint(scale)) > 0.001;
}

// Views align in their window's coordinates, where y may run the other way.
static NSRect align_in_window(id view, NSRect rect, NSAlignmentOptions options) {
  CGFloat top = [view convertRect:NSMakeRect(0, 0, 0, 0) toView:nil].origin.y;
  CGFloat below = [view convertRect:NSMakeRect(0, 1, 0, 0) toView:nil].origin.y;
  if (below < top) {
    const NSAlignmentOptions min = NSAlignMinYInward | NSAlignMinYOutward | NSAlignMinYNearest;
    const NSAlignmentOptions max = NSAlignMaxYInward | NSAlignMaxYOutward | NSAlignMaxYNearest;
    options = (options & ~(min | max)) | (options & min) << 2 | (options & max) >> 2;
  }
  return [view convertRect:NSIntegralRectWithOptions([view convertRect:rect toView:nil], options) fromView:nil];
}

static void replace(const char *class_name, SEL selector, id (^make)(IMP original)) {
  Class class = objc_getClass(class_name);
  Method method = class ? class_getInstanceMethod(class, selector) : NULL;
  if (!method) return;
  IMP new = imp_implementationWithBlock(make(method_getImplementation(method)));
  if (!class_addMethod(class, selector, new, method_getTypeEncoding(method))) method_setImplementation(method, new);
}

__attribute__((constructor)) static void install(void) {
  const char *classes[] = {"NSWindow", "NSView", "NSScreen"};
  for (int i = 0; i < 3; i++) {
    BOOL view = i == 1;
    SEL selector = sel_registerName("backingAlignedRect:options:");
    replace(classes[i], selector, ^id(IMP original) {
      return [^NSRect(id self, NSRect rect, NSAlignmentOptions options) {
        if (fractional(self)) return view ? align_in_window(self, rect, options) : NSIntegralRectWithOptions(rect, options);
        return ((NSRect(*)(id, SEL, NSRect, NSAlignmentOptions))original)(self, selector, rect, options);
      } copy];
    });
  }
  SEL selector = sel_registerName("centerScanRect:");
  replace("NSView", selector, ^id(IMP original) {
    return [^NSRect(id self, NSRect rect) {
      if (fractional(self)) {
        NSRect r = [self convertRect:rect toView:nil];
        r = NSIntegralRectWithOptions(r, NSAlignMinXNearest | NSAlignMinYNearest | NSAlignWidthNearest | NSAlignHeightNearest);
        return [self convertRect:r fromView:nil];
      }
      return ((NSRect(*)(id, SEL, NSRect))original)(self, selector, rect);
    } copy];
  });
}
