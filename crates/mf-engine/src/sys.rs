//! Raw declarations, transcribed by hand from `engine/include/mpv/client.h`, `render.h` and
//! `render_d3d11.h` at the pinned commit (`engine/engine.lock.json`). Keep the headers' names.
//! C enums are `int` on MSVC; `unsigned long` is 32 bits on Windows.
#![allow(non_camel_case_types, dead_code)]

use std::ffi::{c_char, c_double, c_int, c_ulong, c_void};

pub type mpv_handle = c_void;
pub type mpv_render_context = c_void;

pub type mpv_format = c_int;
pub const MPV_FORMAT_NONE: mpv_format = 0;
pub const MPV_FORMAT_STRING: mpv_format = 1;
pub const MPV_FORMAT_OSD_STRING: mpv_format = 2;
pub const MPV_FORMAT_FLAG: mpv_format = 3;
pub const MPV_FORMAT_INT64: mpv_format = 4;
pub const MPV_FORMAT_DOUBLE: mpv_format = 5;
pub const MPV_FORMAT_NODE: mpv_format = 6;
pub const MPV_FORMAT_NODE_ARRAY: mpv_format = 7;
pub const MPV_FORMAT_NODE_MAP: mpv_format = 8;
pub const MPV_FORMAT_BYTE_ARRAY: mpv_format = 9;

pub const MPV_ERROR_SUCCESS: c_int = 0;
pub const MPV_ERROR_EVENT_QUEUE_FULL: c_int = -1;
pub const MPV_ERROR_NOMEM: c_int = -2;
pub const MPV_ERROR_UNINITIALIZED: c_int = -3;
pub const MPV_ERROR_INVALID_PARAMETER: c_int = -4;
pub const MPV_ERROR_OPTION_NOT_FOUND: c_int = -5;
pub const MPV_ERROR_OPTION_FORMAT: c_int = -6;
pub const MPV_ERROR_OPTION_ERROR: c_int = -7;
pub const MPV_ERROR_PROPERTY_NOT_FOUND: c_int = -8;
pub const MPV_ERROR_PROPERTY_FORMAT: c_int = -9;
pub const MPV_ERROR_PROPERTY_UNAVAILABLE: c_int = -10;
pub const MPV_ERROR_PROPERTY_ERROR: c_int = -11;
pub const MPV_ERROR_COMMAND: c_int = -12;
pub const MPV_ERROR_LOADING_FAILED: c_int = -13;
pub const MPV_ERROR_AO_INIT_FAILED: c_int = -14;
pub const MPV_ERROR_VO_INIT_FAILED: c_int = -15;
pub const MPV_ERROR_NOTHING_TO_PLAY: c_int = -16;
pub const MPV_ERROR_UNKNOWN_FORMAT: c_int = -17;
pub const MPV_ERROR_UNSUPPORTED: c_int = -18;
pub const MPV_ERROR_NOT_IMPLEMENTED: c_int = -19;
pub const MPV_ERROR_GENERIC: c_int = -20;

