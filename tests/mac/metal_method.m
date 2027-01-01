// Calls methods of Metal objects by their address, as QuartzCore does to draw images. With the GPU bridge the
// address must be one of arm64 code. By hand, on an Intel Mac:
//   clang -fobjc-arc -arch arm64 -framework Foundation -framework Metal tests/mac/metal_method.m -o /tmp/metal_method
//   maclator --gpu /tmp/metal_method
#import <Foundation/Foundation.h>
#import <Metal/Metal.h>

int main(void) {
  @autoreleasepool {
    setbuf(stdout, NULL);
    id<MTLDevice> device = MTLCreateSystemDefaultDevice();
    if (!device) return puts("no Metal device"), 2;

    SEL s = @selector(newBufferWithLength:options:);
    id (*new_buffer)(id, SEL, NSUInteger, MTLResourceOptions) __attribute__((ns_returns_retained)) =
      (void *)[(NSObject *)device methodForSelector:s];
    id<MTLBuffer> buffer = new_buffer(device, s, 64, MTLResourceStorageModeShared);
    s = @selector(length);
    NSUInteger length = ((NSUInteger(*)(id, SEL))[(NSObject *)buffer methodForSelector:s])(buffer, s);
    printf("buffer: %lu bytes\n", length);

    // A void method with arguments, several times, as a renderer would.
    memset(buffer.contents, 1, 64);
    id<MTLCommandBuffer> commands = [[device newCommandQueue] commandBuffer];
    id<MTLBlitCommandEncoder> blit = [commands blitCommandEncoder];
    s = @selector(fillBuffer:range:value:);
    void (*fill)(id, SEL, id, NSRange, uint8_t) = (void *)[(NSObject *)blit methodForSelector:s];
    for (int i = 0; i < 4; i++) fill(blit, s, buffer, NSMakeRange(i * 16, 16), 10 + i);
    [blit endEncoding];
    [commands commit];
    [commands waitUntilCompleted];
    const uint8_t *p = buffer.contents;
    printf("filled: %d %d %d %d\n", p[0], p[16], p[32], p[63]);

    BOOL ok = length == 64 && p[0] == 10 && p[16] == 11 && p[32] == 12 && p[63] == 13;
    puts(ok ? "ok" : "FAIL");
    return !ok;
  }
}
