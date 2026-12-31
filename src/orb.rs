use super::*;
use std::sync::atomic::{AtomicIsize, AtomicUsize};
use windows::core::BOOL;
static OWNER: AtomicIsize = AtomicIsize::new(0);
static PHASE: AtomicUsize = AtomicUsize::new(0);
static VOLUME: AtomicUsize = AtomicUsize::new(0);
static ORB: AtomicIsize = AtomicIsize::new(0);
static ALPHA: AtomicUsize = AtomicUsize::new(0);
pub const SHOW: u32 = WM_APP + 46;
pub fn init(h: HWND) {
    OWNER.store(h.0 as isize, Ordering::Relaxed)
}
pub fn level(v: f32) {
    VOLUME.store((v.clamp(0., 1.) * 100.) as usize, Ordering::Relaxed)
}
pub fn phase(p: usize) {
    PHASE.store(p, Ordering::Relaxed);
    level(0.);
    let id = OWNER.load(Ordering::Relaxed);
    if id != 0 {
        unsafe {
            let _ = PostMessageW(Some(HWND(id as _)), SHOW, WPARAM(0), LPARAM(0));
        }
    }
}
unsafe extern "system" fn find(mon: HMONITOR, _: HDC, _: *mut RECT, l: LPARAM) -> BOOL {
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if GetMonitorInfoW(mon, &mut info).as_bool() && info.dwFlags & 1 == 0 {
        *(l.0 as *mut RECT) = info.rcMonitor;
        return BOOL(0);
    }
    BOOL(1)
}
pub unsafe fn show() {
    if PHASE.load(Ordering::Relaxed) == 0 || ORB.load(Ordering::Relaxed) != 0 {
        return;
    }
    let mut r = RECT::default();
    let _ = EnumDisplayMonitors(None, None, Some(find), LPARAM(&mut r as *mut RECT as isize));
    if r.right <= r.left {
        return;
    }
    let Ok(module) = GetModuleHandleW(None) else {
        return;
    };
    let class = WNDCLASSW {
        lpfnWndProc: Some(proc),
        hInstance: module.into(),
        lpszClassName: w!("GlowReactor"),
        ..Default::default()
    };
    RegisterClassW(&class);
    if let Ok(h) = CreateWindowExW(
        WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
        class.lpszClassName,
        w!("GlowTray Reactor"),
        WS_POPUP,
        r.left,
        r.top,
        r.right - r.left,
        r.bottom - r.top,
        None,
        None,
        Some(class.hInstance),
        None,
    ) {
        ORB.store(h.0 as isize, Ordering::Relaxed);
        ALPHA.store(0, Ordering::Relaxed);
        let _ = SetLayeredWindowAttributes(h, COLORREF(0), 0, LWA_ALPHA);
        let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
        SetTimer(Some(h), 8, 33, None);
    }
}
unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_NCHITTEST => return LRESULT(HTTRANSPARENT as i32 as isize),
        WM_ERASEBKGND => return LRESULT(1),
        WM_DISPLAYCHANGE => {
            let _ = DestroyWindow(h);
        }
        WM_DESTROY => {
            ORB.store(0, Ordering::Relaxed);
        }
        WM_TIMER => {
            let a = ALPHA.load(Ordering::Relaxed);
            let next = if PHASE.load(Ordering::Relaxed) == 0 {
                a.saturating_sub(24)
            } else {
                (a + 22).min(215)
            };
            if next == 0 {
                let _ = DestroyWindow(h);
            } else {
                if next != a {
                    ALPHA.store(next, Ordering::Relaxed);
                    let _ = SetLayeredWindowAttributes(h, COLORREF(0), next as u8, LWA_ALPHA);
                }
                let _ = InvalidateRect(Some(h), None, false);
            }
        }
        WM_PAINT => paint(h),
        _ => return DefWindowProcW(h, m, w, l),
    }
    LRESULT(0)
}
unsafe fn paint(h: HWND) {
    let mut ps = PAINTSTRUCT::default();
    let out = BeginPaint(h, &mut ps);
    let mut r = RECT::default();
    let _ = GetClientRect(h, &mut r);
    let d = CreateCompatibleDC(Some(out));
    let bmp = CreateCompatibleBitmap(out, r.right, r.bottom);
    let old = SelectObject(d, bmp.into());
    let _ = FillRect(d, &r, HBRUSH(GetStockObject(BLACK_BRUSH).0));
    let _ = SetViewportOrgEx(d, r.right / 2, r.bottom / 2, None);
    SelectObject(d, GetStockObject(DC_BRUSH));
    SelectObject(d, GetStockObject(NULL_PEN));
    let dot = |x: i32, y: i32, r: i32, c: u32| {
        SetDCBrushColor(d, COLORREF(swap(c)));
        let _ = Ellipse(d, x - r, y - r, x + r, y + r);
    };
    static START: OnceLock<Instant> = OnceLock::new();
    let t = START.get_or_init(Instant::now).elapsed().as_secs_f32();
    let stage = PHASE.load(Ordering::Relaxed);
    let amp = if stage == 3 {
        VOLUME.load(Ordering::Relaxed) as f32 / 100.
    } else {
        VOLUME.load(Ordering::Relaxed) as f32 / 100.
    };
    let radius = 110. + amp * 27. + 5. * (3. * t).sin();
    for i in (1..=142).rev() {
        let v = (1. - i as f32 / 143.).powi(3);
        dot(0, 0, i * 2, ((v * 104.) as u32) << 8 | (v * 240.) as u32)
    }
    SelectObject(d, GetStockObject(NULL_BRUSH));
    let pos = |r: f32, a: f32| ((r * a.cos()) as i32, (r * a.sin()) as i32);
    for i in 0..12 {
        let r = [262, 241, 228, 211, 201, 194, 184, 170, 162, 151, 145, 139][i];
        let pen = CreatePen(
            PS_SOLID,
            [1, 2, 1, 6, 1, 2, 1, 4, 1, 2, 3, 1][i],
            COLORREF(swap(
                [0x064369, 0x007ade, 0x0f4971, 0x00edff, 0x2774f3, 0x0068ab][i % 6],
            )),
        );
        let last = SelectObject(d, pen.into());
        let n = [12, 4, 48, 3, 6, 24][i % 6];
        for j in 0..n {
            let angle = (if i % 2 == 0 { 1. } else { -1. })
                * t
                * (0.14 + i as f32 * 0.04)
                * if stage == 2 { 2.6 } else { 1. }
                + 6.283185 * j as f32 / n as f32;
            let (x, y) = pos(r as f32, angle);
            let (a, b) = pos(r as f32, angle - 4.4 / n as f32);
            let _ = Arc(d, -r, -r, r, r, x, y, a, b);
        }
        SelectObject(d, last);
        let _ = DeleteObject(pen.into());
    }
    SelectObject(d, GetStockObject(DC_BRUSH));
    for i in 0..180 {
        let a = i as f32 * 6.283185 / 180.;
        let (x, y) = pos(218., a);
        dot(x, y, if i % 5 == 0 { 3 } else { 1 }, 0x50dfff);
    }
    for i in 0..320 {
        let f = i as f32;
        let a = f * 2.4 + t * (0.12 + f % 7. * 0.018);
        let (x, y) = pos(142. + (f * 67. + t * 18.) % 200., a);
        dot(
            x,
            y,
            if i % 12 == 0 { 2 } else { 1 },
            if i % 7 == 0 { 0xa8ffff } else { 0x057abc },
        )
    }
    for i in (1..=100).rev() {
        let v = 1. - i as f32 / 100.;
        dot(
            0,
            0,
            (radius * i as f32 / 100.) as i32,
            ((v.powi(3) * 255.) as u32) << 16 | ((48. + v * 207.) as u32) << 8 | 255,
        );
    }
    for i in 0..36 {
        let lat = (i as f32 - 17.5) * 0.083;
        let r = radius * lat.cos();
        for j in 0..96 {
            let a = j as f32 * 0.06545 + t + lat;
            let x = r * a.cos();
            let z = r * a.sin();
            let y = radius * lat.sin();
            let b = 0.38 * (t * 0.7).cos();
            let yy = y * b.cos() - z * b.sin();
            let depth = z * b.cos() + y * b.sin();
            if depth > 0. {
                dot(
                    (x * 0.94 - yy * 0.34) as i32,
                    (x * 0.34 + yy * 0.94) as i32,
                    if j % 6 == 0 { 2 } else { 1 },
                    if i % 3 == 0 { 0xffffff } else { 0x65faff },
                )
            }
        }
    }
    let f = CreateFontW(
        -22,
        0,
        0,
        0,
        600,
        0,
        0,
        0,
        DEFAULT_CHARSET,
        OUT_DEFAULT_PRECIS,
        CLIP_DEFAULT_PRECIS,
        ANTIALIASED_QUALITY,
        0,
        w!("Bahnschrift"),
    );
    let prev = SelectObject(d, f.into());
    SetTextAlign(d, TA_CENTER);
    SetBkMode(d, TRANSPARENT);
    SetTextColor(d, COLORREF(swap(0x83eaff)));
    let title = match stage {
        1 => "L I S T E N I N G",
        2 => "P R O C E S S I N G",
        3 => "J A R V I S",
        _ => "",
    };
    let _ = TextOutW(d, 0, 286, &title.encode_utf16().collect::<Vec<_>>());
    SelectObject(d, prev);
    let _ = DeleteObject(f.into());
    let _ = SetViewportOrgEx(d, 0, 0, None);
    let _ = BitBlt(out, 0, 0, r.right, r.bottom, Some(d), 0, 0, SRCCOPY);
    SelectObject(d, old);
    let _ = DeleteObject(bmp.into());
    let _ = DeleteDC(d);
    let _ = EndPaint(h, &ps);
}
