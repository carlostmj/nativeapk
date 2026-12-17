pub mod collections;
pub mod context;
pub mod framework;

use std::collections::BTreeMap;

use na_dex::{
    DalvikHostBridge, DalvikValue, DalvikVm, DexFile, HostCallOutcome, InvokeKind, VmExecutionTrace,
};

pub use collections::{JdkClass, JdkStore};
pub use context::{AppContextMeta, ContextClass, ContextState};
pub use framework::{
    AndroidLogEntry, AndroidLogLevel, FrameworkClass, FrameworkState, RenderedUiElement,
};

#[derive(Debug, Clone, Default)]
pub struct AndroidFrameworkBridge {
    pub framework: FrameworkState,
    pub jdk: JdkStore,
    pub context: ContextState,
}

impl AndroidFrameworkBridge {
    pub fn logs(&self) -> &[AndroidLogEntry] {
        &self.framework.logs
    }

    pub fn ui_elements(&self) -> &[RenderedUiElement] {
        &self.framework.ui_elements
    }

    fn start_unity_thread(&mut self, class_desc: &str, method_name: &str, args: &[DalvikValue]) -> Option<HostCallOutcome> {
        if method_name != "start"
            || !(class_desc == "Ljava/lang/Thread;"
                || class_desc.starts_with("Lcom/unity3d/player/UnityPlayer$"))
        {
            return None;
        }
        if let Some(DalvikValue::Object { class_name, .. }) = args.first() {
            if class_name.starts_with("Lcom/unity3d/player/UnityPlayer$") {
                if !self.context.pending_runnables.contains(&args[0]) {
                    self.context.pending_runnables.push(args[0].clone());
                }
                if std::env::var_os("NA_TRACE_NATIVE").is_some() {
                    eprintln!("[na-thread] Unity Thread.start queued {}.run", class_name);
                }
            }
        }
        Some(HostCallOutcome::Handled(DalvikValue::Void))
    }
}

impl DalvikHostBridge for AndroidFrameworkBridge {
    fn on_method_entered(&mut self, class_desc: &str) {
        self.jdk.set_current_method_class(class_desc);
    }

    fn on_invoke(
        &mut self,
        kind: InvokeKind,
        class_desc: &str,
        method_name: &str,
        args: &[DalvikValue],
    ) -> HostCallOutcome {
        if let Some(result) = self.start_unity_thread(class_desc, method_name, args) {
            return result;
        }
        if std::env::var_os("NA_TRACE_NATIVE").is_some()
            && (class_desc.contains("NativeLoader")
                || (class_desc == "Ljava/lang/System;" && matches!(method_name, "load" | "loadLibrary")))
        {
            eprintln!("[na-native] host invoke {class_desc}->{method_name} args={args:?}");
        }
        if class_desc == "Lcom/unity3d/player/NativeLoader;" && method_name == "load" {
            return HostCallOutcome::Handled(DalvikValue::Int(i32::from(
                self.framework.load_unity_native_libraries(),
            )));
        }
        if let HostCallOutcome::Handled(v) = self.framework.handle_invoke(class_desc, method_name, args)
        {
            return HostCallOutcome::Handled(v);
        }
        if let HostCallOutcome::Handled(v) = self.context.handle_invoke(class_desc, method_name, args) {
            return HostCallOutcome::Handled(v);
        }
        if let HostCallOutcome::Handled(v) = self.jdk.handle_invoke(class_desc, method_name, args) {
            return HostCallOutcome::Handled(v);
        }
        if let Some((mod_id, addr, sym, ret)) = self
            .framework
            .try_resolve_native_jni(
                class_desc,
                method_name,
                args,
                None,
                matches!(kind, InvokeKind::Static),
            )
        {
            self.framework
                .resolved_jni_exports
                .push(format!("{sym} (mod#{mod_id} @ 0x{addr:x}) -> {}", ret.as_display()));
            return HostCallOutcome::Handled(ret);
        }
        HostCallOutcome::Unhandled
    }