#[repr(C)]
#[derive(Clone, Copy)]
pub union mpv_node_u {
    pub string: *mut c_char,
    pub flag: c_int,
    pub int64: i64,
    pub double_: c_double,
    pub list: *mut mpv_node_list,
    pub ba: *mut mpv_byte_array,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct mpv_node {
    pub u: mpv_node_u,
    pub format: mpv_format,
}

#[repr(C)]
pub struct mpv_node_list {
    pub num: c_int,
    pub values: *mut mpv_node,
    pub keys: *mut *mut c_char,
}

#[repr(C)]
pub struct mpv_byte_array {
    pub data: *mut c_void,
    pub size: usize,
}

pub type mpv_event_id = c_int;
pub const MPV_EVENT_NONE: mpv_event_id = 0;
pub const MPV_EVENT_SHUTDOWN: mpv_event_id = 1;
pub const MPV_EVENT_LOG_MESSAGE: mpv_event_id = 2;
pub const MPV_EVENT_GET_PROPERTY_REPLY: mpv_event_id = 3;
pub const MPV_EVENT_SET_PROPERTY_REPLY: mpv_event_id = 4;
pub const MPV_EVENT_COMMAND_REPLY: mpv_event_id = 5;
pub const MPV_EVENT_START_FILE: mpv_event_id = 6;
pub const MPV_EVENT_END_FILE: mpv_event_id = 7;
pub const MPV_EVENT_FILE_LOADED: mpv_event_id = 8;
pub const MPV_EVENT_IDLE: mpv_event_id = 11;
pub const MPV_EVENT_TICK: mpv_event_id = 14;
pub const MPV_EVENT_CLIENT_MESSAGE: mpv_event_id = 16;
pub const MPV_EVENT_VIDEO_RECONFIG: mpv_event_id = 17;
pub const MPV_EVENT_AUDIO_RECONFIG: mpv_event_id = 18;
pub const MPV_EVENT_SEEK: mpv_event_id = 20;
pub const MPV_EVENT_PLAYBACK_RESTART: mpv_event_id = 21;
pub const MPV_EVENT_PROPERTY_CHANGE: mpv_event_id = 22;
pub const MPV_EVENT_QUEUE_OVERFLOW: mpv_event_id = 24;
pub const MPV_EVENT_HOOK: mpv_event_id = 25;

#[repr(C)]
pub struct mpv_event_property {
    pub name: *const c_char,
    pub format: mpv_format,
    pub data: *mut c_void,
}

#[repr(C)]
pub struct mpv_event_log_message {
    pub prefix: *const c_char,
    pub level: *const c_char,
    pub text: *const c_char,
    pub log_level: c_int,
}

pub const MPV_END_FILE_REASON_EOF: c_int = 0;
pub const MPV_END_FILE_REASON_STOP: c_int = 2;
pub const MPV_END_FILE_REASON_QUIT: c_int = 3;
pub const MPV_END_FILE_REASON_ERROR: c_int = 4;
pub const MPV_END_FILE_REASON_REDIRECT: c_int = 5;

#[repr(C)]
pub struct mpv_event_start_file {
    pub playlist_entry_id: i64,
}

#[repr(C)]
pub struct mpv_event_end_file {
    pub reason: c_int,
    pub error: c_int,
    pub playlist_entry_id: i64,
    pub playlist_insert_id: i64,
    pub playlist_insert_num_entries: c_int,
}

#[repr(C)]
pub struct mpv_event_client_message {
    pub num_args: c_int,
    pub args: *mut *const c_char,
}

#[repr(C)]
pub struct mpv_event_hook {
    pub name: *const c_char,
    pub id: u64,
}

#[repr(C)]
pub struct mpv_event_command {
    pub result: mpv_node,
}

#[repr(C)]
pub struct mpv_event {
    pub event_id: mpv_event_id,
    pub error: c_int,
    pub reply_userdata: u64,
    pub data: *mut c_void,
}

// render.h
pub type mpv_render_param_type = c_int;
pub const MPV_RENDER_PARAM_INVALID: mpv_render_param_type = 0;
pub const MPV_RENDER_PARAM_API_TYPE: mpv_render_param_type = 1;
pub const MPV_RENDER_PARAM_FLIP_Y: mpv_render_param_type = 4;
pub const MPV_RENDER_PARAM_DEPTH: mpv_render_param_type = 5;
pub const MPV_RENDER_PARAM_ICC_PROFILE: mpv_render_param_type = 6;
pub const MPV_RENDER_PARAM_ADVANCED_CONTROL: mpv_render_param_type = 10;
pub const MPV_RENDER_PARAM_NEXT_FRAME_INFO: mpv_render_param_type = 11;
pub const MPV_RENDER_PARAM_BLOCK_FOR_TARGET_TIME: mpv_render_param_type = 12;
pub const MPV_RENDER_PARAM_SKIP_RENDERING: mpv_render_param_type = 13;
pub const MPV_RENDER_PARAM_SW_SIZE: mpv_render_param_type = 17;
pub const MPV_RENDER_PARAM_SW_FORMAT: mpv_render_param_type = 18;
pub const MPV_RENDER_PARAM_SW_STRIDE: mpv_render_param_type = 19;
pub const MPV_RENDER_PARAM_SW_POINTER: mpv_render_param_type = 20;
pub const MPV_RENDER_PARAM_D3D11_INIT_PARAMS: mpv_render_param_type = 21;
pub const MPV_RENDER_PARAM_D3D11_FBO: mpv_render_param_type = 22;
pub const MPV_RENDER_PARAM_RENDERER: mpv_render_param_type = 23;

pub const MPV_RENDER_UPDATE_FRAME: u64 = 1 << 0;

#[repr(C)]
pub struct mpv_render_param {
    pub type_: mpv_render_param_type,
    pub data: *mut c_void,
}

#[repr(C)]
pub struct mpv_render_frame_info {
    pub flags: u64,
    pub target_time: i64,
}

// render_d3d11.h
#[repr(C)]
pub struct mpv_d3d11_init_params {
    pub device: *mut c_void,
}

#[repr(C)]
pub struct mpv_d3d11_fbo {
    pub tex: *mut c_void,
}

pub type Callback = unsafe extern "C" fn(data: *mut c_void);

/// Every engine function MediaForm uses, resolved from the DLL once.
pub struct Api {
    pub mpv_client_api_version: unsafe extern "C" fn() -> c_ulong,
    pub mpv_error_string: unsafe extern "C" fn(c_int) -> *const c_char,
    pub mpv_free: unsafe extern "C" fn(*mut c_void),
    pub mpv_create: unsafe extern "C" fn() -> *mut mpv_handle,
    pub mpv_initialize: unsafe extern "C" fn(*mut mpv_handle) -> c_int,
    pub mpv_terminate_destroy: unsafe extern "C" fn(*mut mpv_handle),
    pub mpv_free_node_contents: unsafe extern "C" fn(*mut mpv_node),
    pub mpv_set_option:
        unsafe extern "C" fn(*mut mpv_handle, *const c_char, mpv_format, *mut c_void) -> c_int,
    pub mpv_set_option_string: unsafe extern "C" fn(*mut mpv_handle, *const c_char, *const c_char) -> c_int,
    pub mpv_command: unsafe extern "C" fn(*mut mpv_handle, *mut *const c_char) -> c_int,
    pub mpv_command_node: unsafe extern "C" fn(*mut mpv_handle, *mut mpv_node, *mut mpv_node) -> c_int,
    pub mpv_command_async: unsafe extern "C" fn(*mut mpv_handle, u64, *mut *const c_char) -> c_int,
    pub mpv_command_node_async: unsafe extern "C" fn(*mut mpv_handle, u64, *mut mpv_node) -> c_int,
    pub mpv_abort_async_command: unsafe extern "C" fn(*mut mpv_handle, u64),
    pub mpv_set_property:
        unsafe extern "C" fn(*mut mpv_handle, *const c_char, mpv_format, *mut c_void) -> c_int,
    pub mpv_set_property_string: unsafe extern "C" fn(*mut mpv_handle, *const c_char, *const c_char) -> c_int,
    pub mpv_set_property_async:
        unsafe extern "C" fn(*mut mpv_handle, u64, *const c_char, mpv_format, *mut c_void) -> c_int,
    pub mpv_get_property:
        unsafe extern "C" fn(*mut mpv_handle, *const c_char, mpv_format, *mut c_void) -> c_int,
    pub mpv_get_property_string: unsafe extern "C" fn(*mut mpv_handle, *const c_char) -> *mut c_char,
    pub mpv_get_property_async:
        unsafe extern "C" fn(*mut mpv_handle, u64, *const c_char, mpv_format) -> c_int,
    pub mpv_observe_property: unsafe extern "C" fn(*mut mpv_handle, u64, *const c_char, mpv_format) -> c_int,
    pub mpv_unobserve_property: unsafe extern "C" fn(*mut mpv_handle, u64) -> c_int,
    pub mpv_wait_event: unsafe extern "C" fn(*mut mpv_handle, c_double) -> *mut mpv_event,
    pub mpv_wakeup: unsafe extern "C" fn(*mut mpv_handle),
    pub mpv_set_wakeup_callback: unsafe extern "C" fn(*mut mpv_handle, Option<Callback>, *mut c_void),
    pub mpv_request_log_messages: unsafe extern "C" fn(*mut mpv_handle, *const c_char) -> c_int,
    pub mpv_request_event: unsafe extern "C" fn(*mut mpv_handle, mpv_event_id, c_int) -> c_int,
    pub mpv_event_name: unsafe extern "C" fn(mpv_event_id) -> *const c_char,
    pub mpv_render_context_create:
        unsafe extern "C" fn(*mut *mut mpv_render_context, *mut mpv_handle, *mut mpv_render_param) -> c_int,
    pub mpv_render_context_set_parameter:
        unsafe extern "C" fn(*mut mpv_render_context, mpv_render_param) -> c_int,
    pub mpv_render_context_get_info: unsafe extern "C" fn(*mut mpv_render_context, mpv_render_param) -> c_int,
    pub mpv_render_context_set_update_callback:
        unsafe extern "C" fn(*mut mpv_render_context, Option<Callback>, *mut c_void),
    pub mpv_render_context_update: unsafe extern "C" fn(*mut mpv_render_context) -> u64,
    pub mpv_render_context_render:
        unsafe extern "C" fn(*mut mpv_render_context, *mut mpv_render_param) -> c_int,
    pub mpv_render_context_report_swap: unsafe extern "C" fn(*mut mpv_render_context),
    pub mpv_render_context_free: unsafe extern "C" fn(*mut mpv_render_context),
}

/// The symbol names, in the order `Api` declares them; the loader resolves each one.
pub const SYMBOLS: [&str; 36] = [
    "mpv_client_api_version",
    "mpv_error_string",
    "mpv_free",
    "mpv_create",
    "mpv_initialize",
    "mpv_terminate_destroy",
    "mpv_free_node_contents",
    "mpv_set_option",
    "mpv_set_option_string",
    "mpv_command",
    "mpv_command_node",
    "mpv_command_async",
    "mpv_command_node_async",
    "mpv_abort_async_command",
    "mpv_set_property",
    "mpv_set_property_string",
    "mpv_set_property_async",
    "mpv_get_property",
    "mpv_get_property_string",
    "mpv_get_property_async",
    "mpv_observe_property",
    "mpv_unobserve_property",
    "mpv_wait_event",
    "mpv_wakeup",
    "mpv_set_wakeup_callback",
    "mpv_request_log_messages",
    "mpv_request_event",
    "mpv_event_name",
    "mpv_render_context_create",
    "mpv_render_context_set_parameter",
    "mpv_render_context_get_info",
    "mpv_render_context_set_update_callback",
    "mpv_render_context_update",
    "mpv_render_context_render",
    "mpv_render_context_report_swap",
    "mpv_render_context_free",
];

/// Builds the table from resolved addresses in `SYMBOLS` order.
///
/// # Safety
/// Every pointer must be the address of the export named at the same index of `SYMBOLS`, from a
/// libmpv whose client API matches the vendored headers.
#[allow(clippy::missing_transmute_annotations)] // the target type is each field's declared type
pub unsafe fn api_from_symbols(p: &[*mut c_void; 36]) -> Api {
    // SAFETY: the caller guarantees each address is the named export with the declared signature.
    unsafe {
        use std::mem::transmute as t;
        Api {
            mpv_client_api_version: t(p[0]),
            mpv_error_string: t(p[1]),
            mpv_free: t(p[2]),
            mpv_create: t(p[3]),
            mpv_initialize: t(p[4]),
            mpv_terminate_destroy: t(p[5]),
            mpv_free_node_contents: t(p[6]),
            mpv_set_option: t(p[7]),
            mpv_set_option_string: t(p[8]),
            mpv_command: t(p[9]),
            mpv_command_node: t(p[10]),
            mpv_command_async: t(p[11]),
            mpv_command_node_async: t(p[12]),
            mpv_abort_async_command: t(p[13]),
            mpv_set_property: t(p[14]),
            mpv_set_property_string: t(p[15]),
            mpv_set_property_async: t(p[16]),
            mpv_get_property: t(p[17]),
            mpv_get_property_string: t(p[18]),
            mpv_get_property_async: t(p[19]),
            mpv_observe_property: t(p[20]),
            mpv_unobserve_property: t(p[21]),
            mpv_wait_event: t(p[22]),
            mpv_wakeup: t(p[23]),
            mpv_set_wakeup_callback: t(p[24]),
            mpv_request_log_messages: t(p[25]),
            mpv_request_event: t(p[26]),
            mpv_event_name: t(p[27]),
            mpv_render_context_create: t(p[28]),
            mpv_render_context_set_parameter: t(p[29]),
            mpv_render_context_get_info: t(p[30]),
            mpv_render_context_set_update_callback: t(p[31]),
            mpv_render_context_update: t(p[32]),
            mpv_render_context_render: t(p[33]),
            mpv_render_context_report_swap: t(p[34]),
            mpv_render_context_free: t(p[35]),
        }
    }
}
