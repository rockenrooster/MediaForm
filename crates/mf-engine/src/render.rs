//! The render API: Direct3D 11 (the app's video and the offscreen test path) and the software
//! backend (seek-bar thumbnails). See plans/01-engine.md §5 and §10.
//!
//! Rules the caller must keep (render.h, "Threading"): the thread that calls these methods calls no
//! other engine function and never waits on a thread that does; the update callback only signals.

use std::ffi::{CString, c_int, c_void};
use std::sync::Mutex;

use crate::handle::{Handle, MpvError, Result};
use crate::sys::{self, mpv_render_context, mpv_render_param};

type Update = Box<dyn Fn() + Send + Sync>;

/// Which of the engine's renderers draws into the target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Renderer {
    /// Let the engine choose (gpu-next when it initialises, else gpu).
    Auto,
    GpuNext,
    Gpu,
}

pub struct RenderContext {
    raw: *mut mpv_render_context,
    handle: Handle,
    update: Mutex<Option<Box<Update>>>,
}

// SAFETY: the render API may be used from any one thread at a time (render.h, render_d3d11.h).
unsafe impl Send for RenderContext {}

unsafe extern "C" fn update_trampoline(data: *mut c_void) {
    // SAFETY: points at the boxed closure owned by the context, which outlives the engine's use.
    let f = unsafe { &*(data as *const Update) };
    f();
}

fn check(handle: &Handle, code: c_int) -> Result<()> {
    if code >= 0 {
        Ok(())
    } else {
        Err(MpvError {
            code,
            text: crate::handle::error_text(handle.api(), code),
        })
    }
}

impl RenderContext {
    /// A Direct3D 11 context on `device` (an `ID3D11Device*`; the engine adds its own reference).
    /// Must be created before the first file is loaded.
    pub fn new_d3d11(handle: &Handle, device: *mut c_void, renderer: Renderer) -> Result<RenderContext> {
        let api_type = CString::new("d3d11").expect("literal");
        let mut init = sys::mpv_d3d11_init_params { device };
        let renderer_name = match renderer {
            Renderer::Auto => None,
            Renderer::GpuNext => Some(CString::new("gpu-next").expect("literal")),
            Renderer::Gpu => Some(CString::new("gpu").expect("literal")),
        };
        let mut params = vec![
            mpv_render_param {
                type_: sys::MPV_RENDER_PARAM_API_TYPE,
                data: api_type.as_ptr() as *mut c_void,
            },
            mpv_render_param {
                type_: sys::MPV_RENDER_PARAM_D3D11_INIT_PARAMS,
                data: (&mut init as *mut sys::mpv_d3d11_init_params).cast(),
            },
        ];
        if let Some(name) = &renderer_name {
            params.push(mpv_render_param {
                type_: sys::MPV_RENDER_PARAM_RENDERER,
                data: name.as_ptr() as *mut c_void,
            });
        }
        params.push(mpv_render_param {
            type_: sys::MPV_RENDER_PARAM_INVALID,
            data: std::ptr::null_mut(),
        });
        Self::create(handle, &mut params)
    }

    /// A software context (slow; for small frames only).
    pub fn new_sw(handle: &Handle) -> Result<RenderContext> {
        let api_type = CString::new("sw").expect("literal");
        let mut params = vec![
            mpv_render_param {
                type_: sys::MPV_RENDER_PARAM_API_TYPE,
                data: api_type.as_ptr() as *mut c_void,
            },
            mpv_render_param {
                type_: sys::MPV_RENDER_PARAM_INVALID,
                data: std::ptr::null_mut(),
            },
        ];
        Self::create(handle, &mut params)
    }

    fn create(handle: &Handle, params: &mut [mpv_render_param]) -> Result<RenderContext> {
        let mut raw: *mut mpv_render_context = std::ptr::null_mut();
        // SAFETY: a terminated parameter list whose pointers live for the call.
        let code =
            unsafe { (handle.api().mpv_render_context_create)(&mut raw, handle.raw(), params.as_mut_ptr()) };
        check(handle, code)?;
        Ok(RenderContext {
            raw,
            handle: handle.clone(),
            update: Mutex::new(None),
        })
    }

    /// Sets the function the engine calls when a new frame may be ready. It must only signal.
    pub fn set_update_callback(&self, f: impl Fn() + Send + Sync + 'static) {
        let boxed: Box<Update> = Box::new(Box::new(f));
        let data = &*boxed as *const Update as *mut c_void;
        let mut slot = self.update.lock().unwrap_or_else(|e| e.into_inner());
        // SAFETY: `data` stays valid until the context is freed or the callback replaced.
        unsafe {
            (self.handle.api().mpv_render_context_set_update_callback)(
                self.raw,
                Some(update_trampoline),
                data,
            )
        };
        *slot = Some(boxed);
    }

    /// `MPV_RENDER_UPDATE_FRAME` set means a frame should be rendered.
    pub fn update(&self) -> u64 {
        // SAFETY: valid context.
        unsafe { (self.handle.api().mpv_render_context_update)(self.raw) }
    }

