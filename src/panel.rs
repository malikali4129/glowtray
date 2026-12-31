use super::*;
use std::sync::atomic::{AtomicI32, AtomicUsize};
const ROOM_COLORS: [u32; 9] = [
    0xffffff, 0xff8000, 0x9900ff, 0x0000ff, 0x00ff00, 0xff0000, 0x00ffff, 0xff0088, 0xffff00,
];
const W: i32 = 960;
const H: i32 = 546;
const RED: u32 = 0xff3853;
const WHITE: u32 = 0xf1f5ff;
const DIM: u32 = 0xa0acc1;
const EDGE: &[(i32, i32)] = &[
    (0, 82),
    (33, 49),
    (244, 49),
    (272, 21),
    (340, 21),
    (361, 0),
    (599, 0),
    (620, 21),
    (688, 21),
    (716, 49),
    (927, 49),
    (960, 82),
    (960, 395),
    (936, 419),
    (936, 487),
    (908, 515),
    (684, 515),
    (653, 546),
    (307, 546),
    (276, 515),
    (52, 515),
    (24, 487),
    (24, 419),
    (0, 395),
];
static SECTOR: AtomicUsize = AtomicUsize::new(999);
static HOVER: AtomicI32 = AtomicI32::new(0);
static DRAG: AtomicI32 = AtomicI32::new(0);
static KEYS: AtomicBool = AtomicBool::new(false);
static EDIT: AtomicUsize = AtomicUsize::new(99);
static FAILED: AtomicUsize = AtomicUsize::new(0);
const NAMES: [&str; 10] = [
    "Show / hide console",
    "Strip on / off",
    "Brightness up",
    "Brightness down",
    "Next strip effect",
    "Room on",
    "Room off",
    "Room toggle",
    "Next room mode",
    "Reset to white",
];
fn bindings() -> &'static Mutex<[u8; 10]> {
    static KEYS_FILE: OnceLock<Mutex<[u8; 10]>> = OnceLock::new();
    KEYS_FILE.get_or_init(|| {
        let mut k = *b"TBUDE  LNW";
        if let Ok(c) = room::config() {
            for (i, n) in ["on", "off", "toggle", "next_mode", "reset_white"]
                .iter()
                .enumerate()
            {
                if let Some(v) = c["hotkeys"][*n].as_str() {
                    k[5 + i] = v
                        .to_uppercase()
                        .strip_prefix("CTRL+ALT+")
                        .and_then(|s| s.as_bytes().first().copied())
                        .unwrap_or(b' ');
                }
            }
        }
        if let Ok(v) = fs::read(path().with_file_name("keys.txt")) {
            if v.len() == 10 {
                k.copy_from_slice(&v)
            }
        }
        Mutex::new(k)
    })
}
pub unsafe fn register(h: HWND) {
    let mut failed = 0;
    for i in 0..10 {
        let _ = UnregisterHotKey(Some(h), 200 + i);
    }
    for (i, &key) in bindings().lock().unwrap().iter().enumerate() {
        if key.is_ascii_alphanumeric()
            && RegisterHotKey(
                Some(h),
                200 + i as i32,
                MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
                key as u32,
            )
            .is_err()
        {
            failed |= 1 << i
        }
    }
    FAILED.store(failed, Ordering::Relaxed);
    HOTKEY_ERROR.store(failed != 0, Ordering::Relaxed);
}
fn polar(x: i32, r: f32, a: f32) -> (i32, i32) {
    let a = a.to_radians();
    (
        x + (a.sin() * r).round() as i32,
        249 - (a.cos() * r).round() as i32,
    )
}
fn angle(x: i32, y: i32) -> f32 {
    (x as f32).atan2(-y as f32).to_degrees().rem_euclid(360.)
}
fn mix(a: u32, b: u32, t: f32) -> u32 {
    let c =
        |n: u32| ((((a >> n) & 255) as f32 * (1. - t) + ((b >> n) & 255) as f32 * t) as u32) << n;
    c(0) | c(8) | c(16)
}
struct Canvas(HDC);
impl Canvas {
    unsafe fn poly(&self, pts: &[(i32, i32)], c: u32) {
        let p: Vec<_> = pts
            .iter()
            .map(|&(x, y)| POINT { x: x * 2, y: y * 2 })
            .collect();
        SetDCBrushColor(self.0, COLORREF(swap(c)));
        let _ = Polygon(self.0, &p);
    }
    unsafe fn rect(&self, x: i32, y: i32, w: i32, h: i32, c: u32) {
        SetDCBrushColor(self.0, COLORREF(swap(c)));
        let _ = Rectangle(self.0, x * 2, y * 2, (x + w) * 2, (y + h) * 2);
    }
    unsafe fn dot(&self, x: i32, y: i32, r: i32, c: u32) {
        SetDCBrushColor(self.0, COLORREF(swap(c)));
        let _ = Ellipse(self.0, (x - r) * 2, (y - r) * 2, (x + r) * 2, (y + r) * 2);
    }
    unsafe fn txt(&self, x: i32, y: i32, size: i32, c: u32, s: &str) {
        let f = CreateFontW(
            -size * 2,
            0,
            0,
            0,
            if size > 16 { 700 } else { 600 },
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            ANTIALIASED_QUALITY,
            0,
            if size >= 26 {
                w!("Bahnschrift")
            } else {
                w!("Segoe UI")
            },
        );
        let old = SelectObject(self.0, f.into());
        SetTextColor(self.0, COLORREF(swap(c)));
        let _ = TextOutW(self.0, x * 2, y * 2, &s.encode_utf16().collect::<Vec<_>>());
        SelectObject(self.0, old);
        let _ = DeleteObject(f.into());
    }
    unsafe fn btn(&self, id: i32, x: i32, y: i32, w: i32, h: i32, label: &str, on: bool) {
        let hover = HOVER.load(Ordering::Relaxed) == id;
        let plate = |d: i32, c| {
            self.poly(
                &[
                    (x + d, y + 6),
                    (x + 6, y + d),
                    (x + w - d, y + d),
                    (x + w - d, y + h - 6),
                    (x + w - 6, y + h - d),
                    (x + d, y + h - d),
                ],
                c,
            )
        };
        plate(
            0,
            if hover {
                WHITE
            } else if on {
                RED
            } else {
                0x414957
            },
        );
        plate(
            1,
            if hover {
                0x3c4657
            } else if on {
                0x511827
            } else {
                0x1c222d
            },
        );
        self.txt(
            x + w / 2,
            y + (h - 17) / 2,
            13,
            if hover || on { WHITE } else { 0xc6cfdf },
            label,
        );
    }
}
fn hit(x: i32, y: i32) -> i32 {
    if y < 91 && x >= 845 && y >= 49 {
        return if x >= 895 { 91 } else { 90 };
    }
    if KEYS.load(Ordering::Relaxed) && (502..537).contains(&y) && (336..624).contains(&x) {
        return 92;
    }
    if KEYS.load(Ordering::Relaxed) {
        if (154..414).contains(&y) && (96..864).contains(&x) {
            return 200 + (x - 96) / 384 * 5 + (y - 154) / 52;
        }
        return 0;
    }
    for (cx, id) in [(177, 60), (783, 61)] {
        let d = (x - cx).pow(2) + (y - 249).pow(2);
        if d < 126 * 126 {
            return if d < 79 * 79 {
                if id == 60 { 3 } else { 102 }
            } else {
                id
            };
        }
    }
    if (391..428).contains(&y) {
        for (a, b, id) in [
            (54, 130, 1),
            (137, 213, 2),
            (220, 300, 7),
            (659, 729, 100),
            (735, 805, 101),
            (811, 907, 104),
        ] {
            if (a..b).contains(&x) {
                return id;
            }
        }
    }
    if (340..620).contains(&x) {
        if (166..207).contains(&y) {
            return 62;
        }
        if (248..288).contains(&y) {
            return 10 + (x - 340) * 9 / 280;
        }
        if (330..408).contains(&y) {
            return [1, 4, 5, 6][((x - 340) / 140 + (y - 330) / 39 * 2) as usize];
        }
    }
    if (452..493).contains(&y) {
        if (60..298).contains(&x) {
            return 93;
        }
        if (660..902).contains(&x) {
            return 103;
        }
        if (506..616).contains(&x) {
            return 94;
        }
        if (344..500).contains(&x) {
            return 92;
        }
    }
    0
}
unsafe fn draw(c: &Canvas) {
    let (s, status) = {
        let a = app();
        (a.state, a.status)
    };
    let cfg = room::config().unwrap_or_default();
    let modes = cfg["modes"].as_array().cloned().unwrap_or_default();
    let idx = cfg["state"]["currentMode"].as_u64().unwrap_or(99) as usize;
    let off = cfg["state"]["power"] == "off";
    let hover = HOVER.load(Ordering::Relaxed);
    let preview = if hover == 61 {
        SECTOR.load(Ordering::Relaxed) * modes.len() / 360
    } else {
        999
    };
    c.rect(0, 0, W, H, 0x090b10);
    for (d, color) in [
        (0, 0x8994a6),
        (2, 0x292f39),
        (6, 0x424956),
        (8, 0x090c12),
        (12, 0x111620),
    ] {
        c.poly(
            &EDGE
                .iter()
                .map(|&(x, y)| {
                    (
                        x + if x < 480 { d } else { -d },
                        y + if y < 270 { d } else { -d },
                    )
                })
                .collect::<Vec<_>>(),
            color,
        );
    }
    for i in 0..22 {
        c.rect(12, 153 + 9 * i, 4, 6, RED);
        c.rect(944, 153 + 9 * i, 4, 6, RED);
    }
    for x in [34, 926] {
        for y in [87, 386] {
            c.dot(x, y, 6, 0x040509);
            c.dot(x, y, 4, 0x485061);
            c.rect(x - 3, y - 1, 6, 2, 0x131923)
        }
    }
    c.poly(
        &[
            (263, 51),
            (286, 28),
            (357, 28),
            (375, 10),
            (585, 10),
            (603, 28),
            (674, 28),
            (697, 51),
            (659, 89),
            (301, 89),
        ],
        0x303742,
    );
    c.poly(
        &[
            (270, 51),
            (288, 32),
            (359, 32),
            (377, 14),
            (583, 14),
            (601, 32),
            (672, 32),
            (690, 51),
            (657, 85),
            (303, 85),
        ],
        0x171d28,
    );
    for i in 0..3 {
        let x = 302 + i * 13;
        c.poly(&[(x, 62), (x + 12, 41), (x + 21, 41), (x + 9, 62)], RED);
        let x = 611 + i * 13;
        c.poly(&[(x, 41), (x + 12, 62), (x + 21, 62), (x + 9, 41)], RED);
    }
    c.txt(480, 31, 34, WHITE, "G L O W T R A Y");
    c.rect(359, 84, 242, 3, RED);
    c.txt(140, 68, 13, DIM, "01    /    BLUETOOTH");
    c.txt(769, 68, 13, DIM, "02    /    WI-FI");
    c.txt(869, 57, 23, if hover == 90 { RED } else { DIM }, "−");
    c.txt(911, 57, 23, if hover == 91 { RED } else { DIM }, "×");
    if KEYS.load(Ordering::Relaxed) {
        c.txt(480, 103, 26, WHITE, "GLOBAL SHORTCUTS");
        let k = *bindings().lock().unwrap();
        for i in 0..10 {
            let x = 96 + (i / 5) * 384;
            let y = 154 + i % 5 * 52;
            let j = i as usize;
            let edit = EDIT.load(Ordering::Relaxed) == j;
            c.txt(x + 96, y + 9, 15, WHITE, NAMES[j]);
            let label = if edit {
                "Press a key".into()
            } else if FAILED.load(Ordering::Relaxed) & (1 << i) != 0 {
                format!("{}  /  In use", k[j] as char)
            } else if k[j] == 32 {
                "Unassigned".into()
            } else {
                format!("Ctrl + Alt + {}", k[j] as char)
            };
            c.btn(200 + i, x + 194, y, 167, 37, &label, edit);
        }
        c.txt(480,435,15,DIM,"Select a shortcut, then press a letter or number.    Delete clears it.    Esc cancels.");
        c.txt(480, 467, 13, RED, "CHANGES SAVE AUTOMATICALLY");
    } else {
        for x in [177, 783] {
            let left = x == 177;
            let color = if left {
                s.color
            } else {
                ROOM_COLORS.get(idx).copied().unwrap_or(DIM)
            };
            for (r, v) in [
                (139, 0x06080d),
                (136, 0x353e4d),
                (134, 0x1b222d),
                (128, 0x080c13),
            ] {
                c.dot(x, 249, r, v)
            }
            for i in 0..120 {
                let (u, v) = polar(x, if i % 5 == 0 { 131. } else { 132. }, i as f32 * 3.);
                c.dot(
                    u,
                    v,
                    if i % 5 == 0 { 2 } else { 1 },
                    if i % 5 == 0 { WHITE } else { 0x7c8798 },
                );
            }
            for i in 0..720 {
                let a = i as f32 / 2.;
                let n = modes.len().max(1);
                let j = i * n / 720;
                let value = if left {
                    wheel((i * 1530 / 720) as u32)
                } else if i * n % 720 < 26 {
                    0x090c11
                } else {
                    ROOM_COLORS.get(j).copied().unwrap_or(DIM)
                };
                c.poly(
                    &[
                        polar(x, 121., a),
                        polar(x, 121., a + 1.),
                        polar(x, 94., a + 1.),
                        polar(x, 94., a),
                    ],
                    value,
                );
            }
            if !left {
                for j in 0..modes.len() {
                    let (xx, yy) = polar(x, 107., (j as f32 + 0.52) * 360. / modes.len() as f32);
                    let selected = j == idx && !off;
                    if j == preview || selected {
                        c.dot(xx, yy, 12, 0xffffff);
                        c.dot(xx, yy, 11, 0x0a101a);
                    }
                    if !selected && j == preview {
                        c.dot(xx, yy, 9, ROOM_COLORS.get(j).copied().unwrap_or(DIM));
                    }
                    c.txt(
                        xx,
                        yy - 9,
                        14,
                        if selected || matches!(j, 2 | 3) {
                            0xffffff
                        } else {
                            0x080a10
                        },
                        &(j + 1).to_string(),
                    );
                }
            } else {
                let [_, r, g, b] = color.to_be_bytes();
                let a = ((g as f32 - b as f32) * 1.732)
                    .atan2(2. * r as f32 - g as f32 - b as f32)
                    .to_degrees();
                let (xx, yy) = polar(x, 108., a);
                c.dot(xx, yy, 10, 0x090b11);
                c.dot(xx, yy, 7, WHITE);
                c.dot(xx, yy, 4, color);
            }
            c.dot(x, 249, 90, 0x424c5d);
            c.dot(x, 249, 88, 0x090c13);
            let active = if left { s.mode != Mode::Off } else { !off };
            for r in (1..=82).rev() {
                c.dot(
                    x,
                    249,
                    r,
                    mix(
                        0x101620,
                        color,
                        if active {
                            0.24 * (1. - r as f32 / 83.)
                        } else {
                            0.
                        },
                    ),
                )
            }
            c.txt(
                x,
                191,
                13,
                DIM,
                if left { "L E D   S T R I P" } else { "R O O M" },
            );
            let name = if let Some(p) = modes.get(preview) {
                p["name"].as_str().unwrap_or("Mode")
            } else if off {
                "Off"
            } else {
                modes
                    .get(idx)
                    .and_then(|m| m["name"].as_str())
                    .unwrap_or("Unknown")
            };
            c.txt(
                x,
                225,
                if left {
                    34
                } else if name.len() > 7 {
                    21
                } else {
                    30
                },
                WHITE,
                &if left {
                    format!("{}%", s.bright)
                } else {
                    name.into()
                },
            );
            c.txt(
                x,
                275,
                14,
                if active { WHITE } else { DIM },
                &if left {
                    format!("#{:06X}", s.color)
                } else if preview < modes.len() {
                    "Click to select".into()
                } else {
                    "Toggle power".into()
                },
            );
        }
        c.txt(480, 122, 15, WHITE, "STRIP BRIGHTNESS");
        for i in 0..40 {
            c.rect(
                341 + i * 7,
                172,
                5,
                22,
                if i * 100 < s.bright as i32 * 40 {
                    mix(0xce1436, 0xff5865, i as f32 / 40.)
                } else {
                    0x343d4b
                },
            );
        }
        c.rect(340 + s.bright as i32 * 277 / 100, 166, 4, 34, WHITE);
        c.txt(480, 220, 13, DIM, "COLOR PRESETS");
        for (i, (_, col)) in COLORS.iter().enumerate() {
            let x = 355 + i as i32 * 31;
            if *col == s.color || hover == 10 + i as i32 {
                c.dot(x, 268, 14, WHITE);
                c.dot(x, 268, 12, 0x101520)
            }
            c.dot(x, 268, 10, *col);
        }
        c.txt(480, 301, 13, DIM, "STRIP EFFECTS");
        for (i, (id, label, mode)) in [
            (1, "Solid", Mode::Solid),
            (4, "Rainbow", Mode::Rainbow),
            (5, "Screen sync", Mode::Screen),
            (6, "Music pulse", Mode::Music),
        ]
        .iter()
        .enumerate()
        {
            c.btn(
                *id,
                340 + i as i32 % 2 * 143,
                330 + i as i32 / 2 * 39,
                137,
                33,
                label,
                s.mode == *mode,
            )
        }
        for (id, x, w, t, on) in [
            (1, 54, 76, "On", !matches!(s.mode, Mode::Idle | Mode::Off)),
            (2, 137, 76, "Off", s.mode == Mode::Off),
            (7, 220, 80, "Relink", false),
            (100, 659, 70, "On", !off),
            (101, 735, 70, "Off", off),
            (104, 811, 96, "Reset white", false),
        ] {
            c.btn(id, x, 391, w, 36, t, on);
        }
        c.rect(54, 442, 852, 1, 0x37404f);
        c.btn(93, 60, 454, 238, 36, "Custom color", false);
        c.btn(92, 344, 454, 156, 36, "Keyboard shortcuts", false);
        c.btn(94, 506, 454, 110, 36, "Jarvis voice", false);
        c.btn(103, 660, 454, 242, 36, "Next room mode", false);
        c.txt(
            480,
            511,
            13,
            DIM,
            &format!(
                "{}    /    {}",
                LABELS[status],
                *room::STATUS.lock().unwrap()
            ),
        );
    }
    if KEYS.load(Ordering::Relaxed) {
        c.btn(92, 352, 502, 256, 32, "Back to controls", false);
    }
}

