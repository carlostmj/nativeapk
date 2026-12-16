#![allow(non_camel_case_types, non_snake_case)]

use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};

use na_packager::StubManifest;
use na_runtime::{
    gl_attach_window, gl_begin_frame, gl_detach_window, gl_end_frame, gl_render_frame,
    push_key_event, push_motion_event, DalvikSession, KeyAction, MotionAction,
};

use crate::mode::StubRenderMode;

type HWND = *mut c_void;
type HINSTANCE = *mut c_void;
type HICON = *mut c_void;
type HCURSOR = *mut c_void;
type HBRUSH = *mut c_void;
type HMENU = *mut c_void;
type HDC = *mut c_void;
type HFONT = *mut c_void;
type HGDIOBJ = *mut c_void;
type LRESULT = isize;
type WPARAM = usize;
type LPARAM = isize;
type UINT = u32;
type DWORD = u32;
type BOOL = i32;
type ATOM = u16;
type COLORREF = u32;

const WS_OVERLAPPEDWINDOW: DWORD = 0x00CF_0000;
const WS_VISIBLE: DWORD = 0x1000_0000;
const CW_USEDEFAULT: i32 = 0x8000_0000u32 as i32;
const SW_SHOW: i32 = 5;
const WM_DESTROY: UINT = 0x0002;
const WM_PAINT: UINT = 0x000F;
const WM_KEYDOWN: UINT = 0x0100;
const WM_KEYUP: UINT = 0x0101;
const WM_MOUSEMOVE: UINT = 0x0200;
const WM_LBUTTONDOWN: UINT = 0x0201;
const WM_LBUTTONUP: UINT = 0x0202;
const VK_ESCAPE: WPARAM = 0x1B;
const IDC_ARROW: *const u16 = 32512 as *const u16;
const TRANSPARENT: i32 = 1;
const DT_LEFT: UINT = 0x0000;
const DT_WORDBREAK: UINT = 0x0010;
const FW_BOLD: i32 = 700;
const FW_NORMAL: i32 = 400;
const DEFAULT_CHARSET: DWORD = 1;
const CLEARTYPE_QUALITY: DWORD = 5;
const GWLP_USERDATA: i32 = -21;
const WM_ERASEBKGND: UINT = 0x0014;
const WM_NCCREATE: UINT = 0x0081;
const PM_REMOVE: UINT = 0x0001;
const WM_QUIT: UINT = 0x0012;
const ATTACH_PARENT_PROCESS: DWORD = 0xFFFF_FFFF;

#[repr(C)]
struct WNDCLASSEXW {
    cbSize: UINT,
    style: UINT,
    lpfnWndProc: Option<unsafe extern "system" fn(HWND, UINT, WPARAM, LPARAM) -> LRESULT>,
    cbClsExtra: i32,
    cbWndExtra: i32,
    hInstance: HINSTANCE,
    hIcon: HICON,
    hCursor: HCURSOR,
    hbrBackground: HBRUSH,
    lpszMenuName: *const u16,
    lpszClassName: *const u16,
    hIconSm: HICON,
}

#[repr(C)]
struct CREATESTRUCTW {
    lpCreateParams: *mut c_void,
    hInstance: HINSTANCE,
    hMenu: HMENU,
    hwndParent: HWND,
    cy: i32,
    cx: i32,
    y: i32,
    x: i32,
    style: i32,
    lpszName: *const u16,
    lpszClass: *const u16,
    dwExStyle: DWORD,
}

