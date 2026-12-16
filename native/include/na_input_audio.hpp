#pragma once

#include <cstdint>

namespace na::input {

enum class InputEventType : int32_t {
    Key = 1,
    Motion = 2,
};

enum class MotionAction : int32_t {
    Down = 0,
    Up = 1,
    Move = 2,
    Cancel = 3,
};

enum class KeyAction : int32_t {
    Down = 0,
    Up = 1,
};

struct AndroidInputRecord {
    InputEventType type = InputEventType::Motion;
    int32_t action = 0;
    int32_t code = 0;
    float x = 0.0f;
    float y = 0.0f;
};

void push_motion_event(MotionAction action, float x, float y, int32_t pointer_id = 0) noexcept;
void push_key_event(KeyAction action, int32_t key_code) noexcept;
uint32_t pending_count() noexcept;
void clear_events() noexcept;
void* resolve_input_symbol(const char* name) noexcept;

} // namespace na::input

namespace na::audio {

enum class AudioBackend : uint32_t {
    None = 0,
    Win32WaveOut = 1,
    LinuxPulse = 2,
};

enum class AudioSampleFormat : int32_t {
    Invalid = 0,
    PcmI16 = 1,
    PcmFloat = 2,
};

struct AudioProbeResult {
    AudioBackend backend = AudioBackend::None;
    uint8_t ready = 0;
    uint32_t device_count = 0;
    uint32_t active_streams = 0;
};

AudioProbeResult probe_audio_backend() noexcept;
void* resolve_audio_symbol(const char* name) noexcept;

} // namespace na::audio
