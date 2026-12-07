//! The taskbar thumbnail toolbar: previous, play/pause, next (plans/03-platform-release.md §3). Made after the
//! taskbar announces the button and the start-up work is done; clicks arrive as `WM_COMMAND` / `THBN_CLICKED`.

use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_FEATURE_LEVEL_DEFAULT,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_DEFAULT, D2D1_RENDER_TARGET_USAGE_NONE,
    D2D1CreateFactory, ID2D1Factory,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWriteCreateFactory, IDWriteFactory,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS,
    DeleteDC, DeleteObject, HGDIOBJ, SelectObject,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::UI::Shell::{
    ITaskbarList3, THB_FLAGS, THB_ICON, THB_TOOLTIP, THBF_ENABLED, THUMBBUTTON, TaskbarList,
};
use windows::Win32::UI::WindowsAndMessaging::{CreateIconIndirect, HICON, ICONINFO};
use windows::core::w;

use crate::ui::glyph;

pub const ID_PREV: u32 = 1;
pub const ID_PLAY: u32 = 2;
pub const ID_NEXT: u32 = 3;

pub struct Taskbar {
    list: ITaskbarList3,
    play: HICON,
    pause: HICON,
    shown: Option<bool>,
}

/// A white glyph from the interface's icon font as a 32-bit icon with alpha.
fn glyph_icon(ch: char, size: u32) -> Option<HICON> {
    // SAFETY: a memory DC with a DIB section, drawn by a Direct2D DC render target and released in order.
    unsafe {
        let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).ok()?;
        let props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            usage: D2D1_RENDER_TARGET_USAGE_NONE,
            minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
        };
        let rt = factory.CreateDCRenderTarget(&props).ok()?;
        let dc = CreateCompatibleDC(None);
        let bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size as i32,
                biHeight: -(size as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let dib = CreateDIBSection(Some(dc), &bi, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
        let old = SelectObject(dc, HGDIOBJ(dib.0));
        let r = RECT {
            left: 0,
            top: 0,
            right: size as i32,
            bottom: size as i32,
        };
        let mut ok = rt.BindDC(dc, &r).is_ok();
        if ok {
            let dwrite: Option<IDWriteFactory> = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok();
            let fmt = dwrite.and_then(|f| {
                f.CreateTextFormat(
                    w!("Segoe Fluent Icons"),
                    None,
                    DWRITE_FONT_WEIGHT_NORMAL,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    size as f32 * 0.8,
                    w!("en-us"),
                )
                .ok()
            });
            let white = D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 1.0,
            };
            match (fmt, rt.CreateSolidColorBrush(&white, None)) {
                (Some(fmt), Ok(brush)) => {
                    let _ = fmt.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
                    let _ = fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
                    rt.BeginDraw();
                    rt.Clear(Some(&D2D1_COLOR_F::default()));
                    let text: Vec<u16> = ch.to_string().encode_utf16().collect();
                    let rect = D2D_RECT_F {
                        left: 0.0,
                        top: 0.0,
                        right: size as f32,
                        bottom: size as f32,
                    };
                    rt.DrawText(
                        &text,
                        &fmt,
                        &rect,
                        &brush,
                        D2D1_DRAW_TEXT_OPTIONS_NONE,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );
                    ok = rt.EndDraw(None, None).is_ok();
                }
                _ => ok = false,
            }
        }
        if ok {
            // Premultiplied white becomes straight white with the same alpha, which icons expect.
            let px = std::slice::from_raw_parts_mut(bits as *mut u8, (size * size * 4) as usize);
            for p in px.chunks_exact_mut(4) {
                if p[3] > 0 {
                    p[0] = 255;
                    p[1] = 255;
                    p[2] = 255;
                }
            }
        }
        SelectObject(dc, old);
        let _ = DeleteDC(dc);
        let icon = if ok {
            let mask = CreateBitmap(size as i32, size as i32, 1, 1, None);
            let info = ICONINFO {
                fIcon: true.into(),
                xHotspot: 0,
                yHotspot: 0,
                hbmMask: mask,
                hbmColor: dib,
            };
            let icon = CreateIconIndirect(&info).ok();
            let _ = DeleteObject(HGDIOBJ(mask.0));
            icon
        } else {
            None
        };
        let _ = DeleteObject(HGDIOBJ(dib.0));
        icon
    }
}

fn tip(text: &str) -> [u16; 260] {
    let mut out = [0u16; 260];
    for (i, c) in text.encode_utf16().take(259).enumerate() {
        out[i] = c;
    }
    out
}

impl Taskbar {
    /// Adds the three buttons. COM must be initialised on this thread.
    pub fn new(hwnd: HWND, icon_size: u32) -> Option<Taskbar> {
        // SAFETY: COM calls on the UI thread.
        unsafe {
            let list: ITaskbarList3 = CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER).ok()?;
            list.HrInit().ok()?;
            let prev = glyph_icon(glyph::PREV, icon_size)?;
            let play = glyph_icon(glyph::PLAY, icon_size)?;
            let pause = glyph_icon(glyph::PAUSE, icon_size)?;
            let next = glyph_icon(glyph::NEXT, icon_size)?;
            let button = |id: u32, icon: HICON, text: &str| THUMBBUTTON {
                dwMask: THB_ICON | THB_TOOLTIP | THB_FLAGS,
                iId: id,
                iBitmap: 0,
                hIcon: icon,
                szTip: tip(text),
                dwFlags: THBF_ENABLED,
            };
            let buttons = [
                button(ID_PREV, prev, "Previous"),
                button(ID_PLAY, play, "Play"),
                button(ID_NEXT, next, "Next"),
            ];
            list.ThumbBarAddButtons(hwnd, &buttons).ok()?;
            Some(Taskbar {
                list,
                play,
                pause,
                shown: None,
            })
        }
    }

    /// Shows pause while playing, play otherwise.
    pub fn update(&mut self, hwnd: HWND, playing: bool) {
        if self.shown == Some(playing) {
            return;
        }
        self.shown = Some(playing);
        let b = THUMBBUTTON {
            dwMask: THB_ICON | THB_TOOLTIP | THB_FLAGS,
            iId: ID_PLAY,
            iBitmap: 0,
            hIcon: if playing { self.pause } else { self.play },
            szTip: tip(if playing { "Pause" } else { "Play" }),
            dwFlags: THBF_ENABLED,
        };
        // SAFETY: COM call on the UI thread.
        let _ = unsafe { self.list.ThumbBarUpdateButtons(hwnd, &[b]) };
    }
}
