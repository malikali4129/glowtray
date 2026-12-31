use super::*;
use crate::intent::*;
use crate::wake::Wake;
use std::{
    io::Write,
    os::windows::process::CommandExt,
    process::{Command, Stdio},
    sync::atomic::{AtomicU8, AtomicUsize},
};
use windows::core::PSTR;
static TESTING: AtomicBool = AtomicBool::new(false);
static MODE: AtomicU8 = AtomicU8::new(0);
static KEY: AtomicUsize = AtomicUsize::new(0x4a);
static READY: AtomicU8 = AtomicU8::new(0);
static START: AtomicBool = AtomicBool::new(false);
static CONFLICT: AtomicBool = AtomicBool::new(false);
static CANCEL: AtomicBool = AtomicBool::new(false);
pub const EVENT: u32 = WM_APP + 44;
pub const TALK: i32 = 511;
static QUEUE: Mutex<Option<Request>> = Mutex::new(None);
pub(crate) fn dir() -> std::path::PathBuf {
    std::env::current_exe().unwrap().with_file_name("voice")
}
fn sleep(ms: u64) {
    thread::sleep(Duration::from_millis(ms))
}
fn wav(samples: &[i16]) -> Vec<u8> {
    let n = (samples.len() * 2) as u32;
    let mut v = b"RIFF".to_vec();
    v.extend((n + 36).to_le_bytes());
    v.extend(b"WAVEfmt ");
    for q in [16u32, 65537, 16000, 32000, 1048578] {
        v.extend(q.to_le_bytes());
    }
    v.extend(b"data");
    v.extend(n.to_le_bytes());
    for s in samples {
        v.extend(s.to_le_bytes())
    }
    v
}
fn tone(end: bool) {
    let s: Vec<i16> = (0..1930)
        .map(|i| {
            let t = i as f32 / 16000.;
            let f = if end {
                990. - 1900. * t
            } else {
                480. + 2200. * t
            };
            ((6.283185 * t * f).sin() * 3000. * (t * 26.).sin()) as i16
        })
        .collect();
    let bytes = wav(&s);
    unsafe {
        let _ = PlaySoundW(
            PCWSTR(bytes.as_ptr().cast()),
            None,
            SND_MEMORY | SND_SYNC | SND_NODEFAULT,
        );
    }
}
unsafe fn capture(ptt: bool) -> Option<Vec<u8>> {
    let fmt = WAVEFORMATEX {
        wFormatTag: 1,
        nChannels: 1,
        nSamplesPerSec: 16000,
        nAvgBytesPerSec: 32000,
        nBlockAlign: 2,
        wBitsPerSample: 16,
        cbSize: 0,
    };
    let mut h = HWAVEIN::default();
    if waveInOpen(
        Some(&mut h),
        crate::wake::mic()?.0,
        &fmt,
        None,
        None,
        CALLBACK_NULL,
    ) != 0
    {
        return None;
    }
    let mut blocks = vec![[0i16; 800]; 8];
    let mut hdr = vec![WAVEHDR::default(); 8];
    let size = std::mem::size_of::<WAVEHDR>() as u32;
    let mut prepared = 0;
    for (b, w) in blocks.iter_mut().zip(&mut hdr) {
        w.lpData = PSTR(b.as_mut_ptr().cast());
        w.dwBufferLength = 1600;
        if waveInPrepareHeader(h, w, size) != 0 {
            break;
        }
        prepared += 1;
        if waveInAddBuffer(h, w, size) != 0 {
            break;
        }
    }
    let mut data = Vec::new();
    let mut voice = 0;
    let mut quiet = 0;
    if prepared == 8 && waveInStart(h) == 0 {
        let start = Instant::now();
        let mut i = 0;
        while start.elapsed().as_secs() < 8 && !CANCEL.load(Ordering::Relaxed) {
            if ptt
                && (GetAsyncKeyState(KEY.load(Ordering::Relaxed) as i32) >= 0
                    || GetAsyncKeyState(0x11) >= 0
                    || GetAsyncKeyState(0x12) >= 0)
            {
                break;
            }
            let w = &mut hdr[i];
            if std::ptr::addr_of!(w.dwFlags).read_volatile() & WHDR_DONE == 0 {
                sleep(12);
                continue;
            }
            let b = &blocks[i];
            let rms = (b.iter().map(|s| (*s as f32).powi(2)).sum::<f32>() / 800.).sqrt();
            orb::level(rms / 3000.);
            if rms > 170. {
                quiet = 0;
                voice += 1
            } else {
                quiet += 1
            }
            data.extend_from_slice(b);
            if !ptt && ((voice >= 3 && quiet >= 16) || (voice < 3 && data.len() > 80000)) {
                break;
            }
            if waveInAddBuffer(h, w, size) != 0 {
                break;
            }
            i = (i + 1) % 8;
        }
    }
    waveInReset(h);
    for w in hdr.iter_mut().take(prepared) {
        waveInUnprepareHeader(h, w, size);
    }
    waveInClose(h);
    if voice < 3 || CANCEL.load(Ordering::Relaxed) {
        return None;
    }
    data.extend([0; 4800]);
    Some(wav(&data))
}
fn recognize(bytes: &[u8], answer: bool) -> Option<String> {
    let d = dir();
    let mut child=Command::new(d.join("whisper-cli.exe")).current_dir(&d).args(["-m","base.bin","-l","auto","-nf","--prompt",if answer{"GlowTray. Lights, LED strip, room, red, green, blue, orange, cyan, pink, yellow, white, on, off, screen sync, music, brightness, percent. Kamre, batti, band, dono, jala, roshni, kar do."}else{"Smart lights. Room lights, LED strip, on, off, blue, red, cyan, music, brightness, percent. Kamre ki batti, dono, band, jala. LED strip ko, blue, green, kar do."},"-t","4","-nt","-np","-otxt","-of","-","-f","-"]).creation_flags(0x08000000).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let begin = Instant::now();
    if child.stdin.take()?.write_all(bytes).is_err() {
        let _ = child.kill();
        let _ = child.wait();
        return None;
    }
    loop {
        if child.try_wait().ok()?.is_some() {
            break;
        }
        if begin.elapsed().as_secs() > 18 || CANCEL.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        sleep(40)
    }
    let out = child.wait_with_output().ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
}
fn reply(l: &str, key: &str) {
    if CANCEL.load(Ordering::Relaxed) {
        return;
    }
    orb::phase(3);
    if key == "ok" {
        tone(true)
    }
    let f = dir().join(format!("{l}_{key}.wav"));
    let name = wide(&f.to_string_lossy());
    if let Ok(buf) = fs::read(&f) {
        if let Some(pos) = buf
            .windows(4)
            .position(|k| k == b"data")
            .filter(|i| i + 8 <= buf.len() && buf.len() > 28)
        {
            let chunk = (u32::from_le_bytes(buf[24..28].try_into().unwrap()) as usize / 30)
                .clamp(1, 4000)
                * 2;
            let start = Instant::now();
            unsafe {
                let _ = PlaySoundW(
                    PCWSTR(name.as_ptr()),
                    None,
                    SND_FILENAME | SND_ASYNC | SND_NODEFAULT,
                );
            }
            for (i, block) in buf[pos + 8..].chunks(chunk).enumerate() {
                if CANCEL.load(Ordering::Relaxed) {
                    unsafe {
                        let _ = PlaySoundW(None, None, SND_SYNC);
                    }
                    break;
                }
                let peak = block
                    .chunks_exact(2)
                    .map(|s| i16::from_le_bytes([s[0], s[1]]).unsigned_abs())
                    .max()
                    .unwrap_or_default();
                orb::level(peak as f32 / 16500.);
                thread::sleep(
                    Duration::from_millis(((i + 1) * 1000 / 30) as u64)
                        .saturating_sub(start.elapsed()),
                );
            }
            sleep(100);
            return;
        }
    }
    unsafe {
        let _ = PlaySoundW(
            PCWSTR(name.as_ptr()),
            None,
            SND_FILENAME | SND_SYNC | SND_NODEFAULT,
        );
    }
}
fn listen(ptt: bool) -> Option<Vec<u8>> {
    orb::phase(1);
    tone(false);
    let b = unsafe { capture(ptt) };
    orb::phase(2);
    b
}
fn decode(bytes: &[u8], answer: bool) -> Option<String> {
    recognize(bytes, answer)
}
fn interact(h: usize, ptt: bool) {
    let Some(audio) = listen(ptt) else { return };
    let text = decode(&audio, false).unwrap_or_default();
    let lang = language(&text);
    let bright = app().state.bright;
    let Some(mut req) = parse(&text, bright) else {
        return reply(lang, "retry");
    };
    if req.target == 0 {
        reply(lang, "ask");
        sleep(180);
        if ptt {
            let start = Instant::now();
            while !START.swap(false, Ordering::Relaxed) {
                if start.elapsed().as_secs() > 7 || CANCEL.load(Ordering::Relaxed) {
                    return;
                }
                sleep(35)
            }
        }
        let Some(a) = listen(ptt) else { return };
        let answer = decode(&a, true).unwrap_or_default();
        req.target = target(&answer);
        if req.target == 0 || !req.supports(req.target) {
            return reply(lang, "retry");
        }
    }
    if CANCEL.load(Ordering::Relaxed) {
        return;
    }
    if req.target & 2 != 0 && room::BUSY.load(Ordering::SeqCst) {
        return reply(lang, "error");
    }
    *QUEUE.lock().unwrap() = Some(req);
    unsafe {
        let _ = SendMessageW(HWND(h as _), EVENT, None, None);
    }
    let start = Instant::now();
    loop {
        let status = app().status;
        let waiting = (req.target & 1 != 0 && status == 1)
            || (req.target & 2 != 0 && room::BUSY.load(Ordering::SeqCst));
        if !waiting || start.elapsed().as_secs() >= 16 {
            let failed = waiting
                || (req.target & 1 != 0 && !matches!(status, 3 | 6))
                || (req.target & 2 != 0 && !room::STATUS.lock().unwrap().ends_with("sent"));
            reply(lang, if failed { "error" } else { "ok" });
            break;
        }
        if CANCEL.load(Ordering::Relaxed) {
            break;
        }
        sleep(80)
    }
}
pub unsafe fn dispatch(h: HWND) {
    let Some(req) = QUEUE.lock().unwrap().take() else {
        return;
    };
    if req.target & 1 != 0 {
        if req.color.is_some() || req.level.is_some_and(|v| v > 0) {
            let mut s = app().state;
            if let Some(c) = req.color {
                s.color = c;
                s.mode = Mode::Solid
            }
            if let Some(v) = req.level {
                s.bright = v;
                if matches!(s.mode, Mode::Idle | Mode::Off) {
                    s.mode = Mode::Solid
                }
            }
            apply(h, s)
        } else {
            let _ = command(h, req.strip);
        }
    }
    if req.target & 2 != 0 {
        room::run(req.room);
        let _ = SetTimer(Some(h), 2, 350, None);
    }
}

