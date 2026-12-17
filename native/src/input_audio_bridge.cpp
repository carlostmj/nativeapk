#include "na_input_audio.hpp"
#include "na_no_exceptions.hpp"

#include <cstring>
#include <deque>
#include <mutex>
#include <string_view>
#include <unordered_map>

#if defined(_WIN32)
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <mmsystem.h>
#endif

#if defined(_WIN32) && (defined(__GNUC__) || defined(__clang__))
#define NA_SYSV_ABI __attribute__((sysv_abi))
#else
#define NA_SYSV_ABI
#endif

namespace {

// --- Fila de eventos AInputEvent ---

struct InputState {
    std::mutex mu;
    std::deque<na::input::AndroidInputRecord> queue;
    uint64_t next_handle = 0x6000;
    std::unordered_map<uint64_t, na::input::AndroidInputRecord> inflight;
};

InputState& input_state() {
    static InputState s;
    return s;
}

int32_t impl_get_event(void** out_event) noexcept {
    if (!out_event) return -1;
    try {
        auto& st = input_state();
        std::lock_guard lock(st.mu);
        if (st.queue.empty()) {
            *out_event = nullptr;
            return -1;
        }
        const auto rec = st.queue.front();
        st.queue.pop_front();
        const uint64_t handle = ++st.next_handle;
        st.inflight[handle] = rec;
        *out_event = reinterpret_cast<void*>(handle);
        return 0;
    } catch (...) {
        *out_event = nullptr;
        return -1;
    }
}

void impl_finish_event(void* event) noexcept {
    if (!event) return;
    try {
        auto& st = input_state();
        std::lock_guard lock(st.mu);
        st.inflight.erase(reinterpret_cast<uint64_t>(event));
    } catch (...) {
    }
}

na::input::AndroidInputRecord lookup_event(void* event) noexcept {
    if (!event) return {};
    try {
        auto& st = input_state();
        std::lock_guard lock(st.mu);
        auto it = st.inflight.find(reinterpret_cast<uint64_t>(event));
        if (it != st.inflight.end()) {
            return it->second;
        }
    } catch (...) {
    }
    return {};
}

NA_SYSV_ABI int32_t shim_input_queue_get_event(void*, void** out_event) {
    return impl_get_event(out_event);
}
NA_SYSV_ABI int32_t shim_input_queue_pre_dispatch(void*, void*) { return 0; }
NA_SYSV_ABI void shim_input_queue_finish_event(void*, void* event, int) {
    impl_finish_event(event);
}
NA_SYSV_ABI int32_t shim_input_event_get_type(void* event) {
    return static_cast<int32_t>(lookup_event(event).type);
}
NA_SYSV_ABI int32_t shim_motion_get_action(void* event) {
    return lookup_event(event).action;
}
NA_SYSV_ABI float shim_motion_get_x(void* event, size_t) {
    return lookup_event(event).x;
}
NA_SYSV_ABI float shim_motion_get_y(void* event, size_t) {
    return lookup_event(event).y;
}
NA_SYSV_ABI size_t shim_motion_get_pointer_count(void* event) {
    return event ? 1 : 0;
}
NA_SYSV_ABI int32_t shim_key_get_action(void* event) {
    return lookup_event(event).action;
}
NA_SYSV_ABI int32_t shim_key_get_code(void* event) {
    return lookup_event(event).code;
}

// --- AAudio & OpenSLES Shims ---

struct AudioBuilder {
    int32_t sample_rate = 48000;
    int32_t channels = 2;
    na::audio::AudioSampleFormat format = na::audio::AudioSampleFormat::PcmI16;
};

struct AudioStream {
    int32_t sample_rate = 48000;
    int32_t channels = 2;
    na::audio::AudioSampleFormat format = na::audio::AudioSampleFormat::PcmI16;
    bool running = false;
#if defined(_WIN32)
    HWAVEOUT hwo = nullptr;
#endif
};

struct AudioRegistry {
    std::mutex mu;
    uint32_t active_streams = 0;
};

AudioRegistry& audio_registry() {
    static AudioRegistry r;
    return r;
}

void* impl_create_builder() noexcept {
    return new (std::nothrow) AudioBuilder{};
}

int32_t impl_open_stream(void* b_ptr, void** out_stream) noexcept {
    if (!b_ptr || !out_stream) return -1;
    auto* b = static_cast<AudioBuilder*>(b_ptr);
    auto* s = new (std::nothrow) AudioStream{b->sample_rate, b->channels, b->format, false
#if defined(_WIN32)
                                             , nullptr
#endif
    };
    if (!s) return -1;
#if defined(_WIN32)
    if (waveOutGetNumDevs() > 0) {
        WAVEFORMATEX wf{};
        wf.wFormatTag = WAVE_FORMAT_PCM;
        wf.nChannels = static_cast<WORD>(s->channels > 0 ? s->channels : 2);
        wf.nSamplesPerSec = static_cast<DWORD>(s->sample_rate > 0 ? s->sample_rate : 48000);
        wf.wBitsPerSample = 16;
        wf.nBlockAlign = static_cast<WORD>(wf.nChannels * (wf.wBitsPerSample / 8));
        wf.nAvgBytesPerSec = wf.nSamplesPerSec * wf.nBlockAlign;
        (void)waveOutOpen(&s->hwo, WAVE_MAPPER, &wf, 0, 0, CALLBACK_NULL);
    }
#endif
    try {
        auto& reg = audio_registry();
        std::lock_guard lock(reg.mu);
        ++reg.active_streams;
    } catch (...) {
    }
    *out_stream = s;
    return 0;
}

void impl_close_stream(void* s_ptr) noexcept {
    if (!s_ptr) return;
    auto* s = static_cast<AudioStream*>(s_ptr);
#if defined(_WIN32)
    if (s->hwo) {
        waveOutReset(s->hwo);
        waveOutClose(s->hwo);
        s->hwo = nullptr;
    }
#endif
    try {
        auto& reg = audio_registry();
        std::lock_guard lock(reg.mu);
        if (reg.active_streams > 0) --reg.active_streams;
    } catch (...) {
    }
    delete s;
}

NA_SYSV_ABI int32_t shim_aaudio_create_builder(void** out_builder) {
    if (!out_builder) return -1;
    *out_builder = impl_create_builder();
    return *out_builder ? 0 : -1;
}
NA_SYSV_ABI void shim_aaudio_builder_set_rate(void* b, int32_t hz) {
    if (b) static_cast<AudioBuilder*>(b)->sample_rate = hz;
}
NA_SYSV_ABI void shim_aaudio_builder_set_channels(void* b, int32_t ch) {
    if (b) static_cast<AudioBuilder*>(b)->channels = ch;
}
NA_SYSV_ABI void shim_aaudio_builder_set_format(void* b, int32_t fmt) {
    if (b) static_cast<AudioBuilder*>(b)->format = static_cast<na::audio::AudioSampleFormat>(fmt);
}
NA_SYSV_ABI int32_t shim_aaudio_open_stream(void* b, void** out_stream) {
    return impl_open_stream(b, out_stream);
}
NA_SYSV_ABI void shim_aaudio_delete_builder(void* b) {
    delete static_cast<AudioBuilder*>(b);
}
NA_SYSV_ABI int32_t shim_aaudio_stream_start(void* s) {
    if (!s) return -1;
    static_cast<AudioStream*>(s)->running = true;
    return 0;
}
NA_SYSV_ABI int32_t shim_aaudio_stream_stop(void* s) {
    if (!s) return -1;
    static_cast<AudioStream*>(s)->running = false;
    return 0;
}
NA_SYSV_ABI int32_t shim_aaudio_stream_close(void* s) {
    impl_close_stream(s);
    return 0;
}
NA_SYSV_ABI int32_t shim_sl_create_engine(void** out_engine, uint32_t, const void*, uint32_t,
                                          const void*, const void*) {
    if (out_engine) *out_engine = reinterpret_cast<void*>(0x7001);
    return 0;
}

struct SymPair {
    const char* name;
    void* addr;
};

const SymPair kInputSyms[] = {
    {"AInputQueue_getEvent", reinterpret_cast<void*>(&shim_input_queue_get_event)},
    {"AInputQueue_preDispatchEvent", reinterpret_cast<void*>(&shim_input_queue_pre_dispatch)},
    {"AInputQueue_finishEvent", reinterpret_cast<void*>(&shim_input_queue_finish_event)},
    {"AInputEvent_getType", reinterpret_cast<void*>(&shim_input_event_get_type)},
    {"AMotionEvent_getAction", reinterpret_cast<void*>(&shim_motion_get_action)},
    {"AMotionEvent_getX", reinterpret_cast<void*>(&shim_motion_get_x)},
    {"AMotionEvent_getY", reinterpret_cast<void*>(&shim_motion_get_y)},
    {"AMotionEvent_getPointerCount", reinterpret_cast<void*>(&shim_motion_get_pointer_count)},
    {"AKeyEvent_getAction", reinterpret_cast<void*>(&shim_key_get_action)},
    {"AKeyEvent_getKeyCode", reinterpret_cast<void*>(&shim_key_get_code)},
};

const SymPair kAudioSyms[] = {
    {"AAudio_createStreamBuilder", reinterpret_cast<void*>(&shim_aaudio_create_builder)},
    {"AAudioStreamBuilder_setSampleRate", reinterpret_cast<void*>(&shim_aaudio_builder_set_rate)},
    {"AAudioStreamBuilder_setChannelCount", reinterpret_cast<void*>(&shim_aaudio_builder_set_channels)},
    {"AAudioStreamBuilder_setFormat", reinterpret_cast<void*>(&shim_aaudio_builder_set_format)},
    {"AAudioStreamBuilder_openStream", reinterpret_cast<void*>(&shim_aaudio_open_stream)},
    {"AAudioStreamBuilder_delete", reinterpret_cast<void*>(&shim_aaudio_delete_builder)},
    {"AAudioStream_requestStart", reinterpret_cast<void*>(&shim_aaudio_stream_start)},
    {"AAudioStream_requestStop", reinterpret_cast<void*>(&shim_aaudio_stream_stop)},
    {"AAudioStream_close", reinterpret_cast<void*>(&shim_aaudio_stream_close)},
    {"slCreateEngine", reinterpret_cast<void*>(&shim_sl_create_engine)},
};

} // namespace