    /// The frame to be rendered next is a new picture: not one that is drawn again or shown for longer. To be asked before
    /// it is rendered or skipped. A file's last picture that was dropped is drawn after all when the next file starts, and
    /// not marked as drawn again; but it has no time, which a new one always has (`video-sync` is not a display mode).
    pub fn next_is_new(&self) -> bool {
        let mut info = sys::mpv_render_frame_info {
            flags: 0,
            target_time: 0,
        };
        let param = mpv_render_param {
            type_: sys::MPV_RENDER_PARAM_NEXT_FRAME_INFO,
            data: (&mut info as *mut sys::mpv_render_frame_info).cast(),
        };
        // SAFETY: valid context; the parameter points at a local of the type it asks for.
        let code = unsafe { (self.handle.api().mpv_render_context_get_info)(self.raw, param) };
        const PRESENT: u64 = 1;
        const REDRAW: u64 = 1 << 1;
        const REPEAT: u64 = 1 << 2;
        code >= 0 && info.flags & (PRESENT | REDRAW | REPEAT) == PRESENT && info.target_time != 0
    }

    pub fn wants_frame(flags: u64) -> bool {
        flags & sys::MPV_RENDER_UPDATE_FRAME != 0
    }

    /// Renders into `texture` (an `ID3D11Texture2D*` on the context's device with the render-target
    /// bind flag). Blocks until the frame's display time unless `block` is false.
    pub fn render_d3d11(&self, texture: *mut c_void, block: bool) -> Result<()> {
        let mut fbo = sys::mpv_d3d11_fbo { tex: texture };
        let mut block_flag: c_int = block as c_int;
        let mut params = [
            mpv_render_param {
                type_: sys::MPV_RENDER_PARAM_D3D11_FBO,
                data: (&mut fbo as *mut sys::mpv_d3d11_fbo).cast(),
            },
            mpv_render_param {
                type_: sys::MPV_RENDER_PARAM_BLOCK_FOR_TARGET_TIME,
                data: (&mut block_flag as *mut c_int).cast(),
            },
            mpv_render_param {
                type_: sys::MPV_RENDER_PARAM_INVALID,
                data: std::ptr::null_mut(),
            },
        ];
        // SAFETY: valid context and a terminated parameter list alive for the call.
        let code = unsafe { (self.handle.api().mpv_render_context_render)(self.raw, params.as_mut_ptr()) };
        check(&self.handle, code)
    }

    /// Consumes a frame without drawing it (the window is hidden); timing continues.
    pub fn render_skip(&self) -> Result<()> {
        let mut skip: c_int = 1;
        let mut params = [
            mpv_render_param {
                type_: sys::MPV_RENDER_PARAM_SKIP_RENDERING,
                data: (&mut skip as *mut c_int).cast(),
            },
            mpv_render_param {
                type_: sys::MPV_RENDER_PARAM_INVALID,
                data: std::ptr::null_mut(),
            },
        ];
        // SAFETY: valid context and parameter list.
        let code = unsafe { (self.handle.api().mpv_render_context_render)(self.raw, params.as_mut_ptr()) };
        check(&self.handle, code)
    }

    /// Software rendering into `pixels` (`stride` bytes per row, `format` such as "bgr0").
    pub fn render_sw(
        &self,
        width: i32,
        height: i32,
        format: &str,
        stride: usize,
        pixels: &mut [u8],
    ) -> Result<()> {
        assert!(
            pixels.len() >= stride * height.max(0) as usize,
            "pixel buffer too small"
        );
        let mut size: [c_int; 2] = [width, height];
        let fmt = CString::new(format).expect("format has no NUL");
        let mut stride_v: usize = stride;
        let mut block_flag: c_int = 0;
        let mut params = [
            mpv_render_param {
                type_: sys::MPV_RENDER_PARAM_SW_SIZE,
                data: size.as_mut_ptr().cast(),
            },
            mpv_render_param {
                type_: sys::MPV_RENDER_PARAM_SW_FORMAT,
                data: fmt.as_ptr() as *mut c_void,
            },
            mpv_render_param {
                type_: sys::MPV_RENDER_PARAM_SW_STRIDE,
                data: (&mut stride_v as *mut usize).cast(),
            },
            mpv_render_param {
                type_: sys::MPV_RENDER_PARAM_SW_POINTER,
                data: pixels.as_mut_ptr().cast(),
            },
            mpv_render_param {
                type_: sys::MPV_RENDER_PARAM_BLOCK_FOR_TARGET_TIME,
                data: (&mut block_flag as *mut c_int).cast(),
            },
            mpv_render_param {
                type_: sys::MPV_RENDER_PARAM_INVALID,
                data: std::ptr::null_mut(),
            },
        ];
        // SAFETY: valid context; the buffer is large enough for `height` rows of `stride` bytes.
        let code = unsafe { (self.handle.api().mpv_render_context_render)(self.raw, params.as_mut_ptr()) };
        check(&self.handle, code)
    }

    pub fn report_swap(&self) {
        // SAFETY: valid context.
        unsafe { (self.handle.api().mpv_render_context_report_swap)(self.raw) }
    }
}

impl Drop for RenderContext {
    fn drop(&mut self) {
        // SAFETY: freed once, before the core (this struct holds a clone of the handle).
        unsafe { (self.handle.api().mpv_render_context_free)(self.raw) };
    }
}
