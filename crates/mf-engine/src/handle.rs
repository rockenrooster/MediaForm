//! An owned engine core with typed calls. The client API is thread-safe, so `Handle` is
//! `Send + Sync` and cheap to clone; the core is destroyed when the last clone (including the one a
//! render context keeps) is dropped.

use std::ffi::{CString, c_char, c_int, c_void};
use std::fmt;
use std::sync::Arc;

use crate::loader::{self, EngineError};
use crate::node::{self, Node, RawNode};
use crate::sys::{self, Api, mpv_handle};

/// An engine error code with its text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MpvError {
    pub code: i32,
    pub text: String,
}

impl fmt::Display for MpvError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({})", self.text, self.code)
    }
}

impl std::error::Error for MpvError {}

pub type Result<T> = std::result::Result<T, MpvError>;

pub fn error_text(api: &Api, code: i32) -> String {
    // SAFETY: returns a static string for any code.
    node::cstr_to_string(unsafe { (api.mpv_error_string)(code) })
}

fn check(api: &Api, code: c_int) -> Result<()> {
    if code >= 0 {
        Ok(())
    } else {
        Err(MpvError {
            code,
            text: error_text(api, code),
        })
    }
}

fn cstring(s: &str) -> CString {
    CString::new(s.replace('\0', "")).expect("NULs removed")
}

/// Formats for property reads and observers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    None,
    String,
    Flag,
    Int64,
    Double,
    Node,
}

