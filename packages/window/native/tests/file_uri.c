// cc -std=c11 -O2 -Wall -Wextra -Werror -pedantic file_uri.c -o file_uri
#include <assert.h>
#include <stdio.h>
#include "../native_file_uri.h"

int main(void) {
    CwUriBatch batch;
    char data[] = "# dragged files\r\nFILE:///tmp/first%20file\r\n"
                  "file://LOCALHOST/tmp/%C3%A9%0A%23.txt\n"
                  "file:/tmp/final%3F";
    assert(cw_decode_uri_list(data, strlen(data), &batch) && batch.count == 3);
    const char *expected[] = {"/tmp/first file", "/tmp/é\n#.txt", "/tmp/final?"};
    for (size_t i = 0; i < batch.count; i++) {
        assert(batch.length[i] == strlen(expected[i]));
        assert(!memcmp(data + batch.start[i], expected[i], batch.length[i]));
    }
    const char *invalid[] = {
        "https://example.invalid/path", "file://other/tmp/file", "file:relative",
        "file:///tmp/%00", "file:///tmp/%C0%80", "file:///tmp/%ED%A0%80",
        "file:///tmp/%FF", "file:///tmp/%F4%90%80%80", "file:///tmp/%A",
        "file:///tmp/f?query", "file:///tmp/f#fragment",
        "file:///ok\nfile:///bad%00"
    };
    for (size_t i = 0; i < sizeof(invalid) / sizeof(*invalid); i++) {
        char input[100];
        size_t length = strlen(invalid[i]);
        memcpy(input, invalid[i], length);
        assert(!cw_decode_uri_list(input, length, &batch) && batch.count == 0);
    }
    puts("Native file URI decoding passed");
}
