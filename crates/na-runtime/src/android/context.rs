use na_dex::DalvikValue;
use na_dex::HostCallOutcome;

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
    Display,
    DisplayMetrics,
    Resources,
    Configuration,
    AssetManager,
    GLSurfaceView,
    AudioManager,
    SharedPreferences,
    SharedPreferencesEditor,
    Handler,
    Looper,
    InstallSourceInfo,
    EglContext,
    Egl10,
    Unknown,
}

impl ContextClass {
    pub fn from_descriptor(desc: &str) -> Self {
        match desc {
            "Landroid/content/Context;"
            | "Landroid/content/ContextWrapper;"
            | "Landroid/view/ContextThemeWrapper;" => Self::Context,
            "Landroid/content/pm/PackageManager;" => Self::PackageManager,
            "Landroid/content/pm/PackageInfo;" => Self::PackageInfo,
            "Landroid/content/pm/ApplicationInfo;" => Self::ApplicationInfo,
            "Landroid/content/Intent;" => Self::Intent,
            "Landroid/os/Bundle;" | "Landroid/os/BaseBundle;" => Self::Bundle,
            "Landroid/view/Window;" => Self::Window,
            "Landroid/view/WindowManager;" => Self::WindowManager,
            "Landroid/view/Display;" => Self::Display,
            "Landroid/util/DisplayMetrics;" => Self::DisplayMetrics,
            "Landroid/content/res/Resources;" => Self::Resources,
            "Landroid/content/res/Configuration;" => Self::Configuration,
            "Landroid/content/res/AssetManager;" => Self::AssetManager,
            "Landroid/opengl/GLSurfaceView;" => Self::GLSurfaceView,
            "Landroid/media/AudioManager;" => Self::AudioManager,
            "Landroid/content/SharedPreferences;" => Self::SharedPreferences,
            "Landroid/content/SharedPreferences$Editor;" => Self::SharedPreferencesEditor,
            "Landroid/os/Handler;" => Self::Handler,
            "Landroid/os/Looper;" => Self::Looper,
            "Landroid/content/pm/InstallSourceInfo;" => Self::InstallSourceInfo,
            "Ljavax/microedition/khronos/egl/EGLContext;" => Self::EglContext,
            "Ljavax/microedition/khronos/egl/EGL10;" => Self::Egl10,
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

#[derive(Debug, Default)]
pub struct ContextState {
    pub meta: AppContextMeta,
    pub gl_surface_requested: bool,
    pub started_intents: Vec<String>,
}

impl ContextState {
    pub fn handle_invoke(&mut self, class_desc: &str, method_name: &str) -> HostCallOutcome {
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
                _ => HostCallOutcome::Handled(DalvikValue::Void),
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
            ContextClass::Configuration | ContextClass::AssetManager => {
                HostCallOutcome::Handled(DalvikValue::Void)
            }
            ContextClass::GLSurfaceView => {
                self.gl_surface_requested = true;
                HostCallOutcome::Handled(DalvikValue::Void)
            }
            ContextClass::AudioManager => HostCallOutcome::Handled(DalvikValue::Int(0)),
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
            ContextClass::Handler => HostCallOutcome::Handled(DalvikValue::Int(1)),
            ContextClass::Looper => match method_name {
                "getMainLooper" | "myLooper" => obj("Landroid/os/Looper;", 2008),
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
            ContextClass::Unknown => HostCallOutcome::Unhandled,
        }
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
            "getFilesDir" | "getCacheDir" => obj("Ljava/io/File;", 2012),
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
}

fn obj(class_name: &str, id: u32) -> HostCallOutcome {
    HostCallOutcome::Handled(DalvikValue::Object {
        id,
        class_name: class_name.to_string(),
    })
}
