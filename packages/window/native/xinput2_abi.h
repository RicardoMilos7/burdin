// Private public-ABI subset, adapted from X.Org libXi 1.8.2.
/*
 * Copyright © 2009 Red Hat, Inc.
 *
 * Permission is hereby granted, free of charge, to any person obtaining a
 * copy of this software and associated documentation files (the "Software"),
 * to deal in the Software without restriction, including without limitation
 * the rights to use, copy, modify, merge, publish, distribute, sublicense,
 * and/or sell copies of the Software, and to permit persons to whom the
 * Software is furnished to do so, subject to the following conditions:
 *
 * The above copyright notice and this permission notice (including the next
 * paragraph) shall be included in all copies or substantial portions of the
 * Software.
 *
 * THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
 * IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
 * FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT.  IN NO EVENT SHALL
 * THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
 * LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING
 * FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER
 * DEALINGS IN THE SOFTWARE.
 *
 */

#ifndef CARROT_WINDOW_XINPUT2_ABI_H
#define CARROT_WINDOW_XINPUT2_ABI_H
#include "x11_abi.h"
typedef struct { int device, length; unsigned char *mask; } CwxXiMask;
typedef struct { int length; unsigned char *mask; } CwxXiButtons;
typedef struct { int length; unsigned char *mask; double *values; } CwxXiValuators;
typedef struct { int base, latched, locked, effective; } CwxXiModifiers;
typedef struct { int type, source; } CwxXiClass;
typedef struct { int type, source, number; CwxAtom label; double min, max, value; int resolution, mode; } CwxXiValuator;
typedef struct { int type, source, number, direction; double increment; int flags; } CwxXiScroll;
typedef struct { int device; char *name; int use, attachment, enabled, count; CwxXiClass **classes; } CwxXiDevice;
typedef struct {
    int type; unsigned long serial; int send_event; CwxDisplay *display;
    int extension, evtype; unsigned long time; int device, source, detail;
    CwxWindow root, event, child;
    double root_x, root_y, x, y; int flags;
    CwxXiButtons buttons; CwxXiValuators valuators;
    CwxXiModifiers mods, group;
} CwxXiDeviceEvent;
#endif
