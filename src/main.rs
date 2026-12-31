#![cfg_attr(not(feature = "voice-console"), windows_subsystem = "windows")]
#![allow(unsafe_op_in_unsafe_fn)]
mod intent;
mod orb;
mod panel;
mod room;
mod voice;
mod wake;
use std::sync::atomic::{AtomicBool, Ordering};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
static HOTKEY_ERROR: AtomicBool = AtomicBool::new(false);
unsafe fn room_menu(menu: HMENU) -> Result<()> {
    let Ok(c) = room::config() else {
        item(menu, 99, "Room lights • configuration missing", false);
        return Ok(());
    };
    let sub = CreatePopupMenu()?;
    let off = c["state"]["power"] == "off";
    item(sub, 100, "On", !off);
    item(sub, 101, "Off", off);
    item(sub, 103, "Next mode", false);
    item(sub, 104, "Reset to white", false);
    item(sub, 0, "", false);
    for (i, m) in c["modes"].as_array().unwrap().iter().enumerate() {
        item(
            sub,
            110 + i,
            m["name"].as_str().unwrap_or("Mode"),
            !off && c["state"]["currentMode"] == i,
        );
    }
    if HOTKEY_ERROR.load(Ordering::Relaxed) {
        item(sub, 99, "Shortcut unavailable", false)
    }
    AppendMenuW(
        menu,
        MF_POPUP,
        sub.0 as usize,
        PCWSTR(wide(*room::STATUS.lock().unwrap()).as_ptr()),
    )?;
    item(menu, 0, "", false);
    Ok(())
}
use std::{
    fs,
    sync::{Mutex, OnceLock, mpsc},
    thread,
    time::{Duration, Instant},
};
use windows::{
    Devices::Bluetooth::{BluetoothLEDevice, GenericAttributeProfile::*},
    Storage::Streams::DataWriter,
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        Media::Audio::{Endpoints::IAudioMeterInformation, *},
        System::{Com::*, LibraryLoader::GetModuleHandleW, Threading::CreateMutexW, WinRT::*},
        UI::{Controls::Dialogs::*, Shell::*, WindowsAndMessaging::*},
    },
    core::{Error, GUID, PCWSTR, Result, w},
};

fn parse_address(raw: &str) -> Option<u64> {
    let hex = raw.trim().replace([':', '-'], "");
    if hex.len() != 12 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u64::from_str_radix(&hex, 16)
        .ok()
        .filter(|n| *n != 0 && *n != 0xffff_ffff_ffff)
}

fn strip_address() -> Option<u64> {
    let text = fs::read_to_string(path().with_file_name("strip.txt")).ok()?;
    parse_address(text.trim_start_matches('\u{feff}'))
}

fn edit_strip() -> std::io::Result<()> {
    let file = path().with_file_name("strip.txt");
    fs::create_dir_all(file.parent().unwrap())?;
    fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&file)?;
    let windows = std::env::var_os("SystemRoot").ok_or(std::io::ErrorKind::NotFound)?;
    std::process::Command::new(std::path::PathBuf::from(windows).join("System32/notepad.exe"))
        .arg(file)
        .spawn()?;
    Ok(())
}

