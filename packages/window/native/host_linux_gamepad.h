// Linux evdev gamepad transport for native X11/Wayland hosts. Never reads
// events from devices lacking the gamepad-specific key/axis capabilities.
#ifndef CARROT_WINDOW_LINUX_GAMEPAD_H
#define CARROT_WINDOW_LINUX_GAMEPAD_H
#include "native_file_uri.h"
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <linux/input.h>
#include <stdio.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/stat.h>
#include <unistd.h>

#define CW_PAD_LIMIT 16u
#define CW_PAD_ISSET(bits, bit) ((bits)[(unsigned)(bit) / 8u] & (1u << ((unsigned)(bit) % 8u)))

typedef struct CwPad {
    int fd;
    uint32_t id;
    uint64_t announced;
    char path[64], name[256];
    struct input_absinfo axes[6];
    unsigned axis_mask;
    int hat[2], sync_lost;
} CwPad;
typedef struct CwGamepads {
    CwPad devices[CW_PAD_LIMIT];
    uint32_t next;
    size_t cursor;
    uint64_t scan_after;
    uint64_t target;
    CwEvent queue[64];
    size_t event_head, event_count;
} CwGamepads;

static int cw_pad_button(unsigned code) {
    switch (code) {
        case BTN_SOUTH: return 0;
        case BTN_EAST: return 1;
        case BTN_WEST: return 2;
        case BTN_NORTH: return 3;
        case BTN_TL: return 4;
        case BTN_TR: return 5;
        case BTN_TL2: return 6;
        case BTN_TR2: return 7;
        case BTN_SELECT: return 8;
        case BTN_START: return 9;
        case BTN_MODE: return 10;
        case BTN_THUMBL: return 11;
        case BTN_THUMBR: return 12;
        case BTN_DPAD_UP: return 13;
        case BTN_DPAD_DOWN: return 14;
        case BTN_DPAD_LEFT: return 15;
        case BTN_DPAD_RIGHT: return 16;
        default: return -1;
    }
}
static const unsigned cw_pad_axes[6] = {ABS_X, ABS_Y, ABS_RX, ABS_RY, ABS_Z, ABS_RZ};
static double cw_pad_axis_value(const struct input_absinfo *info, int raw, int trigger) {
    double min = info->minimum, max = info->maximum, value = raw;
    if (max <= min) return 0.0;
    if (value < min) value = min;
    if (value > max) value = max;
    if (trigger) return (value - min) / (max - min);
    double center = (max + min) * 0.5;
    double flat = info->flat > 0 ? (double)info->flat : 0.0;
    if (flat >= (max - min) * 0.5) flat = 0.0;
    if (value > center + flat) return (value - center - flat) / (max - center - flat);
    if (value < center - flat) return (value - center + flat) / (center - min - flat);
    return 0.0;
}
static void cw_pad_enqueue(CwGamepads *pads, CwEvent event) {
    size_t capacity = sizeof(pads->queue) / sizeof(*pads->queue);
    if (!event.window || pads->event_count == capacity) return;
    pads->queue[(pads->event_head + pads->event_count++) % capacity] = event;
}
static void cw_pad_connect(CwGamepads *pads, CwPad *pad, uint64_t window) {
    if (!window) return;
    CwEvent event = {.window = window, .kind = CW_GAMEPAD, .code = pad->id, .a = 0};
    event.length = strlen(pad->name);
    memcpy(event.text, pad->name, event.length);
    cw_pad_enqueue(pads, event);
    pad->announced = window;
}
static void cw_pad_disconnect(CwGamepads *pads, CwPad *pad) {
    if (!pad->announced) return;
    cw_pad_enqueue(pads, (CwEvent){.window = pad->announced, .kind = CW_GAMEPAD, .code = pad->id, .a = 1});
    pad->announced = 0;
}
static void cw_pad_retire(CwGamepads *pads, CwPad *pad) {
    if (!pad->path[0]) return;
    cw_pad_disconnect(pads, pad);
    close(pad->fd);
    memset(pad, 0, sizeof(*pad));
}