    fn on_invoke_with_arrays(
        &mut self,
        kind: InvokeKind,
        class_desc: &str,
        method_name: &str,
        args: &[DalvikValue],
        arrays: &mut BTreeMap<u32, Vec<DalvikValue>>,
    ) -> HostCallOutcome {
        if let Some(result) = self.start_unity_thread(class_desc, method_name, args) {
            return result;
        }
        if class_desc == "Lcom/unity3d/player/NativeLoader;" && method_name == "load" {
            let loaded = self.framework.load_unity_native_libraries();
            if std::env::var_os("NA_TRACE_NATIVE").is_some() {
                eprintln!("[na-native] APK NativeLoader.load -> {loaded}");
            }
            return HostCallOutcome::Handled(DalvikValue::Int(i32::from(loaded)));
        }
        if class_desc == "Ljavax/microedition/khronos/egl/EGL10;"
            && method_name == "eglChooseConfig"
        {
            // eglChooseConfig(display, attrib_list, configs, config_size, num_config)
            if let Some(DalvikValue::Object { id, .. }) = args.last() {
                if let Some(vec) = arrays.get_mut(id) {
                    if let Some(slot) = vec.first_mut() {
                        *slot = DalvikValue::Int(1);
                    }
                }
            }
            self.context.gl_surface_requested = true;
            return HostCallOutcome::Handled(DalvikValue::Int(1));
        }
        if class_desc.starts_with('[') && method_name == "clone" {
            if let Some(DalvikValue::Object { id, class_name }) = args.first() {
                if let Some(src) = arrays.get(id).cloned() {
                    let new_id = arrays.keys().max().copied().unwrap_or(50_000) + 1;
                    arrays.insert(new_id, src);
                    return HostCallOutcome::Handled(DalvikValue::Object {
                        id: new_id,
                        class_name: class_name.clone(),
                    });
                }
            }
            return HostCallOutcome::Handled(args.first().cloned().unwrap_or(DalvikValue::Null));
        }
        if matches!(
            class_desc,
            "Landroid/opengl/GLES20;"
                | "Landroid/opengl/GLES30;"
                | "Ljavax/microedition/khronos/opengles/GL10;"
        ) && matches!(method_name, "glGetShaderiv" | "glGetProgramiv" | "glGetIntegerv")
        {
            let write_val = if method_name == "glGetIntegerv" { 4096 } else { 1 };
            for candidate in [args.get(2), args.get(1)].into_iter().flatten() {
                if let DalvikValue::Object { id, .. } = candidate {
                    if let Some(vec) = arrays.get_mut(id) {
                        if let Some(slot) = vec.first_mut() {
                            *slot = DalvikValue::Int(write_val);
                        }
                    }
                    self.jdk.set_buffer_first_int(*id, write_val);
                }
            }
            self.context.gl_draw_calls += 1;
            self.context.gl_call_names.push(method_name.to_string());
            return HostCallOutcome::Handled(DalvikValue::Void);
        }
        if class_desc == "Landroid/view/InputDevice;" && method_name == "getDeviceIds" {
            let new_id = arrays.keys().max().copied().unwrap_or(50_000) + 1;
            arrays.insert(new_id, Vec::new());
            return HostCallOutcome::Handled(DalvikValue::Object {
                id: new_id,
                class_name: "[I".into(),
            });
        }
        if class_desc == "Ljava/lang/String;" && method_name == "split" {
            let s = args.first().map(DalvikValue::as_display).unwrap_or_default();
            let sep = args.get(1).map(DalvikValue::as_display).unwrap_or_default();
            let parts: Vec<DalvikValue> = if sep.is_empty() {
                vec![DalvikValue::String(s)]
            } else {
                s.split(&sep)
                    .map(|p| DalvikValue::String(p.to_string()))
                    .collect()
            };
            let new_id = arrays.keys().max().copied().unwrap_or(50_000) + 1;
            arrays.insert(new_id, parts);
            return HostCallOutcome::Handled(DalvikValue::Object {
                id: new_id,
                class_name: "[Ljava/lang/String;".into(),
            });
        }
        if class_desc == "Lcom/badlogic/gdx/graphics/g2d/Gdx2DPixmap;" {
            if let HostCallOutcome::Handled(value) = self
                .jdk
                .handle_gdx_pixmap_with_arrays(method_name, args, arrays)
            {
                return HostCallOutcome::Handled(value);
            }
        }
        if class_desc == "Lcom/badlogic/gdx/utils/BufferUtils;"
            && method_name == "newDisposableByteBuffer"
        {
            let size = args.first().map(DalvikValue::as_int).unwrap_or(1).max(1) as usize;
            return HostCallOutcome::Handled(self.jdk.allocate_direct_byte_buffer(size));
        }
        if class_desc.starts_with("Lcom/badlogic/gdx/graphics/g2d/freetype/FreeType")
            && method_name == "newMemoryFace"
        {
            return HostCallOutcome::Handled(DalvikValue::Long(self.jdk.allocate_native_handle()));
        }
        if class_desc.starts_with("Lcom/badlogic/gdx/graphics/g2d/freetype/FreeType") {
            match method_name {
                "setPixelSizes" => return HostCallOutcome::Handled(DalvikValue::Int(1)),
                "getFaceFlags" => return HostCallOutcome::Handled(DalvikValue::Int(1)),
                _ => {}
            }
        }
        if let Some((mod_id, addr, sym, ret)) = self
            .framework
            .try_resolve_native_jni(
                class_desc,
                method_name,
                args,
                Some(arrays),
                matches!(kind, InvokeKind::Static),
            )
        {
            self.framework
                .resolved_jni_exports
                .push(format!("{sym} (mod#{mod_id} @ 0x{addr:x}) -> {}", ret.as_display()));
            return HostCallOutcome::Handled(ret);
        }
        if let HostCallOutcome::Handled(value) = self.jdk.handle_invoke_with_arrays(
            class_desc,
            method_name,
            args,
            arrays,
        ) {
            return HostCallOutcome::Handled(value);
        }
        self.on_invoke(kind, class_desc, method_name, args)
    }
}