#[repr(C)]
struct RECT {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[repr(C)]
struct PAINTSTRUCT {
    hdc: HDC,
    fErase: BOOL,
    rcPaint: RECT,
    fRestore: BOOL,
    fIncUpdate: BOOL,
    rgbReserved: [u8; 32],
}

#[repr(C)]
struct POINT {
    x: i32,
    y: i32,
}

#[repr(C)]
struct MSG {
    hwnd: HWND,
    message: UINT,
    wParam: WPARAM,
    lParam: LPARAM,
    time: DWORD,
    pt: POINT,
}

#[link(name = "kernel32")]
extern "system" {
    fn GetModuleHandleW(lpModuleName: *const u16) -> HINSTANCE;
    fn AttachConsole(dwProcessId: DWORD) -> BOOL;
    fn Sleep(dwMilliseconds: DWORD);
}

#[link(name = "user32")]
extern "system" {
    fn RegisterClassExW(lpwcx: *const WNDCLASSEXW) -> ATOM;
    fn CreateWindowExW(
        dwExStyle: DWORD,
        lpClassName: *const u16,
        lpWindowName: *const u16,
        dwStyle: DWORD,
        X: i32,
        Y: i32,
        nWidth: i32,
        nHeight: i32,
        hWndParent: HWND,
        hMenu: HMENU,
        hInstance: HINSTANCE,
        lpParam: *mut c_void,
    ) -> HWND;
    fn ShowWindow(hWnd: HWND, nCmdShow: i32) -> BOOL;
    fn UpdateWindow(hWnd: HWND) -> BOOL;
    fn GetMessageW(lpMsg: *mut MSG, hWnd: HWND, wMsgFilterMin: UINT, wMsgFilterMax: UINT) -> BOOL;
    fn PeekMessageW(
        lpMsg: *mut MSG,
        hWnd: HWND,
        wMsgFilterMin: UINT,
        wMsgFilterMax: UINT,
        wRemoveMsg: UINT,
    ) -> BOOL;
    fn TranslateMessage(lpMsg: *const MSG) -> BOOL;
    fn DispatchMessageW(lpMsg: *const MSG) -> LRESULT;
    fn DefWindowProcW(hWnd: HWND, Msg: UINT, wParam: WPARAM, lParam: LPARAM) -> LRESULT;
    fn PostQuitMessage(nExitCode: i32);
    fn LoadCursorW(hInstance: HINSTANCE, lpCursorName: *const u16) -> HCURSOR;
    fn BeginPaint(hWnd: HWND, lpPaint: *mut PAINTSTRUCT) -> HDC;
    fn EndPaint(hWnd: HWND, lpPaint: *const PAINTSTRUCT) -> BOOL;
    fn GetClientRect(hWnd: HWND, lpRect: *mut RECT) -> BOOL;
    fn FillRect(hDC: HDC, lprc: *const RECT, hbr: HBRUSH) -> i32;
    fn DrawTextW(
        hdc: HDC,
        lpchText: *const u16,
        cchText: i32,
        lprc: *mut RECT,
        format: UINT,
    ) -> i32;
    fn SetWindowLongPtrW(hWnd: HWND, nIndex: i32, dwNewLong: isize) -> isize;
    fn GetWindowLongPtrW(hWnd: HWND, nIndex: i32) -> isize;
}

#[link(name = "gdi32")]
extern "system" {
    fn CreateSolidBrush(color: COLORREF) -> HBRUSH;
    fn DeleteObject(ho: HGDIOBJ) -> BOOL;
    fn SetBkMode(hdc: HDC, mode: i32) -> i32;
    fn SetTextColor(hdc: HDC, color: COLORREF) -> COLORREF;
    fn SelectObject(hdc: HDC, h: HGDIOBJ) -> HGDIOBJ;
    fn CreateFontW(
        cHeight: i32,
        cWidth: i32,
        cEscapement: i32,
        cOrientation: i32,
        cWeight: i32,
        bItalic: DWORD,
        bUnderline: DWORD,
        bStrikeOut: DWORD,
        iCharSet: DWORD,
        iOutPrecision: DWORD,
        iClipPrecision: DWORD,
        iQuality: DWORD,
        iPitchAndFamily: DWORD,
        pszFaceName: *const u16,
    ) -> HFONT;
}

const fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn attach_parent_console() {
    unsafe {
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

pub struct WindowData {
    pub manifest: StubManifest,
    pub vm_summary: String,
    pub render_mode: StubRenderMode,
}

pub fn show_app_window(
    manifest: &StubManifest,
    vm_summary: &str,
    render_mode: StubRenderMode,
    mut session: Option<DalvikSession>,
) -> Result<(), String> {
    unsafe {
        let hinstance = GetModuleHandleW(null());
        let class_name = to_wide("NativeAPKStubWindow");
        let bg_brush = CreateSolidBrush(rgb(18, 22, 31));

        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as UINT,
            style: 0x0003,
            lpfnWndProc: Some(wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: null_mut(),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: bg_brush,
            lpszMenuName: null(),
            lpszClassName: class_name.as_ptr(),
            hIconSm: null_mut(),
        };

        if RegisterClassExW(&wc) == 0 {
            DeleteObject(bg_brush);
            return Err("falha ao registrar classe de janela Win32".into());
        }

        let title_suffix = match render_mode {
            StubRenderMode::CardGdi => "NativeAPK",
            StubRenderMode::OpenGlSurface => "NativeAPK [OpenGL Hardware]",
        };
        let title = to_wide(&format!("{} — {title_suffix}", manifest.app_name));
        let data_ptr = Box::into_raw(Box::new(WindowData {
            manifest: manifest.clone(),
            vm_summary: vm_summary.to_string(),
            render_mode,
        }));

        let hwnd = CreateWindowExW(
            0,
            class_name.as_ptr(),
            title.as_ptr(),
            WS_OVERLAPPEDWINDOW | WS_VISIBLE,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            820,
            540,
            null_mut(),
            null_mut(),
            hinstance,
            data_ptr.cast(),
        );

        if hwnd.is_null() {
            drop(Box::from_raw(data_ptr));
            DeleteObject(bg_brush);
            return Err("falha ao criar janela Win32".into());
        }

        ShowWindow(hwnd, SW_SHOW);
        UpdateWindow(hwnd);

        let gl_attached = if render_mode == StubRenderMode::OpenGlSurface {
            gl_attach_window(hwnd)
        } else {
            false
        };

        let mut msg: MSG = zeroed();
        if gl_attached {
            let mut client: RECT = zeroed();
            GetClientRect(hwnd, &mut client);
            let mut app_drives_gl = false;
            if let Some(ref mut sess) = session {
                if sess.has_gl_renderer() {
                    gl_begin_frame(client.right - client.left, client.bottom - client.top);
                    let _ = sess.step_gl_surface_created(
                        client.right - client.left,
                        client.bottom - client.top,
                    );
                    app_drives_gl = sess.gl_draw_calls() > 0;
                }
            }

            let mut phase = 0.0f32;
            'gl_loop: loop {
                while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                    if msg.message == WM_QUIT {
                        break 'gl_loop;
                    }
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                GetClientRect(hwnd, &mut client);
                let w = client.right - client.left;
                let h = client.bottom - client.top;
                if app_drives_gl {
                    if let Some(ref mut sess) = session {
                        gl_begin_frame(w, h);
                        if sess.step_gl_draw_frame().is_err() {
                            app_drives_gl = false;
                            gl_render_frame(w, h, phase);
                        } else {
                            gl_end_frame();
                        }
                    }
                } else {
                    gl_render_frame(w, h, phase);
                }
                phase += 0.035;
                Sleep(16);
            }
            gl_detach_window();
        } else {
            while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }

        DeleteObject(bg_brush);
        Ok(())
    }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: UINT,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_NCCREATE => {
            let cs = &*(lparam as *const CREATESTRUCTW);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_KEYDOWN if wparam == VK_ESCAPE => {
            PostQuitMessage(0);
            0
        }
        WM_KEYDOWN => {
            push_key_event(KeyAction::Down, wparam as i32);
            0
        }
        WM_KEYUP => {
            push_key_event(KeyAction::Up, wparam as i32);
            0
        }
        WM_LBUTTONDOWN => {
            let x = (lparam as i16) as f32;
            let y = ((lparam >> 16) as i16) as f32;
            push_motion_event(MotionAction::Down, x, y, 0);
            0
        }
        WM_LBUTTONUP => {
            let x = (lparam as i16) as f32;
            let y = ((lparam >> 16) as i16) as f32;
            push_motion_event(MotionAction::Up, x, y, 0);
            0
        }
        WM_MOUSEMOVE if (wparam & 1) != 0 => {
            let x = (lparam as i16) as f32;
            let y = ((lparam >> 16) as i16) as f32;
            push_motion_event(MotionAction::Move, x, y, 0);
            0
        }
        WM_ERASEBKGND => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const WindowData;
            if !ptr.is_null() && (*ptr).render_mode == StubRenderMode::OpenGlSurface {
                1
            } else {
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
        }
        WM_PAINT => paint_window(hwnd),
        WM_DESTROY => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut WindowData;
            if !ptr.is_null() {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                drop(Box::from_raw(ptr));
            }
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe fn paint_window(hwnd: HWND) -> LRESULT {
    let mut ps: PAINTSTRUCT = zeroed();
    let hdc = BeginPaint(hwnd, &mut ps);
    let mut client: RECT = zeroed();
    GetClientRect(hwnd, &mut client);

    let bg = CreateSolidBrush(rgb(18, 22, 31));
    FillRect(hdc, &client, bg);
    DeleteObject(bg);

    let card_rect = RECT {
        left: 32,
        top: 28,
        right: (client.right - 32).max(120),
        bottom: (client.bottom - 28).max(120),
    };
    let card_brush = CreateSolidBrush(rgb(28, 34, 48));
    FillRect(hdc, &card_rect, card_brush);
    DeleteObject(card_brush);

    SetBkMode(hdc, TRANSPARENT);

    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const WindowData;
    if !ptr.is_null() {
        draw_manifest_card(hdc, &*ptr, &card_rect);
    }

    EndPaint(hwnd, &ps);
    0
}

unsafe fn draw_manifest_card(hdc: HDC, data: &WindowData, card_rect: &RECT) {
    let m = &data.manifest;
    let font_face = to_wide("Segoe UI");
    let title_font = CreateFontW(
        30, 0, 0, 0, FW_BOLD, 0, 0, 0, DEFAULT_CHARSET, 0, 0, CLEARTYPE_QUALITY, 0,
        font_face.as_ptr(),
    );
    let body_font = CreateFontW(
        19, 0, 0, 0, FW_NORMAL, 0, 0, 0, DEFAULT_CHARSET, 0, 0, CLEARTYPE_QUALITY, 0,
        font_face.as_ptr(),
    );

    let old_font = SelectObject(hdc, title_font);
    SetTextColor(hdc, rgb(240, 246, 252));
    let mut title_rc = RECT {
        left: 56,
        top: 52,
        right: card_rect.right - 24,
        bottom: 100,
    };
    let title_w = to_wide(&m.app_name);
    DrawTextW(hdc, title_w.as_ptr(), -1, &mut title_rc, DT_LEFT);

    SelectObject(hdc, body_font);
    SetTextColor(hdc, rgb(147, 197, 253));
    let mut sub_rc = RECT {
        left: 56,
        top: 96,
        right: card_rect.right - 24,
        bottom: 130,
    };
    let sub_w = to_wide(&format!(
        "Package: {}   |   Versão: {}",
        m.package_name, m.version_name
    ));
    DrawTextW(hdc, sub_w.as_ptr(), -1, &mut sub_rc, DT_LEFT);

    SetTextColor(hdc, rgb(203, 213, 225));
    let details = format!(
        "MainActivity: {}\n\
         ABIs Nativas: {}\n\
         DEX: {}   |   Assets: {}   |   APK: {} bytes\n\n\
         {}\n\n\
         Pressione ESC ou feche a janela para sair.",
        m.main_activity, m.abis, m.dex_count, m.asset_count, m.apk_size, data.vm_summary
    );
    let mut body_rc = RECT {
        left: 56,
        top: 148,
        right: card_rect.right - 24,
        bottom: card_rect.bottom - 20,
    };
    let details_w = to_wide(&details);
    DrawTextW(
        hdc,
        details_w.as_ptr(),
        -1,
        &mut body_rc,
        DT_LEFT | DT_WORDBREAK,
    );

    SelectObject(hdc, old_font);
    DeleteObject(title_font);
    DeleteObject(body_font);
}