static int cw_pad_candidate(const char *name) {
    if (strncmp(name, "event", 5) != 0 || !name[5]) return 0;
    size_t i = 5;
    for (; name[i] >= '0' && name[i] <= '9'; ++i)
        if (i - 5 >= 5) return 0;
    return name[i] == 0;
}
static void cw_pad_probe(CwGamepads *pads, const char *entry) {
    if (!cw_pad_candidate(entry) || pads->next == UINT32_MAX) return;
    char path[64];
    int written = snprintf(path, sizeof(path), "/dev/input/%s", entry);
    if (written < 0 || (size_t)written >= sizeof(path)) return;
    CwPad *slot = NULL;
    for (size_t i = 0; i < CW_PAD_LIMIT; i++) {
        CwPad *pad = &pads->devices[i];
        if (!strcmp(pad->path, path)) return;
        if (!pad->path[0] && !slot) slot = pad;
    }
    if (!slot) return;
    int fd = open(path, O_RDONLY | O_NONBLOCK | O_CLOEXEC | O_NOFOLLOW);
    if (fd < 0) return;
    struct stat status;
    unsigned char keys[(KEY_MAX + 8u) / 8u] = {0}, axes[(ABS_MAX + 8u) / 8u] = {0};
    if (fstat(fd, &status) != 0 || !S_ISCHR(status.st_mode) ||
        ioctl(fd, EVIOCGBIT(EV_KEY, sizeof(keys)), keys) < 0 ||
        !(CW_PAD_ISSET(keys, BTN_GAMEPAD) || CW_PAD_ISSET(keys, BTN_EAST) ||
          CW_PAD_ISSET(keys, BTN_NORTH)) ||
        ioctl(fd, EVIOCGBIT(EV_ABS, sizeof(axes)), axes) < 0) {
        close(fd);
        return;
    }
    slot->fd = fd;
    slot->id = ++pads->next;
    memcpy(slot->path, path, (size_t)written + 1);
    if (ioctl(fd, EVIOCGNAME(sizeof(slot->name) - 1), slot->name) < 0 ||
        !slot->name[0] || !cw_file_utf8(slot->name, strlen(slot->name)))
        memcpy(slot->name, "Game controller", sizeof("Game controller"));
    for (size_t i = 0; i < 6; i++)
        if (CW_PAD_ISSET(axes, cw_pad_axes[i]) &&
            ioctl(fd, EVIOCGABS(cw_pad_axes[i]), &slot->axes[i]) == 0 &&
            slot->axes[i].maximum > slot->axes[i].minimum)
            slot->axis_mask |= 1u << i;
    cw_pad_connect(pads, slot, pads->target);
}
static void cw_pad_scan(CwGamepads *pads, uint64_t ns) {
    if (pads->scan_after && ns < pads->scan_after) return;
    pads->scan_after = ns <= UINT64_MAX - UINT64_C(1500000000) ? ns + UINT64_C(1500000000) : UINT64_MAX;
    DIR *input = opendir("/dev/input");
    if (!input) return;
    for (unsigned budget = 0; budget < 512; budget++) {
        struct dirent *entry = readdir(input);
        if (!entry) break;
        cw_pad_probe(pads, entry->d_name);
    }
    closedir(input);
}