#[derive(Debug, Clone, Default)]
pub struct ActivityLaunchReport {
    pub main_activity: String,
    pub executed: bool,
    pub instructions_executed: usize,
    pub logs: Vec<AndroidLogEntry>,
    pub ui_elements: Vec<RenderedUiElement>,
    pub loaded_libraries: Vec<String>,
    pub loaded_elf_modules: Vec<u32>,
    pub resolved_jni_exports: Vec<String>,
    pub gl_surface_requested: bool,
    pub has_gl_renderer: bool,
    pub gl_draw_calls: u32,
    pub unhandled_calls: Vec<String>,
    pub recent_calls: Vec<String>,
    pub error: Option<String>,
}

/// Sessão ativa da Mini VM Dalvik mantendo estado entre `onCreate` e callbacks gráficos `GLSurfaceView`.
#[derive(Clone)]
pub struct DalvikSession {
    dexes: Vec<DexFile>,
    vm: DalvikVm,
    bridge: AndroidFrameworkBridge,
    trace: VmExecutionTrace,
    activity: DalvikValue,
    main_activity: String,
    started: bool,
    resumed: bool,
}

fn find_method_across_dexes(
    dexes: &[DexFile],
    class_name: &str,
    method_name: &str,
) -> Option<(usize, na_dex::DexEncodedMethod)> {
    for (idx, dex) in dexes.iter().enumerate() {
        if let Ok((_, m)) = dex.find_method_in_class_with_proto(class_name, method_name, None) {
            return Some((idx, m));
        }
    }
    None
}

impl DalvikSession {
    pub fn set_java_assets(&mut self, assets: BTreeMap<String, Vec<u8>>) {
        self.bridge.jdk.set_assets(assets);
    }

    pub fn has_gl_renderer(&self) -> bool {
        self.bridge.context.gl_renderer.is_some()
    }

    pub fn gl_draw_calls(&self) -> u32 {
        self.bridge.context.gl_draw_calls
    }

    pub fn gl_call_names(&self) -> &[String] {
        &self.bridge.context.gl_call_names
    }

    pub fn has_android_surface_callbacks(&self) -> bool {
        !self.bridge.context.surface_callbacks.is_empty()
    }

    pub fn has_unity_native_renderer(&self) -> bool {
        self.has_android_surface_callbacks()
            && self.bridge.framework.loaded_libraries.iter().any(|name| name == "libunity.so")
    }

