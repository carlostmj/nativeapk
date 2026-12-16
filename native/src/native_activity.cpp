#include "na_native_activity.hpp"
#include "na_jni.hpp"
#include "na_native.h"

#include <cstring>

#if defined(_WIN32) && (defined(__GNUC__) || defined(__clang__))
#define NA_SYSV_ABI __attribute__((sysv_abi))
#else
#define NA_SYSV_ABI
#endif

namespace {

using OnCreateFn = NA_SYSV_ABI void (*)(na::activity::ANativeActivity* activity,
                                        void* savedState, size_t savedStateSize);

bool has_any_callback(const na::activity::ANativeActivityCallbacks& cb) noexcept {
    return cb.onStart || cb.onResume || cb.onPause || cb.onStop || cb.onDestroy ||
           cb.onNativeWindowCreated || cb.onNativeWindowResized ||
           cb.onNativeWindowRedrawNeeded || cb.onNativeWindowDestroyed ||
           cb.onInputQueueCreated || cb.onInputQueueDestroyed ||
           cb.onWindowFocusChanged || cb.onContentRectChanged ||
           cb.onConfigurationChanged || cb.onLowMemory || cb.onSaveInstanceState;
}

void dispatch_lifecycle_event(na::activity::NativeActivityEvent ev,
                              na::activity::ANativeActivity& act,
                              void* dummy_window,
                              na::activity::NativeActivityReport& rep) noexcept {
    const auto* cb = act.callbacks;
    if (!cb) return;

    switch (ev) {
    case na::activity::NativeActivityEvent::Created:
        break;
    case na::activity::NativeActivityEvent::Started:
        if (cb->onStart) {
            cb->onStart(&act);
            rep.invoked_start = 1;
        }
        break;
    case na::activity::NativeActivityEvent::Resumed:
        if (cb->onResume) {
            cb->onResume(&act);
            rep.invoked_resume = 1;
        }
        break;
    case na::activity::NativeActivityEvent::WindowCreated:
        if (cb->onNativeWindowCreated) {
            cb->onNativeWindowCreated(&act, dummy_window);
            rep.invoked_window_created = 1;
        }
        break;
    case na::activity::NativeActivityEvent::WindowRedrawNeeded:
        if (cb->onNativeWindowRedrawNeeded) {
            cb->onNativeWindowRedrawNeeded(&act, dummy_window);
        }
        break;
    case na::activity::NativeActivityEvent::WindowDestroyed:
        if (cb->onNativeWindowDestroyed) {
            cb->onNativeWindowDestroyed(&act, dummy_window);
            rep.invoked_window_destroyed = 1;
        }
        break;
    case na::activity::NativeActivityEvent::Paused:
        if (cb->onPause) {
            cb->onPause(&act);
        }
        break;
    case na::activity::NativeActivityEvent::Stopped:
        if (cb->onStop) {
            cb->onStop(&act);
        }
        break;
    case na::activity::NativeActivityEvent::Destroyed:
        if (cb->onDestroy) {
            cb->onDestroy(&act);
            rep.invoked_destroy = 1;
        }
        break;
    }
}

} // namespace

namespace na::activity {

NativeActivityReport run_native_activity(uint32_t module_id, bool run_full_lifecycle) noexcept {
    NativeActivityReport rep{};
    if (module_id == 0) {
        rep.status = NativeActivityStatus::InvalidModule;
        return rep;
    }

    const uint64_t on_create_addr = na_native_find_export(module_id, "ANativeActivity_onCreate");
    if (on_create_addr == 0) {
        rep.status = NativeActivityStatus::NoEntryPoint;
        return rep;
    }
    rep.has_on_create = 1;

    ANativeActivityCallbacks callbacks{};
    ANativeActivity activity{};
    activity.callbacks = &callbacks;
    activity.vm = na::jni::get_java_vm();
    activity.env = na::jni::get_jni_env();
    activity.clazz = reinterpret_cast<void*>(0xAC710001);
    activity.internalDataPath = "./na_data";
    activity.externalDataPath = "./na_ext";
    activity.sdkVersion = 34;
    activity.reserved_pad = 0;
    activity.instance = nullptr;
    activity.assetManager = reinterpret_cast<void*>(0xAA55E701);
    activity.obbPath = "./na_obb";

    const auto on_create = reinterpret_cast<OnCreateFn>(on_create_addr);
    on_create(&activity, nullptr, 0);

    rep.callbacks_registered = (activity.callbacks && has_any_callback(*activity.callbacks)) ? 1 : 0;

    if (run_full_lifecycle) {
        void* dummy_window = reinterpret_cast<void*>(0x571D0001);
        const NativeActivityEvent seq[] = {
            NativeActivityEvent::Started,
            NativeActivityEvent::Resumed,
            NativeActivityEvent::WindowCreated,
            NativeActivityEvent::WindowRedrawNeeded,
            NativeActivityEvent::WindowDestroyed,
            NativeActivityEvent::Paused,
            NativeActivityEvent::Stopped,
            NativeActivityEvent::Destroyed,
        };
        for (const auto ev : seq) {
            dispatch_lifecycle_event(ev, activity, dummy_window, rep);
        }
    }

    rep.instance_ptr = reinterpret_cast<uint64_t>(activity.instance);
    rep.status = NativeActivityStatus::Ok;
    return rep;
}

} // namespace na::activity

extern "C" NaNativeActivityReport na_native_run_native_activity(uint32_t module_id,
                                                                 uint8_t run_full_lifecycle) {
    const auto r = na::activity::run_native_activity(module_id, run_full_lifecycle != 0);
    NaNativeActivityReport out{};
    out.status = static_cast<NaNativeActivityStatus>(static_cast<uint32_t>(r.status));
    out.has_on_create = r.has_on_create;
    out.callbacks_registered = r.callbacks_registered;
    out.invoked_start = r.invoked_start;
    out.invoked_resume = r.invoked_resume;
    out.invoked_window_created = r.invoked_window_created;
    out.invoked_window_destroyed = r.invoked_window_destroyed;
    out.invoked_destroy = r.invoked_destroy;
    out.instance_ptr = r.instance_ptr;
    return out;
}
