#include <stdint.h>
#include <inttypes.h>
#include <stdio.h>
typedef unsigned __int128 U;
typedef __int128 I;
int main(void) {
    uint64_t lo, hi;
    while (scanf("%" SCNx64 " %" SCNx64, &lo, &hi)==2) {
        U u=((U)hi<<64)|lo;
        union { uint32_t bits; float f; } f0={.f=(float)u}, f1={.f=(float)(I)u};
        union { uint64_t bits; double f; } d0={.f=(double)u}, d1={.f=(double)(I)u};
        printf("%" PRIx64 " %" PRIx64 " %" PRIx32 " %" PRIx32 "\n", d0.bits,d1.bits,f0.bits,f1.bits);
    }
}
