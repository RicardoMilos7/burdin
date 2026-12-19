// AccessKit (notably AT-SPI) and OS dialogs can invoke callbacks on other
// threads. Never borrow a Carrot reference or a native window there. A
// generation token, not an address or a reusable window ID, names the recipient.
enum {
    UI_ACCESS_ACTIVE = 0x20000, UI_ACCESS_INACTIVE, UI_ACCESS_ACTION,
    UI_DIALOG_RESULT, UI_COMMAND, UI_DROP_FILES, UI_DIALOG_FILES
};

struct Mail {
    struct Mail *next;
    uint32_t type, code;
    uint64_t target;
    double number;
    DropBatch *paths;
    char text[];
};

#if defined(_WIN32)
static CRITICAL_SECTION queue_cs;
static volatile LONG queue_lock_init;
static void queue_lock_enter(void) {
    if (InterlockedCompareExchange(&queue_lock_init, 1, 0) == 0) {
        InitializeCriticalSection(&queue_cs);
        InterlockedExchange(&queue_lock_init, 2);
    }
    while (InterlockedCompareExchange(&queue_lock_init, 2, 2) != 2) Sleep(0);
    EnterCriticalSection(&queue_cs);
}
static void queue_lock_leave(void) { LeaveCriticalSection(&queue_cs); }
#else
#include <pthread.h>
static pthread_mutex_t queue_mutex = PTHREAD_MUTEX_INITIALIZER;
static void queue_lock_enter(void) { pthread_mutex_lock(&queue_mutex); }
static void queue_lock_leave(void) { pthread_mutex_unlock(&queue_mutex); }
#endif

static uint32_t last_token;
static Mail *current_mail;

static void free_mail(Mail *m) {
    if (!m) return;
    free(m->paths);
    free(m);
}

const char *carrot_ui_event_dialog_path(size_t index) {
    const DropBatch *batch = current_mail && current_mail->type == UI_DIALOG_FILES ? current_mail->paths : NULL;
    if (!batch || index >= batch->count) return NULL;
    return batch->paths + batch->offsets[index];
}

static bool queue_init(void) {
    return true;
}

static void queue_add(Host *h) {
    queue_lock_enter();
    if (++last_token == 0) ++last_token;
    h->token = last_token;
    h->next = hosts;
    hosts = h;
    queue_lock_leave();
}

static void queue_remove(Host *h) {
    queue_lock_enter();
    Host **link = &hosts;
    while (*link && *link != h) link = &(*link)->next;
    if (*link == h) *link = h->next;
    while (h->first) {
        Mail *m = h->first;
        h->first = m->next;
        free_mail(m);
    }
    queue_lock_leave();
    if (!hosts) {
        free_mail(current_mail);
        current_mail = NULL;
    }
}

// Consumes paths even when allocation fails or the window has closed.
static void post_payload(uint32_t token, uint32_t type, uint32_t code, uint64_t target, const char *text, double number,
                         DropBatch *paths) {
    size_t len = text ? strlen(text) : 0;
    Mail *m = len < SIZE_MAX - sizeof(Mail) ? malloc(sizeof(*m) + len + 1) : NULL;
    if (!m) { free(paths); return; }
    m->next = NULL;
    m->type = type;
    m->code = code;
    m->target = target;
    m->number = number;
    m->paths = paths;
    if (len) memcpy(m->text, text, len);
    m->text[len] = '\0';
    queue_lock_enter();
    for (Host *h = hosts; h; h = h->next) {
        if (h->token != token) continue;
        if (h->last) h->last->next = m;
        else h->first = m;
        h->last = m;
        m = NULL;
        break;
    }
    queue_lock_leave();
    free_mail(m); // Closed before this callback ran.
}

static void post_value(uint32_t token, uint32_t type, uint32_t code, uint64_t target, const char *text, double number) {
    post_payload(token, type, code, target, text, number, NULL);
}

static void post(uint32_t token, uint32_t type, uint32_t code, uint64_t target, const char *text) {
    post_value(token, type, code, target, text, 0);
}

static uint32_t queue_next(double *out, const char **text) {
    free_mail(current_mail);
    current_mail = NULL;
    queue_lock_enter();
    for (Host *h = hosts; h; h = h->next) {
        if (!h->first) continue;
        current_mail = h->first;
        h->first = current_mail->next;
        if (!h->first) h->last = NULL;
        out[0] = h->id;
        if (current_mail->type == UI_ACCESS_ACTIVE) h->reading = true;
        if (current_mail->type == UI_ACCESS_INACTIVE) h->reading = false;
        break;
    }
    queue_lock_leave();
    if (!current_mail) return 0;
    out[1] = current_mail->code;
    // Do not lose integer precision if a stable ID exceeds 2^53.
    out[2] = (uint32_t)current_mail->target;
    out[3] = current_mail->target >> 32;
    out[4] = current_mail->number;
    *text = current_mail->text;
    return current_mail->type;
}
