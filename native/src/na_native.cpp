#include "na_assets.hpp"
#include "na_gles.hpp"
#include "na_input_audio.hpp"
#include "na_jni.hpp"
#include "na_native.h"

namespace na::platform {
NaHostOs detect_host_os() noexcept;
NaHostArch detect_host_arch() noexcept;
} // namespace na::platform

namespace {
constexpr uint32_t kAbiVersion = 2;
}

extern "C" NaNativeInfo na_native_get_info(void) {
    return NaNativeInfo{
        .abi_version = kAbiVersion,
        .host_os = na::platform::detect_host_os(),
        .host_arch = na::platform::detect_host_arch(),
        .elf_loader_state = NA_SUBSYSTEM_EXPERIMENTAL,
        .graphics_bridge_state = NA_SUBSYSTEM_EXPERIMENTAL,
        .arm64_translator_state = NA_SUBSYSTEM_EXPERIMENTAL,
    };
}

extern "C" NaGpuProbeReport na_native_probe_gpu(void) {
    const auto r = na::gles::probe_gpu_context();
    return NaGpuProbeReport{
        .backend = static_cast<NaGraphicsBackend>(r.backend),
        .context_created = r.context_created,
        .vendor = r.vendor,
        .renderer = r.renderer,
        .version = r.version,
    };
}

extern "C" uint8_t na_native_gl_attach_window(void* native_hwnd) {
    return na::gles::attach_window_surface(native_hwnd);
}

extern "C" void na_native_gl_render_frame(int32_t width, int32_t height, float phase_rad) {
    na::gles::render_surface_frame(width, height, phase_rad);
}

extern "C" void na_native_gl_detach_window(void) {
    na::gles::detach_window_surface();
}

extern "C" void na_native_register_asset(const char* path, const uint8_t* data, size_t len) {
    na::assets::register_asset(path, data, len);
}

extern "C" void na_native_clear_assets(void) {
    na::assets::clear_assets();
}

extern "C" uint32_t na_native_asset_count(void) {
    return na::assets::asset_count();
}

extern "C" int64_t na_native_invoke_java_i64(uint64_t fn_addr, int64_t arg0, int64_t arg1) {
    return na::jni::invoke_java_i64(fn_addr, arg0, arg1);
}

extern "C" int64_t na_native_invoke_java_i64_args(uint64_t fn_addr, uint64_t receiver,
                                                     const uint64_t* args, size_t count) {
    return na::jni::invoke_java_i64_args(fn_addr, receiver, args, count);
}

extern "C" void na_native_register_primitive_array(uint64_t handle, void* data, size_t count,
                                                     size_t element_size) {
    na::jni::register_primitive_array(handle, data, count, element_size);
}

extern "C" void na_native_unregister_primitive_array(uint64_t handle) {
    na::jni::unregister_primitive_array(handle);
}

extern "C" void na_native_gl_begin_frame(int32_t width, int32_t height) {
    na::gles::begin_surface_frame(width, height);
}

extern "C" void na_native_gl_end_frame(void) {
    na::gles::end_surface_frame();
}

extern "C" void na_native_gl_release_context(void) {
    na::gles::release_surface_context();
}

extern "C" uint8_t na_native_gl_make_context_current(void) {
    return na::gles::make_surface_context_current();
}

extern "C" void na_native_gl_clear_color(float r, float g, float b, float a) {
    na::gles::host_gl_clear_color(r, g, b, a);
}

extern "C" void na_native_gl_clear(uint32_t mask) {
    na::gles::host_gl_clear(mask);
}

extern "C" void na_native_gl_viewport(int32_t x, int32_t y, int32_t w, int32_t h) {
    na::gles::host_gl_viewport(x, y, w, h);
}

extern "C" void na_native_gl_enable(uint32_t cap) {
    na::gles::host_gl_enable(cap);
}

extern "C" void na_native_gl_disable(uint32_t cap) {
    na::gles::host_gl_disable(cap);
}

extern "C" void na_native_gl_blend_func(uint32_t sfactor, uint32_t dfactor) {
    na::gles::host_gl_blend_func(sfactor, dfactor);
}

extern "C" NaAudioProbeReport na_native_probe_audio(void) {
    const auto a = na::audio::probe_audio_backend();
    return NaAudioProbeReport{
        .backend = static_cast<NaAudioBackend>(static_cast<uint32_t>(a.backend)),
        .ready = a.ready,
        .device_count = a.device_count,
        .active_streams = a.active_streams,
    };
}

extern "C" void na_native_push_motion_event(int32_t action, float x, float y, int32_t pointer_id) {
    na::input::push_motion_event(static_cast<na::input::MotionAction>(action), x, y, pointer_id);
}

extern "C" void na_native_push_key_event(int32_t action, int32_t key_code) {
    na::input::push_key_event(static_cast<na::input::KeyAction>(action), key_code);
}

extern "C" uint32_t na_native_input_queue_count(void) {
    return na::input::pending_count();
}

extern "C" void na_native_clear_input_events(void) {
    na::input::clear_events();
}
