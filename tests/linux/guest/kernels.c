// Small loops that each stress one thing: `kernels` runs all of them, `kernels NAME...` some. Each prints a
// checksum of its result, which must not depend on the machine.
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define NOINLINE __attribute__((noinline))
typedef uint8_t u8;
typedef uint32_t u32;
typedef uint64_t u64;

// Calls and returns.
static NOINLINE int fib_step(int n) { return n < 2 ? n : fib_step(n - 1) + fib_step(n - 2); }
static u64 fib(u8 *heap) { return fib_step(32); }

// Unpredictable branches and calls through a pointer.
static NOINLINE int compare(const int *a, const int *b) { return (*a > *b) - (*a < *b); }
static void sort(int *a, long l, long r, int (*cmp)(const int *, const int *)) {
    while (l < r) {
        int pivot = a[(l + r) / 2];
        long i = l, j = r;
        while (i <= j) {
            while (cmp(&a[i], &pivot) < 0) i++;
            while (cmp(&a[j], &pivot) > 0) j--;
            if (i <= j) { int t = a[i]; a[i++] = a[j]; a[j--] = t; }
        }
        if (j - l < r - i) { sort(a, l, j, cmp); l = i; } else { sort(a, i, r, cmp); r = j; }
    }
}
static u64 qsort_(u8 *heap) {
    int n = 400000, *a = (int *)heap;
    u32 seed = 1;
    for (int i = 0; i < n; i++) { seed = seed * 1664525 + 1013904223; a[i] = seed >> 8; }
    sort(a, 0, n - 1, compare);
    u64 sum = 0;
    for (int i = 0; i < n; i += 1000) sum = sum * 31 + a[i];
    return sum;
}

// Byte loads and stores in short loops.
static u64 sieve(u8 *composite) {
    int n = 8000000, primes = 0;
    memset(composite, 0, n);
    for (int i = 2; i < n; i++)
        if (!composite[i]) {
            primes++;
            for (long j = (long)i * i; j < n; j += i) composite[j] = 1;
        }
    return primes;
}

// Table lookups.
static u64 crc(u8 *heap) {
    u32 *table = (u32 *)heap;
    u8 *data = heap + 4096;
    for (u32 i = 0; i < 256; i++) {
        u32 c = i;
        for (int k = 0; k < 8; k++) c = c & 1 ? 0xEDB88320 ^ (c >> 1) : c >> 1;
        table[i] = c;
    }
    for (int i = 0; i < 1 << 20; i++) data[i] = i * 7;
    u32 c = ~0u;
    for (int r = 0; r < 40; r++)
        for (int i = 0; i < 1 << 20; i++) c = table[(c ^ data[i]) & 255] ^ (c >> 8);
    return c;
}

// Pointer chasing with LDP.
struct node { struct node *next; u64 value; };
static u64 list(u8 *heap) {
    struct node *nodes = (struct node *)heap, *p = nodes;
    int n = 20000;
    for (int i = 0; i < n; i++) nodes[i] = (struct node){&nodes[(i * 7919L + 1) % n], i};
    u64 sum = 0;
    for (int i = 0; i < 40000000; i++) { sum += p->value; p = p->next; }
    return sum;
}

// Scalar fused multiply-adds.
static u64 matmul(u8 *heap) {
    int n = 200;
    double *a = (double *)heap, *b = a + n * n, *c = b + n * n;
    for (int i = 0; i < n * n; i++) { a[i] = i % 7; b[i] = i % 5; }
    for (int i = 0; i < n; i++)
        for (int j = 0; j < n; j++) {
            double sum = 0;
            for (int k = 0; k < n; k++) sum = fma(a[i * n + k], b[k * n + j], sum);
            c[i * n + j] = sum;
        }
    u64 sum = 0;
    for (int i = 0; i < n * n; i += 97) sum = sum * 31 + (u64)c[i];
    return sum;
}

// Loads and stores of register pairs.
static NOINLINE void copy(void *to, const void *from, u64 size) {
    u64 *d = to;
    const u64 *s = from;
    for (u64 i = 0; i < size / 16; i++, d += 2, s += 2) { u64 x = s[0], y = s[1]; d[0] = x; d[1] = y; }
}
static u64 copy_(u8 *heap) {
    int size = 1 << 20;
    for (int i = 0; i < size; i++) heap[i] = i;
    for (int r = 0; r < 400; r++) { copy(heap + size, heap, size); heap[r] ^= heap[size + r * 31]; }
    return heap[5] + heap[77];
}