    /// Deliver Activity lifecycle callbacks once the native host window exists.
    pub fn step_activity_lifecycle(&mut self) -> Result<usize, String> {
        let before = self.trace.instructions_executed;
        for name in ["onStart", "onResume"] {
            let already_delivered = if name == "onStart" { self.started } else { self.resumed };
            if already_delivered {
                continue;
            }
            if let Some((didx, method)) =
                find_method_across_dexes(&self.dexes, &self.main_activity, name)
            {
                self.vm
                    .execute_method_multi(
                        &self.dexes,
                        didx,
                        &method,
                        std::slice::from_ref(&self.activity),
                        &mut self.bridge,
                        &mut self.trace,
                    )
                    .map_err(|e| e.to_string())?;
            }
            if name == "onStart" {
                self.started = true;
            } else {
                self.resumed = true;
            }
            self.step_android_message_queue()?;
        }
        Ok(self.trace.instructions_executed.saturating_sub(before))
    }

    /// Deliver the host window focus callback to the Android Activity.
    pub fn step_activity_window_focus_changed(&mut self, focused: bool) -> Result<usize, String> {
        let before = self.trace.instructions_executed;
        if let Some((didx, method)) = find_method_across_dexes(
            &self.dexes,
            &self.main_activity,
            "onWindowFocusChanged",
        ) {
            self.vm
                .execute_method_multi(
                    &self.dexes,
                    didx,
                    &method,
                    &[self.activity.clone(), DalvikValue::Int(i32::from(focused))],
                    &mut self.bridge,
                    &mut self.trace,
                )
                .map_err(|e| e.to_string())?;
        }
        self.step_android_message_queue()?;
        Ok(self.trace.instructions_executed.saturating_sub(before))
    }

    /// Pumps queued Handler messages, Runnable callbacks, and one MessageQueue idle turn.
    pub fn step_android_message_queue(&mut self) -> Result<usize, String> {
        let before = self.trace.instructions_executed;
        self.drain_android_callbacks()?;

        let idle_handlers = self.bridge.context.idle_handlers.clone();
        for handler in idle_handlers {
            let result = self.execute_android_callback(&handler, "queueIdle", &[])?;
            if result.as_int() == 0 {
                self.bridge.context.idle_handlers.retain(|known| known != &handler);
            }
        }

        self.drain_android_callbacks()?;
        Ok(self.trace.instructions_executed.saturating_sub(before))
    }

    fn drain_android_callbacks(&mut self) -> Result<(), String> {
        for _ in 0..128 {
            if let Some(runnable) = self.bridge.context.pending_runnables.pop() {
                self.execute_android_callback(&runnable, "run", &[])?;
                continue;
            }
            let Some(message) = self.bridge.context.pending_messages.first().cloned() else {
                break;
            };
            self.bridge.context.pending_messages.remove(0);
            self.vm.set_instance_field(
                &message.message,
                "Landroid/os/Message;",
                "what",
                DalvikValue::Int(message.what),
            );
            self.vm.set_instance_field(
                &message.message,
                "Landroid/os/Message;",
                "obj",
                message.obj.clone(),
            );
            if let Some(runnable) = message.runnable {
                self.execute_android_callback(&runnable, "run", &[])?;
            } else if let Some(handler) = message.handler {
                if let Some(callback) = self.bridge.context.handler_callback(&handler) {
                    self.execute_android_callback(
                        &callback,
                        "handleMessage",
                        std::slice::from_ref(&message.message),
                    )?;
                } else {
                    self.execute_android_callback(
                        &handler,
                        "handleMessage",
                        std::slice::from_ref(&message.message),
                    )?;
                }
            }
        }
        Ok(())
    }

    fn execute_android_callback(
        &mut self,
        receiver: &DalvikValue,
        method_name: &str,
        extra_args: &[DalvikValue],
    ) -> Result<DalvikValue, String> {
        let DalvikValue::Object { class_name, .. } = receiver else {
            return Ok(DalvikValue::Void);
        };
        if std::env::var_os("NA_TRACE_MESSAGES").is_some() {
            eprintln!("[na-callback] {class_name}->{method_name} args={extra_args:?}");
        }
        let Some((didx, method)) =
            find_method_across_dexes(&self.dexes, class_name, method_name)
        else {
            return Ok(DalvikValue::Void);
        };
        let mut args = Vec::with_capacity(extra_args.len() + 1);
        args.push(receiver.clone());
        args.extend_from_slice(extra_args);
        self.vm
            .execute_method_multi(
                &self.dexes,
                didx,
                &method,
                &args,
                &mut self.bridge,
                &mut self.trace,
            )
            .map_err(|error| error.to_string())
    }

