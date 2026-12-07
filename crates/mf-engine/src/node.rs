//! `mpv_node` ↔ an owned Rust value.

use std::ffi::{CStr, CString, c_char, c_int, c_void};

use crate::sys::{self, mpv_byte_array, mpv_node, mpv_node_list, mpv_node_u};

/// An engine value. Maps keep the engine's key order.
#[derive(Clone, Debug, PartialEq, Default)]
pub enum Node {
    #[default]
    None,
    String(String),
    Flag(bool),
    Int64(i64),
    Double(f64),
    Array(Vec<Node>),
    Map(Vec<(String, Node)>),
    ByteArray(Vec<u8>),
}

impl Node {
    pub fn str(s: impl Into<String>) -> Node {
        Node::String(s.into())
    }

    /// A command as an array of strings.
    pub fn command(args: &[&str]) -> Node {
        Node::Array(args.iter().map(|a| Node::String((*a).to_string())).collect())
    }

    pub fn is_none(&self) -> bool {
        matches!(self, Node::None)
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Node::String(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Node::Flag(b) => Some(*b),
            Node::String(s) if s == "yes" => Some(true),
            Node::String(s) if s == "no" => Some(false),
            _ => None,
        }
    }

    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Node::Int64(v) => Some(*v),
            Node::Double(v) if v.is_finite() => Some(*v as i64),
            Node::Flag(b) => Some(*b as i64),
            _ => None,
        }
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Node::Double(v) => Some(*v),
            Node::Int64(v) => Some(*v as f64),
            _ => None,
        }
    }

    pub fn as_array(&self) -> &[Node] {
        match self {
            Node::Array(v) => v,
            _ => &[],
        }
    }

    pub fn as_map(&self) -> &[(String, Node)] {
        match self {
            Node::Map(v) => v,
            _ => &[],
        }
    }

    /// A map entry, or `Node::None` when absent or not a map.
    pub fn get(&self, key: &str) -> &Node {
        static NONE: Node = Node::None;
        self.as_map()
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v)
            .unwrap_or(&NONE)
    }

    pub fn get_str(&self, key: &str) -> Option<&str> {
        self.get(key).as_str()
    }

    pub fn get_f64(&self, key: &str) -> Option<f64> {
        self.get(key).as_f64()
    }

    pub fn get_i64(&self, key: &str) -> Option<i64> {
        self.get(key).as_i64()
    }

    pub fn get_bool(&self, key: &str) -> Option<bool> {
        self.get(key).as_bool()
    }
}

pub(crate) fn cstr_to_string(p: *const c_char) -> String {
    if p.is_null() {
        return String::new();
    }
    // SAFETY: the engine hands out NUL-terminated UTF-8 strings; invalid bytes are replaced.
    unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
}

/// Copies an engine node into an owned value.
///
/// # Safety
/// `node` must point to a valid `mpv_node` as produced by the engine.
pub(crate) unsafe fn from_raw(node: *const mpv_node) -> Node {
    if node.is_null() {
        return Node::None;
    }
    // SAFETY: the caller guarantees validity; the union member read matches `format`.
    unsafe {
        let n = &*node;
        match n.format {
            sys::MPV_FORMAT_STRING | sys::MPV_FORMAT_OSD_STRING => Node::String(cstr_to_string(n.u.string)),
            sys::MPV_FORMAT_FLAG => Node::Flag(n.u.flag != 0),
            sys::MPV_FORMAT_INT64 => Node::Int64(n.u.int64),
            sys::MPV_FORMAT_DOUBLE => Node::Double(n.u.double_),
            sys::MPV_FORMAT_NODE_ARRAY | sys::MPV_FORMAT_NODE_MAP => {
                let list = n.u.list;
                if list.is_null() {
                    return if n.format == sys::MPV_FORMAT_NODE_ARRAY {
                        Node::Array(vec![])
                    } else {
                        Node::Map(vec![])
                    };
                }
                let list = &*list;
                let count = list.num.max(0) as usize;
                if n.format == sys::MPV_FORMAT_NODE_ARRAY {
                    Node::Array((0..count).map(|i| from_raw(list.values.add(i))).collect())
                } else {
                    Node::Map(
                        (0..count)
                            .map(|i| (cstr_to_string(*list.keys.add(i)), from_raw(list.values.add(i))))
                            .collect(),
                    )
                }
            }
            sys::MPV_FORMAT_BYTE_ARRAY => {
                let ba = n.u.ba;
                if ba.is_null() || (*ba).data.is_null() {
                    Node::ByteArray(vec![])
                } else {
                    Node::ByteArray(std::slice::from_raw_parts((*ba).data as *const u8, (*ba).size).to_vec())
                }
            }
            _ => Node::None,
        }
    }
}

/// Copies a property value of the given format (as found in `mpv_event_property.data` and in
/// `mpv_get_property` results) into an owned node.
///
/// # Safety
/// `data` must point to a value of the type `format` names, or be null for `MPV_FORMAT_NONE`.
pub(crate) unsafe fn from_format(format: c_int, data: *const c_void) -> Node {
    if data.is_null() {
        return Node::None;
    }
    // SAFETY: the caller guarantees `data` points to the type `format` names.
    unsafe {
        match format {
            sys::MPV_FORMAT_NODE => from_raw(data as *const mpv_node),
            sys::MPV_FORMAT_STRING | sys::MPV_FORMAT_OSD_STRING => {
                Node::String(cstr_to_string(*(data as *const *const c_char)))
            }
            sys::MPV_FORMAT_FLAG => Node::Flag(*(data as *const c_int) != 0),
            sys::MPV_FORMAT_INT64 => Node::Int64(*(data as *const i64)),
            sys::MPV_FORMAT_DOUBLE => Node::Double(*(data as *const f64)),
            _ => Node::None,
        }
    }
}

