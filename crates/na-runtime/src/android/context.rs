use na_dex::DalvikValue;
use na_dex::HostCallOutcome;
use std::collections::BTreeMap;

/// Classes de contexto, manifesto, janela e gráficos do Android Framework.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContextClass {
    Context,
    PackageManager,
    PackageInfo,
    ApplicationInfo,
    Intent,
    Bundle,
    Window,
    WindowManager,
    WindowMetrics,
    Rect,
    Display,
    DisplayMetrics,
    Resources,
    Configuration,
    AssetManager,
    SurfaceView,
    SurfaceHolder,
    Surface,
    GLSurfaceView,
    AudioManager,
    MediaBuilder,
    HardwareService,
    SharedPreferences,
    SharedPreferencesEditor,
    Handler,
    Message,
    Looper,
    MessageQueue,
    InstallSourceInfo,
    EglContext,
    Egl10,
    Gl10,
    Gles20,
    Unknown,
}

impl ContextClass {
    pub fn from_descriptor(desc: &str) -> Self {
        match desc {
            "Landroid/content/Context;"
            | "Landroid/content/ContextWrapper;"
            | "Landroid/view/ContextThemeWrapper;"
            | "Landroid/app/Activity;"
            | "Landroidx/appcompat/app/AppCompatActivity;"
            | "Landroidx/activity/ComponentActivity;" => Self::Context,
            "Landroid/content/pm/PackageManager;" => Self::PackageManager,
            "Landroid/content/pm/PackageInfo;" => Self::PackageInfo,
            "Landroid/content/pm/ApplicationInfo;" => Self::ApplicationInfo,
            "Landroid/content/Intent;" => Self::Intent,
            "Landroid/os/Bundle;" | "Landroid/os/BaseBundle;" => Self::Bundle,
            "Landroid/view/Window;" => Self::Window,
            "Landroid/view/WindowManager;" => Self::WindowManager,
            "Landroid/view/WindowMetrics;" => Self::WindowMetrics,
            "Landroid/graphics/Rect;" => Self::Rect,
            "Landroid/view/Display;" => Self::Display,
            "Landroid/util/DisplayMetrics;" => Self::DisplayMetrics,
            "Landroid/content/res/Resources;" => Self::Resources,
            "Landroid/content/res/Configuration;" => Self::Configuration,
            "Landroid/content/res/AssetManager;" => Self::AssetManager,
            "Landroid/view/SurfaceView;" => Self::SurfaceView,
            "Landroid/view/SurfaceHolder;" => Self::SurfaceHolder,
            "Landroid/view/Surface;" => Self::Surface,
            "Landroid/opengl/GLSurfaceView;" => Self::GLSurfaceView,
            "Landroid/media/AudioManager;" => Self::AudioManager,
            "Landroid/media/AudioAttributes$Builder;"
            | "Landroid/media/SoundPool$Builder;"
            | "Landroid/app/AlertDialog$Builder;" => Self::MediaBuilder,
            "Landroid/os/VibratorManager;"
            | "Landroid/os/Vibrator;"
            | "Landroid/os/HandlerThread;"
            | "Landroid/media/SoundPool;"
            | "Landroid/telephony/PhoneStateListener;"
            | "Landroid/hardware/display/DisplayManager;"
            | "Landroid/window/OnBackInvokedDispatcher;" => Self::HardwareService,
            "Landroid/content/SharedPreferences;" => Self::SharedPreferences,
            "Landroid/content/SharedPreferences$Editor;" => Self::SharedPreferencesEditor,
            "Landroid/os/Handler;" => Self::Handler,
            "Landroid/os/Message;" => Self::Message,
            "Landroid/os/Looper;" => Self::Looper,
            "Landroid/os/MessageQueue;" => Self::MessageQueue,
            "Landroid/content/pm/InstallSourceInfo;" => Self::InstallSourceInfo,
            "Ljavax/microedition/khronos/egl/EGLContext;" => Self::EglContext,
            "Ljavax/microedition/khronos/egl/EGL10;" => Self::Egl10,
            "Ljavax/microedition/khronos/opengles/GL10;"
            | "Ljavax/microedition/khronos/opengles/GL11;" => Self::Gl10,
            "Landroid/opengl/GLES20;" | "Landroid/opengl/GLES30;" => Self::Gles20,
            _ => Self::Unknown,
        }
    }
}