#[cfg(test)]
#[test]
fn strip_address_formats() {
    for text in ["12:34:56:78:90:ab", "1234567890AB\n", "12-34-56-78-90-AB"] {
        assert_eq!(parse_address(text), Some(0x1234567890ab));
    }
    for bad in ["", "000000000000", "12:3", "FFFFFFFFFFFF", "invalid mac!"] {
        assert!(parse_address(bad).is_none());
    }
}
const TRAY: u32 = WM_APP + 1;
const STATUS: u32 = WM_APP + 2;
const COLORS: [(&str, u32); 9] = [
    ("Blue", 0x0000ff),
    ("Ice", 0x28ceff),
    ("Mint", 0x00ff95),
    ("Green", 0x00ff00),
    ("Warm white", 0xffae65),
    ("White", 0xffffff),
    ("Red", 0xff0000),
    ("Rose", 0xff1469),
    ("Violet", 0x8700ff),
];
#[derive(Clone, Copy, PartialEq, Debug)]
enum Mode {
    Solid,
    Rainbow,
    Screen,
    Music,
    Off,
    Idle,
}
#[derive(Clone, Copy)]
struct State {
    color: u32,
    bright: u8,
    mode: Mode,
}
fn packet(rgb: u32, level: u8) -> [u8; 8] {
    let [_, r, g, b] = rgb.to_be_bytes();
    let scale = |v: u8| (v as u16 * level as u16 / 100) as u8;
    [0x69, 0x96, 5, 2, scale(r), scale(g), scale(b), scale(255)]
}
use windows::{
    Devices::Bluetooth::{Advertisement::*, BluetoothCacheMode, BluetoothConnectionStatus},
    Foundation::TypedEventHandler,
};
const EEA0: GUID = GUID::from_u128(0x0000eea0_0000_1000_8000_00805f9b34fb);
const EE01: GUID = GUID::from_u128(0x0000ee01_0000_1000_8000_00805f9b34fb);
struct Device(BluetoothLEDevice);
impl Drop for Device {
    fn drop(&mut self) {
        let _ = self.0.Close();
    }
}
struct Service(GattDeviceService);
impl Drop for Service {
    fn drop(&mut self) {
        let _ = self.0.Close();
    }
}
// Drop the characteristic before closing its service, then release the device.
struct Link {
    ch: GattCharacteristic,
    _service: Service,
    dev: Device,
}
fn rediscover() -> Result<bool> {
    let address = strip_address().ok_or(Error::from(E_INVALIDARG))?;
    let scan = BluetoothLEAdvertisementWatcher::new()?;
    scan.SetScanningMode(BluetoothLEScanningMode::Active)?;
    let (tx, rx) = mpsc::sync_channel(1);
    let token = scan.Received(&TypedEventHandler::<
        BluetoothLEAdvertisementWatcher,
        BluetoothLEAdvertisementReceivedEventArgs,
    >::new(move |_, args| {
        if let Some(a) = args.as_ref() {
            if a.BluetoothAddress()? == address {
                let _ = tx.try_send(());
            }
        }
        Ok(())
    }))?;
    scan.Start()?;
    let found = rx.recv_timeout(Duration::from_secs(6)).is_ok();
    let _ = scan.Stop();
    let _ = scan.RemoveReceived(token);
    Ok(found)
}
impl Link {
    fn connected(&self) -> bool {
        self.dev.0.ConnectionStatus().ok() == Some(BluetoothConnectionStatus::Connected)
    }
    fn open() -> Result<Self> {
        let dev = Device(
            BluetoothLEDevice::FromBluetoothAddressAsync(
                strip_address().ok_or(Error::from(E_INVALIDARG))?,
            )?
            .join()?,
        );
        let services = dev
            .0
            .GetGattServicesForUuidWithCacheModeAsync(EEA0, BluetoothCacheMode::Uncached)?
            .join()?;
        if services.Status()? != GattCommunicationStatus::Success {
            return Err(Error::from(E_FAIL));
        }
        let service = Service(services.Services()?.GetAt(0)?);
        drop(services);
        if dev.0.Name()? != "BJ_LED" {
            return Err(Error::from(E_FAIL));
        }
        let status = service
            .0
            .OpenAsync(GattSharingMode::SharedReadAndWrite)?
            .join()?;
        if !matches!(
            status,
            GattOpenStatus::Success | GattOpenStatus::AlreadyOpened
        ) {
            return Err(Error::from(E_ACCESSDENIED));
        }
        let list = service
            .0
            .GetCharacteristicsWithCacheModeAsync(BluetoothCacheMode::Uncached)?
            .join()?;
        if list.Status()? == GattCommunicationStatus::AccessDenied {
            return Err(Error::from(E_ACCESSDENIED));
        }
        if list.Status()? != GattCommunicationStatus::Success {
            return Err(Error::from(E_FAIL));
        }
        let chars = list.Characteristics()?;
        for i in 0..chars.Size()? {
            let ch = chars.GetAt(i)?;
            if ch.Uuid()? == EE01
                && ch
                    .CharacteristicProperties()?
                    .contains(GattCharacteristicProperties::WriteWithoutResponse)
            {
                return Ok(Self {
                    ch,
                    _service: service,
                    dev,
                });
            }
        }
        Err(Error::from(E_FAIL))
    }
    fn write(&self, data: &[u8]) -> Result<()> {
        let writer = DataWriter::new()?;
        writer.WriteBytes(data)?;
        let status = self
            .ch
            .WriteValueWithOptionAsync(
                &writer.DetachBuffer()?,
                GattWriteOption::WriteWithoutResponse,
            )?
            .join()?;
        if status != GattCommunicationStatus::Success {
            return Err(Error::from(E_FAIL));
        }
        Ok(())
    }
}
fn wheel(t: u32) -> u32 {
    let p = t % 1530;
    let x = p % 255;
    let y = 255 - x;
    match p / 255 {
        0 => 0xff0000 + x * 256,
        1 => y * 65536 + 0xff00,
        2 => 0xff00 + x,
        3 => y * 256 + 255,
        4 => x * 65536 + 255,
        _ => 0xff0000 + y,
    }
}
unsafe fn screen() -> Option<u32> {
    let dc = GetDC(None);
    if dc.is_invalid() {
        return None;
    }
    let (mut r, mut g, mut b, mut n) = (0u32, 0u32, 0u32, 0u32);
    let (width, height) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
    for i in 1..=5 {
        for j in 1..=3 {
            let v = GetPixel(dc, width * i / 6, height * j / 4).0;
            if v != u32::MAX {
                r += v & 255;
                g += (v >> 8) & 255;
                b += (v >> 16) & 255;
                n += 1;
            }
        }
    }
    ReleaseDC(None, dc);
    (n > 0).then(|| (r / n) << 16 | (g / n) << 8 | b / n)
}
unsafe fn meter() -> Result<IAudioMeterInformation> {
    let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
    devices
        .GetDefaultAudioEndpoint(eRender, eMultimedia)?
        .Activate(CLSCTX_ALL, None)
}
fn worker(rx: mpsc::Receiver<State>, hwnd: usize) {
    unsafe {
        if RoInitialize(RO_INIT_MULTITHREADED).is_err() {
            return;
        }
    }
    let notify = |v| unsafe {
        let _ = PostMessageW(Some(HWND(hwnd as _)), STATUS, WPARAM(v), LPARAM(0));
    };
    let start = Instant::now();
    let mut link: Option<Link> = None;
    let mut failures = 0u32;
    let mut audio = None;
    let mut last = None;
    let mut wait = None;
    let mut state = State {
        color: 0,
        bright: 50,
        mode: Mode::Idle,
    };
    let mut wake = false;
    loop {
        let incoming = match wait {
            None if link.is_some() => match rx.recv_timeout(Duration::from_secs(20)) {
                Ok(v) => Some(v),
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    link = None;
                    if state.mode == Mode::Idle {
                        notify(0)
                    }
                    continue;
                }
                Err(_) => return,
            },
            None => rx.recv().ok(),
            Some(d) => match rx.recv_timeout(d) {
                Ok(v) => Some(v),
                Err(mpsc::RecvTimeoutError::Timeout) => None,
                Err(_) => return,
            },
        };
        if let Some(mut s) = incoming {
            if s.mode == Mode::Idle {
                link = None;
            }
            while let Ok(new) = rx.try_recv() {
                s = new;
            }
            wake = s.mode != Mode::Off && s.mode != Mode::Idle;
            state = s;
            last = None;
            audio = None;
        } else if wait.is_none() {
            return;
        }
        if link.as_ref().is_some_and(|l| !l.connected()) {
            link = None;
            last = None;
            failures = 1;
        }
        if link.is_none() {
            if strip_address().is_none() {
                notify(9);
                wait = Some(Duration::from_secs(5));
                continue;
            }
            notify(1);
            if failures > 0 {
                notify(7);
                let _ = rediscover();
            }
            match Link::open() {
                Ok(l) => {
                    link = Some(l);
                    failures = 0;
                    last = None;
                    wake = !matches!(state.mode, Mode::Idle | Mode::Off);
                }
                Err(e) => {
                    failures = failures.saturating_add(1);
                    notify(if e.code() == E_ACCESSDENIED { 8 } else { 2 });
                    wait = Some(Duration::from_secs(if failures < 3 { 2 } else { 6 }));
                    continue;
                }
            }
            while let Ok(new) = rx.try_recv() {
                state = new;
                wake = !matches!(state.mode, Mode::Idle | Mode::Off);
                audio = None;
            }
        }
        let Some(conn) = link.as_ref() else {
            notify(2);
            wait = Some(Duration::from_secs(5));
            continue;
        };
        wait = None;
        let mut level = state.bright;
        let rgb = match state.mode {
            Mode::Idle => {
                notify(3);
                continue;
            }
            Mode::Off => 0,
            Mode::Solid => state.color,
            Mode::Rainbow => {
                wait = Some(Duration::from_millis(120));
                wheel((start.elapsed().as_millis() / 12) as u32)
            }
            Mode::Screen => {
                wait = Some(Duration::from_millis(250));
                let Some(c) = (unsafe { screen() }) else {
                    notify(4);
                    continue;
                };
                c
            }
            Mode::Music => {
                wait = Some(Duration::from_millis(100));
                if audio.is_none() {
                    audio = unsafe { meter() }.ok();
                }
                let Some(peak) = audio
                    .as_ref()
                    .and_then(|m| unsafe { m.GetPeakValue().ok() })
                else {
                    audio = None;
                    notify(5);
                    wait = Some(Duration::from_secs(2));
                    continue;
                };
                level = (level as f32 * (0.06 + 0.94 * peak.sqrt())) as u8;
                state.color
            }
        };
        let data = packet(rgb, level);
        if last == Some(data)
            && conn.dev.0.ConnectionStatus().ok()
                == Some(windows::Devices::Bluetooth::BluetoothConnectionStatus::Connected)
        {
            continue;
        }
        let send = || -> Result<()> {
            if state.mode == Mode::Off {
                return conn.write(&[0x69, 0x96, 2, 1, 0]);
            }
            if wake {
                conn.write(&[0x69, 0x96, 6, 1, 1])?;
                thread::sleep(Duration::from_millis(70));
            }
            conn.write(&data)
        };
        if send().is_err() {
            failures = 1;
            link = None;
            last = None;
            notify(2);
            wait = Some(Duration::from_secs(4));
        } else {
            if last.is_none() {
                notify(6)
            }
            last = Some(data);
            wake = false;
        }
    }
}
struct App {
    state: State,
    custom: [u32; 16],
    status: usize,
    tx: mpsc::Sender<State>,
}
static APP: OnceLock<Mutex<App>> = OnceLock::new();
fn app() -> std::sync::MutexGuard<'static, App> {
    APP.get().unwrap().lock().unwrap()
}
fn path() -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default())
        .join("GlowTray")
        .join("preferences.txt")
}
fn load(tx: mpsc::Sender<State>) -> App {
    let text = fs::read_to_string(path()).unwrap_or_default();
    let mut it = text
        .split_whitespace()
        .filter_map(|s| s.parse::<u32>().ok());
    let color = it.next().unwrap_or(255) & 0xffffff;
    let bright = it.next().unwrap_or(50).clamp(1, 100) as u8;
    let mut custom = [0xffffff; 16];
    for c in &mut custom {
        *c = it.next().unwrap_or(0xffffff) & 0xffffff;
    }
    App {
        state: State {
            color,
            bright,
            mode: Mode::Idle,
        },
        custom,
        status: 0,
        tx,
    }
}
fn save(a: &App) {
    let mut text = format!("{} {}", a.state.color, a.state.bright);
    for c in a.custom {
        text.push_str(&format!(" {c}"));
    }
    let p = path();
    let _ = fs::create_dir_all(p.parent().unwrap());
    let _ = fs::write(p, text);
}
const LABELS: [&str; 10] = [
    "Ready",
    "Connecting...",
    "Strip unavailable • retrying",
    "Connected",
    "Screen unavailable",
    "Audio unavailable",
    "Command sent",
    "Scanning for strip",
    "Strip busy • retrying",
    "Set strip address via tray",
];
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
unsafe fn icon(h: HWND, action: NOTIFY_ICON_MESSAGE) {
    let mut d = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as _,
        hWnd: h,
        uID: 1,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: TRAY,
        ..Default::default()
    };
    let a = app();
    let s = a.state;
    let title = wide(&format!(
        "GlowTray • BJ_LED\n{} • {:?} • {}%",
        LABELS[a.status], s.mode, s.bright
    ));
    d.szTip[..title.len()].copy_from_slice(&title);
    drop(a);
    let mut mask = [255u8; 32];
    let mut pixels = [0u8; 1024];
    let c = if s.mode == Mode::Off {
        0x777777
    } else {
        s.color
    };
    for y in 0..16 {
        for x in 0..16 {
            let r = (2 * x as i32 - 15).pow(2) + (2 * y as i32 - 15).pow(2);
            if r <= 210 {
                mask[y * 2 + x / 8] &= !(128 >> (x % 8));
                let k = (y * 16 + x) * 4;
                let v = if r > 150 { 0xffeeeeee } else { 0xff000000 | c };
                pixels[k..k + 4].copy_from_slice(&v.to_le_bytes());
            }
        }
    }
    d.hIcon = CreateIcon(None, 16, 16, 1, 32, mask.as_ptr(), pixels.as_ptr()).unwrap_or_default();
    let added = Shell_NotifyIconW(action, &d).as_bool();
    if action == NIM_ADD && !added {
        let _ = SetTimer(Some(h), 3, 3000, None);
    } else if action == NIM_ADD {
        let _ = KillTimer(Some(h), 3);
    }
    let _ = DestroyIcon(d.hIcon);
}
unsafe fn item(menu: HMENU, id: usize, text: &str, checked: bool) {
    let flags = if id == 0 {
        MF_SEPARATOR
    } else if id == 99 {
        MF_DISABLED
    } else if checked {
        MF_CHECKED
    } else {
        MF_STRING
    };
    let _ = AppendMenuW(menu, flags, id, PCWSTR(wide(text).as_ptr()));
}
fn swap(c: u32) -> u32 {
    c.swap_bytes() >> 8
}
unsafe fn popup(h: HWND) -> Result<()> {
    let menu = CreatePopupMenu()?;
    let (s, _colors, status) = {
        let a = app();
        (a.state, a.custom, a.status)
    };
    item(menu, 9, "Open GlowTray", false);
    item(menu, 91, "Edit strip address…", false);
    voice::menu(menu)?;
    room_menu(menu)?;
    item(
        menu,
        99,
        &format!("LED strip   •   {}", LABELS[status]),
        false,
    );
    item(menu, 1, "On  /  solid color", s.mode == Mode::Solid);
    item(menu, 2, "Off", s.mode == Mode::Off);
    item(menu, 0, "", false);
    item(
        menu,
        3,
        &format!("Choose color…     #{:06X}", s.color),
        false,
    );
    let palette = CreatePopupMenu()?;
    for (i, (name, c)) in COLORS.iter().enumerate() {
        item(palette, 10 + i, name, *c == s.color);
    }
    AppendMenuW(menu, MF_POPUP, palette.0 as usize, w!("Presets"))?;
    let dim = CreatePopupMenu()?;
    for i in 1..=20 {
        item(
            dim,
            30 + i,
            &format!("{}%", 5 * i),
            5 * i == s.bright as usize,
        );
    }
    AppendMenuW(
        menu,
        MF_POPUP,
        dim.0 as usize,
        PCWSTR(wide(&format!("Brightness    {}%", s.bright)).as_ptr()),
    )?;
    item(menu, 0, "", false);
    item(menu, 4, "Rainbow", s.mode == Mode::Rainbow);
    item(menu, 5, "Screen color", s.mode == Mode::Screen);
    item(menu, 6, "Music pulse", s.mode == Mode::Music);
    item(menu, 0, "", false);
    item(menu, 7, "Stop effects / reconnect", false);
    item(menu, 8, "Exit GlowTray", false);
    let mut p = POINT::default();
    GetCursorPos(&mut p)?;
    let _ = SetForegroundWindow(h);
    let id = TrackPopupMenu(
        menu,
        TPM_RETURNCMD | TPM_RIGHTBUTTON,
        p.x,
        p.y,
        Some(0),
        h,
        None,
    )
    .0 as usize;
    DestroyMenu(menu)?;
    let _ = PostMessageW(Some(h), WM_NULL, WPARAM(0), LPARAM(0));
    command(h, id)
}
unsafe fn command(h: HWND, id: usize) -> Result<()> {
    let (s, mut colors) = {
        let a = app();
        (a.state, a.custom)
    };
    let mut next = s;
    match id {
        91 => {
            if edit_strip().is_err() {
                let _ = MessageBoxW(
                    Some(h),
                    w!("Could not open strip.txt"),
                    w!("GlowTray"),
                    MB_OK,
                );
            }
            return Ok(());
        }
        300..=320 => {
            voice::action(h, id);
            return Ok(());
        }
        9 => {
            panel::show(h, true);
            return Ok(());
        }
        1 => next.mode = Mode::Solid,
        2 => next.mode = Mode::Off,
        3 => {
            let mut cc = CHOOSECOLORW {
                lStructSize: std::mem::size_of::<CHOOSECOLORW>() as _,
                hwndOwner: h,
                rgbResult: COLORREF(swap(s.color)),
                lpCustColors: colors.as_mut_ptr() as _,
                Flags: CC_FULLOPEN | CC_RGBINIT,
                ..Default::default()
            };
            if !ChooseColorW(&mut cc).as_bool() {
                return Ok(());
            }
            app().custom = colors;
            next.color = swap(cc.rgbResult.0);
            next.mode = Mode::Solid;
        }
        4 => next.mode = Mode::Rainbow,
        5 => next.mode = Mode::Screen,
        6 => next.mode = Mode::Music,
        7 => {
            next.mode = Mode::Idle;
        }
        8 => {
            if !room::BUSY.load(Ordering::SeqCst) {
                return DestroyWindow(h);
            }
            return Ok(());
        }
        100..=173 => {
            room::run(id);
            return Ok(());
        }
        10..=18 => {
            next.color = COLORS[id - 10].1;
            next.mode = Mode::Solid;
        }
        31..=50 => {
            next.bright = ((id - 30) * 5) as u8;
            if matches!(s.mode, Mode::Idle | Mode::Off) {
                next.mode = Mode::Solid;
            }
        }
        _ => return Ok(()),
    }
    apply(h, next);
    Ok(())
}
unsafe fn apply(h: HWND, next: State) {
    {
        let mut a = app();
        a.state = next;
        a.status = 1;
        save(&a);
        let _ = a.tx.send(next);
    }
    icon(h, NIM_MODIFY);
    panel::refresh(h);
}
unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        orb::SHOW => orb::show(),
        voice::EVENT => voice::dispatch(h),
        WM_HOTKEY if wp.0 == voice::TALK as usize => voice::trigger(),
        WM_HOTKEY => panel::hot(h, wp.0.wrapping_sub(200)),
        WM_TIMER if wp.0 == 3 => icon(h, NIM_ADD),
        WM_TIMER if wp.0 == 2 => {
            panel::refresh(h);
            if !room::BUSY.load(Ordering::Relaxed) {
                let _ = KillTimer(Some(h), 2);
            }
        }
        WM_PAINT => panel::paint(h),
        WM_ERASEBKGND => return LRESULT(1),
        0x02a3 => panel::leave(h),
        WM_LBUTTONDOWN | WM_MOUSEMOVE | WM_LBUTTONUP => panel::mouse(h, msg, lp),
        WM_CAPTURECHANGED => panel::mouse(h, WM_LBUTTONUP, lp),
        WM_KEYDOWN => panel::key(h, wp.0),
        WM_CLOSE => panel::show(h, false),
        m if m == WM_APP + 8 => voice::action(h, 319),
        m if m == WM_APP + 7 => panel::show(h, true),
        TRAY => {
            if lp.0 as u32 == WM_LBUTTONUP {
                panel::show(h, true)
            } else if lp.0 as u32 == WM_RBUTTONUP {
                let _ = popup(h);
                panel::refresh(h);
            }
        }
        STATUS => {
            app().status = wp.0;
            icon(h, NIM_MODIFY);
            panel::refresh(h);
        }
        WM_DESTROY => {
            icon(h, NIM_DELETE);
            PostQuitMessage(0);
        }
        _ if msg >= 0xc000 && msg == RegisterWindowMessageW(w!("TaskbarCreated")) => {
            icon(h, NIM_ADD)
        }
        _ => return DefWindowProcW(h, msg, wp, lp),
    }
    LRESULT(0)
}
fn main() -> Result<()> {
    unsafe {
        if std::env::args().any(|s| s == "--wake-check") {
            if let Err(e) = wake::test_files() {
                let _ = fs::write("target/wake-check.txt", format!("{e}"));
                std::process::exit(1)
            }
            return Ok(());
        }
        if std::env::args().any(|s| s == "--voice-debug") {
            voice::debug_console();
            return Ok(());
        }
        if std::env::args().any(|s| s == "--voice-check") {
            voice::check();
            return Ok(());
        }
        if std::env::args().any(|s| s == "--room-probe") {
            if let Err(e) = room::probe() {
                let _ = fs::write("probe.log", e.to_string());
                std::process::exit(2)
            }
            return Ok(());
        }
        if std::env::args().any(|s| s == "--ble-check") {
            RoInitialize(RO_INIT_MULTITHREADED)?;
            let mut report = String::new();
            for _ in 0..3 {
                report += &format!("Fresh link {:?}\n", Link::open().map(|l| l.connected()));
                thread::sleep(Duration::from_millis(800));
            }
            fs::write("target/ble-check.txt", report).unwrap();
            return Ok(());
        }
        if std::env::args().any(|s| s == "--probe") {
            RoInitialize(RO_INIT_MULTITHREADED)?;
            let link = Link::open().or_else(|_| {
                let _ = rediscover();
                Link::open()
            })?;
            link.ch.CharacteristicProperties()?;
            return Ok(());
        }
        if std::env::args().any(|a| a == "--reactor-preview") {
            orb::phase(1);
            orb::show();
            let start = Instant::now();
            let mut msg = MSG::default();
            while start.elapsed().as_millis() < 4600 {
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&msg);
                }
                orb::level((start.elapsed().as_secs_f32() * 9.).sin().abs());
                thread::sleep(Duration::from_millis(5));
            }
            return Ok(());
        }
        if !std::env::args().any(|s| s == "--tray" || s == "--test-mic") {
            if let Ok(existing) = FindWindowW(w!("GlowTrayWindow"), w!("GlowTray")) {
                let _ = PostMessageW(Some(existing), WM_APP + 7, WPARAM(0), LPARAM(0));
                return Ok(());
            }
        }
        let _lock = CreateMutexW(None, false, w!("Local\\GlowTrayBJLED"))?;
        let already = GetLastError() == ERROR_ALREADY_EXISTS;
        let silent = std::env::args().any(|a| a == "--tray");
        if already {
            if !silent {
                if let Ok(h) = FindWindowW(w!("GlowTrayWindow"), None) {
                    let _ = PostMessageW(
                        Some(h),
                        if std::env::args().any(|s| s == "--test-mic") {
                            WM_APP + 8
                        } else {
                            WM_APP + 7
                        },
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            }
            return Ok(());
        }
        let (tx, rx) = mpsc::channel();
        let _ = APP.set(Mutex::new(load(tx)));
        let class = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            hInstance: GetModuleHandleW(None)?.into(),
            lpszClassName: w!("GlowTrayWindow"),
            ..Default::default()
        };
        RegisterClassW(&class);
        let h = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class.lpszClassName,
            w!("GlowTray"),
            WS_POPUP,
            ((GetSystemMetrics(SM_CXSCREEN) - 960) / 2).max(0),
            ((GetSystemMetrics(SM_CYSCREEN) - 546) / 2).max(0),
            960,
            546,
            None,
            None,
            Some(class.hInstance),
            None,
        )?;
        if std::env::args().any(|s| s == "--self-test") {
            icon(h, NIM_ADD);
            let m = CreatePopupMenu()?;
            room_menu(m)?;
            DestroyMenu(m)?;
            RoInitialize(RO_INIT_MULTITHREADED)?;
            let _ = meter()?;
            if screen().is_none() {
                std::process::exit(11)
            }
            if room::config().is_err() {
                std::process::exit(12)
            }
            DestroyWindow(h)?;
            return Ok(());
        }
        // Permit the ordinary Start menu shortcut to show the already elevated window.
        let _ = ChangeWindowMessageFilterEx(h, WM_APP + 7, MSGFLT_ALLOW, None);
        panel::setup(h);
        panel::register(h);
        orb::init(h);
        voice::start(h);
        if std::env::args().any(|s| s == "--test-mic") {
            voice::action(h, 319);
        }
        let id = h.0 as usize;
        thread::spawn(move || worker(rx, id));
        icon(h, NIM_ADD);
        if !silent {
            panel::show(h, true)
        }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        Ok(())
    }
}
#[test]
fn blue() {
    assert_eq!(packet(255, 50), [105, 150, 5, 2, 0, 0, 127, 127]);
}
#[test]
fn color_order() {
    assert_eq!(swap(0x0099ff), 0xff9900);
    assert_eq!(packet(0xaabbcc, 100)[4..], [170, 187, 204, 255]);
}
#[test]
fn rainbow() {
    assert_eq!(wheel(0), wheel(1530));
    assert_eq!(wheel(510), 0xff00);
    assert_eq!(wheel(1020), 255);
}