unsafe fn options() -> Result<HMENU> {
    let sub = CreatePopupMenu()?;
    let mode = MODE.load(Ordering::Relaxed);
    let label = match READY.load(Ordering::Relaxed) {
        1 => "Listening for Hey Jarvis",
        2 => "Hold shortcut to talk",
        3 => "Voice off",
        4 => "Microphone or wake engine unavailable",
        5 => "Command in progress",
        6 => "Voice files missing",
        7 => "Live test • manual controls active",
        _ => "Starting voice…",
    };
    item(sub, 99, label, false);
    item(
        sub,
        99,
        &crate::wake::mic()
            .map(|v| v.1)
            .unwrap_or_else(|| "Waiting for USB microphone".into()),
        false,
    );
    item(sub, 0, "", false);
    for (i, n) in ["Hey Jarvis", "Push to talk only", "Voice off"]
        .iter()
        .enumerate()
    {
        item(sub, 300 + i, n, mode == i as u8)
    }
    item(sub, 0, "", false);
    let k = KEY.load(Ordering::Relaxed);
    for (i, code) in [74, 86, 89, 75].iter().enumerate() {
        item(
            sub,
            310 + i,
            &format!("Hold Ctrl + Alt + {}", *code as u8 as char),
            k == *code,
        )
    }
    if CONFLICT.load(Ordering::Relaxed) {
        item(sub, 99, "Shortcut in use. Choose another.", false)
    }
    item(
        sub,
        319,
        if TESTING.load(Ordering::Relaxed) {
            "Live test open"
        } else {
            "Open live microphone test"
        },
        false,
    );
    item(sub, 320, "Cancel current command", false);
    Ok(sub)
}
pub unsafe fn popup(h: HWND) -> Result<()> {
    let sub = options()?;
    let mut p = POINT::default();
    GetCursorPos(&mut p)?;
    let id = TrackPopupMenu(
        sub,
        TPM_RETURNCMD | TPM_RIGHTBUTTON,
        p.x,
        p.y,
        Some(0),
        h,
        None,
    )
    .0 as usize;
    DestroyMenu(sub)?;
    if (300..=320).contains(&id) {
        action(h, id)
    }
    Ok(())
}
pub unsafe fn menu(m: HMENU) -> Result<()> {
    let sub = options()?;
    AppendMenuW(m, MF_POPUP, sub.0 as usize, w!("Jarvis voice"))?;
    Ok(())
}
pub unsafe fn action(h: HWND, id: usize) {
    if id == 319 {
        if TESTING.swap(true, Ordering::SeqCst) {
            return;
        }
        CANCEL.store(true, Ordering::Relaxed);
        thread::spawn(|| {
            sleep(300);
            if let Ok(exe) = std::env::current_exe() {
                let _ = Command::new(exe)
                    .arg("--voice-debug")
                    .creation_flags(0x10)
                    .status();
            }
            START.store(false, Ordering::Relaxed);
            TESTING.store(false, Ordering::SeqCst);
        });
        return;
    }
    if id == 320 {
        CANCEL.store(true, Ordering::Relaxed);
        return;
    }
    if id <= 302 {
        MODE.store((id - 300) as u8, Ordering::Relaxed);
        CANCEL.store(true, Ordering::Relaxed);
    }
    if let Some(k) = id.checked_sub(310).and_then(|i| [74, 86, 89, 75].get(i)) {
        KEY.store(*k, Ordering::Relaxed);
        let p = path().with_file_name("talk.txt");
        let _ = fs::create_dir_all(p.parent().unwrap());
        let _ = fs::write(p, [*k as u8]);
    }
    let _ = UnregisterHotKey(Some(h), TALK);
    let conflict = MODE.load(Ordering::Relaxed) != 2
        && RegisterHotKey(
            Some(h),
            TALK,
            MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
            KEY.load(Ordering::Relaxed) as u32,
        )
        .is_err();
    CONFLICT.store(conflict, Ordering::Relaxed);
}
pub fn trigger() {
    if MODE.load(Ordering::Relaxed) != 2 {
        START.store(true, Ordering::Relaxed);
    }
}
pub unsafe fn start(h: HWND) {
    if let Ok(k) = fs::read(path().with_file_name("talk.txt")) {
        if k.len() == 1 && [74, 86, 89, 75].contains(&k[0]) {
            KEY.store(k[0] as usize, Ordering::Relaxed)
        }
    }
    action(h, 300);
    let id = h.0 as usize;
    thread::spawn(move || {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        if !dir().join("base.bin").exists() || !dir().join("whisper-cli.exe").exists() {
            READY.store(6, Ordering::Relaxed);
            return;
        }
        let mut wake = None;
        let mut next = Instant::now();
        loop {
            let mode = MODE.load(Ordering::Relaxed);
            if TESTING.load(Ordering::SeqCst) {
                wake = None;
                next = Instant::now();
                READY.store(7, Ordering::Relaxed);
                sleep(120);
                continue;
            }
            if mode != 0 {
                wake = None;
                next = Instant::now();
                READY.store(mode + 1, Ordering::Relaxed)
            } else if wake.is_none() && Instant::now() >= next {
                wake = Wake::open().ok();
                READY.store(if wake.is_some() { 1 } else { 4 }, Ordering::Relaxed);
                next = Instant::now() + Duration::from_secs(3);
            }

            let detected = if let Some(w) = wake.as_mut() {
                match w.heard() {
                    Ok(v) => v,
                    Err(_) => {
                        wake = None;
                        next = Instant::now() + Duration::from_secs(2);
                        READY.store(4, Ordering::Relaxed);
                        false
                    }
                }
            } else {
                sleep(80);
                false
            };
            let ptt = START.swap(false, Ordering::Relaxed);
            if !TESTING.load(Ordering::SeqCst)
                && (detected || ptt)
                && MODE.load(Ordering::Relaxed) == mode
                && mode != 2
            {
                CANCEL.store(false, Ordering::Relaxed);
                READY.store(5, Ordering::Relaxed);

                drop(wake.take());
                interact(id, ptt);
                orb::phase(0);
                sleep(300);
                START.store(false, Ordering::Relaxed);
                next = Instant::now();
            }
        }
    });
}
pub unsafe fn check() {
    let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    let mut report = format!("Wake engine {:?}\n", Wake::open().map(|_| ()));
    report += &format!("Wake cases {:?}\n", crate::wake::test_files());
    for n in [
        "en", "ur", "mix", "ur2", "ur3", "ur4", "mix2", "mix3", "mix4", "both", "room", "strip",
        "wake",
    ] {
        if let Ok(data) = fs::read(format!("target/speech/{n}.wav")) {
            let t = Instant::now();
            let result = decode(&data, matches!(n, "both" | "strip" | "room")).unwrap_or_default();
            report += &format!(
                "{} {:?} {} {} {:?}\n",
                n,
                t.elapsed(),
                result,
                language(&result),
                parse(&result, 50)
            );
        }
    }
    let _ = fs::write("target/voice-check.txt", report);
}

