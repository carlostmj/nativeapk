use std::collections::{BTreeMap, BTreeSet};

use na_dex::{DalvikValue, HostCallOutcome};

/// Classes JDK suportadas pelos stubs de coleções e concorrência na Etapa 2.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JdkClass {
    HashMap,
    HashSet,
    ArrayList,
    CopyOnWriteArraySet,
    AtomicReference,
    WeakReference,
    Thread,
    Objects,
    Class,
    Unknown,
}

impl JdkClass {
    pub fn from_descriptor(desc: &str) -> Self {
        match desc {
            "Ljava/util/HashMap;" | "Ljava/util/WeakHashMap;" | "Ljava/util/LinkedHashMap;" => {
                Self::HashMap
            }
            "Ljava/util/HashSet;" | "Ljava/util/LinkedHashSet;" => Self::HashSet,
            "Ljava/util/ArrayList;" => Self::ArrayList,
            "Ljava/util/concurrent/CopyOnWriteArraySet;" => Self::CopyOnWriteArraySet,
            "Ljava/util/concurrent/atomic/AtomicReference;" => Self::AtomicReference,
            "Ljava/lang/ref/WeakReference;" => Self::WeakReference,
            "Ljava/lang/Thread;" => Self::Thread,
            "Ljava/util/Objects;" => Self::Objects,
            "Ljava/lang/Class;" => Self::Class,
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
            JdkClass::HashMap => self.handle_map(method_name, args),
            JdkClass::HashSet | JdkClass::CopyOnWriteArraySet => self.handle_set(method_name, args),
            JdkClass::ArrayList => self.handle_list(method_name, args),
            JdkClass::AtomicReference | JdkClass::WeakReference => {
                self.handle_ref(method_name, args)
            }
            JdkClass::Thread => handle_thread(method_name),
            JdkClass::Objects => handle_objects(method_name, args),
            JdkClass::Class => handle_class(method_name, args),
            JdkClass::Unknown => HostCallOutcome::Unhandled,
        }
    }

    fn handle_map(&mut self, method_name: &str, args: &[DalvikValue]) -> HostCallOutcome {
        let Some(id) = obj_id(args.first()) else {
            return HostCallOutcome::Unhandled;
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
            return HostCallOutcome::Unhandled;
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
            return HostCallOutcome::Unhandled;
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
                let sz = self.lists.get(&id).map(|l| l.len() as i32).unwrap_or(0);
                HostCallOutcome::Handled(DalvikValue::Int(sz))
            }
            "isEmpty" => {
                let empty = self.lists.get(&id).map(|l| l.is_empty()).unwrap_or(true);
                HostCallOutcome::Handled(DalvikValue::Int(i32::from(empty)))
            }
            _ => HostCallOutcome::Unhandled,
        }
    }

    fn handle_ref(&mut self, method_name: &str, args: &[DalvikValue]) -> HostCallOutcome {
        let Some(id) = obj_id(args.first()) else {
            return HostCallOutcome::Unhandled;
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

fn handle_thread(method_name: &str) -> HostCallOutcome {
    match method_name {
        "currentThread" => HostCallOutcome::Handled(DalvikValue::Object {
            id: 9001,
            class_name: "Ljava/lang/Thread;".into(),
        }),
        "getName" => HostCallOutcome::Handled(DalvikValue::String("main".into())),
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
            HostCallOutcome::Handled(DalvikValue::String(s))
        }
        _ => HostCallOutcome::Unhandled,
    }
}

fn obj_id(val: Option<&DalvikValue>) -> Option<u32> {
    match val {
        Some(DalvikValue::Object { id, .. }) => Some(*id),
        _ => None,
    }
}