impl Format {
    fn raw(self) -> c_int {
        match self {
            Format::None => sys::MPV_FORMAT_NONE,
            Format::String => sys::MPV_FORMAT_STRING,
            Format::Flag => sys::MPV_FORMAT_FLAG,
            Format::Int64 => sys::MPV_FORMAT_INT64,
            Format::Double => sys::MPV_FORMAT_DOUBLE,
            Format::Node => sys::MPV_FORMAT_NODE,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EndReason {
    Eof,
    Stop,
    Quit,
    Error,
    Redirect,
    Other(i32),
}

/// An engine event, copied out of the engine's buffer.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Shutdown,
    LogMessage {
        prefix: String,
        level: String,
        text: String,
    },
    GetPropertyReply {
        reply: u64,
        error: i32,
        name: String,
        value: Node,
    },
    SetPropertyReply {
        reply: u64,
        error: i32,
    },
    CommandReply {
        reply: u64,
        error: i32,
        result: Node,
    },
    StartFile {
        entry_id: i64,
    },
    EndFile {
        reason: EndReason,
        error: i32,
        entry_id: i64,
        insert_id: i64,
        insert_count: i32,
    },
    FileLoaded,
    VideoReconfig,
    AudioReconfig,
    Seek,
    PlaybackRestart,
    PropertyChange {
        reply: u64,
        name: String,
        value: Node,
    },
    QueueOverflow,
    ClientMessage(Vec<String>),
    Other(i32),
}

type Wakeup = Box<dyn Fn() + Send + Sync>;

struct Inner {
    api: &'static Api,
    raw: *mut mpv_handle,
    wakeup: std::sync::Mutex<Option<Box<Wakeup>>>,
}

// SAFETY: the client API is documented as thread-safe for every function used through `Handle`,
// except `mpv_wait_event`, which `Handle::wait_event` documents for its callers.
unsafe impl Send for Inner {}
// SAFETY: as above.
unsafe impl Sync for Inner {}

impl Drop for Inner {
    fn drop(&mut self) {
        // SAFETY: the last reference; every render context holds a clone, so all are freed already.
        unsafe { (self.api.mpv_terminate_destroy)(self.raw) };
        // The wake-up closure is dropped after this, when no callback can run any more.
    }
}

#[derive(Clone)]
pub struct Handle {
    inner: Arc<Inner>,
}

unsafe extern "C" fn wakeup_trampoline(data: *mut c_void) {
    // SAFETY: `data` points at the boxed closure owned by `Inner`, which outlives the core.
    let f = unsafe { &*(data as *const Wakeup) };
    f();
}

impl Handle {
    /// Creates a core with the loaded engine (`loader::load` must have succeeded).
    pub fn create() -> std::result::Result<Handle, EngineError> {
        let api = loader::api().ok_or(EngineError::NotFound(vec![]))?;
        // SAFETY: plain constructor.
        let raw = unsafe { (api.mpv_create)() };
        if raw.is_null() {
            return Err(EngineError::CreateFailed);
        }
        Ok(Handle {
            inner: Arc::new(Inner {
                api,
                raw,
                wakeup: std::sync::Mutex::new(None),
            }),
        })
    }

    pub fn api(&self) -> &'static Api {
        self.inner.api
    }

    pub(crate) fn raw(&self) -> *mut mpv_handle {
        self.inner.raw
    }

    fn check(&self, code: c_int) -> Result<()> {
        check(self.inner.api, code)
    }

    /// Before `initialize` only.
    pub fn set_option(&self, name: &str, value: &str) -> Result<()> {
        let (n, v) = (cstring(name), cstring(value));
        // SAFETY: valid handle and NUL-terminated strings.
        self.check(unsafe { (self.inner.api.mpv_set_option_string)(self.inner.raw, n.as_ptr(), v.as_ptr()) })
    }

    pub fn initialize(&self) -> Result<()> {
        // SAFETY: valid handle.
        self.check(unsafe { (self.inner.api.mpv_initialize)(self.inner.raw) })
    }

    pub fn request_log_messages(&self, level: &str) -> Result<()> {
        let l = cstring(level);
        // SAFETY: valid handle and string.
        self.check(unsafe { (self.inner.api.mpv_request_log_messages)(self.inner.raw, l.as_ptr()) })
    }

    /// Sets the function called when an event may be waiting. It must only signal another thread:
    /// it must not call the engine, block, or allocate much.
    pub fn set_wakeup_callback(&self, f: impl Fn() + Send + Sync + 'static) {
        let boxed: Box<Wakeup> = Box::new(Box::new(f));
        let data = &*boxed as *const Wakeup as *mut c_void;
        let mut slot = self.inner.wakeup.lock().unwrap_or_else(|e| e.into_inner());
        // SAFETY: `data` stays valid until the core is destroyed (or replaced below, after the
        // engine has switched to the new pointer under its own lock).
        unsafe { (self.inner.api.mpv_set_wakeup_callback)(self.inner.raw, Some(wakeup_trampoline), data) };
        *slot = Some(boxed);
    }

    pub fn wakeup(&self) {
        // SAFETY: valid handle.
        unsafe { (self.inner.api.mpv_wakeup)(self.inner.raw) }
    }

    /// A synchronous command. Blocks until the engine has run it.
    pub fn command(&self, args: &[&str]) -> Result<()> {
        let owned: Vec<CString> = args.iter().map(|a| cstring(a)).collect();
        let mut ptrs: Vec<*const c_char> = owned.iter().map(|c| c.as_ptr()).collect();
        ptrs.push(std::ptr::null());
        // SAFETY: a NULL-terminated array of NUL-terminated strings, alive for the call.
        self.check(unsafe { (self.inner.api.mpv_command)(self.inner.raw, ptrs.as_mut_ptr()) })
    }

    /// A synchronous command with node arguments and a result.
    pub fn command_node(&self, args: &Node) -> Result<Node> {
        let mut raw = RawNode::new(args);
        let mut result = sys::mpv_node {
            u: sys::mpv_node_u { int64: 0 },
            format: sys::MPV_FORMAT_NONE,
        };
        // SAFETY: `raw` owns a valid tree; `result` is filled by the engine and freed below.
        let code =
            unsafe { (self.inner.api.mpv_command_node)(self.inner.raw, raw.as_mut_ptr(), &mut result) };
        self.check(code)?;
        // SAFETY: on success `result` is a valid node owned by us.
        let value = unsafe { node::from_raw(&result) };
        // SAFETY: freeing the engine-allocated contents exactly once.
        unsafe { (self.inner.api.mpv_free_node_contents)(&mut result) };
        Ok(value)
    }

    /// An asynchronous command; the result arrives as `Event::CommandReply { reply, .. }`.
    pub fn command_async(&self, reply: u64, args: &[&str]) -> Result<()> {
        let owned: Vec<CString> = args.iter().map(|a| cstring(a)).collect();
        let mut ptrs: Vec<*const c_char> = owned.iter().map(|c| c.as_ptr()).collect();
        ptrs.push(std::ptr::null());
        // SAFETY: the engine copies the arguments before returning.
        self.check(unsafe { (self.inner.api.mpv_command_async)(self.inner.raw, reply, ptrs.as_mut_ptr()) })
    }

    pub fn command_node_async(&self, reply: u64, args: &Node) -> Result<()> {
        let mut raw = RawNode::new(args);
        // SAFETY: the engine copies the arguments before returning.
        self.check(unsafe {
            (self.inner.api.mpv_command_node_async)(self.inner.raw, reply, raw.as_mut_ptr())
        })
    }

    pub fn abort_async_command(&self, reply: u64) {
        // SAFETY: valid handle.
        unsafe { (self.inner.api.mpv_abort_async_command)(self.inner.raw, reply) }
    }

    pub fn set_property(&self, name: &str, value: &Node) -> Result<()> {
        let n = cstring(name);
        let mut raw = RawNode::new(value);
        // SAFETY: MPV_FORMAT_NODE with a pointer to a valid node.
        self.check(unsafe {
            (self.inner.api.mpv_set_property)(
                self.inner.raw,
                n.as_ptr(),
                sys::MPV_FORMAT_NODE,
                raw.as_mut_ptr().cast(),
            )
        })
    }

    pub fn set_property_string(&self, name: &str, value: &str) -> Result<()> {
        let (n, v) = (cstring(name), cstring(value));
        // SAFETY: valid strings.
        self.check(unsafe {
            (self.inner.api.mpv_set_property_string)(self.inner.raw, n.as_ptr(), v.as_ptr())
        })
    }

    pub fn set_property_async(&self, reply: u64, name: &str, value: &Node) -> Result<()> {
        let n = cstring(name);
        let mut raw = RawNode::new(value);
        // SAFETY: the engine copies the value before returning.
        self.check(unsafe {
            (self.inner.api.mpv_set_property_async)(
                self.inner.raw,
                reply,
                n.as_ptr(),
                sys::MPV_FORMAT_NODE,
                raw.as_mut_ptr().cast(),
            )
        })
    }

    /// Reads a property as a node.
    pub fn get_property(&self, name: &str) -> Result<Node> {
        let n = cstring(name);
        let mut result = sys::mpv_node {
            u: sys::mpv_node_u { int64: 0 },
            format: sys::MPV_FORMAT_NONE,
        };
        // SAFETY: MPV_FORMAT_NODE with a pointer to an mpv_node to fill.
        let code = unsafe {
            (self.inner.api.mpv_get_property)(
                self.inner.raw,
                n.as_ptr(),
                sys::MPV_FORMAT_NODE,
                (&mut result as *mut sys::mpv_node).cast(),
            )
        };
        self.check(code)?;
        // SAFETY: filled by the engine on success.
        let value = unsafe { node::from_raw(&result) };
        // SAFETY: freed exactly once.
        unsafe { (self.inner.api.mpv_free_node_contents)(&mut result) };
        Ok(value)
    }

    pub fn get_property_string(&self, name: &str) -> Result<String> {
        let n = cstring(name);
        // SAFETY: returns an engine-allocated string or null.
        let p = unsafe { (self.inner.api.mpv_get_property_string)(self.inner.raw, n.as_ptr()) };
        if p.is_null() {
            return Err(MpvError {
                code: sys::MPV_ERROR_PROPERTY_UNAVAILABLE,
                text: error_text(self.inner.api, sys::MPV_ERROR_PROPERTY_UNAVAILABLE),
            });
        }
        let s = node::cstr_to_string(p);
        // SAFETY: freeing the engine's string once.
        unsafe { (self.inner.api.mpv_free)(p.cast()) };
        Ok(s)
    }

    pub fn get_property_async(&self, reply: u64, name: &str, format: Format) -> Result<()> {
        let n = cstring(name);
        // SAFETY: valid handle and name.
        self.check(unsafe {
            (self.inner.api.mpv_get_property_async)(self.inner.raw, reply, n.as_ptr(), format.raw())
        })
    }

    pub fn observe_property(&self, reply: u64, name: &str, format: Format) -> Result<()> {
        let n = cstring(name);
        // SAFETY: valid handle and name.
        self.check(unsafe {
            (self.inner.api.mpv_observe_property)(self.inner.raw, reply, n.as_ptr(), format.raw())
        })
    }

    pub fn unobserve_property(&self, reply: u64) -> Result<()> {
        // SAFETY: valid handle.
        self.check(unsafe { (self.inner.api.mpv_unobserve_property)(self.inner.raw, reply) })
    }

    /// Waits up to `timeout` seconds (0 = poll) for the next event and copies it out; `None` when
    /// there is none. Only one thread may call this at a time for the same core.
    pub fn wait_event(&self, timeout: f64) -> Option<Event> {
        // SAFETY: valid handle; the returned pointer is valid until the next call, and is copied now.
        let ev = unsafe { (self.inner.api.mpv_wait_event)(self.inner.raw, timeout) };
        if ev.is_null() {
            return None;
        }
        // SAFETY: the engine's event buffer, valid until the next wait.
        let ev = unsafe { &*ev };
        // SAFETY: each `data` cast matches the event id as documented in client.h.
        let event = unsafe {
            match ev.event_id {
                sys::MPV_EVENT_NONE => return None,
                sys::MPV_EVENT_SHUTDOWN => Event::Shutdown,
                sys::MPV_EVENT_LOG_MESSAGE => {
                    let m = &*(ev.data as *const sys::mpv_event_log_message);
                    Event::LogMessage {
                        prefix: node::cstr_to_string(m.prefix),
                        level: node::cstr_to_string(m.level),
                        text: node::cstr_to_string(m.text),
                    }
                }
                sys::MPV_EVENT_GET_PROPERTY_REPLY => {
                    let (name, value) = property(ev.data);
                    Event::GetPropertyReply {
                        reply: ev.reply_userdata,
                        error: ev.error,
                        name,
                        value,
                    }
                }
                sys::MPV_EVENT_SET_PROPERTY_REPLY => Event::SetPropertyReply {
                    reply: ev.reply_userdata,
                    error: ev.error,
                },
                sys::MPV_EVENT_COMMAND_REPLY => {
                    let result = if ev.data.is_null() {
                        Node::None
                    } else {
                        node::from_raw(&(*(ev.data as *const sys::mpv_event_command)).result)
                    };
                    Event::CommandReply {
                        reply: ev.reply_userdata,
                        error: ev.error,
                        result,
                    }
                }
                sys::MPV_EVENT_START_FILE => {
                    let s = &*(ev.data as *const sys::mpv_event_start_file);
                    Event::StartFile {
                        entry_id: s.playlist_entry_id,
                    }
                }
                sys::MPV_EVENT_END_FILE => {
                    let e = &*(ev.data as *const sys::mpv_event_end_file);
                    let reason = match e.reason {
                        sys::MPV_END_FILE_REASON_EOF => EndReason::Eof,
                        sys::MPV_END_FILE_REASON_STOP => EndReason::Stop,
                        sys::MPV_END_FILE_REASON_QUIT => EndReason::Quit,
                        sys::MPV_END_FILE_REASON_ERROR => EndReason::Error,
                        sys::MPV_END_FILE_REASON_REDIRECT => EndReason::Redirect,
                        other => EndReason::Other(other),
                    };
                    Event::EndFile {
                        reason,
                        error: e.error,
                        entry_id: e.playlist_entry_id,
                        insert_id: e.playlist_insert_id,
                        insert_count: e.playlist_insert_num_entries,
                    }
                }
                sys::MPV_EVENT_FILE_LOADED => Event::FileLoaded,
                sys::MPV_EVENT_VIDEO_RECONFIG => Event::VideoReconfig,
                sys::MPV_EVENT_AUDIO_RECONFIG => Event::AudioReconfig,
                sys::MPV_EVENT_SEEK => Event::Seek,
                sys::MPV_EVENT_PLAYBACK_RESTART => Event::PlaybackRestart,
                sys::MPV_EVENT_PROPERTY_CHANGE => {
                    let (name, value) = property(ev.data);
                    Event::PropertyChange {
                        reply: ev.reply_userdata,
                        name,
                        value,
                    }
                }
                sys::MPV_EVENT_QUEUE_OVERFLOW => Event::QueueOverflow,
                sys::MPV_EVENT_CLIENT_MESSAGE => {
                    let m = &*(ev.data as *const sys::mpv_event_client_message);
                    let args = (0..m.num_args.max(0) as usize)
                        .map(|i| node::cstr_to_string(*m.args.add(i)))
                        .collect();
                    Event::ClientMessage(args)
                }
                other => Event::Other(other),
            }
        };
        Some(event)
    }
}

/// # Safety
/// `data` must be null or point to an `mpv_event_property`.
unsafe fn property(data: *mut c_void) -> (String, Node) {
    if data.is_null() {
        return (String::new(), Node::None);
    }
    // SAFETY: as documented for property events.
    unsafe {
        let p = &*(data as *const sys::mpv_event_property);
        (node::cstr_to_string(p.name), node::from_format(p.format, p.data))
    }
}
