use std::collections::{BTreeMap, BTreeSet};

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
            "Ljava/lang/Runnable;" => Self::Runnable,
            _ => Self::Unknown,
        }
    }
}

#[derive(Debug, Default)]
pub struct JdkStore {
    maps: BTreeMap<u32, BTreeMap<String, DalvikValue>>,
    sets: BTreeMap<u32, BTreeSet<String>>,
    lists: BTreeMap<u32, Vec<DalvikValue>>,
    refs: BTreeMap<u32, DalvikValue>,
    ints: BTreeMap<u32, i32>,
    buffers: BTreeMap<u32, Vec<DalvikValue>>,
    iterators: BTreeMap<u32, (Vec<DalvikValue>, usize)>,
    next_alloc_id: u32,
}

impl JdkStore {
    fn alloc_id(&mut self) -> u32 {
        self.next_alloc_id = self.next_alloc_id.max(20_000) + 1;
        self.next_alloc_id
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
            JdkClass::File => handle_file(method_name),
            JdkClass::StackTraceElement => handle_stack_trace_element(method_name),
            JdkClass::Objects => handle_objects(method_name, args),
            JdkClass::Class => handle_class(method_name, args),
            JdkClass::Throwable => handle_throwable(method_name, args),
            JdkClass::Pattern => handle_pattern(method_name),
            JdkClass::Enum => handle_enum(method_name, args),
            JdkClass::Random => handle_random(method_name),
            JdkClass::Math => handle_math(method_name, args),
            JdkClass::BoxedNumber => handle_boxed_number(method_name, args),
            JdkClass::Arrays => handle_arrays(method_name, args),
            JdkClass::Collections => self.handle_collections(method_name),
            JdkClass::NioBuffer => self.handle_nio_buffer(class_desc, method_name, args),
            JdkClass::IoWriter => handle_io_writer(method_name, args),
            JdkClass::Runnable => HostCallOutcome::Handled(DalvikValue::Void),
            JdkClass::Unknown => HostCallOutcome::Unhandled,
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
        if class_desc == "Ljava/nio/ByteOrder;" {
            return HostCallOutcome::Handled(DalvikValue::Object {
                id: 9020,
                class_name: "Ljava/nio/ByteOrder;".into(),
            });
        }
        match method_name {
            "allocateDirect" | "allocate" => {
                let cap = args.first().map(DalvikValue::as_int).unwrap_or(4).clamp(1, 4096) as usize;
                let id = self.alloc_id();
                self.buffers.insert(id, vec![DalvikValue::Int(0); cap]);
                HostCallOutcome::Handled(DalvikValue::Object {
                    id,
                    class_name: class_desc.to_string(),
                })
            }
            "order" | "position" | "limit" | "clear" | "flip" | "rewind" | "mark" => {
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
                let idx = args.get(1).map(DalvikValue::as_int).unwrap_or(0).max(0) as usize;
                let val = self
                    .buffers
                    .get(&id)
                    .and_then(|b| b.get(idx).cloned())
                    .unwrap_or(DalvikValue::Int(0));
                HostCallOutcome::Handled(val)
            }
            "put" => {
                if let Some(id) = obj_id(args.first()) {
                    if args.len() >= 3 {
                        let idx = args.get(1).map(DalvikValue::as_int).unwrap_or(0).max(0) as usize;
                        let v = args.get(2).cloned().unwrap_or(DalvikValue::Int(0));
                        let buf = self.buffers.entry(id).or_default();
                        if idx >= buf.len() {
                            buf.resize(idx + 1, DalvikValue::Int(0));
                        }
                        buf[idx] = v;
                    } else if let Some(v) = args.get(1) {
                        let buf = self.buffers.entry(id).or_default();
                        if buf.is_empty() {
                            buf.push(v.clone());
                        } else {
                            buf[0] = v.clone();
                        }
                    }
                }
                HostCallOutcome::Handled(args.first().cloned().unwrap_or(DalvikValue::Null))
            }
            "capacity" | "remaining" => {
                let id = obj_id(args.first()).unwrap_or(0);
                let len = self.buffers.get(&id).map(|b| b.len() as i32).unwrap_or(0);
                HostCallOutcome::Handled(DalvikValue::Int(len))
            }
            _ => HostCallOutcome::Handled(DalvikValue::Int(0)),
        }
    }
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
        "start" | "<init>" | "setDefaultUncaughtExceptionHandler" => {
            HostCallOutcome::Handled(DalvikValue::Void)
        }
        "getDefaultUncaughtExceptionHandler" => HostCallOutcome::Handled(DalvikValue::Null),
        "getId" => HostCallOutcome::Handled(DalvikValue::Long(1)),
        _ => HostCallOutcome::Unhandled,
    }
}

fn handle_file(method_name: &str) -> HostCallOutcome {
    match method_name {
        "<init>" => HostCallOutcome::Handled(DalvikValue::Void),
        "getAbsolutePath" | "getPath" => {
            HostCallOutcome::Handled(DalvikValue::String("./na_data".into()))
        }
        "exists" => HostCallOutcome::Handled(DalvikValue::Int(1)),
        _ => HostCallOutcome::Handled(DalvikValue::Void),
    }
}

fn handle_stack_trace_element(method_name: &str) -> HostCallOutcome {
    match method_name {
        "getClassName" => {
            HostCallOutcome::Handled(DalvikValue::String("com.nativeapk.MainActivity".into()))
        }
        "getMethodName" => HostCallOutcome::Handled(DalvikValue::String("onCreate".into())),
        "getLineNumber" => HostCallOutcome::Handled(DalvikValue::Int(1)),
        _ => HostCallOutcome::Handled(DalvikValue::String(String::new())),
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
            HostCallOutcome::Handled(DalvikValue::String(s))
        }
        "getResource" | "getResourceAsStream" => HostCallOutcome::Handled(DalvikValue::Null),
        _ => HostCallOutcome::Unhandled,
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

fn handle_enum(method_name: &str, args: &[DalvikValue]) -> HostCallOutcome {
    match method_name {
        "<init>" => HostCallOutcome::Handled(DalvikValue::Void),
        "ordinal" => HostCallOutcome::Handled(DalvikValue::Int(0)),
        "name" | "toString" => {
            let name = args.first().map(DalvikValue::as_display).unwrap_or_default();
            HostCallOutcome::Handled(DalvikValue::String(name))
        }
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

fn obj_id(val: Option<&DalvikValue>) -> Option<u32> {
    match val {
        Some(DalvikValue::Object { id, .. }) => Some(*id),
        _ => None,
    }
}
