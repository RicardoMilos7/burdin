// Included once by recording_input.h. Input discovery borrows an already-live
// output catalog's SDL AUDIO ref; it never looks up, loads or initializes a
// provider, changes subsystem refs, opens devices or starts capture.
#ifdef CA_RECORDING_ENABLED
typedef struct {
    uint64_t generation, scope;
    int count;
    uint32_t ids[CA_CATALOG_ROWS];
} CaInputSnapshot;

static CaInputSnapshot ca_input_snapshots[CA_MAX_CATALOGS];
static uint64_t ca_next_input_snapshot = 1;

static CaInputSnapshot *ca_input_snapshot(uint64_t generation) {
    if (!generation) return NULL;
    for (int i = 0; i < CA_MAX_CATALOGS; ++i)
        if (ca_input_snapshots[i].generation == generation) return &ca_input_snapshots[i];
    return NULL;
}

static int ca_input_metadata_ready(uint64_t scope, const char *operation) {
    if (!ca_on_main_thread())
        return ca_fail(CA_WRONG_THREAD, operation, "use input choices on the process main thread");
    if (ca_output_catalog_slot(scope) < 0)
        return ca_fail(CA_UNAVAILABLE, operation, "requires the same live playback catalog; will not initialize audio");
    if (!ca_api.IsMainThread())
        return ca_fail(CA_WRONG_THREAD, operation, "SDL belongs to a different main thread");
    if (!ca_api.GetAudioRecordingDevices || !ca_api.GetAudioDeviceName || !ca_api.free ||
        !ca_api.IsAudioDevicePhysical || !ca_api.IsAudioDevicePlayback)
        return ca_fail(CA_UNAVAILABLE, operation, "SDL provider lacks input discovery");
    return CA_OK;
}

// Read the initialized provider's current physical-input registry only.
// Each successful read transfers this SDL array to the caller, including an
// empty array. Failure frees any array before returning and exposes no rows.
static int ca_read_input_ids(uint32_t **ids, const char *operation) {
    int count = 0;
    uint32_t *list = ca_api.GetAudioRecordingDevices(&count);
    if (!list) return ca_fail(CA_BACKEND, operation, ca_api.GetError());
    if (count < 0 || count > CA_CATALOG_ROWS) {
        ca_api.free(list);
        return ca_fail(CA_BACKEND, operation, "invalid recording input count (limit: 64)");
    }
    for (int i = 0; i < count; ++i) {
        bool valid = ca_nondefault_device_id(list[i]) && ca_api.IsAudioDevicePhysical(list[i]) &&
            !ca_api.IsAudioDevicePlayback(list[i]);
        for (int j = 0; j < i; ++j)
            if (list[j] == list[i]) valid = false;
        if (!valid) {
            ca_api.free(list);
            return ca_fail(CA_BACKEND, operation, "provider returned an invalid or duplicate physical input ID");
        }
    }
    *ids = list;
    return count;
}

static bool ca_input_has(const uint32_t *ids, int count, uint32_t device) {
    for (int i = 0; i < count; ++i)
        if (ids[i] == device) return true;
    return false;
}

static int ca_check_selected_input(uint64_t scope, uint64_t generation, uint32_t device) {
    const char *operation = "start selected recording";
    int ready = ca_input_metadata_ready(scope, operation);
    if (ready < 0) return ready;
    CaInputSnapshot *snapshot = ca_input_snapshot(generation);
    if (!snapshot || snapshot->scope != scope || !ca_input_has(snapshot->ids, snapshot->count, device))
        return ca_fail(CA_INVALID, operation, "input selection does not belong to that live snapshot");
    uint32_t *ids;
    int count = ca_read_input_ids(&ids, operation);
    if (count < 0) return count;
    const bool found = ca_input_has(ids, count, device);
    ca_api.free(ids);
    if (!found)
        return ca_fail(CA_BACKEND, operation, "recording input no longer connected; refresh choices");
    return CA_OK;
}
#endif

int carrot_audio_input_scan(uint64_t scope, uint32_t *ids, size_t slots,
    unsigned char *names, size_t capacity, uint64_t *generation) {
    const char *operation = "scan recording inputs";
    if (generation) *generation = 0;
    if (!ids || slots != CA_CATALOG_ROWS || !names || capacity != CA_CATALOG_ROWS * CA_CATALOG_NAME_BYTES || !generation)
        return ca_fail(CA_INVALID, operation, "invalid catalog buffers");
#ifndef CA_RECORDING_ENABLED
    (void)scope;
    return ca_fail(CA_UNAVAILABLE, operation, "recording choices unavailable for this target");
#else
    int ready = ca_input_metadata_ready(scope, operation);
    if (ready < 0) return ready;

    int slot = 0;
    while (slot < CA_MAX_CATALOGS && ca_input_snapshots[slot].generation) ++slot;
    if (slot == CA_MAX_CATALOGS || ca_next_input_snapshot == UINT64_MAX)
        return ca_fail(CA_BACKEND, operation, "recording input catalog limit reached");
    uint32_t *list;
    int count = ca_read_input_ids(&list, operation);
    if (count < 0) return count;

    CaInputSnapshot *snapshot = &ca_input_snapshots[slot];
    for (int i = 0; i < count; ++i) {
        snapshot->ids[i] = ids[i] = list[i];
        unsigned char *out = names + (size_t)i * CA_CATALOG_NAME_BYTES;
        const char *name = ca_api.GetAudioDeviceName(list[i]);
        size_t written = 0;
        if (name) {
            for (; written + 1 < CA_CATALOG_NAME_BYTES && name[written]; ++written)
                out[written] = (unsigned char)name[written];
        }
        out[written] = '\0';
    }
    ca_api.free(list);
    snapshot->scope = scope;
    snapshot->count = count;
    snapshot->generation = ca_next_input_snapshot++;
    *generation = snapshot->generation;
    return count;
#endif
}

void carrot_audio_input_drop(uint64_t generation) {
#ifdef CA_RECORDING_ENABLED
    if (!ca_on_main_thread()) return;
    CaInputSnapshot *snapshot = ca_input_snapshot(generation);
    if (snapshot) memset(snapshot, 0, sizeof(*snapshot));
#else
    (void)generation;
#endif
}
