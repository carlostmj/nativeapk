#pragma once

#include <cstddef>
#include <cstdint>

namespace na::jni {

enum class JniVersion : int32_t {
    V1_1 = 0x00010001,
    V1_2 = 0x00010002,
    V1_4 = 0x00010004,
    V1_6 = 0x00010006,
};

enum class JniResult : int32_t {
    Ok = 0,
    Err = -1,
    Detached = -2,
    Eversion = -3,
};

struct JniCounters {
    uint32_t classes_found;
    uint32_t fields_resolved;
    uint32_t methods_resolved;
    uint32_t natives_registered;
    uint32_t direct_buffers_created;
};

/** Retorna o ponteiro global `JavaVM*` e `JNIEnv*` compatíveis com ABI System V AMD64. */
void* get_java_vm() noexcept;
void* get_jni_env() noexcept;
JniCounters get_counters() noexcept;
void reset_counters() noexcept;

/** Invoca `JNI_OnLoad(JavaVM*, nullptr)` usando ABI System V AMD64. */
int32_t invoke_jni_onload(uint64_t fn_addr) noexcept;

/** Invoca função JNI `(JNIEnv*, jclass, int64, int64) -> int64` usando ABI System V AMD64. */
int64_t invoke_java_i64(uint64_t fn_addr, int64_t arg0, int64_t arg1) noexcept;
int64_t invoke_java_i64_args(uint64_t fn_addr, uint64_t receiver, const uint64_t* args,
                             size_t count) noexcept;
void register_primitive_array(uint64_t handle, void* data, size_t count, size_t element_size) noexcept;
void unregister_primitive_array(uint64_t handle) noexcept;

/** Invoca `BufferUtils.newDisposableByteBuffer(JNIEnv*, jclass, int)` e `getBufferAddress`/`freeMemory`. */
uint64_t test_libgdx_direct_buffer(uint64_t new_buf_fn, uint64_t get_addr_fn, uint64_t free_fn,
                                   int32_t size_bytes) noexcept;

} // namespace na::jni
