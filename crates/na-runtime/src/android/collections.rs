use std::collections::{BTreeMap, BTreeSet};

use na_dex::{DalvikValue, HostCallOutcome};

/// Classes JDK suportadas pelos stubs de coleções, strings e reflexão na Etapa 2.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JdkClass {
    String,
    HashMap,
    HashSet,
    ArrayList,
    CopyOnWriteArraySet,
    AtomicReference,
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
    Unknown,
}

impl JdkClass {
    pub fn from_descriptor(desc: &str) -> Self {
        match desc {
            "Ljava/lang/String;" => Self::String,
            "Ljava/util/HashMap;"
            | "Ljava/util/AbstractMap;"
            | "Ljava/util/WeakHashMap;"
            | "Ljava/util/LinkedHashMap;" => Self::HashMap,
            "Ljava/util/HashSet;" | "Ljava/util/LinkedHashSet;" => Self::HashSet,
            "Ljava/util/ArrayList;"
            | "Ljava/util/LinkedList;"
            | "Ljava/util/AbstractList;"
            | "Ljava/util/AbstractCollection;" => Self::ArrayList,
            "Ljava/util/concurrent/CopyOnWriteArraySet;" => Self::CopyOnWriteArraySet,
            "Ljava/util/concurrent/atomic/AtomicReference;" => Self::AtomicReference,
            "Ljava/lang/ref/WeakReference;" => Self::WeakReference,
            "Ljava/lang/Thread;" => Self::Thread,
            "Ljava/io/File;" => Self::File,
            "Ljava/lang/StackTraceElement;" => Self::StackTraceElement,
            "Ljava/util/Objects;" => Self::Objects,
            "Ljava/lang/Class;" => Self::Class,
            "Ljava/lang/Throwable;"
            | "Ljava/lang/Exception;"
            | "Ljava/lang/RuntimeException;"
            | "Ljava/lang/IllegalStateException;"
            | "Ljava/lang/IllegalArgumentException;" => Self::Throwable,
            "Ljava/util/regex/Pattern;" => Self::Pattern,
            "Ljava/lang/Enum;" => Self::Enum,
            "Ljava/util/Random;" => Self::Random,
            "Ljava/lang/Math;" => Self::Math,
            "Ljava/lang/Long;" | "Ljava/lang/Integer;" | "Ljava/lang/Boolean;" | "Ljava/lang/Float;" => {
                Self::BoxedNumber
            }
            "Ljava/util/Arrays;" => Self::Arrays,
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
}

impl JdkStore {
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
            JdkClass::AtomicReference | JdkClass::WeakReference => {
                self.handle_ref(method_name, args)
            }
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
            "clear" => {
                if let Some(m) = self.maps.get_mut(&id) {
                    m.clear();
                }
                HostCallOutcome::Handled(DalvikValue::Void)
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
            _ => HostCallOutcome::Unhandled,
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
}

fn handle_string(method_name: &str, args: &[DalvikValue]) -> HostCallOutcome {
    let s = args.first().map(DalvikValue::as_display).unwrap_or_default();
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
        "length" => HostCallOutcome::Handled(DalvikValue::Int(s.len() as i32)),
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
        "start" => HostCallOutcome::Handled(DalvikValue::Void),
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
        "intValue" | "booleanValue" => {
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
