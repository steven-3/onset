#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <cpuid.h>
#include <stdint.h>
#include <stdio.h>

static uint64_t read_xcr0(void) {
    uint32_t eax = 0;
    uint32_t edx = 0;
    __asm__ __volatile__("xgetbv" : "=a"(eax), "=d"(edx) : "c"(0));
    return ((uint64_t)edx << 32) | eax;
}

int main(void) {
    unsigned int eax = 0, ebx = 0, ecx = 0, edx = 0;
    unsigned int max_leaf = __get_cpuid_max(0, NULL);
    char vendor[13] = {0};
    __cpuid(0, eax, ebx, ecx, edx);
    ((unsigned int *)vendor)[0] = ebx;
    ((unsigned int *)vendor)[1] = edx;
    ((unsigned int *)vendor)[2] = ecx;

    int sse3 = 0, ssse3 = 0, sse41 = 0, sse42 = 0, popcnt = 0, aes = 0;
    int osxsave = 0, avx = 0, f16c = 0, fma = 0;
    int bmi1 = 0, bmi2 = 0, avx2 = 0, avx512f = 0;

    if (max_leaf >= 1) {
        __cpuid(1, eax, ebx, ecx, edx);
        sse3 = (ecx >> 0) & 1;
        ssse3 = (ecx >> 9) & 1;
        fma = (ecx >> 12) & 1;
        sse41 = (ecx >> 19) & 1;
        sse42 = (ecx >> 20) & 1;
        popcnt = (ecx >> 23) & 1;
        aes = (ecx >> 25) & 1;
        osxsave = (ecx >> 27) & 1;
        avx = (ecx >> 28) & 1;
        f16c = (ecx >> 29) & 1;
    }
    if (max_leaf >= 7) {
        __cpuid_count(7, 0, eax, ebx, ecx, edx);
        bmi1 = (ebx >> 3) & 1;
        avx2 = (ebx >> 5) & 1;
        bmi2 = (ebx >> 8) & 1;
        avx512f = (ebx >> 16) & 1;
    }

    uint64_t xcr0 = 0;
    int os_avx = 0;
    if (osxsave) {
        xcr0 = read_xcr0();
        os_avx = ((xcr0 & 0x6) == 0x6);
    }

    printf("vendor=%s\n", vendor);
    printf("max_leaf=0x%x\n", max_leaf);
    printf("SSE3=%d\n", sse3);
    printf("SSSE3=%d\n", ssse3);
    printf("SSE4.1=%d\n", sse41);
    printf("SSE4.2=%d\n", sse42);
    printf("POPCNT=%d\n", popcnt);
    printf("AES=%d\n", aes);
    printf("OSXSAVE=%d\n", osxsave);
    printf("XCR0=0x%llx\n", (unsigned long long)xcr0);
    printf("OS_AVX=%d\n", os_avx);
    printf("AVX=%d\n", avx);
    printf("FMA=%d\n", fma);
    printf("F16C=%d\n", f16c);
    printf("BMI1=%d\n", bmi1);
    printf("BMI2=%d\n", bmi2);
    printf("AVX2=%d\n", avx2);
    printf("AVX512F=%d\n", avx512f);
    printf("PF_AVX=%d\n", IsProcessorFeaturePresent(39) != 0);
    printf("PF_AVX2=%d\n", IsProcessorFeaturePresent(40) != 0);
    return 0;
}