// Small methods called through objects.
struct object { u64 (*method)(struct object *, u64, u64); u64 a, b, c; };
static NOINLINE u64 leaf(struct object *o, u64 x, u64 y) { o->a += x; return o->a ^ y; }
static NOINLINE u64 outer(struct object *o, u64 x, u64 y) { o->b ^= y; return leaf(o, x, o->b) + o->c; }
static u64 calls(u8 *heap) {
    struct object *o = (struct object *)heap;
    for (int i = 0; i < 4; i++) o[i] = (struct object){i & 1 ? leaf : outer, i, 2 * i, 3};
    u64 sum = 0;
    for (u64 i = 0; i < 12000000; i++) sum = o[i & 3].method(&o[i & 3], i, sum);
    return sum;
}

// Scalar floating point.
static u64 nbody(u8 *heap) {
    double *p = (double *)heap, *v = p + 40, *m = v + 40;
    for (int i = 0; i < 8; i++) {
        for (int c = 0; c < 3; c++) { p[i * 3 + c] = (i * 7 + c * 3) % 11 + 0.5; v[i * 3 + c] = ((i + c) % 5) * 0.01; }
        m[i] = 1.0 + i * 0.25;
    }
    for (int step = 0; step < 40000; step++) {
        for (int i = 0; i < 8; i++)
            for (int j = i + 1; j < 8; j++) {
                double d[3], distance = 0.01;
                for (int c = 0; c < 3; c++) { d[c] = p[i * 3 + c] - p[j * 3 + c]; distance += d[c] * d[c]; }
                double g = 0.001 / (distance * sqrt(distance));
                for (int c = 0; c < 3; c++) { v[i * 3 + c] -= d[c] * m[j] * g; v[j * 3 + c] += d[c] * m[i] * g; }
            }
        for (int i = 0; i < 24; i++) p[i] += 0.001 * v[i];
    }
    u64 x, y;
    memcpy(&x, &p[4], 8);
    memcpy(&y, &v[7], 8);
    return x ^ y;
}

// A loop over bytes until zero.
static u64 str(u8 *heap) {
    for (int i = 0; i < 65535; i++) heap[i] = 1 + i * 13 % 250;
    heap[65535] = 0;
    u64 sum = 0;
    for (int r = 0; r < 250; r++) {
        u8 *q = heap;
        for (; *q; q++) if (*q == 'a' || *q == 'z') sum++;
        sum += q - heap;
        if (!(heap[r] ^= 3)) heap[r] = 9;
    }
    return sum;
}

// Shifts, xors and conditional selects.
static u64 hash(u8 *heap) {
    u64 *table = (u64 *)heap, x = 88172645463325252u, sum = 0;
    memset(table, 0, 65536 * 8);
    for (int i = 0; i < 4000000; i++) {
        x ^= x << 13; x ^= x >> 7; x ^= x << 17;
        u64 *slot = &table[x & 0xffff], old = *slot;
        *slot = old < x ? old + 1 : (old ^ x) >> 1;
        sum += old > 100;
    }
    return sum;
}

// A bytecode interpreter's switch.
static u64 vm(u8 *program) {
    for (int i = 0; i < 256; i++) program[i] = (i * 37 + 11) % 8;
    u64 a = 1, b = 2, sum = 0;
    u8 pc = 0;
    for (int i = 0; i < 12000000; i++)
        switch (program[pc++]) {
        case 0: a += b; break;
        case 1: b ^= a >> 3; break;
        case 2: a *= 5; break;
        case 3: sum += a & 255; break;
        case 4: b += 7; break;
        case 5: if (a > b) sum++; break;
        case 6: a = a >> 7 | a << 57; break;
        case 7: sum ^= b; break;
        }
    return sum ^ a;
}

static const struct { const char *name; u64 (*run)(u8 *); } kernels[] = {
    {"fib", fib}, {"qsort", qsort_}, {"sieve", sieve}, {"crc", crc}, {"list", list}, {"matmul", matmul},
    {"copy", copy_}, {"calls", calls}, {"nbody", nbody}, {"str", str}, {"hash", hash}, {"vm", vm},
};

int main(int argc, char **argv) {
    u8 *heap = malloc(16 << 20);
    for (int i = 0; i < (int)(sizeof kernels / sizeof *kernels); i++) {
        int wanted = argc == 1;
        for (int a = 1; a < argc; a++) wanted |= !strcmp(argv[a], kernels[i].name);
        if (wanted) printf("%s %llx\n", kernels[i].name, (unsigned long long)kernels[i].run(heap));
    }
    return 0;
}