#[derive(Debug, Clone)]
pub struct AppContextMeta {
    pub package_name: String,
    pub version_name: String,
    pub version_code: i32,
}

impl Default for AppContextMeta {
    fn default() -> Self {
        Self {
            package_name: "com.nativeapk.app".into(),
            version_name: "1.0.0".into(),
            version_code: 1,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct ContextState {
    pub meta: AppContextMeta,
    pub gl_surface_requested: bool,
    pub gl_renderer: Option<DalvikValue>,
    pub surface_callbacks: Vec<DalvikValue>,
    pub gl_draw_calls: u32,
    pub gl_call_names: Vec<String>,
    pub started_intents: Vec<String>,
    next_message_id: u32,
    message_callbacks: BTreeMap<u32, AndroidQueuedMessage>,
    handler_callbacks: BTreeMap<u32, DalvikValue>,
    pub idle_handlers: Vec<DalvikValue>,
    pub pending_messages: Vec<AndroidQueuedMessage>,
    pub pending_runnables: Vec<DalvikValue>,
}

#[derive(Debug, Clone)]
pub struct AndroidQueuedMessage {
    pub message: DalvikValue,
    pub handler: Option<DalvikValue>,
    pub what: i32,
    pub obj: DalvikValue,
    pub runnable: Option<DalvikValue>,
}

impl ContextState {
    pub fn handler_callback(&self, handler: &DalvikValue) -> Option<DalvikValue> {
        match handler {
            DalvikValue::Object { id, .. } => self.handler_callbacks.get(id).cloned(),
            _ => None,
        }
    }

    pub fn handle_invoke(
        &mut self,
        class_desc: &str,
        method_name: &str,
        args: &[DalvikValue],
    ) -> HostCallOutcome {
        match ContextClass::from_descriptor(class_desc) {
            ContextClass::Context => self.handle_context(method_name),
            ContextClass::PackageManager => self.handle_package_manager(method_name),
            ContextClass::PackageInfo => self.handle_package_info(method_name),
            ContextClass::ApplicationInfo => HostCallOutcome::Handled(DalvikValue::String(
                self.meta.package_name.clone(),
            )),
            ContextClass::Intent => self.handle_intent(method_name),
            ContextClass::Bundle => self.handle_bundle(method_name),
            ContextClass::Window => HostCallOutcome::Handled(DalvikValue::Void),
            ContextClass::WindowManager => match method_name {
                "getDefaultDisplay" => obj("Landroid/view/Display;", 2003),
                "getMaximumWindowMetrics" | "getCurrentWindowMetrics" => {
                    obj("Landroid/view/WindowMetrics;", 2019)
                }
                _ => HostCallOutcome::Handled(DalvikValue::Void),
            },
            ContextClass::WindowMetrics => match method_name {
                "getBounds" => obj("Landroid/graphics/Rect;", 2022),
                "getDensity" => HostCallOutcome::Handled(DalvikValue::Float(1.0)),
                _ => HostCallOutcome::Handled(DalvikValue::Void),
            },
            ContextClass::Rect => match method_name {
                "width" => HostCallOutcome::Handled(DalvikValue::Int(1280)),
                "height" => HostCallOutcome::Handled(DalvikValue::Int(720)),
                "isEmpty" => HostCallOutcome::Handled(DalvikValue::Int(0)),
                "toString" => HostCallOutcome::Handled(DalvikValue::String(
                    "Rect(0, 0 - 1280, 720)".into(),
                )),
                _ => HostCallOutcome::Handled(DalvikValue::Int(0)),
            },
            ContextClass::Display => match method_name {
                "getWidth" => HostCallOutcome::Handled(DalvikValue::Int(1280)),
                "getHeight" => HostCallOutcome::Handled(DalvikValue::Int(720)),
                "getMetrics" | "getRealMetrics" => HostCallOutcome::Handled(DalvikValue::Void),
                _ => HostCallOutcome::Handled(DalvikValue::Int(0)),
            },
            ContextClass::DisplayMetrics => HostCallOutcome::Handled(DalvikValue::Void),
            ContextClass::Resources => match method_name {
                "getDisplayMetrics" => obj("Landroid/util/DisplayMetrics;", 2004),
                "getConfiguration" => obj("Landroid/content/res/Configuration;", 2005),
                "getAssets" => obj("Landroid/content/res/AssetManager;", 2006),
                _ => HostCallOutcome::Handled(DalvikValue::Int(0)),
            },
            ContextClass::Configuration => HostCallOutcome::Handled(DalvikValue::Void),
            ContextClass::AssetManager => HostCallOutcome::Unhandled,
            ContextClass::SurfaceView => match method_name {
                "getHolder" => obj("Landroid/view/SurfaceHolder;", 2090),
                _ => HostCallOutcome::Handled(DalvikValue::Void),
            },
            ContextClass::SurfaceHolder => match method_name {
                "setFormat" | "setType" | "setFixedSize" | "setSizeFromLayout"
                | "setKeepScreenOn" => HostCallOutcome::Handled(DalvikValue::Void),
                "getSurface" => obj("Landroid/view/Surface;", 2091),
                "addCallback" => {
                    self.gl_surface_requested = true;
                    if let Some(callback) = args.get(1) {
                        if !self.surface_callbacks.contains(callback) {
                            self.surface_callbacks.push(callback.clone());
                        }
                    }
                    HostCallOutcome::Handled(DalvikValue::Void)
                }
                "removeCallback" => {
                    if let Some(callback) = args.get(1) {
                        self.surface_callbacks.retain(|known| known != callback);
                    }
                    HostCallOutcome::Handled(DalvikValue::Void)
                }
                "isCreating" => HostCallOutcome::Handled(DalvikValue::Int(0)),
                _ => HostCallOutcome::Unhandled,
            },
            ContextClass::Surface => match method_name {
                "isValid" => HostCallOutcome::Handled(DalvikValue::Int(1)),
                "getGenerationId" => HostCallOutcome::Handled(DalvikValue::Int(1)),
                "release" | "unlockCanvasAndPost" => HostCallOutcome::Handled(DalvikValue::Void),
                _ => HostCallOutcome::Unhandled,
            },
            ContextClass::GLSurfaceView => {
                self.gl_surface_requested = true;
                if method_name == "setRenderer" {
                    if let Some(renderer) = args.get(1) {
                        self.gl_renderer = Some(renderer.clone());
                    }
                }
                HostCallOutcome::Handled(DalvikValue::Void)
            }
            ContextClass::AudioManager => HostCallOutcome::Handled(DalvikValue::Int(0)),
            ContextClass::MediaBuilder => match method_name {
                "<init>" => HostCallOutcome::Handled(DalvikValue::Void),
                "build" => match class_desc {
                    "Landroid/media/AudioAttributes$Builder;" => {
                        obj("Landroid/media/AudioAttributes;", 2060)
                    }
                    _ => obj("Landroid/media/SoundPool;", 2061),
                },
                _ => HostCallOutcome::Handled(args.first().cloned().unwrap_or(DalvikValue::Null)),
            },
            ContextClass::HardwareService => match method_name {
                "getDefaultVibrator" => obj("Landroid/os/Vibrator;", 2062),
                "getDisplay" => obj("Landroid/view/Display;", 2003),
                "getLooper" => obj("Landroid/os/Looper;", 2008),
                "hasVibrator" => HostCallOutcome::Handled(DalvikValue::Int(0)),
                "load" => HostCallOutcome::Handled(DalvikValue::Int(1)),
                _ => HostCallOutcome::Handled(DalvikValue::Void),
            },
            ContextClass::SharedPreferences => match method_name {
                "edit" => obj("Landroid/content/SharedPreferences$Editor;", 2007),
                "getBoolean" => HostCallOutcome::Handled(DalvikValue::Int(0)),
                "getInt" => HostCallOutcome::Handled(DalvikValue::Int(0)),
                "getString" => HostCallOutcome::Handled(DalvikValue::Null),
                _ => HostCallOutcome::Handled(DalvikValue::Void),
            },
            ContextClass::SharedPreferencesEditor => match method_name {
                "commit" => HostCallOutcome::Handled(DalvikValue::Int(1)),
                "apply" => HostCallOutcome::Handled(DalvikValue::Void),
                _ => obj("Landroid/content/SharedPreferences$Editor;", 2007),
            },
            ContextClass::Handler => match method_name {
                "<init>" => {
                    if let (Some(DalvikValue::Object { id, .. }), Some(callback)) =
                        (args.first(), args.get(1))
                    {
                        self.handler_callbacks.insert(*id, callback.clone());
                    }
                    HostCallOutcome::Handled(DalvikValue::Void)
                }
                "obtainMessage" => {
                    let id = self.alloc_message_id();
                    let message = DalvikValue::Object {
                        id,
                        class_name: "Landroid/os/Message;".into(),
                    };
                    if let Some(handler) = args.first() {
                        self.message_callbacks.insert(id, AndroidQueuedMessage {
                            message: message.clone(),
                            handler: Some(handler.clone()),
                            what: args.get(1).map(DalvikValue::as_int).unwrap_or(0),
                            obj: args.get(2).cloned().unwrap_or(DalvikValue::Null),
                            runnable: None,
                        });
                    }
                    HostCallOutcome::Handled(DalvikValue::Object {
                        id,
                        class_name: "Landroid/os/Message;".into(),
                    })
                }
                _ => HostCallOutcome::Handled(DalvikValue::Int(1)),
            },
            ContextClass::Message => match method_name {
                "obtain" => {
                    let id = self.alloc_message_id();
                    let handler = args.iter().find(|value| matches!(value,
                        DalvikValue::Object { class_name, .. } if class_name == "Landroid/os/Handler;"
                    )).cloned();
                    let has_handler = args.iter().any(|value| matches!(value,
                        DalvikValue::Object { class_name, .. }
                            if class_name == "Landroid/os/Handler;"
                    ));
                    let what = args.iter().find_map(|value| match value {
                        DalvikValue::Int(value) => Some(*value),
                        _ => None,
                    }).unwrap_or(0);
                    let has_what = args.iter().any(|value| matches!(value, DalvikValue::Int(_)));
                    let runnable = args.iter().find(|value| matches!(value,
                        DalvikValue::Object { class_name, .. }
                            if class_name.contains("Runnable")
                                || class_name == "Lcom/unity3d/player/UnityPlayer$18;"
                                || (has_handler && !has_what && class_name.starts_with("Lcom/unity3d/player/UnityPlayer$"))
                    )).cloned();
                    let object = args.iter().rev().find(|value| matches!(value,
                        DalvikValue::Object { class_name, .. }
                            if class_name != "Landroid/os/Handler;"
                                && !class_name.contains("Runnable")
                                && !class_name.contains("UnityPlayer$18")
                                && class_name != "Landroid/os/Message;"
                    )).cloned().unwrap_or(DalvikValue::Null);
                    let message = DalvikValue::Object {
                        id,
                        class_name: "Landroid/os/Message;".into(),
                    };
                    self.message_callbacks.insert(id, AndroidQueuedMessage {
                        message: message.clone(),
                        handler,
                        what,
                        obj: object,
                        runnable,
                    });
                    HostCallOutcome::Handled(message)
                }
                "sendToTarget" => {
                    if let Some(DalvikValue::Object { id, .. }) = args.first() {
                        if let Some(message) = self.message_callbacks.remove(id) {
                            if message.handler.is_none() {
                                if let Some(runnable) = message.runnable.clone() {
                                    self.pending_runnables.push(runnable);
                                }
                            }
                            self.pending_messages.push(message);
                        }
                    }
                    HostCallOutcome::Handled(DalvikValue::Void)
                }
                "<init>" => HostCallOutcome::Handled(DalvikValue::Void),
                _ => HostCallOutcome::Handled(DalvikValue::Void),
            },
            ContextClass::Looper => match method_name {
                "getMainLooper" | "myLooper" => obj("Landroid/os/Looper;", 2008),
                "myQueue" => obj("Landroid/os/MessageQueue;", 2009),
                _ => HostCallOutcome::Handled(DalvikValue::Void),
            },
            ContextClass::MessageQueue => match method_name {
                "addIdleHandler" => {
                    if let Some(handler) = args.get(1) {
                        if !self.idle_handlers.contains(handler) {
                            self.idle_handlers.push(handler.clone());
                        }
                    }
                    HostCallOutcome::Handled(DalvikValue::Int(1))
                }
                "removeIdleHandler" => {
                    if let Some(handler) = args.get(1) {
                        self.idle_handlers.retain(|known| known != handler);
                    }
                    HostCallOutcome::Handled(DalvikValue::Int(1))
                }
                _ => HostCallOutcome::Handled(DalvikValue::Void),
            },
            ContextClass::InstallSourceInfo => HostCallOutcome::Handled(DalvikValue::String(
                self.meta.package_name.clone(),
            )),
            ContextClass::EglContext => match method_name {
                "getEGL" => obj("Ljavax/microedition/khronos/egl/EGL10;", 2040),
                _ => HostCallOutcome::Handled(DalvikValue::Void),
            },
            ContextClass::Egl10 => self.handle_egl10(method_name),
            ContextClass::Gl10 | ContextClass::Gles20 => self.handle_gl_es(method_name, args),
            ContextClass::Unknown => HostCallOutcome::Unhandled,
        }
    }

    fn alloc_message_id(&mut self) -> u32 {
        if self.next_message_id == 0 {
            self.next_message_id = 0x4000_0000;
        }
        let id = self.next_message_id;
        self.next_message_id = self.next_message_id.wrapping_add(1);
        id
    }

    fn handle_context(&mut self, method_name: &str) -> HostCallOutcome {
        match method_name {
            "getPackageName" => {
                HostCallOutcome::Handled(DalvikValue::String(self.meta.package_name.clone()))
            }
            "getPackageManager" => obj("Landroid/content/pm/PackageManager;", 2001),
            "getApplicationContext" => obj("Landroid/content/Context;", 2000),
            "getApplicationInfo" => obj("Landroid/content/pm/ApplicationInfo;", 2009),
            "getResources" => obj("Landroid/content/res/Resources;", 2010),
            "getAssets" => obj("Landroid/content/res/AssetManager;", 2006),
            "getSharedPreferences" => obj("Landroid/content/SharedPreferences;", 2011),
            "getSystemService" => obj("Landroid/view/WindowManager;", 2002),
            "getFilesDir" | "getCacheDir" | "getExternalFilesDir" => obj("Ljava/io/File;", 2012),
            "getComponentName" => obj("Landroid/content/ComponentName;", 2016),
            "startActivity" => {
                self.started_intents.push("startActivity".into());
                HostCallOutcome::Handled(DalvikValue::Void)
            }
            _ => HostCallOutcome::Unhandled,
        }
    }

    fn handle_package_manager(&self, method_name: &str) -> HostCallOutcome {
        match method_name {
            "getPackageInfo" => obj("Landroid/content/pm/PackageInfo;", 2013),
            "getInstallSourceInfo" => obj("Landroid/content/pm/InstallSourceInfo;", 2014),
            "getInstallerPackageName" => HostCallOutcome::Handled(DalvikValue::Null),
            "hasSystemFeature" => HostCallOutcome::Handled(DalvikValue::Int(1)),
            _ => HostCallOutcome::Handled(DalvikValue::Null),
        }
    }

    fn handle_package_info(&self, method_name: &str) -> HostCallOutcome {
        match method_name {
            "getLongVersionCode" => {
                HostCallOutcome::Handled(DalvikValue::Long(self.meta.version_code as i64))
            }
            _ => HostCallOutcome::Handled(DalvikValue::String(self.meta.version_name.clone())),
        }
    }

    fn handle_intent(&mut self, method_name: &str) -> HostCallOutcome {
        match method_name {
            "<init>" | "setAction" | "addFlags" | "putExtra" => {
                HostCallOutcome::Handled(DalvikValue::Void)
            }
            "getAction" => HostCallOutcome::Handled(DalvikValue::String(
                "android.intent.action.MAIN".into(),
            )),
            _ => HostCallOutcome::Handled(DalvikValue::Null),
        }
    }

    fn handle_bundle(&self, method_name: &str) -> HostCallOutcome {
        match method_name {
            "<init>" => HostCallOutcome::Handled(DalvikValue::Void),
            "containsKey" | "getBoolean" | "getInt" => HostCallOutcome::Handled(DalvikValue::Int(0)),
            _ => HostCallOutcome::Handled(DalvikValue::Null),
        }
    }

    fn handle_egl10(&mut self, method_name: &str) -> HostCallOutcome {
        match method_name {
            "eglGetDisplay" => obj("Ljavax/microedition/khronos/egl/EGLDisplay;", 2041),
            "eglInitialize" => {
                let ok = crate::ffi::probe_gpu_opengl().context_created;
                self.gl_surface_requested = true;
                HostCallOutcome::Handled(DalvikValue::Int(i32::from(ok)))
            }
            "eglChooseConfig" | "eglTerminate" | "eglMakeCurrent" | "eglSwapBuffers" => {
                HostCallOutcome::Handled(DalvikValue::Int(1))
            }
            _ => HostCallOutcome::Handled(DalvikValue::Int(0)),
        }
    }

    fn handle_gl_es(&mut self, method_name: &str, args: &[DalvikValue]) -> HostCallOutcome {
        self.gl_draw_calls += 1;
        if self.gl_call_names.len() < 32 {
            self.gl_call_names.push(method_name.to_string());
        }
        // GL10 métodos de instância têm `this` em args[0], GLES20 estáticos começam em args[0].
        let off = usize::from(matches!(
            args.first(),
            Some(DalvikValue::Object { class_name, .. }) if class_name.contains("GL10")
        ));
        match method_name {
            "glGetString" => {
                let pname = args.get(off).map(DalvikValue::as_int).unwrap_or(0) as u32;
                let s = match pname {
                    0x1F00 => "NativeAPK WGL",
                    0x1F01 => "NativeAPK OpenGL Hardware Bridge",
                    0x1F02 => "OpenGL ES 3.0 NativeAPK",
                    _ => "GL_OES_texture_npot GL_EXT_framebuffer_object",
                };
                HostCallOutcome::Handled(DalvikValue::String(s.into()))
            }
            "glClearColor" => {
                let f = |i: usize| match args.get(off + i) {
                    Some(DalvikValue::Float(v)) => *v,
                    _ => 0.0,
                };
                crate::ffi::gl_clear_color(f(0), f(1), f(2), f(3));
                HostCallOutcome::Handled(DalvikValue::Void)
            }
            "glClear" => {
                let mask = args.get(off).map(DalvikValue::as_int).unwrap_or(0) as u32;
                crate::ffi::gl_clear(mask);
                HostCallOutcome::Handled(DalvikValue::Void)
            }
            "glViewport" => {
                let i = |idx: usize| args.get(off + idx).map(DalvikValue::as_int).unwrap_or(0);
                crate::ffi::gl_viewport(i(0), i(1), i(2), i(3));
                HostCallOutcome::Handled(DalvikValue::Void)
            }
            "glEnable" => {
                let cap = args.get(off).map(DalvikValue::as_int).unwrap_or(0) as u32;
                crate::ffi::gl_enable(cap);
                HostCallOutcome::Handled(DalvikValue::Void)
            }
            "glDisable" => {
                let cap = args.get(off).map(DalvikValue::as_int).unwrap_or(0) as u32;
                crate::ffi::gl_disable(cap);
                HostCallOutcome::Handled(DalvikValue::Void)
            }
            "glBlendFunc" => {
                let sf = args.get(off).map(DalvikValue::as_int).unwrap_or(0) as u32;
                let df = args.get(off + 1).map(DalvikValue::as_int).unwrap_or(0) as u32;
                crate::ffi::gl_blend_func(sf, df);
                HostCallOutcome::Handled(DalvikValue::Void)
            }
            "glGetError" => HostCallOutcome::Handled(DalvikValue::Int(0)),
            "glCreateProgram" => HostCallOutcome::Handled(DalvikValue::Int(1)),
            "glCreateShader" => HostCallOutcome::Handled(DalvikValue::Int(2)),
            "glGetUniformLocation" | "glGetAttribLocation" => {
                HostCallOutcome::Handled(DalvikValue::Int(1))
            }
            "glGetShaderInfoLog" | "glGetProgramInfoLog" => {
                HostCallOutcome::Handled(DalvikValue::String(String::new()))
            }
            _ => HostCallOutcome::Handled(DalvikValue::Void),
        }
    }
}

fn obj(class_name: &str, id: u32) -> HostCallOutcome {
    HostCallOutcome::Handled(DalvikValue::Object {
        id,
        class_name: class_name.to_string(),
    })
}