namespace na::input {

void push_motion_event(MotionAction action, float x, float y, int32_t pointer_id) noexcept {
    try {
        auto& st = input_state();
        std::lock_guard lock(st.mu);
        if (st.queue.size() < 256) {
            st.queue.push_back(AndroidInputRecord{
                .type = InputEventType::Motion,
                .action = static_cast<int32_t>(action),
                .code = pointer_id,
                .x = x,
                .y = y,
            });
        }
    } catch (...) {
    }
}

void push_key_event(KeyAction action, int32_t key_code) noexcept {
    try {
        auto& st = input_state();
        std::lock_guard lock(st.mu);
        if (st.queue.size() < 256) {
            st.queue.push_back(AndroidInputRecord{
                .type = InputEventType::Key,
                .action = static_cast<int32_t>(action),
                .code = key_code,
                .x = 0.0f,
                .y = 0.0f,
            });
        }
    } catch (...) {
    }
}

uint32_t pending_count() noexcept {
    try {
        auto& st = input_state();
        std::lock_guard lock(st.mu);
        return static_cast<uint32_t>(st.queue.size());
    } catch (...) {
        return 0;
    }
}

void clear_events() noexcept {
    try {
        auto& st = input_state();
        std::lock_guard lock(st.mu);
        st.queue.clear();
        st.inflight.clear();
    } catch (...) {
    }
}

void* resolve_input_symbol(const char* name) noexcept {
    if (!name) return nullptr;
    const std::string_view sv(name);
    for (const auto& s : kInputSyms) {
        if (sv == s.name) return s.addr;
    }
    return nullptr;
}

} // namespace na::input

namespace na::audio {

AudioProbeResult probe_audio_backend() noexcept {
    AudioProbeResult res{};
#if defined(_WIN32)
    res.backend = AudioBackend::Win32WaveOut;
    res.device_count = static_cast<uint32_t>(waveOutGetNumDevs());
    res.ready = res.device_count > 0 ? 1 : 0;
#elif defined(__linux__)
    res.backend = AudioBackend::LinuxPulse;
    res.device_count = 1;
    res.ready = 1;
#endif
    try {
        auto& reg = audio_registry();
        std::lock_guard lock(reg.mu);
        res.active_streams = reg.active_streams;
    } catch (...) {
    }
    return res;
}

void* resolve_audio_symbol(const char* name) noexcept {
    if (!name) return nullptr;
    const std::string_view sv(name);
    for (const auto& s : kAudioSyms) {
        if (sv == s.name) return s.addr;
    }
    return nullptr;
}

} // namespace na::audio
