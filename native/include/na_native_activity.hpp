#pragma once

#include <cstddef>
#include <cstdint>

namespace na::activity {

enum class NativeActivityStatus : uint32_t {
    Ok = 0,
    NoEntryPoint = 1,
    InvalidModule = 2,
};

enum class NativeActivityEvent : uint8_t {
    Created = 0,
    Started = 1,
    Resumed = 2,
    WindowCreated = 3,
    WindowRedrawNeeded = 4,
    WindowDestroyed = 5,
    Paused = 6,
    Stopped = 7,
    Destroyed = 8,
};

#if defined(_WIN32) && (defined(__GNUC__) || defined(__clang__))
#define NA_ACTIVITY_SYSV __attribute__((sysv_abi))
#else
#define NA_ACTIVITY_SYSV
#endif

struct ANativeActivity;

struct ANativeActivityCallbacks {
    NA_ACTIVITY_SYSV void (*onStart)(ANativeActivity* activity);
    NA_ACTIVITY_SYSV void (*onResume)(ANativeActivity* activity);
    NA_ACTIVITY_SYSV void* (*onSaveInstanceState)(ANativeActivity* activity, size_t* outSize);
    NA_ACTIVITY_SYSV void (*onPause)(ANativeActivity* activity);
    NA_ACTIVITY_SYSV void (*onStop)(ANativeActivity* activity);
    NA_ACTIVITY_SYSV void (*onDestroy)(ANativeActivity* activity);
    NA_ACTIVITY_SYSV void (*onWindowFocusChanged)(ANativeActivity* activity, int hasFocus);
    NA_ACTIVITY_SYSV void (*onNativeWindowCreated)(ANativeActivity* activity, void* window);
    NA_ACTIVITY_SYSV void (*onNativeWindowResized)(ANativeActivity* activity, void* window);
    NA_ACTIVITY_SYSV void (*onNativeWindowRedrawNeeded)(ANativeActivity* activity, void* window);
    NA_ACTIVITY_SYSV void (*onNativeWindowDestroyed)(ANativeActivity* activity, void* window);
    NA_ACTIVITY_SYSV void (*onInputQueueCreated)(ANativeActivity* activity, void* queue);
    NA_ACTIVITY_SYSV void (*onInputQueueDestroyed)(ANativeActivity* activity, void* queue);
    NA_ACTIVITY_SYSV void (*onContentRectChanged)(ANativeActivity* activity, const void* rect);
    NA_ACTIVITY_SYSV void (*onConfigurationChanged)(ANativeActivity* activity);
    NA_ACTIVITY_SYSV void (*onLowMemory)(ANativeActivity* activity);
};

struct ANativeActivity {
    ANativeActivityCallbacks* callbacks;
    void* vm;
    void* env;
    void* clazz;
    const char* internalDataPath;
    const char* externalDataPath;
    int32_t sdkVersion;
    int32_t reserved_pad;
    void* instance;
    void* assetManager;
    const char* obbPath;
};

#undef NA_ACTIVITY_SYSV

struct NativeActivityReport {
    NativeActivityStatus status;
    uint8_t has_on_create;
    uint8_t callbacks_registered;
    uint8_t invoked_start;
    uint8_t invoked_resume;
    uint8_t invoked_window_created;
    uint8_t invoked_window_destroyed;
    uint8_t invoked_destroy;
    uint64_t instance_ptr;
};

/** Invoca `ANativeActivity_onCreate` e opcionalmente o ciclo de vida inicial em um módulo ELF64 carregado. */
NativeActivityReport run_native_activity(uint32_t module_id, bool run_full_lifecycle) noexcept;

} // namespace na::activity
