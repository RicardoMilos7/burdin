/* C stand-in for checking the exact ABI without a Swift compiler. */
#include <stddef.h>
#include <stdint.h>
int32_t carrot_swift_bytes_v1(const uint8_t *input, uint8_t *output, size_t count) {
    if (count > 1048576 || (count && (!input || !output))) return 1;
    if (count && input[0] == 255) return 2;
    for (size_t i = 0; i < count; ++i) output[i] = input[count - 1 - i];
    return 0;
}