    /// Deliver the Android `SurfaceHolder.Callback` events after the host window exists.
    pub fn step_android_surface_created(&mut self, width: i32, height: i32) -> Result<usize, String> {
        let callbacks = self.bridge.context.surface_callbacks.clone();
        if callbacks.is_empty() {
            return Ok(0);
        }
        let holder = DalvikValue::Object {
            id: 2090,
            class_name: "Landroid/view/SurfaceHolder;".into(),
        };
        let before = self.trace.instructions_executed;
        for callback in callbacks {
            let DalvikValue::Object { class_name, .. } = &callback else { continue };
            if let Some((didx, method)) =
                find_method_across_dexes(&self.dexes, class_name, "surfaceCreated")
            {
                self.vm
                    .execute_method_multi(
                        &self.dexes,
                        didx,
                        &method,
                        &[callback.clone(), holder.clone()],
                        &mut self.bridge,
                        &mut self.trace,
                    )
                    .map_err(|e| e.to_string())?;
            }
            if let Some((didx, method)) =
                find_method_across_dexes(&self.dexes, class_name, "surfaceChanged")
            {
                self.vm
                    .execute_method_multi(
                        &self.dexes,
                        didx,
                        &method,
                        &[
                            callback,
                            holder.clone(),
                            DalvikValue::Int(1),
                            DalvikValue::Int(width),
                            DalvikValue::Int(height),
                        ],
                        &mut self.bridge,
                        &mut self.trace,
                    )
                    .map_err(|e| e.to_string())?;
            }
        }
        // Android's Message.obtain(handler, runnable) posts callbacks to the
        // main looper. Run those callbacks synchronously after surface delivery
        // so Unity can continue initializing without a host Android thread.
        self.step_android_message_queue()?;
        Ok(self.trace.instructions_executed.saturating_sub(before))
    }

    pub fn unhandled_calls(&self) -> &[String] {
        &self.trace.unhandled_calls
    }

    pub fn resolved_jni_exports(&self) -> &[String] {
        &self.bridge.framework.resolved_jni_exports
    }

    pub fn recent_calls(&self) -> &[String] {
        &self.trace.recent_calls
    }

    pub fn loaded_elf_modules(&self) -> &[u32] {
        &self.bridge.framework.loaded_elf_modules
    }

    /// Dispara `GLSurfaceView.Renderer.onSurfaceCreated` e `onSurfaceChanged` na instância capturada.
    pub fn step_gl_surface_created(&mut self, width: i32, height: i32) -> Result<usize, String> {
        let Some(renderer) = self.bridge.context.gl_renderer.clone() else {
            return Ok(0);
        };
        let DalvikValue::Object { class_name, .. } = &renderer else {
            return Ok(0);
        };
        let gl10 = DalvikValue::Object {
            id: 2050,
            class_name: "Ljavax/microedition/khronos/opengles/GL10;".into(),
        };
        let cfg = DalvikValue::Object {
            id: 2042,
            class_name: "Ljavax/microedition/khronos/egl/EGLConfig;".into(),
        };
        let before = self.trace.instructions_executed;
        if let Some((didx, m)) = find_method_across_dexes(&self.dexes, class_name, "onSurfaceCreated") {
            self.vm
                .execute_method_multi(
                    &self.dexes,
                    didx,
                    &m,
                    &[renderer.clone(), gl10.clone(), cfg],
                    &mut self.bridge,
                    &mut self.trace,
                )
                .map_err(|e| e.to_string())?;
        }
        if let Some((didx, m)) = find_method_across_dexes(&self.dexes, class_name, "onSurfaceChanged") {
            self.vm
                .execute_method_multi(
                    &self.dexes,
                    didx,
                    &m,
                    &[
                        renderer,
                        gl10,
                        DalvikValue::Int(width),
                        DalvikValue::Int(height),
                    ],
                    &mut self.bridge,
                    &mut self.trace,
                )
                .map_err(|e| e.to_string())?;
        }
        Ok(self.trace.instructions_executed.saturating_sub(before))
    }

