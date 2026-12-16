use std::collections::{BTreeMap, BTreeSet};
use std::io::Cursor;

use na_dex::{DalvikValue, HostCallOutcome};

/// Classes JDK suportadas pelos stubs de coleções, strings e reflexão na Etapa 2.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JdkClass {
    String,
    HashMap,
    HashSet,
    ArrayList,
    Iterator,
    CopyOnWriteArraySet,
    AtomicReference,
    AtomicInteger,
    Executor,
    WeakReference,
    Thread,
    File,
    StackTraceElement,
    Objects,
    Class,
    Throwable,
    Pattern,
    Enum,
    Random,
    Math,
    BoxedNumber,
    Arrays,
    Collections,
    NioBuffer,
    IoWriter,
    AssetManager,
    AssetFileDescriptor,
    InputStream,
    InputStreamReader,
    BufferedReader,
    Reader,
    OutputStream,
    ByteArrayOutputStream,
    Runnable,
    Unknown,
}

impl JdkClass {
    pub fn from_descriptor(desc: &str) -> Self {
        match desc {
            "Ljava/lang/String;" => Self::String,
            "Ljava/util/HashMap;"
            | "Ljava/util/concurrent/ConcurrentHashMap;"
            | "Ljava/util/AbstractMap;"
            | "Ljava/util/WeakHashMap;"
            | "Ljava/util/LinkedHashMap;" => Self::HashMap,
            "Ljava/util/HashSet;" | "Ljava/util/LinkedHashSet;" => Self::HashSet,
            "Ljava/util/ArrayList;"
            | "Ljava/util/LinkedList;"
            | "Ljava/util/concurrent/ConcurrentLinkedQueue;"
            | "Ljava/util/List;"
            | "Ljava/util/Collection;"
            | "Ljava/util/Set;"
            | "Ljava/util/AbstractList;"
            | "Ljava/util/AbstractCollection;" => Self::ArrayList,
            "Ljava/util/Iterator;" => Self::Iterator,
            "Ljava/util/concurrent/CopyOnWriteArraySet;" => Self::CopyOnWriteArraySet,
            "Ljava/util/concurrent/atomic/AtomicReference;" => Self::AtomicReference,
            "Ljava/util/concurrent/atomic/AtomicInteger;"
            | "Ljava/util/concurrent/atomic/AtomicBoolean;" => Self::AtomicInteger,
            "Ljava/util/concurrent/SynchronousQueue;"
            | "Ljava/util/concurrent/ThreadPoolExecutor;"
            | "Ljava/util/concurrent/Executor;" => Self::Executor,
            "Ljava/lang/ref/WeakReference;" => Self::WeakReference,
            "Ljava/lang/Thread;" => Self::Thread,
            "Ljava/io/File;" => Self::File,
            "Ljava/lang/StackTraceElement;" => Self::StackTraceElement,
            "Ljava/util/Objects;" => Self::Objects,
            "Ljava/lang/Class;" => Self::Class,
            "Ljava/lang/Throwable;"
            | "Ljava/lang/Exception;"
            | "Ljava/lang/RuntimeException;"
            | "Ljava/lang/Error;"
            | "Ljava/io/IOException;"
            | "Ljava/lang/IllegalStateException;"
            | "Ljava/lang/IllegalArgumentException;" => Self::Throwable,
            "Ljava/util/regex/Pattern;" | "Ljava/util/regex/Matcher;" => Self::Pattern,
            "Ljava/lang/Enum;" => Self::Enum,
            "Ljava/util/Random;" => Self::Random,
            "Ljava/lang/Math;" => Self::Math,
            "Ljava/lang/Long;"
            | "Ljava/lang/Integer;"
            | "Ljava/lang/Boolean;"
            | "Ljava/lang/Float;"
            | "Ljava/lang/Double;"
            | "Ljava/lang/Character;" => Self::BoxedNumber,
            "Ljava/util/Arrays;" => Self::Arrays,
            "Ljava/util/Collections;" => Self::Collections,
            "Ljava/nio/ByteBuffer;"
            | "Ljava/nio/ByteOrder;"
            | "Ljava/nio/IntBuffer;"
            | "Ljava/nio/FloatBuffer;"
            | "Ljava/nio/ShortBuffer;"
            | "Ljava/nio/Buffer;" => Self::NioBuffer,
            "Ljava/io/StringWriter;" | "Ljava/io/PrintWriter;" => Self::IoWriter,
            "Landroid/content/res/AssetManager;" => Self::AssetManager,
            "Landroid/content/res/AssetFileDescriptor;" => Self::AssetFileDescriptor,
            "Ljava/io/InputStream;" | "Ljava/io/ByteArrayInputStream;" => Self::InputStream,
            "Ljava/io/InputStreamReader;" => Self::InputStreamReader,
            "Ljava/io/BufferedReader;" => Self::BufferedReader,
            "Ljava/io/Reader;" => Self::Reader,
            "Ljava/io/OutputStream;" => Self::OutputStream,
            "Ljava/io/ByteArrayOutputStream;" => Self::ByteArrayOutputStream,
            "Ljava/lang/Runnable;" => Self::Runnable,
            _ => Self::Unknown,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct JdkStore {
    maps: BTreeMap<u32, BTreeMap<String, DalvikValue>>,
    sets: BTreeMap<u32, BTreeSet<String>>,
    lists: BTreeMap<u32, Vec<DalvikValue>>,
    refs: BTreeMap<u32, DalvikValue>,
    ints: BTreeMap<u32, i32>,
    buffers: BTreeMap<u32, Vec<DalvikValue>>,
    buffer_positions: BTreeMap<u32, usize>,
    buffer_limits: BTreeMap<u32, usize>,
    pixmaps: BTreeMap<u32, PixmapData>,
    iterators: BTreeMap<u32, (Vec<DalvikValue>, usize)>,
    assets: BTreeMap<String, Vec<u8>>,
    input_streams: BTreeMap<u32, (Vec<u8>, usize)>,
    reader_states: BTreeMap<u32, (Vec<u16>, usize)>,
    byte_outputs: BTreeMap<u32, Vec<u8>>,
    file_paths: BTreeMap<u32, String>,
    asset_descriptors: BTreeMap<u32, String>,
    current_method_class: String,
    stack_trace_classes: BTreeMap<u32, String>,
    enum_values: BTreeMap<u32, (String, i32)>,
    next_alloc_id: u32,
}

#[derive(Debug, Clone)]
struct PixmapData {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

impl JdkStore {
    pub fn set_assets(&mut self, assets: BTreeMap<String, Vec<u8>>) {
        self.assets = assets;
    }

    pub fn allocate_direct_byte_buffer(&mut self, capacity: usize) -> DalvikValue {
        let cap = capacity.clamp(1, 16 * 1024 * 1024);
        let id = self.alloc_id();
        self.buffers.insert(id, vec![DalvikValue::Int(0); cap]);
        self.buffer_positions.insert(id, 0);
        self.buffer_limits.insert(id, cap);
        DalvikValue::Object { id, class_name: "Ljava/nio/ByteBuffer;".into() }
    }

    pub fn allocate_native_handle(&mut self) -> i64 {
        self.alloc_id() as i64
    }

    pub fn handle_invoke_with_arrays(
        &mut self,
        class_desc: &str,
        method_name: &str,
        args: &[DalvikValue],
        arrays: &mut BTreeMap<u32, Vec<DalvikValue>>,
    ) -> HostCallOutcome {
        if std::env::var_os("NA_TRACE_IO").is_some()
            && (class_desc.starts_with("Ljava/io/") || class_desc.starts_with("Landroid/content/res/"))
        {
            eprintln!("[na-io] call {class_desc}->{method_name} args={args:?}");
        }
        match JdkClass::from_descriptor(class_desc) {
            JdkClass::Thread if method_name == "getStackTrace" => {
                let array_id = self.alloc_id();
                let frame_id = self.alloc_id();
                self.stack_trace_classes.insert(frame_id, self.current_method_class.clone());
                arrays.insert(array_id, vec![DalvikValue::Object {
                    id: frame_id,
                    class_name: "Ljava/lang/StackTraceElement;".into(),
                }]);
                HostCallOutcome::Handled(DalvikValue::Object {
                    id: array_id,
                    class_name: "[Ljava/lang/StackTraceElement;".into(),
                })
            }
            JdkClass::File => self.handle_file_with_arrays(method_name, args, arrays),
            JdkClass::AssetManager => self.handle_asset_manager_with_arrays(method_name, args, arrays),
            JdkClass::AssetFileDescriptor => self.handle_asset_file_descriptor(method_name, args),
            JdkClass::InputStream => self.handle_input_stream(method_name, args, arrays),
            JdkClass::InputStreamReader | JdkClass::BufferedReader | JdkClass::Reader => {
                self.handle_reader(class_desc, method_name, args, arrays)
            }
            JdkClass::NioBuffer => self.handle_nio_buffer_with_arrays(class_desc, method_name, args, arrays),
            JdkClass::OutputStream | JdkClass::ByteArrayOutputStream => {
                self.handle_output_stream(method_name, args, arrays)
            }
            _ => HostCallOutcome::Unhandled,
        }
    }

    pub fn handle_gdx_pixmap_with_arrays(
        &mut self,
        method_name: &str,
        args: &[DalvikValue],
        arrays: &mut BTreeMap<u32, Vec<DalvikValue>>,
    ) -> HostCallOutcome {
        match method_name {
            "load" => {
                let Some(DalvikValue::Object { id: native_data_id, .. }) = args.first() else {
                    return HostCallOutcome::Handled(DalvikValue::Null);
                };
                let Some(DalvikValue::Object { id: encoded_id, .. }) = args.get(1) else {
                    return HostCallOutcome::Handled(DalvikValue::Null);
                };
                let Some(encoded) = arrays.get(encoded_id) else {
                    return HostCallOutcome::Handled(DalvikValue::Null);
                };
                let offset = args.get(2).map(DalvikValue::as_int).unwrap_or(0).max(0) as usize;
                let length = args.get(3).map(DalvikValue::as_int).unwrap_or(0).max(0) as usize;
                let Some(end) = offset.checked_add(length).filter(|end| *end <= encoded.len()) else {
                    return HostCallOutcome::Handled(DalvikValue::Null);
                };
                let bytes: Vec<u8> = encoded[offset..end]
                    .iter()
                    .map(|value| value.as_int() as i8 as u8)
                    .collect();
                let Ok(rgba) = decode_png_rgba(&bytes) else {
                    return HostCallOutcome::Handled(DalvikValue::Null);
                };
                let buffer_id = self.alloc_id();
                let Some(metadata) = arrays.get_mut(native_data_id) else {
                    return HostCallOutcome::Handled(DalvikValue::Null);
                };
                metadata.resize(4, DalvikValue::Long(0));
                metadata[0] = DalvikValue::Long(buffer_id as i64);
                metadata[1] = DalvikValue::Long(rgba.0 as i64);
                metadata[2] = DalvikValue::Long(rgba.1 as i64);
                metadata[3] = DalvikValue::Long(7); // GDX2D_FORMAT_RGBA8888
                self.pixmaps.insert(buffer_id, PixmapData {
                    width: rgba.0,
                    height: rgba.1,
                    rgba: rgba.2.clone(),
                });
                self.buffers.insert(
                    buffer_id,
                    rgba.2
                        .into_iter()
                        .take(4096)
                        .map(|byte| DalvikValue::Int(byte as i8 as i32))
                        .collect(),
                );
                HostCallOutcome::Handled(DalvikValue::Object {
                    id: buffer_id,
                    class_name: "Ljava/nio/ByteBuffer;".into(),
                })
            }
            "getFailureReason" => HostCallOutcome::Handled(DalvikValue::Null),
            "newPixmap" => {
                let Some(DalvikValue::Object { id: native_data_id, .. }) = args.first() else {
                    return HostCallOutcome::Handled(DalvikValue::Null);
                };
                let width = args.get(1).map(DalvikValue::as_int).unwrap_or(1).clamp(1, 8192) as u32;
                let height = args.get(2).map(DalvikValue::as_int).unwrap_or(1).clamp(1, 8192) as u32;
                let Some(byte_len) = (width as usize).checked_mul(height as usize).and_then(|n| n.checked_mul(4))
                    .filter(|&n| n <= 128 * 1024 * 1024) else {
                    return HostCallOutcome::Handled(DalvikValue::Null);
                };
                let buffer_id = self.alloc_id();
                let Some(metadata) = arrays.get_mut(native_data_id) else {
                    return HostCallOutcome::Handled(DalvikValue::Null);
                };
                metadata.resize(4, DalvikValue::Long(0));
                metadata[0] = DalvikValue::Long(buffer_id as i64);
                metadata[1] = DalvikValue::Long(width as i64);
                metadata[2] = DalvikValue::Long(height as i64);
                metadata[3] = DalvikValue::Long(7);
                self.pixmaps.insert(buffer_id, PixmapData {
                    width,
                    height,
                    rgba: vec![0; byte_len],
                });
                self.buffers.insert(buffer_id, vec![DalvikValue::Int(0); byte_len.min(4096)]);
                HostCallOutcome::Handled(DalvikValue::Object {
                    id: buffer_id,
                    class_name: "Ljava/nio/ByteBuffer;".into(),
                })
            }
            "getPixel" => {
                let id = args.first().map(DalvikValue::as_long).unwrap_or(0) as u32;
                let x = args.get(args.len().saturating_sub(2)).map(DalvikValue::as_int).unwrap_or(-1);
                let y = args.last().map(DalvikValue::as_int).unwrap_or(-1);
                let color = self.pixmaps.get(&id).and_then(|pixmap| {
                    if x < 0 || y < 0 || x as u32 >= pixmap.width || y as u32 >= pixmap.height {
                        return None;
                    }
                    let offset = (y as usize * pixmap.width as usize + x as usize) * 4;
                    Some(i32::from(pixmap.rgba[offset])
                        | (i32::from(pixmap.rgba[offset + 1]) << 8)
                        | (i32::from(pixmap.rgba[offset + 2]) << 16)
                        | (i32::from(pixmap.rgba[offset + 3]) << 24))
                }).unwrap_or(0);
                HostCallOutcome::Handled(DalvikValue::Int(color))
            }
            "free" => {
                if let Some(id) = args.first().map(DalvikValue::as_long) {
                    self.buffers.remove(&(id as u32));
                    self.pixmaps.remove(&(id as u32));
                }
                HostCallOutcome::Handled(DalvikValue::Void)
            }
            "clear" | "drawPixmap" | "fillCircle" | "fillRect" | "setPixel" | "setBlend" | "setScale" => {
                HostCallOutcome::Handled(DalvikValue::Void)
            }
            _ => HostCallOutcome::Unhandled,
        }
    }

    fn alloc_id(&mut self) -> u32 {
        self.next_alloc_id = self.next_alloc_id.max(20_000) + 1;
        self.next_alloc_id
    }

    fn handle_asset_manager(&mut self, method_name: &str, args: &[DalvikValue]) -> HostCallOutcome {
        match method_name {
            "open" | "openFd" => {
                let path = args.get(1).map(DalvikValue::as_display).unwrap_or_default();
                let normalized = normalize_asset_path(&path);
                let Some(data) = self.assets.get(&normalized).cloned() else {
                    if std::env::var_os("NA_TRACE_IO").is_some() {
                        eprintln!("[na-io] asset miss: {normalized}");
                    }
                    return HostCallOutcome::Handled(DalvikValue::Null);
                };
                let id = self.alloc_id();
                if method_name == "openFd" {
                    self.asset_descriptors.insert(id, normalized);
                    return HostCallOutcome::Handled(DalvikValue::Object {
                        id,
                        class_name: "Landroid/content/res/AssetFileDescriptor;".into(),
                    });
                }
                if std::env::var_os("NA_TRACE_IO").is_some() {
                    eprintln!("[na-io] asset open: {normalized} ({} bytes)", data.len());
                }
                self.input_streams.insert(id, (data, 0));
                HostCallOutcome::Handled(DalvikValue::Object {
                    id,
                    class_name: "Ljava/io/InputStream;".into(),
                })
            }
            "list" => HostCallOutcome::Handled(DalvikValue::Null),
            _ => HostCallOutcome::Unhandled,
        }
    }

    fn handle_asset_manager_with_arrays(
        &mut self,
        method_name: &str,
        args: &[DalvikValue],
        arrays: &mut BTreeMap<u32, Vec<DalvikValue>>,
    ) -> HostCallOutcome {
        if method_name != "list" {
            return self.handle_asset_manager(method_name, args);
        }
        let path = args.get(1).map(DalvikValue::as_display).unwrap_or_default();
        let normalized = normalize_asset_path(&path);
        let prefix = if normalized.is_empty() { String::new() } else { format!("{normalized}/") };
        let mut children = BTreeSet::new();
        for asset in self.assets.keys() {
            if let Some(rest) = asset.strip_prefix(&prefix) {
                if let Some((child, _)) = rest.split_once('/') {
                    children.insert(child.to_string());
                } else if !rest.is_empty() {
                    children.insert(rest.to_string());
                }
            }
        }
        let array_id = arrays.keys().max().copied().unwrap_or(50_000).saturating_add(1);
        arrays.insert(array_id, children.into_iter().map(DalvikValue::String).collect());
        HostCallOutcome::Handled(DalvikValue::Object {
            id: array_id,
            class_name: "[Ljava/lang/String;".into(),
        })
    }

    fn handle_asset_file_descriptor(
        &mut self,
        method_name: &str,
        args: &[DalvikValue],
    ) -> HostCallOutcome {
        let id = obj_id(args.first()).unwrap_or(0);
        let path = self.asset_descriptors.get(&id).cloned().unwrap_or_default();
        match method_name {
            "getLength" | "getDeclaredLength" => HostCallOutcome::Handled(DalvikValue::Long(
                self.assets.get(&path).map_or(-1, |bytes| bytes.len() as i64),
            )),
            "createInputStream" => {
                let Some(bytes) = self.assets.get(&path).cloned() else {
                    return HostCallOutcome::Handled(DalvikValue::Null);
                };
                let stream_id = self.alloc_id();
                self.input_streams.insert(stream_id, (bytes, 0));
                HostCallOutcome::Handled(DalvikValue::Object {
                    id: stream_id,
                    class_name: "Ljava/io/FileInputStream;".into(),
                })
            }
            "close" => {
                self.asset_descriptors.remove(&id);
                HostCallOutcome::Handled(DalvikValue::Void)
            }
            "getFileDescriptor" => HostCallOutcome::Handled(DalvikValue::Object {
                id: id.wrapping_add(1),
                class_name: "Ljava/io/FileDescriptor;".into(),
            }),
            "getStartOffset" => HostCallOutcome::Handled(DalvikValue::Long(0)),
            _ => HostCallOutcome::Unhandled,
        }
    }

    fn handle_file(&mut self, method_name: &str, args: &[DalvikValue]) -> HostCallOutcome {
        let id = obj_id(args.first()).unwrap_or(0);
        match method_name {
            "<init>" => {
                let path = match args.get(1) {
                    Some(DalvikValue::String(parent)) => {
                        if let Some(child) = args.get(2) {
                            join_file_path(parent, &child.as_display())
                        } else {
                            parent.clone()
                        }
                    }
                    Some(DalvikValue::Object { id: parent_id, .. }) => {
                        let parent = self.file_paths.get(parent_id).cloned().unwrap_or_else(|| "./na_data".into());
                        let child = args.get(2).map(DalvikValue::as_display).unwrap_or_default();
                        join_file_path(&parent, &child)
                    }
                    _ => String::new(),
                };
                self.file_paths.insert(id, normalize_file_path(&path));
                HostCallOutcome::Handled(DalvikValue::Void)
            }
            "getPath" | "toString" => HostCallOutcome::Handled(DalvikValue::String(
                self.file_paths.get(&id).cloned().unwrap_or_else(|| "./na_data".into()),
            )),
            "getAbsolutePath" | "getCanonicalPath" => {
                let path = self.file_paths.get(&id).cloned().unwrap_or_else(|| "./na_data".into());
                HostCallOutcome::Handled(DalvikValue::String(if path.starts_with('/') || path.contains(":/") {
                    path
                } else {
                    format!("C:/nativeapk/{path}")
                }))
            }
            "getName" => {
                let path = self.file_paths.get(&id).cloned().unwrap_or_default();
                HostCallOutcome::Handled(DalvikValue::String(path.rsplit('/').next().unwrap_or(&path).into()))
            }
            "getParent" => {
                let path = self.file_paths.get(&id).cloned().unwrap_or_default();
                HostCallOutcome::Handled(DalvikValue::String(path.rsplit_once('/').map(|(p, _)| p.to_string()).unwrap_or_default()))
            }
            "exists" | "isFile" | "canRead" => {
                let path = self.file_paths.get(&id).cloned().unwrap_or_default();
                let normalized = normalize_asset_path(&path);
                let file = self.assets.contains_key(&normalized);
                let directory = self.assets.keys().any(|asset| {
                    if normalized.is_empty() { true } else { asset.starts_with(&format!("{normalized}/")) }
                });
                let exists = match method_name {
                    "isFile" | "canRead" => file,
                    _ => file || directory,
                };
                HostCallOutcome::Handled(DalvikValue::Int(i32::from(exists)))
            }
            "isDirectory" => {
                let path = self.file_paths.get(&id).cloned().unwrap_or_default();
                let normalized = normalize_asset_path(&path);
                let is_dir = self.assets.keys().any(|asset| {
                    if normalized.is_empty() { true } else { asset.starts_with(&format!("{normalized}/")) }
                });
                HostCallOutcome::Handled(DalvikValue::Int(i32::from(is_dir)))
            }
            "length" => {
                let path = self.file_paths.get(&id).cloned().unwrap_or_default();
                let len = self.assets.get(&normalize_asset_path(&path)).map_or(0, |b| b.len() as i64);
                HostCallOutcome::Handled(DalvikValue::Long(len))
            }
            "lastModified" => HostCallOutcome::Handled(DalvikValue::Long(0)),
            _ => HostCallOutcome::Unhandled,
        }
    }

    fn handle_file_with_arrays(
        &mut self,
        method_name: &str,
        args: &[DalvikValue],
        arrays: &mut BTreeMap<u32, Vec<DalvikValue>>,
    ) -> HostCallOutcome {
        if !matches!(method_name, "listFiles" | "list") {
            return self.handle_file(method_name, args);
        }
        let id = obj_id(args.first()).unwrap_or(0);
        let path = self.file_paths.get(&id).cloned().unwrap_or_default();
        let normalized = normalize_asset_path(&path);
        let prefix = if normalized.is_empty() { String::new() } else { format!("{normalized}/") };
        let mut children = BTreeSet::new();
        for asset in self.assets.keys() {
            if let Some(rest) = asset.strip_prefix(&prefix) {
                if let Some((child, _)) = rest.split_once('/') {
                    children.insert(child.to_string());
                } else if !rest.is_empty() {
                    children.insert(rest.to_string());
                }
            }
        }
        if children.is_empty() && !self.assets.contains_key(&normalized) {
            return HostCallOutcome::Handled(DalvikValue::Null);
        }
        let values = children.into_iter().map(|child| {
            let child_path = if prefix.is_empty() { child } else { format!("{prefix}{child}") };
            if method_name == "list" { return DalvikValue::String(child_path.rsplit('/').next().unwrap_or(&child_path).to_string()); }
            let object_id = self.alloc_id();
            self.file_paths.insert(object_id, child_path);
            DalvikValue::Object { id: object_id, class_name: "Ljava/io/File;".into() }
        }).collect::<Vec<_>>();
        let array_id = arrays.keys().max().copied().unwrap_or(50_000).saturating_add(1);
        arrays.insert(array_id, values);
        HostCallOutcome::Handled(DalvikValue::Object {
            id: array_id,
            class_name: if method_name == "list" { "[Ljava/lang/String;" } else { "[Ljava/io/File;" }.into(),
        })
    }

    fn handle_input_stream(
        &mut self,
        method_name: &str,
        args: &[DalvikValue],
        arrays: &mut BTreeMap<u32, Vec<DalvikValue>>,
    ) -> HostCallOutcome {
        let Some(id) = obj_id(args.first()) else {
            return HostCallOutcome::Handled(DalvikValue::Int(-1));
        };
        match method_name {
            "read" => {
                let Some((data, cursor)) = self.input_streams.get_mut(&id) else {
                    return HostCallOutcome::Handled(DalvikValue::Int(-1));
                };
                if args.len() == 1 {
                    let value = data.get(*cursor).copied().map(i32::from).unwrap_or(-1);
                    if value >= 0 { *cursor += 1; }
                    if value < 0 && std::env::var_os("NA_TRACE_IO").is_some() {
                        eprintln!("[na-io] input stream EOF id={id}, bytes_read={cursor}");
                    }
                    return HostCallOutcome::Handled(DalvikValue::Int(value));
                }
                let Some(DalvikValue::Object { id: array_id, .. }) = args.get(1) else {
                    return HostCallOutcome::Handled(DalvikValue::Int(-1));
                };
                let offset = args.get(2).map(DalvikValue::as_int).unwrap_or(0).max(0) as usize;
                let requested = args.get(3).map(DalvikValue::as_int).unwrap_or(i32::MAX).max(0) as usize;
                let target_capacity = arrays
                    .get(array_id)
                    .map(|target| target.len().saturating_sub(offset))
                    .unwrap_or(0);
                let count = requested
                    .min(data.len().saturating_sub(*cursor))
                    .min(target_capacity);
                if count == 0 { return HostCallOutcome::Handled(DalvikValue::Int(-1)); }
                if let Some(target) = arrays.get_mut(array_id) {
                    for i in 0..count {
                        if let Some(slot) = target.get_mut(offset + i) {
                            *slot = DalvikValue::Int(data[*cursor + i] as i8 as i32);
                        }
                    }
                }
                *cursor += count;
                HostCallOutcome::Handled(DalvikValue::Int(count as i32))
            }
            "available" => {
                let remaining = self.input_streams.get(&id)
                    .map(|(data, cursor)| data.len().saturating_sub(*cursor) as i32)
                    .unwrap_or(0);
                HostCallOutcome::Handled(DalvikValue::Int(remaining))
            }
            "skip" => {
                let amount = args.get(1).map(DalvikValue::as_long).unwrap_or(0).max(0) as usize;
                let skipped = if let Some((data, cursor)) = self.input_streams.get_mut(&id) {
                    let count = amount.min(data.len().saturating_sub(*cursor));
                    *cursor += count;
                    count
                } else { 0 };
                HostCallOutcome::Handled(DalvikValue::Long(skipped as i64))
            }
            "close" => {
                self.input_streams.remove(&id);
                HostCallOutcome::Handled(DalvikValue::Void)
            }
            _ => HostCallOutcome::Unhandled,
        }
    }

    fn handle_reader(
        &mut self,
        class_desc: &str,
        method_name: &str,
        args: &[DalvikValue],
        arrays: &mut BTreeMap<u32, Vec<DalvikValue>>,
    ) -> HostCallOutcome {
        let id = obj_id(args.first()).unwrap_or(0);
        match method_name {
            "<init>" if class_desc == "Ljava/io/InputStreamReader;" => {
                let Some(stream_id) = obj_id(args.get(1)) else {
                    self.reader_states.insert(id, (Vec::new(), 0));
                    return HostCallOutcome::Handled(DalvikValue::Void);
                };
                let chars = self.input_streams.get(&stream_id).map(|(data, cursor)| {
                    String::from_utf8_lossy(&data[*cursor..]).encode_utf16().collect()
                }).unwrap_or_default();
                self.reader_states.insert(id, (chars, 0));
                HostCallOutcome::Handled(DalvikValue::Void)
            }
            "<init>" if class_desc == "Ljava/io/BufferedReader;" => {
                let state = obj_id(args.get(1))
                    .and_then(|source_id| self.reader_states.get(&source_id).cloned())
                    .unwrap_or_default();
                self.reader_states.insert(id, state);
                HostCallOutcome::Handled(DalvikValue::Void)
            }
            "read" => {
                let Some((chars, cursor)) = self.reader_states.get_mut(&id) else {
                    return HostCallOutcome::Handled(DalvikValue::Int(-1));
                };
                if args.len() == 1 {
                    let ch = chars.get(*cursor).copied().map(i32::from).unwrap_or(-1);
                    if ch >= 0 { *cursor += 1; }
                    return HostCallOutcome::Handled(DalvikValue::Int(ch));
                }
                let Some(DalvikValue::Object { id: array_id, .. }) = args.get(1) else {
                    return HostCallOutcome::Handled(DalvikValue::Int(-1));
                };
                let offset = args.get(2).map(DalvikValue::as_int).unwrap_or(0).max(0) as usize;
                let requested = args.get(3).map(DalvikValue::as_int).unwrap_or(i32::MAX).max(0) as usize;
                let capacity = arrays.get(array_id).map(|a| a.len().saturating_sub(offset)).unwrap_or(0);
                let count = requested.min(capacity).min(chars.len().saturating_sub(*cursor));
                if count == 0 { return HostCallOutcome::Handled(DalvikValue::Int(-1)); }
                if let Some(target) = arrays.get_mut(array_id) {
                    for index in 0..count {
                        if let Some(slot) = target.get_mut(offset + index) {
                            *slot = DalvikValue::Int(chars[*cursor + index] as i32);
                        }
                    }
                }
                *cursor += count;
                HostCallOutcome::Handled(DalvikValue::Int(count as i32))
            }
            "readLine" => {
                let Some((chars, cursor)) = self.reader_states.get_mut(&id) else {
                    return HostCallOutcome::Handled(DalvikValue::Null);
                };
                if *cursor >= chars.len() { return HostCallOutcome::Handled(DalvikValue::Null); }
                let start = *cursor;
                while *cursor < chars.len() && chars[*cursor] != 10 && chars[*cursor] != 13 {
                    *cursor += 1;
                }
                let line = String::from_utf16_lossy(&chars[start..*cursor]);
                if *cursor < chars.len() && chars[*cursor] == 13 { *cursor += 1; }
                if *cursor < chars.len() && chars[*cursor] == 10 { *cursor += 1; }
                HostCallOutcome::Handled(DalvikValue::String(line))
            }
            "ready" => HostCallOutcome::Handled(DalvikValue::Int(i32::from(
                self.reader_states.get(&id).is_some_and(|(chars, cursor)| *cursor < chars.len()),
            ))),
            "skip" => {
                let amount = args.get(1).map(DalvikValue::as_long).unwrap_or(0).max(0) as usize;
                let skipped = self.reader_states.get_mut(&id).map(|(chars, cursor)| {
                    let count = amount.min(chars.len().saturating_sub(*cursor));
                    *cursor += count;
                    count
                }).unwrap_or(0);
                HostCallOutcome::Handled(DalvikValue::Long(skipped as i64))
            }
            "close" => {
                self.reader_states.remove(&id);
                HostCallOutcome::Handled(DalvikValue::Void)
            }
            "mark" | "reset" | "markSupported" => HostCallOutcome::Handled(
                if method_name == "markSupported" { DalvikValue::Int(1) } else { DalvikValue::Void },
            ),
            _ => HostCallOutcome::Unhandled,
        }
    }

    fn handle_output_stream(
        &mut self,
        method_name: &str,
        args: &[DalvikValue],
        arrays: &mut BTreeMap<u32, Vec<DalvikValue>>,
    ) -> HostCallOutcome {
        let id = obj_id(args.first()).unwrap_or(0);
        match method_name {
            "<init>" => {
                self.byte_outputs.entry(id).or_default();
                HostCallOutcome::Handled(DalvikValue::Void)
            }
            "write" => {
                let output = self.byte_outputs.entry(id).or_default();
                if let Some(DalvikValue::Object { id: array_id, .. }) = args.get(1) {
                    if let Some(bytes) = arrays.get(array_id) {
                        let offset = args.get(2).map(DalvikValue::as_int).unwrap_or(0).max(0) as usize;
                        let count = args.get(3).map(DalvikValue::as_int).unwrap_or(bytes.len() as i32).max(0) as usize;
                        output.extend(bytes.iter().skip(offset).take(count).map(|v| v.as_int() as i8 as u8));
                    }
                } else if let Some(value) = args.get(1) {
                    output.push(value.as_int() as u8);
                }
                HostCallOutcome::Handled(DalvikValue::Void)
            }
            "flush" | "close" => HostCallOutcome::Handled(DalvikValue::Void),
            "toByteArray" => {
                let bytes = self.byte_outputs.get(&id).cloned().unwrap_or_default();
                if std::env::var_os("NA_TRACE_IO").is_some() {
                    eprintln!("[na-io] byte output id={id}, {} bytes", bytes.len());
                }
                let array_id = arrays.keys().max().copied().unwrap_or(50_000).saturating_add(1);
                arrays.insert(array_id, bytes.into_iter().map(|byte| DalvikValue::Int(byte as i8 as i32)).collect());
                HostCallOutcome::Handled(DalvikValue::Object { id: array_id, class_name: "[B".into() })
            }
            "size" => HostCallOutcome::Handled(DalvikValue::Int(self.byte_outputs.get(&id).map_or(0, |v| v.len() as i32))),
            "reset" => { self.byte_outputs.entry(id).or_default().clear(); HostCallOutcome::Handled(DalvikValue::Void) }
            _ => HostCallOutcome::Unhandled,
        }
    }

    pub fn set_buffer_first_int(&mut self, id: u32, val: i32) {
        let buf = self.buffers.entry(id).or_insert_with(|| vec![DalvikValue::Int(0)]);
        if buf.is_empty() {
            buf.push(DalvikValue::Int(val));
        } else {
            buf[0] = DalvikValue::Int(val);
        }
    }

    pub fn handle_invoke(
        &mut self,
        class_desc: &str,
        method_name: &str,
        args: &[DalvikValue],
    ) -> HostCallOutcome {
        match JdkClass::from_descriptor(class_desc) {
            JdkClass::String => handle_string(method_name, args),
            JdkClass::HashMap => self.handle_map(method_name, args),
            JdkClass::HashSet | JdkClass::CopyOnWriteArraySet => self.handle_set(method_name, args),
            JdkClass::ArrayList => self.handle_list(method_name, args),
            JdkClass::Iterator => self.handle_iterator(method_name, args),
            JdkClass::AtomicReference | JdkClass::WeakReference => {
                self.handle_ref(method_name, args)
            }
            JdkClass::AtomicInteger => self.handle_atomic_int(method_name, args),
            JdkClass::Executor => HostCallOutcome::Handled(DalvikValue::Void),
            JdkClass::Thread => handle_thread(method_name),
            JdkClass::File => self.handle_file(method_name, args),
            JdkClass::StackTraceElement => self.handle_stack_trace_element(method_name, args),
            JdkClass::Objects => handle_objects(method_name, args),
            JdkClass::Class => handle_class(method_name, args),
            JdkClass::Throwable => handle_throwable(method_name, args),
            JdkClass::Pattern => handle_pattern(method_name),
            JdkClass::Enum => self.handle_enum(method_name, args),
            JdkClass::Random => handle_random(method_name),
            JdkClass::Math => handle_math(method_name, args),
            JdkClass::BoxedNumber => handle_boxed_number(method_name, args),
            JdkClass::Arrays => handle_arrays(method_name, args),
            JdkClass::Collections => self.handle_collections(method_name),
            JdkClass::NioBuffer => self.handle_nio_buffer(class_desc, method_name, args),
            JdkClass::IoWriter => handle_io_writer(method_name, args),
            JdkClass::AssetManager
            | JdkClass::AssetFileDescriptor
            | JdkClass::InputStream
            | JdkClass::InputStreamReader
            | JdkClass::BufferedReader
            | JdkClass::Reader
            | JdkClass::OutputStream
            | JdkClass::ByteArrayOutputStream => HostCallOutcome::Unhandled,
            JdkClass::Runnable => HostCallOutcome::Handled(DalvikValue::Void),
            JdkClass::Unknown => HostCallOutcome::Unhandled,
        }
    }

    pub fn set_current_method_class(&mut self, class_desc: &str) {
        self.current_method_class = class_desc.to_string();
    }

    fn handle_stack_trace_element(&self, method_name: &str, args: &[DalvikValue]) -> HostCallOutcome {
        let class_name = args
            .first()
            .and_then(|value| obj_id(Some(value)))
            .and_then(|id| self.stack_trace_classes.get(&id))
            .map(|name| descriptor_to_binary_name(name))
            .unwrap_or_else(|| "java.lang.Thread".into());
        match method_name {
            "getClassName" => HostCallOutcome::Handled(DalvikValue::String(class_name)),
            "getMethodName" => HostCallOutcome::Handled(DalvikValue::String("getStackTrace".into())),
            "getLineNumber" => HostCallOutcome::Handled(DalvikValue::Int(1)),
            _ => HostCallOutcome::Handled(DalvikValue::String(String::new())),
        }
    }

    fn handle_enum(&mut self, method_name: &str, args: &[DalvikValue]) -> HostCallOutcome {
        let receiver_id = obj_id(args.first());
        match method_name {
            "<init>" => {
                if let Some(id) = receiver_id {
                    let name = args.get(1).map(DalvikValue::as_display).unwrap_or_default();
                    let ordinal = args.get(2).map(DalvikValue::as_int).unwrap_or(0);
                    self.enum_values.insert(id, (name, ordinal));
                }
                HostCallOutcome::Handled(DalvikValue::Void)
            }
            "ordinal" => HostCallOutcome::Handled(DalvikValue::Int(
                receiver_id.and_then(|id| self.enum_values.get(&id).map(|(_, n)| *n)).unwrap_or(0),
            )),
            "name" | "toString" => HostCallOutcome::Handled(DalvikValue::String(
                receiver_id
                    .and_then(|id| self.enum_values.get(&id).map(|(name, _)| name.clone()))
                    .unwrap_or_default(),
            )),
            "compareTo" => {
                let lhs = receiver_id
                    .and_then(|id| self.enum_values.get(&id).map(|(_, ordinal)| *ordinal))
                    .unwrap_or(0);
                let rhs = args
                    .get(1)
                    .and_then(|value| obj_id(Some(value)))
                    .and_then(|id| self.enum_values.get(&id).map(|(_, ordinal)| *ordinal))
                    .unwrap_or(0);
                HostCallOutcome::Handled(DalvikValue::Int(lhs - rhs))
            }
            _ => HostCallOutcome::Handled(DalvikValue::Int(0)),
        }
    }

    fn handle_map(&mut self, method_name: &str, args: &[DalvikValue]) -> HostCallOutcome {
        let Some(id) = obj_id(args.first()) else {
            return match method_name {
                "containsKey" | "isEmpty" => HostCallOutcome::Handled(DalvikValue::Int(0)),
                "size" => HostCallOutcome::Handled(DalvikValue::Int(0)),
                _ => HostCallOutcome::Handled(DalvikValue::Null),
            };
        };
        match method_name {
            "<init>" => {
                self.maps.entry(id).or_default();
                HostCallOutcome::Handled(DalvikValue::Void)
            }
            "put" => {
                let k = args.get(1).map(DalvikValue::as_display).unwrap_or_default();
                let v = args.get(2).cloned().unwrap_or(DalvikValue::Null);
                let prev = self
                    .maps
                    .entry(id)
                    .or_default()
                    .insert(k, v)
                    .unwrap_or(DalvikValue::Null);
                HostCallOutcome::Handled(prev)
            }
            "get" => {
                let k = args.get(1).map(DalvikValue::as_display).unwrap_or_default();
                let val = self
                    .maps
                    .get(&id)
                    .and_then(|m| m.get(&k).cloned())
                    .unwrap_or(DalvikValue::Null);
                HostCallOutcome::Handled(val)
            }
            "containsKey" => {
                let k = args.get(1).map(DalvikValue::as_display).unwrap_or_default();
                let hit = self.maps.get(&id).map(|m| m.contains_key(&k)).unwrap_or(false);
                HostCallOutcome::Handled(DalvikValue::Int(i32::from(hit)))
            }
            "size" => {
                let sz = self.maps.get(&id).map(|m| m.len() as i32).unwrap_or(0);
                HostCallOutcome::Handled(DalvikValue::Int(sz))
            }
            "isEmpty" => {
                let empty = self.maps.get(&id).map(|m| m.is_empty()).unwrap_or(true);
                HostCallOutcome::Handled(DalvikValue::Int(i32::from(empty)))
            }
            "addFirst" => {
                let item = args.get(1).cloned().unwrap_or(DalvikValue::Null);
                self.lists.entry(id).or_default().insert(0, item);
                HostCallOutcome::Handled(DalvikValue::Void)
            }
            "toArray" => {
                let out_id = args
                    .get(1)
                    .and_then(|v| match v {
                        DalvikValue::Object { id, .. } => Some(*id),
                        _ => None,
                    })
                    .unwrap_or(id);
                HostCallOutcome::Handled(DalvikValue::Object {
                    id: out_id,
                    class_name: "[Ljava/lang/Object;".into(),
                })
            }
            "clear" => {
                if let Some(m) = self.maps.get_mut(&id) {
                    m.clear();
                }
                HostCallOutcome::Handled(DalvikValue::Void)
            }
            "values" => {
                let vals: Vec<DalvikValue> = self
                    .maps
                    .get(&id)
                    .map(|m| m.values().cloned().collect())
                    .unwrap_or_default();
                let list_id = self.alloc_id();
                self.lists.insert(list_id, vals);
                HostCallOutcome::Handled(DalvikValue::Object {
                    id: list_id,
                    class_name: "Ljava/util/Collection;".into(),
                })
            }
            "keySet" => {
                let keys: Vec<DalvikValue> = self
                    .maps
                    .get(&id)
                    .map(|m| m.keys().cloned().map(DalvikValue::String).collect())
                    .unwrap_or_default();
                let list_id = self.alloc_id();
                self.lists.insert(list_id, keys);
                HostCallOutcome::Handled(DalvikValue::Object {
                    id: list_id,
                    class_name: "Ljava/util/Set;".into(),
                })
            }
            _ => HostCallOutcome::Unhandled,
        }
    }

    fn handle_set(&mut self, method_name: &str, args: &[DalvikValue]) -> HostCallOutcome {
        let Some(id) = obj_id(args.first()) else {
            return match method_name {
                "contains" | "add" | "remove" => HostCallOutcome::Handled(DalvikValue::Int(0)),
                "isEmpty" => HostCallOutcome::Handled(DalvikValue::Int(1)),
                "size" => HostCallOutcome::Handled(DalvikValue::Int(0)),
                _ => HostCallOutcome::Handled(DalvikValue::Void),
            };
        };
        match method_name {
            "<init>" => {
                self.sets.entry(id).or_default();
                HostCallOutcome::Handled(DalvikValue::Void)
            }
            "add" => {
                let item = args.get(1).map(DalvikValue::as_display).unwrap_or_default();
                let inserted = self.sets.entry(id).or_default().insert(item);
                HostCallOutcome::Handled(DalvikValue::Int(i32::from(inserted)))
            }
            "remove" => {
                let item = args.get(1).map(DalvikValue::as_display).unwrap_or_default();
                let removed = self
                    .sets
                    .get_mut(&id)
                    .map(|s| s.remove(&item))
                    .unwrap_or(false);
                HostCallOutcome::Handled(DalvikValue::Int(i32::from(removed)))
            }
            "contains" => {
                let item = args.get(1).map(DalvikValue::as_display).unwrap_or_default();
                let hit = self.sets.get(&id).map(|s| s.contains(&item)).unwrap_or(false);
                HostCallOutcome::Handled(DalvikValue::Int(i32::from(hit)))
            }
            "size" => {
                let sz = self.sets.get(&id).map(|s| s.len() as i32).unwrap_or(0);
                HostCallOutcome::Handled(DalvikValue::Int(sz))
            }
            "isEmpty" => {
                let empty = self.sets.get(&id).map(|s| s.is_empty()).unwrap_or(true);
                HostCallOutcome::Handled(DalvikValue::Int(i32::from(empty)))
            }
            "iterator" => {
                let snapshot: Vec<DalvikValue> = self
                    .sets
                    .get(&id)
                    .map(|s| s.iter().cloned().map(DalvikValue::String).collect())
                    .unwrap_or_default();
                let iter_id = self.alloc_id();
                self.iterators.insert(iter_id, (snapshot, 0));
                HostCallOutcome::Handled(DalvikValue::Object {
                    id: iter_id,
                    class_name: "Ljava/util/Iterator;".into(),
                })
            }
            "clear" => {
                if let Some(s) = self.sets.get_mut(&id) {
                    s.clear();
                }
                HostCallOutcome::Handled(DalvikValue::Void)
            }
            _ => HostCallOutcome::Unhandled,
        }
    }

    fn handle_list(&mut self, method_name: &str, args: &[DalvikValue]) -> HostCallOutcome {
        let Some(id) = obj_id(args.first()) else {
            return match method_name {
                "isEmpty" => HostCallOutcome::Handled(DalvikValue::Int(1)),
                "size" | "contains" => HostCallOutcome::Handled(DalvikValue::Int(0)),
                _ => HostCallOutcome::Handled(DalvikValue::Null),
            };
        };
        match method_name {
            "<init>" => {
                self.lists.entry(id).or_default();
                HostCallOutcome::Handled(DalvikValue::Void)
            }
            "add" => {
                let item = args.get(1).cloned().unwrap_or(DalvikValue::Null);
                self.lists.entry(id).or_default().push(item);
                HostCallOutcome::Handled(DalvikValue::Int(1))
            }
            "addFirst" => {
                let item = args.get(1).cloned().unwrap_or(DalvikValue::Null);
                self.lists.entry(id).or_default().insert(0, item);
                HostCallOutcome::Handled(DalvikValue::Void)
            }
            "toArray" => {
                let out_id = args
                    .get(1)
                    .and_then(|v| match v {
                        DalvikValue::Object { id, .. } => Some(*id),
                        _ => None,
                    })
                    .unwrap_or(id);
                HostCallOutcome::Handled(DalvikValue::Object {
                    id: out_id,
                    class_name: "[Ljava/lang/Object;".into(),
                })
            }
            "clear" => {
                if let Some(l) = self.lists.get_mut(&id) {
                    l.clear();
                }
                if let Some(s) = self.sets.get_mut(&id) {
                    s.clear();
                }
                HostCallOutcome::Handled(DalvikValue::Void)
            }
            "poll" | "removeFirst" => {
                let first = self
                    .lists
                    .get_mut(&id)
                    .and_then(|l| if l.is_empty() { None } else { Some(l.remove(0)) })
                    .unwrap_or(DalvikValue::Null);
                HostCallOutcome::Handled(first)
            }
            "contains" => {
                let item = args.get(1);
                let hit = self
                    .lists
                    .get(&id)
                    .map(|l| item.map(|v| l.contains(v)).unwrap_or(false))
                    .unwrap_or(false);
                HostCallOutcome::Handled(DalvikValue::Int(i32::from(hit)))
            }
            "get" => {
                let idx = args.get(1).map(DalvikValue::as_int).unwrap_or(-1);
                let val = if idx >= 0 {
                    self.lists
                        .get(&id)
                        .and_then(|l| l.get(idx as usize).cloned())
                        .unwrap_or(DalvikValue::Null)
                } else {
                    DalvikValue::Null
                };
                HostCallOutcome::Handled(val)
            }
            "size" => {
                let sz = self
                    .lists
                    .get(&id)
                    .map(|l| l.len() as i32)
                    .or_else(|| self.sets.get(&id).map(|s| s.len() as i32))
                    .unwrap_or(0);
                HostCallOutcome::Handled(DalvikValue::Int(sz))
            }
            "isEmpty" => {
                let empty = self
                    .lists
                    .get(&id)
                    .map(|l| l.is_empty())
                    .or_else(|| self.sets.get(&id).map(|s| s.is_empty()))
                    .unwrap_or(true);
                HostCallOutcome::Handled(DalvikValue::Int(i32::from(empty)))
            }
            "iterator" => {
                let snapshot = self
                    .lists
                    .get(&id)
                    .cloned()
                    .or_else(|| {
                        self.sets
                            .get(&id)
                            .map(|s| s.iter().cloned().map(DalvikValue::String).collect())
                    })
                    .unwrap_or_default();
                let iter_id = self.alloc_id();
                self.iterators.insert(iter_id, (snapshot, 0));
                HostCallOutcome::Handled(DalvikValue::Object {
                    id: iter_id,
                    class_name: "Ljava/util/Iterator;".into(),
                })
            }
            _ => HostCallOutcome::Unhandled,
        }
    }

    fn handle_iterator(&mut self, method_name: &str, args: &[DalvikValue]) -> HostCallOutcome {
        let Some(id) = obj_id(args.first()) else {
            return match method_name {
                "hasNext" => HostCallOutcome::Handled(DalvikValue::Int(0)),
                _ => HostCallOutcome::Handled(DalvikValue::Null),
            };
        };
        match method_name {
            "hasNext" => {
                let has = self
                    .iterators
                    .get(&id)
                    .map(|(v, idx)| *idx < v.len())
                    .unwrap_or(false);
                HostCallOutcome::Handled(DalvikValue::Int(i32::from(has)))
            }
            "next" => {
                let val = self
                    .iterators
                    .get_mut(&id)
                    .and_then(|(v, idx)| {
                        let item = v.get(*idx).cloned();
                        *idx += 1;
                        item
                    })
                    .unwrap_or(DalvikValue::Null);
                HostCallOutcome::Handled(val)
            }
            "remove" => HostCallOutcome::Handled(DalvikValue::Void),
            _ => HostCallOutcome::Unhandled,
        }
    }

    fn handle_atomic_int(&mut self, method_name: &str, args: &[DalvikValue]) -> HostCallOutcome {
        let Some(id) = obj_id(args.first()) else {
            return HostCallOutcome::Handled(DalvikValue::Int(0));
        };
        match method_name {
            "<init>" => {
                let v = args.get(1).map(DalvikValue::as_int).unwrap_or(0);
                self.ints.insert(id, v);
                HostCallOutcome::Handled(DalvikValue::Void)
            }
            "get" => HostCallOutcome::Handled(DalvikValue::Int(*self.ints.get(&id).unwrap_or(&0))),
            "set" => {
                let v = args.get(1).map(DalvikValue::as_int).unwrap_or(0);
                self.ints.insert(id, v);
                HostCallOutcome::Handled(DalvikValue::Void)
            }
            "incrementAndGet" | "getAndIncrement" => {
                let entry = self.ints.entry(id).or_insert(0);
                let prev = *entry;
                *entry += 1;
                HostCallOutcome::Handled(DalvikValue::Int(if method_name == "incrementAndGet" {
                    *entry
                } else {
                    prev
                }))
            }
            _ => HostCallOutcome::Handled(DalvikValue::Int(0)),
        }
    }

    fn handle_ref(&mut self, method_name: &str, args: &[DalvikValue]) -> HostCallOutcome {
        let Some(id) = obj_id(args.first()) else {
            return HostCallOutcome::Handled(DalvikValue::Null);
        };
        match method_name {
            "<init>" => {
                let val = args.get(1).cloned().unwrap_or(DalvikValue::Null);
                self.refs.insert(id, val);
                HostCallOutcome::Handled(DalvikValue::Void)
            }
            "get" => {
                let val = self.refs.get(&id).cloned().unwrap_or(DalvikValue::Null);
                HostCallOutcome::Handled(val)
            }
            "set" => {
                let val = args.get(1).cloned().unwrap_or(DalvikValue::Null);
                self.refs.insert(id, val);
                HostCallOutcome::Handled(DalvikValue::Void)
            }
            "compareAndSet" => {
                let expected = args.get(1).cloned().unwrap_or(DalvikValue::Null);
                let update = args.get(2).cloned().unwrap_or(DalvikValue::Null);
                let cur = self.refs.get(&id).cloned().unwrap_or(DalvikValue::Null);
                if cur == expected {
                    self.refs.insert(id, update);
                    HostCallOutcome::Handled(DalvikValue::Int(1))
                } else {
                    HostCallOutcome::Handled(DalvikValue::Int(0))
                }
            }
            _ => HostCallOutcome::Unhandled,
        }
    }

    fn handle_collections(&mut self, method_name: &str) -> HostCallOutcome {
        let id = self.alloc_id();
        match method_name {
            "newSetFromMap" | "emptySet" | "singleton" | "unmodifiableSet" => {
                self.sets.insert(id, BTreeSet::new());
                HostCallOutcome::Handled(DalvikValue::Object {
                    id,
                    class_name: "Ljava/util/Set;".into(),
                })
            }
            "emptyMap" | "unmodifiableMap" => {
                self.maps.insert(id, BTreeMap::new());
                HostCallOutcome::Handled(DalvikValue::Object {
                    id,
                    class_name: "Ljava/util/Map;".into(),
                })
            }
            _ => {
                self.lists.insert(id, Vec::new());
                HostCallOutcome::Handled(DalvikValue::Object {
                    id,
                    class_name: "Ljava/util/List;".into(),
                })
            }
        }
    }

    fn handle_nio_buffer(
        &mut self,
        class_desc: &str,
        method_name: &str,
        args: &[DalvikValue],
    ) -> HostCallOutcome {
        let mut arrays = BTreeMap::new();
        self.handle_nio_buffer_with_arrays(class_desc, method_name, args, &mut arrays)
    }

    fn handle_nio_buffer_with_arrays(
        &mut self,
        class_desc: &str,
        method_name: &str,
        args: &[DalvikValue],
        arrays: &mut BTreeMap<u32, Vec<DalvikValue>>,
    ) -> HostCallOutcome {
        if class_desc == "Ljava/nio/ByteOrder;" {
            return HostCallOutcome::Handled(DalvikValue::Object {
                id: 9020,
                class_name: "Ljava/nio/ByteOrder;".into(),
            });
        }
        match method_name {
            "allocateDirect" | "allocate" => {
                let cap = args.first().map(DalvikValue::as_int).unwrap_or(4).clamp(1, 16 * 1024 * 1024) as usize;
                let id = self.alloc_id();
                self.buffers.insert(id, vec![DalvikValue::Int(0); cap]);
                self.buffer_positions.insert(id, 0);
                self.buffer_limits.insert(id, cap);
                HostCallOutcome::Handled(DalvikValue::Object {
                    id,
                    class_name: class_desc.to_string(),
                })
            }
            "position" | "limit" => {
                let id = obj_id(args.first()).unwrap_or(0);
                let (state, cap) = if method_name == "position" {
                    (&mut self.buffer_positions, self.buffer_limits.get(&id).copied().unwrap_or(0))
                } else {
                    (&mut self.buffer_limits, self.buffers.get(&id).map_or(0, Vec::len))
                };
                if args.len() == 1 {
                    HostCallOutcome::Handled(DalvikValue::Int(state.get(&id).copied().unwrap_or(0) as i32))
                } else {
                    let value = args.get(1).map(DalvikValue::as_int).unwrap_or(0).max(0) as usize;
                    state.insert(id, value.min(cap));
                    if method_name == "position" {
                        let limit = self.buffer_limits.get(&id).copied().unwrap_or(0);
                        if value > limit { self.buffer_limits.insert(id, value.min(self.buffers.get(&id).map_or(0, Vec::len))); }
                    }
                    HostCallOutcome::Handled(args.first().cloned().unwrap_or(DalvikValue::Null))
                }
            }
            "order" => HostCallOutcome::Handled(args.first().cloned().unwrap_or(DalvikValue::Null)),
            "clear" | "rewind" | "flip" | "mark" => {
                let id = obj_id(args.first()).unwrap_or(0);
                let pos = self.buffer_positions.get(&id).copied().unwrap_or(0);
                let cap = self.buffers.get(&id).map_or(0, Vec::len);
                match method_name {
                    "flip" => { self.buffer_limits.insert(id, pos); self.buffer_positions.insert(id, 0); }
                    "clear" => { self.buffer_limits.insert(id, cap); self.buffer_positions.insert(id, 0); }
                    "rewind" => { self.buffer_positions.insert(id, 0); }
                    _ => {}
                }
                HostCallOutcome::Handled(args.first().cloned().unwrap_or(DalvikValue::Null))
            }
            "asIntBuffer" | "asFloatBuffer" | "asShortBuffer" => {
                let target_cls = match method_name {
                    "asIntBuffer" => "Ljava/nio/IntBuffer;",
                    "asFloatBuffer" => "Ljava/nio/FloatBuffer;",
                    _ => "Ljava/nio/ShortBuffer;",
                };
                let id = obj_id(args.first()).unwrap_or_else(|| self.alloc_id());
                self.buffers.entry(id).or_insert_with(|| vec![DalvikValue::Int(0); 16]);
                HostCallOutcome::Handled(DalvikValue::Object {
                    id,
                    class_name: target_cls.into(),
                })
            }
            "get" => {
                let id = obj_id(args.first()).unwrap_or(0);
                let position = self.buffer_positions.get(&id).copied().unwrap_or(0);
                if let Some(DalvikValue::Object { id: array_id, .. }) = args.get(1) {
                    let offset = args.get(2).map(DalvikValue::as_int).unwrap_or(0).max(0) as usize;
                    let requested = args.get(3).map(DalvikValue::as_int).unwrap_or(i32::MAX).max(0) as usize;
                    let source = self.buffers.get(&id).cloned().unwrap_or_default();
                    let limit = self.buffer_limits.get(&id).copied().unwrap_or(source.len());
                    let count = requested.min(limit.saturating_sub(position));
                    if let Some(target) = arrays.get_mut(array_id) {
                        for index in 0..count {
                            if let Some(slot) = target.get_mut(offset + index) {
                                *slot = source.get(position + index).cloned().unwrap_or(DalvikValue::Int(0));
                            }
                        }
                    }
                    self.buffer_positions.insert(id, position.saturating_add(count));
                    return HostCallOutcome::Handled(DalvikValue::Object { id: *array_id, class_name: "[B".into() });
                }
                let idx = if args.len() > 1 { args.get(1).map(DalvikValue::as_int).unwrap_or(0).max(0) as usize } else { position };
                let val = self
                    .buffers
                    .get(&id)
                    .and_then(|b| b.get(idx).cloned())
                    .unwrap_or(DalvikValue::Int(0));
                if args.len() == 1 { self.buffer_positions.insert(id, position.saturating_add(1)); }
                HostCallOutcome::Handled(val)
            }
            "isDirect" => HostCallOutcome::Handled(DalvikValue::Int(1)),
            "put" => {
                if let Some(id) = obj_id(args.first()) {
                    if let Some(DalvikValue::Object { id: array_id, .. }) = args.get(1) {
                        let offset = args.get(2).map(DalvikValue::as_int).unwrap_or(0).max(0) as usize;
                        let requested = args.get(3).map(DalvikValue::as_int).unwrap_or(i32::MAX).max(0) as usize;
                        let position = self.buffer_positions.get(&id).copied().unwrap_or(0);
                        if let Some(source) = arrays.get(array_id) {
                            let count = requested.min(source.len().saturating_sub(offset));
                            let buf = self.buffers.entry(id).or_default();
                            if position + count > buf.len() { buf.resize(position + count, DalvikValue::Int(0)); }
                            for index in 0..count { buf[position + index] = source[offset + index].clone(); }
                            self.buffer_positions.insert(id, position + count);
                        }
                    } else if args.len() >= 3 {
                        let idx = args.get(1).map(DalvikValue::as_int).unwrap_or(0).max(0) as usize;
                        let v = args.get(2).cloned().unwrap_or(DalvikValue::Int(0));
                        let buf = self.buffers.entry(id).or_default();
                        if idx >= buf.len() {
                            buf.resize(idx + 1, DalvikValue::Int(0));
                        }
                        buf[idx] = v;
                    } else if let Some(v) = args.get(1) {
                        let position = self.buffer_positions.get(&id).copied().unwrap_or(0);
                        let buf = self.buffers.entry(id).or_default();
                        if position >= buf.len() { buf.resize(position + 1, DalvikValue::Int(0)); }
                        buf[position] = v.clone();
                        self.buffer_positions.insert(id, position + 1);
                    }
                }
                HostCallOutcome::Handled(args.first().cloned().unwrap_or(DalvikValue::Null))
            }
            "capacity" | "remaining" => {
                let id = obj_id(args.first()).unwrap_or(0);
                let len = if method_name == "remaining" {
                    self.buffer_limits.get(&id).copied().unwrap_or(0).saturating_sub(self.buffer_positions.get(&id).copied().unwrap_or(0)) as i32
                } else { self.buffers.get(&id).map(|b| b.len() as i32).unwrap_or(0) };
                HostCallOutcome::Handled(DalvikValue::Int(len))
            }
            _ => HostCallOutcome::Handled(DalvikValue::Int(0)),
        }
    }
}

fn decode_png_rgba(bytes: &[u8]) -> Result<(u32, u32, Vec<u8>), ()> {
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().map_err(|_| ())?;
    let mut decoded = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut decoded).map_err(|_| ())?;
    let source = &decoded[..info.buffer_size()];
    let pixel_count = (info.width as usize).checked_mul(info.height as usize).ok_or(())?;
    let rgba_capacity = pixel_count.checked_mul(4).filter(|&n| n <= 128 * 1024 * 1024).ok_or(())?;
    let mut rgba = Vec::with_capacity(rgba_capacity);
    match info.color_type {
        png::ColorType::Rgba => rgba.extend_from_slice(source),
        png::ColorType::Rgb => {
            for pixel in source.chunks_exact(3) {
                rgba.extend_from_slice(&[pixel[0], pixel[1], pixel[2], 255]);
            }
        }
        png::ColorType::Grayscale => {
            for &gray in source {
                rgba.extend_from_slice(&[gray, gray, gray, 255]);
            }
        }
        png::ColorType::GrayscaleAlpha => {
            for pixel in source.chunks_exact(2) {
                rgba.extend_from_slice(&[pixel[0], pixel[0], pixel[0], pixel[1]]);
            }
        }
        png::ColorType::Indexed => return Err(()),
    }
    Ok((info.width, info.height, rgba))
}

fn handle_io_writer(method_name: &str, _args: &[DalvikValue]) -> HostCallOutcome {
    match method_name {
        "toString" => HostCallOutcome::Handled(DalvikValue::String(String::new())),
        _ => HostCallOutcome::Handled(DalvikValue::Void),
    }
}

fn handle_string(method_name: &str, args: &[DalvikValue]) -> HostCallOutcome {
    let s = args.first().map(DalvikValue::as_display).unwrap_or_default();
    let utf16: Vec<u16> = s.encode_utf16().collect();
    match method_name {
        "equals" => {
            let rhs = args.get(1).map(DalvikValue::as_display).unwrap_or_default();
            HostCallOutcome::Handled(DalvikValue::Int(i32::from(s == rhs)))
        }
        "equalsIgnoreCase" => {
            let rhs = args.get(1).map(DalvikValue::as_display).unwrap_or_default();
            HostCallOutcome::Handled(DalvikValue::Int(i32::from(s.eq_ignore_ascii_case(&rhs))))
        }
        "contains" => {
            let sub = args.get(1).map(DalvikValue::as_display).unwrap_or_default();
            HostCallOutcome::Handled(DalvikValue::Int(i32::from(s.contains(&sub))))
        }
        "startsWith" => {
            let p = args.get(1).map(DalvikValue::as_display).unwrap_or_default();
            HostCallOutcome::Handled(DalvikValue::Int(i32::from(s.starts_with(&p))))
        }
        "endsWith" => {
            let p = args.get(1).map(DalvikValue::as_display).unwrap_or_default();
            HostCallOutcome::Handled(DalvikValue::Int(i32::from(s.ends_with(&p))))
        }
        "length" => HostCallOutcome::Handled(DalvikValue::Int(utf16.len() as i32)),
        "isEmpty" => HostCallOutcome::Handled(DalvikValue::Int(i32::from(s.is_empty()))),
        "trim" => HostCallOutcome::Handled(DalvikValue::String(s.trim().to_string())),
        "concat" => {
            let rhs = args.get(1).map(DalvikValue::as_display).unwrap_or_default();
            HostCallOutcome::Handled(DalvikValue::String(format!("{s}{rhs}")))
        }
        "replace" => {
            let from = args.get(1).map(DalvikValue::as_display).unwrap_or_default();
            let to = args.get(2).map(DalvikValue::as_display).unwrap_or_default();
            HostCallOutcome::Handled(DalvikValue::String(s.replace(&from, &to)))
        }
        "charAt" => {
            let idx = args.get(1).map(DalvikValue::as_int).unwrap_or(-1);
            let ch = usize::try_from(idx)
                .ok()
                .and_then(|i| utf16.get(i).copied())
                .unwrap_or(0);
            HostCallOutcome::Handled(DalvikValue::Int(ch as i32))
        }
        "substring" => {
            let start = args.get(1).map(DalvikValue::as_int).unwrap_or(0).max(0) as usize;
            let end = args
                .get(2)
                .map(DalvikValue::as_int)
                .unwrap_or(utf16.len() as i32)
                .max(start as i32) as usize;
            let start = start.min(utf16.len());
            let end = end.min(utf16.len()).max(start);
            HostCallOutcome::Handled(DalvikValue::String(String::from_utf16_lossy(
                &utf16[start..end],
            )))
        }
        "compareTo" => {
            let other = args.get(1).map(DalvikValue::as_display).unwrap_or_default();
            let other_utf16: Vec<u16> = other.encode_utf16().collect();
            let order = utf16.iter().zip(&other_utf16).find_map(|(a, b)| (a != b).then_some(*a as i32 - *b as i32));
            let result = order.unwrap_or(utf16.len() as i32 - other_utf16.len() as i32);
            HostCallOutcome::Handled(DalvikValue::Int(result))
        }
        "hashCode" => {
            let hash = utf16.iter().fold(0i32, |acc, unit| {
                acc.wrapping_mul(31).wrapping_add(*unit as i32)
            });
            HostCallOutcome::Handled(DalvikValue::Int(hash))
        }
        "toString" => HostCallOutcome::Handled(DalvikValue::String(s)),
        "valueOf" => HostCallOutcome::Handled(DalvikValue::String(s)),
        _ => HostCallOutcome::Unhandled,
    }
}

fn handle_thread(method_name: &str) -> HostCallOutcome {
    match method_name {
        "currentThread" => HostCallOutcome::Handled(DalvikValue::Object {
            id: 9001,
            class_name: "Ljava/lang/Thread;".into(),
        }),
        "getName" => HostCallOutcome::Handled(DalvikValue::String("main".into())),
        "getStackTrace" => HostCallOutcome::Handled(DalvikValue::Object {
            id: 9002,
            class_name: "[Ljava/lang/StackTraceElement;".into(),
        }),
        "start" | "<init>" | "setName" | "setDefaultUncaughtExceptionHandler" => {
            HostCallOutcome::Handled(DalvikValue::Void)
        }
        "getDefaultUncaughtExceptionHandler" => HostCallOutcome::Handled(DalvikValue::Null),
        "getId" => HostCallOutcome::Handled(DalvikValue::Long(1)),
        _ => HostCallOutcome::Unhandled,
    }
}

fn handle_objects(method_name: &str, args: &[DalvikValue]) -> HostCallOutcome {
    match method_name {
        "requireNonNull" => {
            let v = args.first().cloned().unwrap_or(DalvikValue::Null);
            HostCallOutcome::Handled(v)
        }
        "equals" => {
            let eq = args.first() == args.get(1);
            HostCallOutcome::Handled(DalvikValue::Int(i32::from(eq)))
        }
        _ => HostCallOutcome::Unhandled,
    }
}

fn handle_class(method_name: &str, args: &[DalvikValue]) -> HostCallOutcome {
    match method_name {
        "getSimpleName" | "getName" => {
            let s = args.first().map(DalvikValue::as_display).unwrap_or_default();
            HostCallOutcome::Handled(DalvikValue::String(descriptor_to_binary_name(&s)))
        }
        "getResource" | "getResourceAsStream" => HostCallOutcome::Handled(DalvikValue::Null),
        _ => HostCallOutcome::Unhandled,
    }
}

fn descriptor_to_binary_name(descriptor: &str) -> String {
    if descriptor.starts_with('L') && descriptor.ends_with(';') {
        descriptor[1..descriptor.len() - 1].replace('/', ".")
    } else if descriptor.starts_with('[') {
        descriptor.replace('/', ".")
    } else {
        match descriptor {
            "Z" => "boolean".into(),
            "B" => "byte".into(),
            "C" => "char".into(),
            "S" => "short".into(),
            "I" => "int".into(),
            "J" => "long".into(),
            "F" => "float".into(),
            "D" => "double".into(),
            "V" => "void".into(),
            _ => descriptor.to_string(),
        }
    }
}

fn handle_throwable(method_name: &str, args: &[DalvikValue]) -> HostCallOutcome {
    match method_name {
        "<init>" => HostCallOutcome::Handled(DalvikValue::Void),
        "getMessage" => {
            let m = args.first().map(DalvikValue::as_display).unwrap_or_default();
            HostCallOutcome::Handled(DalvikValue::String(m))
        }
        _ => HostCallOutcome::Handled(DalvikValue::Void),
    }
}

fn handle_pattern(method_name: &str) -> HostCallOutcome {
    match method_name {
        "compile" => HostCallOutcome::Handled(DalvikValue::Object {
            id: 9003,
            class_name: "Ljava/util/regex/Pattern;".into(),
        }),
        "matcher" => HostCallOutcome::Handled(DalvikValue::Object {
            id: 9004,
            class_name: "Ljava/util/regex/Matcher;".into(),
        }),
        "find" | "matches" => HostCallOutcome::Handled(DalvikValue::Int(0)),
        "group" => HostCallOutcome::Handled(DalvikValue::String(String::new())),
        _ => HostCallOutcome::Handled(DalvikValue::Int(0)),
    }
}

fn handle_random(method_name: &str) -> HostCallOutcome {
    match method_name {
        "<init>" => HostCallOutcome::Handled(DalvikValue::Void),
        "nextFloat" => HostCallOutcome::Handled(DalvikValue::Float(0.5)),
        "nextLong" => HostCallOutcome::Handled(DalvikValue::Long(1)),
        _ => HostCallOutcome::Handled(DalvikValue::Int(1)),
    }
}

fn as_f32(val: Option<&DalvikValue>) -> f32 {
    match val {
        Some(DalvikValue::Float(f)) => *f,
        Some(other) => other.as_int() as f32,
        None => 0.0,
    }
}

fn handle_math(method_name: &str, args: &[DalvikValue]) -> HostCallOutcome {
    let a = args.first().map(DalvikValue::as_int).unwrap_or(0);
    let b = args.get(1).map(DalvikValue::as_int).unwrap_or(0);
    match method_name {
        "max" => match args.first() {
            Some(DalvikValue::Float(fa)) => HostCallOutcome::Handled(DalvikValue::Float(fa.max(as_f32(args.get(1))))),
            Some(DalvikValue::Long(la)) => HostCallOutcome::Handled(DalvikValue::Long((*la).max(b as i64))),
            _ => HostCallOutcome::Handled(DalvikValue::Int(a.max(b))),
        },
        "min" => match args.first() {
            Some(DalvikValue::Float(fa)) => HostCallOutcome::Handled(DalvikValue::Float(fa.min(as_f32(args.get(1))))),
            _ => HostCallOutcome::Handled(DalvikValue::Int(a.min(b))),
        },
        "abs" => match args.first() {
            Some(DalvikValue::Float(fa)) => HostCallOutcome::Handled(DalvikValue::Float(fa.abs())),
            _ => HostCallOutcome::Handled(DalvikValue::Int(a.saturating_abs())),
        },
        "ceil" => HostCallOutcome::Handled(DalvikValue::Float(as_f32(args.first()).ceil())),
        "floor" => HostCallOutcome::Handled(DalvikValue::Float(as_f32(args.first()).floor())),
        "round" => HostCallOutcome::Handled(DalvikValue::Int(as_f32(args.first()).round() as i32)),
        "sqrt" => HostCallOutcome::Handled(DalvikValue::Float(as_f32(args.first()).sqrt())),
        "pow" => HostCallOutcome::Handled(DalvikValue::Float(as_f32(args.first()).powf(as_f32(args.get(1))))),
        _ => HostCallOutcome::Unhandled,
    }
}

fn handle_boxed_number(method_name: &str, args: &[DalvikValue]) -> HostCallOutcome {
    match method_name {
        "numberOfLeadingZeros" => {
            let v = match args.first() {
                Some(DalvikValue::Long(n)) => (*n as u64).leading_zeros() as i32,
                Some(other) => (other.as_int() as u32).leading_zeros() as i32,
                None => 32,
            };
            HostCallOutcome::Handled(DalvikValue::Int(v))
        }
        "bitCount" => {
            let v = match args.first() {
                Some(DalvikValue::Long(n)) => (*n as u64).count_ones() as i32,
                Some(other) => (other.as_int() as u32).count_ones() as i32,
                None => 0,
            };
            HostCallOutcome::Handled(DalvikValue::Int(v))
        }
        "valueOf" => {
            let v = args.first().cloned().unwrap_or(DalvikValue::Int(0));
            HostCallOutcome::Handled(v)
        }
        "isWhitespace" | "isSpace" | "isSpaceChar" | "isDigit" | "isLetter" | "isLetterOrDigit" => {
            let ch = char::from_u32(args.first().map(DalvikValue::as_int).unwrap_or(0) as u32).unwrap_or('\0');
            let value = match method_name {
                "isWhitespace" | "isSpace" => ch.is_whitespace(),
                "isSpaceChar" => matches!(ch, ' ' | '\u{00a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}'),
                "isDigit" => ch.is_numeric(),
                "isLetter" => ch.is_alphabetic(),
                _ => ch.is_alphanumeric(),
            };
            HostCallOutcome::Handled(DalvikValue::Int(i32::from(value)))
        }
        "intValue" | "booleanValue" | "charValue" => {
            HostCallOutcome::Handled(DalvikValue::Int(args.first().map(DalvikValue::as_int).unwrap_or(0)))
        }
        "longValue" => {
            let v = match args.first() {
                Some(DalvikValue::Long(n)) => *n,
                Some(other) => other.as_int() as i64,
                None => 0,
            };
            HostCallOutcome::Handled(DalvikValue::Long(v))
        }
        "toString" => {
            HostCallOutcome::Handled(DalvikValue::String(args.first().map(DalvikValue::as_display).unwrap_or_default()))
        }
        _ => HostCallOutcome::Unhandled,
    }
}

fn handle_arrays(method_name: &str, args: &[DalvikValue]) -> HostCallOutcome {
    match method_name {
        "copyOf" | "copyOfRange" => {
            HostCallOutcome::Handled(args.first().cloned().unwrap_or(DalvikValue::Null))
        }
        "equals" => HostCallOutcome::Handled(DalvikValue::Int(i32::from(args.first() == args.get(1)))),
        _ => HostCallOutcome::Handled(DalvikValue::Void),
    }
}

fn normalize_file_path(path: &str) -> String {
    path.replace('\\', "/")
}

fn normalize_asset_path(path: &str) -> String {
    let normalized = path.replace('\\', "/");
    let normalized = normalized.trim_start_matches("./").trim_start_matches('/');
    normalized.strip_prefix("assets/").unwrap_or(normalized).to_string()
}

fn join_file_path(parent: &str, child: &str) -> String {
    if child.starts_with('/') || child.contains(":/") {
        normalize_file_path(child)
    } else if parent.is_empty() {
        normalize_file_path(child)
    } else {
        format!("{}/{}", parent.trim_end_matches('/'), child.trim_start_matches('/'))
    }
}

fn obj_id(val: Option<&DalvikValue>) -> Option<u32> {
    match val {
        Some(DalvikValue::Object { id, .. }) => Some(*id),
        _ => None,
    }
}
