// Included once by the allowlisted carrot_audio.c. The SDL array is freed
// exactly once with SDL_free. Each name is copied immediately under an owned
// AUDIO reference. No SDL pointers survive the scan.
static bool ca_nondefault_device_id(uint32_t device) {
    return device && device != CA_OUTPUT_DEFAULT && device != CA_RECORDING_DEFAULT;
}

#ifdef CA_LOAD
static unsigned ca_catalog_count;
static uint64_t ca_next_catalog = 1;
static uint64_t ca_output_catalog_tokens[CA_MAX_CATALOGS];

static int ca_output_catalog_slot(uint64_t generation) {
    if (!generation) return -1;
    for (int i = 0; i < CA_MAX_CATALOGS; ++i)
        if (ca_output_catalog_tokens[i] == generation) return i;
    return -1;
}

static bool ca_has_catalog(void) {
    return ca_api.GetAudioPlaybackDevices && ca_api.GetAudioDeviceName && ca_api.free;
}

// Return a bounded physical playback list. On success the caller owns ids,
// including the allocated empty list; on any error nothing is transferred.
static int ca_read_output_ids(uint32_t **ids, const char *operation) {
    int count = 0;
    uint32_t *list = ca_api.GetAudioPlaybackDevices(&count);
    if (!list) return ca_fail(CA_BACKEND, operation, ca_api.GetError());
    if (count < 0 || count > CA_CATALOG_ROWS) {
        ca_api.free(list);
        return ca_fail(CA_BACKEND, operation, "invalid output count (limit: 64)");
    }
    for (int i = 0; i < count; ++i) {
        bool unique = true;
        for (int j = 0; j < i; ++j) {
            if (list[j] == list[i]) unique = false;
        }
        if (!unique || !ca_nondefault_device_id(list[i])) {
            ca_api.free(list);
            return ca_fail(CA_BACKEND, operation, "provider returned invalid or duplicate output IDs");
        }
    }
    *ids = list;
    return count;
}

static int ca_check_selected_output(uint32_t device) {
    const char *operation = "open selected output";
    if (!ca_catalog_count || !ca_has_catalog())
        return ca_fail(CA_BACKEND, operation, "no live output catalog; scan outputs first");
    uint32_t *ids;
    int count = ca_read_output_ids(&ids, operation);
    if (count < 0) return count;
    bool found = false;
    for (int i = 0; i < count; ++i) {
        if (ids[i] == device) found = true;
    }
    ca_api.free(ids);
    if (!found)
        return ca_fail(CA_BACKEND, operation, "output no longer connected; refresh the list");
    return CA_OK;
}
#endif

int carrot_audio_output_scan(uint32_t *ids, size_t slots, unsigned char *names, size_t capacity, uint64_t *generation) {
    const char *operation = "scan audio outputs";
    if (generation) *generation = 0;
    if (!ids || slots != CA_CATALOG_ROWS || !names || capacity != CA_CATALOG_ROWS * CA_CATALOG_NAME_BYTES || !generation)
        return ca_fail(CA_INVALID, operation, "invalid catalog buffers");
#ifndef CA_LOAD
    return ca_fail(CA_UNAVAILABLE, operation, "playback is unavailable for this target");
#else
    int ready = ca_audio_ready(operation);
    if (ready < 0) return ready;
    if (!ca_has_catalog())
        return ca_fail(CA_UNAVAILABLE, operation, "SDL provider does not expose the playback catalog");
    int slot = 0;
    while (slot < CA_MAX_CATALOGS && ca_output_catalog_tokens[slot]) ++slot;
    if (slot == CA_MAX_CATALOGS || ca_next_catalog == UINT64_MAX)
        return ca_fail(CA_BACKEND, operation, "output catalog limit reached");

    int status = ca_init_audio();
    if (status < 0) return status;
    uint32_t *list;
    int count = ca_read_output_ids(&list, operation);
    if (count < 0) {
        ca_api.QuitSubSystem(CA_INIT_AUDIO);
        return count;
    }
    for (int i = 0; i < count; ++i) {
        ids[i] = list[i];
        unsigned char *out = names + (size_t)i * CA_CATALOG_NAME_BYTES;
        const char *name = ca_api.GetAudioDeviceName(list[i]);
        size_t written = 0;
        if (name) {
            // Follow SDL's C-string contract without an unbounded strlen.
            for (; written + 1 < CA_CATALOG_NAME_BYTES && name[written]; ++written)
                out[written] = (unsigned char)name[written];
        }
        out[written] = '\0';
    }
    ca_api.free(list);
    // Retain an AUDIO initialization reference, not a device or list pointer.
    *generation = ca_next_catalog++;
    ca_output_catalog_tokens[slot] = *generation;
    ++ca_catalog_count;
    return count;
#endif
}

void carrot_audio_output_drop(uint64_t generation) {
#ifdef CA_LOAD
    if (!ca_on_main_thread() || !ca_catalog_count) return;
    int slot = ca_output_catalog_slot(generation);
    if (slot < 0) return;
    ca_output_catalog_tokens[slot] = 0;
    --ca_catalog_count;
    ca_api.QuitSubSystem(CA_INIT_AUDIO);
#else
    (void)generation;
#endif
}