/// Owns the C representation of a node tree for the duration of one engine call. The boxes are
/// needed: the tree holds raw pointers to them, which must not move when the vectors grow.
#[allow(clippy::vec_box)]
pub(crate) struct RawNode {
    root: Box<mpv_node>,
    _strings: Vec<CString>,
    _lists: Vec<Box<mpv_node_list>>,
    _values: Vec<Vec<mpv_node>>,
    _keys: Vec<Vec<*mut c_char>>,
    _bytes: Vec<(Vec<u8>, Box<mpv_byte_array>)>,
}

impl RawNode {
    pub(crate) fn new(node: &Node) -> RawNode {
        let mut arena = RawNode {
            root: Box::new(empty_node()),
            _strings: Vec::new(),
            _lists: Vec::new(),
            _values: Vec::new(),
            _keys: Vec::new(),
            _bytes: Vec::new(),
        };
        let root = arena.build(node);
        *arena.root = root;
        arena
    }

    pub(crate) fn as_mut_ptr(&mut self) -> *mut mpv_node {
        &mut *self.root
    }

    fn string(&mut self, s: &str) -> *mut c_char {
        // An interior NUL cannot be represented; the engine would truncate there anyway.
        let c = CString::new(s.replace('\0', "")).expect("NULs removed");
        let p = c.as_ptr() as *mut c_char;
        self._strings.push(c);
        p
    }

    fn build(&mut self, node: &Node) -> mpv_node {
        match node {
            Node::None => empty_node(),
            Node::String(s) => mpv_node {
                u: mpv_node_u {
                    string: self.string(s),
                },
                format: sys::MPV_FORMAT_STRING,
            },
            Node::Flag(b) => mpv_node {
                u: mpv_node_u { flag: *b as c_int },
                format: sys::MPV_FORMAT_FLAG,
            },
            Node::Int64(v) => mpv_node {
                u: mpv_node_u { int64: *v },
                format: sys::MPV_FORMAT_INT64,
            },
            Node::Double(v) => mpv_node {
                u: mpv_node_u { double_: *v },
                format: sys::MPV_FORMAT_DOUBLE,
            },
            Node::Array(items) => {
                let values: Vec<mpv_node> = items.iter().map(|n| self.build(n)).collect();
                self.list(values, None, sys::MPV_FORMAT_NODE_ARRAY)
            }
            Node::Map(entries) => {
                let values: Vec<mpv_node> = entries.iter().map(|(_, n)| self.build(n)).collect();
                let keys: Vec<*mut c_char> = entries.iter().map(|(k, _)| self.string(k)).collect();
                self.list(values, Some(keys), sys::MPV_FORMAT_NODE_MAP)
            }
            Node::ByteArray(bytes) => {
                let mut data = bytes.clone();
                let mut ba = Box::new(mpv_byte_array {
                    data: data.as_mut_ptr().cast(),
                    size: data.len(),
                });
                let p: *mut mpv_byte_array = &mut *ba;
                self._bytes.push((data, ba));
                mpv_node {
                    u: mpv_node_u { ba: p },
                    format: sys::MPV_FORMAT_BYTE_ARRAY,
                }
            }
        }
    }

    fn list(&mut self, mut values: Vec<mpv_node>, keys: Option<Vec<*mut c_char>>, format: c_int) -> mpv_node {
        let num = values.len() as c_int;
        let values_ptr = values.as_mut_ptr();
        let keys_ptr = match keys {
            Some(mut k) => {
                let p = k.as_mut_ptr();
                self._keys.push(k);
                p
            }
            None => std::ptr::null_mut(),
        };
        self._values.push(values);
        let mut list = Box::new(mpv_node_list {
            num,
            values: values_ptr,
            keys: keys_ptr,
        });
        let p: *mut mpv_node_list = &mut *list;
        self._lists.push(list);
        mpv_node {
            u: mpv_node_u { list: p },
            format,
        }
    }
}

fn empty_node() -> mpv_node {
    mpv_node {
        u: mpv_node_u { int64: 0 },
        format: sys::MPV_FORMAT_NONE,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raw_round_trip_without_engine() {
        let value = Node::Map(vec![
            ("name".into(), Node::str("MediaForm")),
            (
                "list".into(),
                Node::Array(vec![
                    Node::Int64(-7),
                    Node::Double(2.5),
                    Node::Flag(true),
                    Node::str("é ü 日本"),
                ]),
            ),
            ("bytes".into(), Node::ByteArray(vec![1, 2, 3])),
            ("none".into(), Node::None),
        ]);
        let mut raw = RawNode::new(&value);
        // SAFETY: `raw` owns a well-formed tree for as long as it lives.
        let back = unsafe { from_raw(raw.as_mut_ptr()) };
        assert_eq!(back, value);
    }

    #[test]
    fn accessors() {
        let v = Node::Map(vec![("a".into(), Node::Int64(3)), ("b".into(), Node::str("yes"))]);
        assert_eq!(v.get_f64("a"), Some(3.0));
        assert_eq!(v.get_bool("b"), Some(true));
        assert!(v.get("missing").is_none());
    }
}