    /// Dispara um frame de `GLSurfaceView.Renderer.onDrawFrame(gl10)`.
    pub fn step_gl_draw_frame(&mut self) -> Result<usize, String> {
        let Some(renderer) = self.bridge.context.gl_renderer.clone() else {
            return Ok(0);
        };
        let DalvikValue::Object { class_name, .. } = &renderer else {
            return Ok(0);
        };
        let gl10 = DalvikValue::Object {
            id: 2050,
            class_name: "Ljavax/microedition/khronos/opengles/GL10;".into(),
        };
        let before = self.trace.instructions_executed;
        self.vm.max_steps = self.trace.instructions_executed.saturating_add(5_000_000);
        if let Some((didx, m)) = find_method_across_dexes(&self.dexes, class_name, "onDrawFrame") {
            self.vm
                .execute_method_multi(
                    &self.dexes,
                    didx,
                    &m,
                    &[renderer, gl10],
                    &mut self.bridge,
                    &mut self.trace,
                )
                .map_err(|e| e.to_string())?;
        }
        Ok(self.trace.instructions_executed.saturating_sub(before))
    }

    /// Call Unity's exported frame entrypoint while the host GL context is current.
    pub fn step_unity_native_render(&mut self) -> Result<bool, String> {
        let Some(player) = self.bridge.context.surface_callbacks.first().cloned() else {
            return Ok(false);
        };
        let method_flags = find_method_across_dexes(
            &self.dexes,
            "Lcom/unity3d/player/UnityPlayer;",
            "nativeRender",
        ).map(|(_, method)| method.access_flags);
        let is_static = method_flags.is_some_and(|flags| flags & 0x8 != 0);
        if std::env::var_os("NA_TRACE_NATIVE").is_some() {
            eprintln!("[na-render] nativeRender access_flags={method_flags:?} static={is_static}");
        }
        let (kind, args) = if is_static {
            (InvokeKind::Static, &[][..])
        } else {
            (InvokeKind::Virtual, std::slice::from_ref(&player))
        };
        match self.bridge.on_invoke(
            kind,
            "Lcom/unity3d/player/UnityPlayer;",
            "nativeRender",
            args,
        ) {
            HostCallOutcome::Handled(_) => Ok(!self.bridge.framework.arm64_last_call_timed_out()),
            HostCallOutcome::Unhandled => Ok(false),
        }
    }

    pub fn step_unity_native_resume(&mut self) -> Result<bool, String> {
        let Some(player) = self.bridge.context.surface_callbacks.first().cloned() else {
            return Ok(false);
        };
        let is_static = find_method_across_dexes(
            &self.dexes,
            "Lcom/unity3d/player/UnityPlayer;",
            "nativeResume",
        ).is_some_and(|(_, method)| method.access_flags & 0x8 != 0);
        let (kind, args) = if is_static {
            (InvokeKind::Static, &[][..])
        } else {
            (InvokeKind::Virtual, std::slice::from_ref(&player))
        };
        match self.bridge.on_invoke(
            kind,
            "Lcom/unity3d/player/UnityPlayer;",
            "nativeResume",
            args,
        ) {
            HostCallOutcome::Handled(_) => Ok(true),
            HostCallOutcome::Unhandled => Ok(false),
        }
    }
}

/// Tenta instanciar `main_activity` e executar `onCreate(null)` nos `DexFile` fornecidos.
pub fn run_activity_on_create(dex_files: &[DexFile], main_activity: &str) -> ActivityLaunchReport {
    run_activity_on_create_with_context(
        dex_files,
        main_activity,
        BTreeMap::new(),
        AppContextMeta::default(),
    )
}

/// Compatibilidade com chamadas existentes passando bibliotecas nativas `x86_64`.
pub fn run_activity_on_create_with_libs(
    dex_files: &[DexFile],
    main_activity: &str,
    native_libs: BTreeMap<String, Vec<u8>>,
) -> ActivityLaunchReport {
    run_activity_on_create_with_context(
        dex_files,
        main_activity,
        native_libs,
        AppContextMeta::default(),
    )
}