pub unsafe fn paint(h: HWND) {
    let mut ps = PAINTSTRUCT::default();
    let out = BeginPaint(h, &mut ps);
    let mem = CreateCompatibleDC(Some(out));
    let bmp = CreateCompatibleBitmap(out, W * 2, H * 2);
    let old = SelectObject(mem, bmp.into());
    SelectObject(mem, GetStockObject(DC_BRUSH));
    SelectObject(mem, GetStockObject(NULL_PEN));
    SetBkMode(mem, TRANSPARENT);
    SetTextAlign(mem, TA_CENTER);
    draw(&Canvas(mem));
    SetStretchBltMode(out, HALFTONE);
    let _ = StretchBlt(out, 0, 0, W, H, Some(mem), 0, 0, W * 2, H * 2, SRCCOPY);
    SelectObject(mem, old);
    let _ = DeleteObject(bmp.into());
    let _ = DeleteDC(mem);
    let _ = EndPaint(h, &ps);
}
pub unsafe fn setup(h: HWND) {
    let pts: Vec<_> = EDGE.iter().map(|&(x, y)| POINT { x, y }).collect();
    SetWindowRgn(h, Some(CreatePolygonRgn(&pts, WINDING)), true);
}
pub unsafe fn refresh(h: HWND) {
    let _ = InvalidateRect(Some(h), None, false);
}
pub unsafe fn show(h: HWND, visible: bool) {
    let _ = ShowWindow(h, if visible { SW_SHOW } else { SW_HIDE });
    if visible {
        let _ = SetForegroundWindow(h);
        refresh(h);
    } else {
        let _ = KillTimer(Some(h), 2);
    }
}
unsafe fn issue(h: HWND, id: i32, x: i32, y: i32) {
    let mut s = app().state;
    match id {
        90 | 91 => return show(h, false),
        94 => {
            let _ = voice::popup(h);
        }
        92 => {
            KEYS.fetch_xor(true, Ordering::Relaxed);
            EDIT.store(99, Ordering::Relaxed);
        }
        200..=209 => EDIT.store(id as usize - 200, Ordering::Relaxed),
        60 | 62 => {
            if id == 60 {
                s.color = wheel((angle(x - 177, y - 249) * 4.25) as u32);
                s.mode = Mode::Solid
            } else {
                s.bright = (((x - 340) * 100 + 140) / 280).clamp(1, 100) as u8;
                if matches!(s.mode, Mode::Off | Mode::Idle) {
                    s.mode = Mode::Solid
                }
            }
            let changed = {
                let a = app();
                a.state.bright != s.bright || a.state.color != s.color || a.state.mode != s.mode
            };
            if changed {
                apply(h, s)
            }
        }
        61 => {
            if let Ok(c) = room::config() {
                let n = c["modes"].as_array().unwrap().len();
                room::run(110 + (angle(x - 783, y - 249) * n as f32 / 360.) as usize);
            }
        }
        _ => {
            let _ = command(h, if id == 93 { 3 } else { id as usize });
        }
    }
    if room::BUSY.load(Ordering::Relaxed) {
        let _ = SetTimer(Some(h), 2, 350, None);
    }
    refresh(h);
}
pub unsafe fn leave(h: HWND) {
    HOVER.store(0, Ordering::Relaxed);
    refresh(h);
}
pub unsafe fn mouse(h: HWND, msg: u32, l: LPARAM) {
    let x = l.0 as i16 as i32;
    let y = (l.0 >> 16) as i16 as i32;
    let id = hit(x, y);
    if msg == WM_LBUTTONUP {
        DRAG.store(0, Ordering::Relaxed);
        let _ = ReleaseCapture();
        return;
    }
    if msg == WM_MOUSEMOVE {
        let mut track = TRACKMOUSEEVENT {
            cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as _,
            dwFlags: TME_LEAVE,
            hwndTrack: h,
            ..Default::default()
        };
        let _ = TrackMouseEvent(&mut track);
        let old = HOVER.swap(id, Ordering::Relaxed);
        let changed = id == 61
            && SECTOR.swap(angle(x - 783, y - 249) as usize, Ordering::Relaxed)
                != angle(x - 783, y - 249) as usize;
        if old != id || changed {
            refresh(h)
        }
        let drag = DRAG.load(Ordering::Relaxed);
        if drag != 0 {
            issue(h, drag, x, y)
        } else if id != 0 {
            SetCursor(LoadCursorW(None, IDC_HAND).ok());
        }
        return;
    }
    if id == 0 {
        if y < 100 {
            let _ = ReleaseCapture();
            SendMessageW(
                h,
                WM_NCLBUTTONDOWN,
                Some(WPARAM(HTCAPTION as usize)),
                Some(LPARAM(0)),
            );
        }
        return;
    }
    if matches!(id, 60 | 62) {
        DRAG.store(id, Ordering::Relaxed);
        SetCapture(h);
    }
    issue(h, id, x, y);
}
pub unsafe fn key(h: HWND, k: usize) {
    let idx = EDIT.load(Ordering::Relaxed);
    if idx < 10 {
        if k == 27 {
            EDIT.store(99, Ordering::Relaxed);
        } else if (48..=57).contains(&k) || (65..=90).contains(&k) || k == 46 || k == 8 {
            let mut keys = bindings().lock().unwrap();
            let v = if k < 48 { 32 } else { k as u8 };
            if v != 32 {
                for a in keys.iter_mut() {
                    if *a == v {
                        *a = 32
                    }
                }
            }
            keys[idx] = v;
            let p = path().with_file_name("keys.txt");
            let _ = fs::create_dir_all(p.parent().unwrap());
            let _ = fs::write(p, *keys);
            drop(keys);
            register(h);
            EDIT.store(99, Ordering::Relaxed);
        }
    } else if k == 27 {
        if KEYS.load(Ordering::Relaxed) {
            KEYS.store(false, Ordering::Relaxed)
        } else {
            show(h, false)
        }
    }
    refresh(h)
}
pub unsafe fn hot(h: HWND, id: usize) {
    let s = app().state;
    match id {
        0 => show(h, !IsWindowVisible(h).as_bool()),
        1 => issue(
            h,
            if matches!(s.mode, Mode::Off | Mode::Idle) {
                1
            } else {
                2
            },
            0,
            0,
        ),
        2 | 3 => issue(
            h,
            62,
            340 + ((s.bright as i32 + if id == 2 { 5 } else { -5 }).clamp(1, 100) * 280 / 100),
            0,
        ),
        4 => issue(
            h,
            match s.mode {
                Mode::Solid => 4,
                Mode::Rainbow => 5,
                Mode::Screen => 6,
                _ => 1,
            },
            0,
            0,
        ),
        5..=9 => issue(h, 95 + id as i32, 0, 0),
        _ => {}
    }
}
#[test]
fn targets() {
    assert_eq!(hit(177, 145), 60);
    assert_eq!(hit(783, 249), 102);
    assert_eq!(hit(421, 185), 62);
    assert_eq!(hit(421, 352), 1);
    assert_eq!(hit(485, 469), 92);
}