// Diagnostic mode deliberately bypasses the lighting dispatcher.

pub unsafe fn debug_console() {
    use std::io::{self, Write};
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn AllocConsole() -> i32;
        fn SetConsoleTitleW(s: *const u16) -> i32;
        fn GetConsoleWindow() -> HWND;
    }
    let _ = AllocConsole();
    let title = wide("GlowTray | Jarvis live microphone test | NO LIGHT ACTIONS");
    SetConsoleTitleW(title.as_ptr());
    let _ = CoInitializeEx(None, COINIT_MULTITHREADED);

    println!("\n  GLOWTRAY  /  JARVIS    LIVE DEBUG     |    Voice actions disabled\n");
    println!("  Say HEY JARVIS, pause for the tone, then say a command.");
    println!("  SPACE   transcribe the next phrase directly (even Hey Jarvis)");
    println!("  ESC     finish testing and return to normal GlowTray");
    println!("  Only command clips are transcribed. No audio or text saved to disk.\n");
    println!("  Dedicated Jarvis detector  |  Two frames at 45% to wake.  Best resets after wake.");
    let mut w = None;
    let mut peak = 0f32;
    loop {
        if w.is_none() {
            match Wake::open() {
                Ok(x) => {
                    w = Some(x);
                    println!("  Wake listener ready  |  {:?}", crate::wake::mic());
                }
                Err(e) => {
                    println!("  Wake error {e}. Retrying in 3 seconds.");
                    for _ in 0..30 {
                        if GetForegroundWindow() == GetConsoleWindow() && GetAsyncKeyState(27) < 0 {
                            return;
                        }
                        sleep(100);
                    }
                    continue;
                }
            }
        }
        let listener = w.as_mut().unwrap();
        let heard = match listener.heard() {
            Ok(v) => v,
            Err(e) => {
                println!("Input error {e}");
                w = None;
                continue;
            }
        };
        let fg = GetForegroundWindow();
        let active = fg == GetConsoleWindow() || {
            let mut name = [0u16; 256];
            let len = GetWindowTextW(fg, &mut name);
            String::from_utf16_lossy(&name[..len as usize]).contains("Jarvis live microphone test")
        };
        if active && GetAsyncKeyState(27) < 0 {
            break;
        }
        let direct = active && GetAsyncKeyState(32) < 0;

        let level = listener.peak;
        peak = level.max(peak * 0.95);
        print!(
            "\r  MIC [{:<22}] {:4.1}%    JARVIS {:5.1}%    BEST {:5.1}%     ",
            "=".repeat((peak.sqrt() * 22.) as usize),
            level * 100.,
            listener.score * 100.,
            listener.best * 100.
        );
        let _ = io::stdout().flush();
        if !heard && !direct {
            continue;
        }
        println!(
            "\n  {}  |  Speak after the tone ...",
            if heard { "WAKE ACCEPTED" } else { "SPACE TEST" }
        );
        drop(w.take());
        sleep(90);
        tone(false);
        if let Some(data) = capture(false) {
            println!(
                "  Captured {:.1}s. Recognizing locally ...",
                data.len() as f32 / 32000.
            );
            if let Some(s) = decode(&data, false) {
                println!(
                    "  Heard: {}",
                    if s.is_empty() { "[no transcript]" } else { &s }
                );
                println!("  Language: {}  |  Test only", language(&s));
                match parse(&s, 50) {
                    Some(r) => println!(
                        "  Target: {}  |  {:?}",
                        ["ask which light", "strip", "room", "both"][r.target as usize],
                        r
                    ),
                    None => println!("  No matching lighting command."),
                }
            } else {
                println!("  Whisper could not run. Check voice files.")
            }
        } else {
            println!("  No usable speech. Check the input level and try again.")
        }
        println!();
        peak = 0.;
    }
}