/// Executa `onCreate(null)` com contexto real do APK e bibliotecas nativas `x86_64`.
pub fn run_activity_on_create_with_context(
    dex_files: &[DexFile],
    main_activity: &str,
    native_libs: BTreeMap<String, Vec<u8>>,
    app_meta: AppContextMeta,
) -> ActivityLaunchReport {
    let (_, report) = start_dalvik_session(dex_files, main_activity, native_libs, app_meta);
    report
}

/// Inicia uma sessão Dalvik ativa e retorna o estado vivo (para `GLSurfaceView`) junto ao relatório inicial.
pub fn start_dalvik_session(
    dex_files: &[DexFile],
    main_activity: &str,
    native_libs: BTreeMap<String, Vec<u8>>,
    app_meta: AppContextMeta,
) -> (Option<DalvikSession>, ActivityLaunchReport) {
    let mut report = ActivityLaunchReport {
        main_activity: main_activity.to_string(),
        ..Default::default()
    };

    for (main_idx, dex) in dex_files.iter().enumerate() {
        if dex.find_class(main_activity).is_none() {
            continue;
        }
        let mut vm = DalvikVm::default();
        vm.max_steps = 1_000_000;
        vm.set_static_field("Landroid/os/Build$VERSION;", "SDK_INT", DalvikValue::Int(34));
        vm.set_static_field("Landroid/os/Build$VERSION;", "RELEASE", DalvikValue::String("14".into()));
        vm.set_static_field("Landroid/os/Build;", "MODEL", DalvikValue::String("NativeAPK-PC".into()));
        vm.set_static_field("Landroid/os/Build;", "MANUFACTURER", DalvikValue::String("NativeAPK".into()));
        vm.set_static_field("Landroid/os/Build;", "BRAND", DalvikValue::String("NativeAPK".into()));
        vm.set_static_field("Landroid/os/Build;", "DEVICE", DalvikValue::String("generic_x86_64".into()));
        let mut bridge = AndroidFrameworkBridge::default();
        bridge.framework.set_available_native_libs(native_libs);
        bridge.context.meta = app_meta;
        let mut trace = VmExecutionTrace::default();

        let activity_obj = vm.alloc_object(DexFile::to_descriptor(main_activity));
        if let Ok((_, init_m)) = dex.find_method_in_class(main_activity, "<init>") {
            if let Err(e) = vm.execute_method_multi(
                dex_files,
                main_idx,
                &init_m,
                std::slice::from_ref(&activity_obj),
                &mut bridge,
                &mut trace,
            ) {
                report.error = Some(e.to_string());
            }
        }

        match find_method_across_dexes(dex_files, main_activity, "onCreate") {
            Some((oc_dex, on_create)) => {
                report.executed = true;
                if let Err(e) = vm.execute_method_multi(
                    dex_files,
                    oc_dex,
                    &on_create,
                    &[activity_obj.clone(), DalvikValue::Null],
                    &mut bridge,
                    &mut trace,
                ) {
                    report.error = Some(e.to_string());
                }
            }
            None => {
                report.error = Some(format!("{main_activity}.onCreate não encontrado"));
            }
        }

        report.instructions_executed = trace.instructions_executed;
        report.logs = bridge.framework.logs.clone();
        report.ui_elements = bridge.framework.ui_elements.clone();
        report.loaded_libraries = bridge.framework.loaded_libraries.clone();
        report.loaded_elf_modules = bridge.framework.loaded_elf_modules.clone();
        report.resolved_jni_exports = bridge.framework.resolved_jni_exports.clone();
        report.gl_surface_requested = bridge.context.gl_surface_requested;
        report.has_gl_renderer = bridge.context.gl_renderer.is_some();
        report.gl_draw_calls = bridge.context.gl_draw_calls;
        report.unhandled_calls = trace.unhandled_calls.clone();
        report.recent_calls = trace.recent_calls.clone();

        let session = DalvikSession {
            dexes: dex_files.to_vec(),
            vm,
            bridge,
            trace,
            activity: activity_obj,
            main_activity: main_activity.to_string(),
            started: false,
            resumed: false,
        };
        return (Some(session), report);
    }

    report.error = Some(format!(
        "classe `{main_activity}` não encontrada nos classes*.dex"
    ));
    (None, report)
}
