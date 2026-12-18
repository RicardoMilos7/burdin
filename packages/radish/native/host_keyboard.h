// The MenuCommand wire format follows Radish's logical SDL translation:
// printable ASCII or the SDL scancode mask with a named key's USB usage.
#ifndef CARROT_UI_HOST_KEYBOARD_H
#define CARROT_UI_HOST_KEYBOARD_H

#define UI_KEY_NAMED UINT32_C(0x40000000)

static inline uint32_t ui_named_scan(uint32_t scan) {
    // SDL exposes aliases for the context menu and a few keypad keys.
    if (scan == 118) scan = 101;
    if (scan == 134) scan = 103;
    if (scan == 220) scan = 99;
    if ((scan >= 40 && scan <= 44) || (scan >= 57 && scan <= 99) ||
        scan == 101 || (scan >= 103 && scan <= 115) || scan == 133 || scan == 216) return scan;
    return 0;
}

static inline uint32_t ui_menu_key_code(uint32_t scan, uint32_t symbol) {
    uint32_t named = ui_named_scan(scan);
    if (!named && (symbol & UI_KEY_NAMED)) named = ui_named_scan(symbol ^ UI_KEY_NAMED);
    if (named) return UI_KEY_NAMED | named;
    if (symbol >= 'A' && symbol <= 'Z') symbol += 'a' - 'A';
    return symbol >= '!' && symbol <= '~' ? symbol : 0;
}

// AppKit's NSMenuItem key equivalents are characters. Function and editing
// keys use NSEvent's private-use Unicode values. Keypad and lock keys must
// route through SDL, not collide with the main keyboard's equivalents.
static inline uint32_t ui_cocoa_key_character(uint32_t symbol) {
    if (symbol >= '!' && symbol <= '~') return symbol;
    if (!(symbol & UI_KEY_NAMED)) return 0;
    uint32_t scan = symbol ^ UI_KEY_NAMED;
    if (scan >= 58 && scan <= 69) return 0xf704 + scan - 58; // NSF1FunctionKey
    if (scan >= 104 && scan <= 115) return 0xf710 + scan - 104; // NSF13FunctionKey
    switch (scan) {
    case 40: return '\r';
    case 41: return 0x1b;
    case 42: return 0x7f;
    case 43: return '\t';
    case 44: return ' ';
    case 70: return 0xf72e; // NSPrintScreenFunctionKey
    case 71: return 0xf72f; // NSScrollLockFunctionKey
    case 72: return 0xf730; // NSPauseFunctionKey
    case 73: return 0xf727; // NSInsertFunctionKey
    case 74: return 0xf729; // NSHomeFunctionKey
    case 75: return 0xf72c; // NSPageUpFunctionKey
    case 76: return 0xf728; // NSDeleteFunctionKey
    case 77: return 0xf72b; // NSEndFunctionKey
    case 78: return 0xf72d; // NSPageDownFunctionKey
    case 79: return 0xf703; // NSRightArrowFunctionKey
    case 80: return 0xf702; // NSLeftArrowFunctionKey
    case 81: return 0xf701; // NSDownArrowFunctionKey
    case 82: return 0xf700; // NSUpArrowFunctionKey
    default: return 0;
    }
}

static inline bool ui_cocoa_key_equivalent(uint32_t symbol, char out[4]) {
    uint32_t code = ui_cocoa_key_character(symbol);
    if (code < 0x80) {
        out[0] = (char)code;
        out[1] = '\0';
    } else {
        // Every supported non-ASCII equivalent is a BMP function character.
        out[0] = (char)(0xe0 | (code >> 12));
        out[1] = (char)(0x80 | ((code >> 6) & 0x3f));
        out[2] = (char)(0x80 | (code & 0x3f));
        out[3] = '\0';
    }
    return code != 0;
}
#endif