static void cw_pad_send_button(CwGamepads *pads, const CwPad *pad, unsigned button, int pressed) {
    cw_pad_enqueue(pads, (CwEvent){.window = pad->announced, .kind = CW_GAMEPAD,
                                   .code = pad->id, .a = 2, .scan = button,
                                   .b = pressed, .x = pressed ? 1.0 : 0.0});
}
static void cw_pad_input(CwGamepads *pads, CwPad *pad, const struct input_event *event) {
    if (event->type == EV_SYN) {
        if (event->code == SYN_DROPPED) {
            pad->sync_lost = 1;
            cw_pad_disconnect(pads, pad);
        } else if (pad->sync_lost && event->code == SYN_REPORT) {
            pad->sync_lost = 0;
            pad->hat[0] = pad->hat[1] = 0;
            cw_pad_connect(pads, pad, pads->target);
        }
        return;
    }
    if (pad->sync_lost || !pad->announced) return;
    if (event->type == EV_KEY) {
        int button = cw_pad_button(event->code);
        if (button >= 0 && (event->value == 0 || event->value == 1))
            cw_pad_send_button(pads, pad, (unsigned)button, event->value == 1);
    } else if (event->type == EV_ABS) {
        if (event->code == ABS_HAT0X || event->code == ABS_HAT0Y) {
            int vertical = event->code == ABS_HAT0Y;
            unsigned negative = vertical ? 13u : 15u, positive = negative + 1u;
            int value = event->value > 0 ? 1 : event->value < 0 ? -1 : 0;
            int before = pad->hat[vertical];
            if (value == before) return;
            if (before) cw_pad_send_button(pads, pad, before < 0 ? negative : positive, 0);
            if (value) cw_pad_send_button(pads, pad, value < 0 ? negative : positive, 1);
            pad->hat[vertical] = value;
            return;
        }
        for (size_t i = 0; i < 6; i++)
            if ((pad->axis_mask & (1u << i)) && cw_pad_axes[i] == event->code) {
                double value = cw_pad_axis_value(&pad->axes[i], event->value, i >= 4);
                // evdev stick Y normally increases down; match XInput and
                // GameController where pulling a stick up is positive.
                if (i == 1 || i == 3) value = -value;
                cw_pad_enqueue(pads, (CwEvent){.window = pad->announced, .kind = CW_GAMEPAD,
                                               .code = pad->id, .a = 3, .scan = (uint32_t)i, .x = value});
                break;
            }
    }
}
static int cw_pad_next(CwGamepads *pads, uint64_t ns, uint64_t focus, CwEvent *out) {
    if (pads->target != focus) {
        pads->target = focus;
        pads->event_head = pads->event_count = 0;
        for (size_t i = 0; i < CW_PAD_LIMIT; i++) {
            CwPad *pad = &pads->devices[i];
            if (!pad->path[0]) continue;
            cw_pad_disconnect(pads, pad);
            pad->hat[0] = pad->hat[1] = 0;
            if (!pad->sync_lost) cw_pad_connect(pads, pad, focus);
        }
    }
    if (!pads->event_count) {
        if (focus) cw_pad_scan(pads, ns);
        for (size_t attempt = 0; attempt < CW_PAD_LIMIT; attempt++) {
            size_t i = pads->cursor++ % CW_PAD_LIMIT;
            CwPad *pad = &pads->devices[i];
            if (!pad->path[0]) continue;
            struct input_event events[4];
            for (unsigned read_count = 0; read_count < 2; read_count++) {
                ssize_t length = read(pad->fd, events, sizeof(events));
                if (length <= 0) {
                    if (length == 0 || (errno != EAGAIN && errno != EWOULDBLOCK && errno != EINTR))
                        cw_pad_retire(pads, pad);
                    break;
                }
                if ((size_t)length % sizeof(*events)) {
                    cw_pad_retire(pads, pad);
                    break;
                }
                for (size_t j = 0; j < (size_t)length / sizeof(*events); j++)
                    cw_pad_input(pads, pad, &events[j]);
                if (pads->event_count > 32u) break;
            }
            if (pads->event_count > 32u) break;
        }
    }
    if (!pads->event_count) return 0;
    *out = pads->queue[pads->event_head];
    pads->event_head = (pads->event_head + 1) % (sizeof(pads->queue) / sizeof(*pads->queue));
    pads->event_count--;
    return 1;
}
static void cw_pad_close(CwGamepads *pads) {
    for (size_t i = 0; i < CW_PAD_LIMIT; i++)
        if (pads->devices[i].path[0]) cw_pad_retire(pads, &pads->devices[i]);
    pads->event_count = 0;
}
#undef CW_PAD_ISSET
#endif
