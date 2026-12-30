// Compress and decompress 6 MB of text-like data.
#include <stdio.h>
#include <stdlib.h>
#include "zlib.h"

int main(void) {
    uLong size = 6 << 20, packed = compressBound(size), unpacked = size;
    Bytef *in = malloc(size), *mid = malloc(packed), *out = malloc(size);
    unsigned r = 1;
    for (uLong i = 0; i < size; i++) {
        r = r * 1103515245 + 12345;
        in[i] = i > 200 && (r >> 16) % 5 ? in[i - (r >> 20) % 180 - 1] : "etaoin shrdlu"[(r >> 18) % 13];
    }
    int c = compress2(mid, &packed, in, size, 6), u = uncompress(out, &unpacked, mid, packed);
    printf("%d %d %lu %lu %lx %lx\n", c, u, packed, unpacked, adler32(1, out, unpacked), crc32(0, out, unpacked));
    return 0;
}
