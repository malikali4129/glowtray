use super::*;
use ort::{session::Session, value::Tensor};
use std::{mem::size_of, path::Path};
use windows::core::PSTR;
const FRAME: usize = 1280;
const LIMIT: f32 = 0.45;
type Fallible<T> = std::result::Result<T, Box<dyn std::error::Error>>;
struct Detector {
    mel: Session,
    embedding: Session,
    keyword: Session,
    samples: Vec<f32>,
    spectra: Vec<f32>,
    features: Vec<f32>,
    prev: f32,
    score: f32,
    frames: usize,
    active: usize,
}
fn infer(s: &mut Session, shape: Vec<usize>, input: &[f32]) -> Fallible<Vec<f32>> {
    let v = Tensor::from_array((shape, input.to_vec()))?;
    let out = s.run(ort::inputs![v])?;
    Ok(out[0].try_extract_tensor::<f32>()?.1.to_vec())
}
fn push(a: &mut [f32], data: &[f32]) {
    let n = a.len() - data.len();
    a.rotate_left(data.len());
    a[n..].copy_from_slice(data);
}
impl Detector {
    fn new(d: &Path) -> Fallible<Self> {
        let dll = d.join("onnxruntime.dll");
        if !dll.is_file() {
            return Err("Missing ONNX runtime".into());
        }
        static INIT: OnceLock<bool> = OnceLock::new();
        if !*INIT.get_or_init(|| ort::init_from(dll.to_string_lossy()).commit().is_ok()) {
            return Err("Runtime initialization failed".into());
        }
        let model = |n: &str| {
            Session::builder()?
                .with_intra_threads(1)?
                .with_inter_threads(1)?
                .commit_from_file(d.join(n))
        };
        Ok(Self {
            mel: model("melspectrogram.onnx")?,
            embedding: model("embedding_model.onnx")?,
            keyword: model("hey_jarvis_v0.1.onnx")?,
            samples: vec![0.; FRAME + 480],
            spectra: vec![1.; 76 * 32],
            features: vec![0.; 16 * 96],
            prev: 0.,
            score: 0.,
            frames: 0,
            active: 0,
        })
    }
    fn frame(&mut self, b: &[i16]) -> Fallible<bool> {
        let peak = b.iter().map(|x| x.unsigned_abs()).max().unwrap_or(0);
        if peak >= 300 {
            self.active = 27
        }
        if self.active == 0 {
            self.score = 0.;
            self.prev = 0.;
            return Ok(false);
        }
        self.active -= 1;
        self.samples.copy_within(FRAME.., 0);
        for (dst, x) in self.samples[480..].iter_mut().zip(b) {
            *dst = *x as f32
        }
        let mut mel = infer(&mut self.mel, vec![1, FRAME + 480], &self.samples)?;
        if mel.len() < 256 {
            return Err("Invalid mel shape".into());
        }
        for v in &mut mel {
            *v = *v / 10. + 2.;
        }
        push(&mut self.spectra, &mel[mel.len() - 256..]);
        let emb = infer(&mut self.embedding, vec![1, 76, 32, 1], &self.spectra)?;
        if emb.len() != 96 {
            return Err("Invalid embedding".into());
        }
        push(&mut self.features, &emb);
        let p = infer(&mut self.keyword, vec![1, 16, 96], &self.features)?[0];
        self.frames += 1;
        self.score = p;
        let wake = self.frames > 6 && self.prev >= LIMIT && p >= LIMIT;
        self.prev = p;
        Ok(wake)
    }
}
pub unsafe fn mic() -> Option<(u32, String)> {
    let mut available = Vec::new();
    for id in 0..waveInGetNumDevs() {
        let mut caps = WAVEINCAPSW::default();
        if waveInGetDevCapsW(id as usize, &mut caps, size_of::<WAVEINCAPSW>() as u32) == 0 {
            let name = caps.szPname;
            available.push((
                id,
                String::from_utf16_lossy(&name)
                    .trim_end_matches(char::from(0))
                    .to_owned(),
            ));
        }
    }
    select(available)
}
fn select(devices: Vec<(u32, String)>) -> Option<(u32, String)> {
    devices
        .into_iter()
        .filter(|(_, s)| !s.to_ascii_lowercase().contains("steam streaming"))
        .min_by_key(|(_, s)| !s.to_ascii_lowercase().contains("usb microphone"))
}
#[test]
fn reconnect() {
    let steam = (0, "Microphone (Steam Streaming Mic".to_owned());
    assert!(select(vec![steam.clone()]).is_none());
    assert_eq!(
        select(vec![steam, (1, "Microphone (USB microphone)".to_owned())])
            .unwrap()
            .0,
        1
    );
}
struct Input {
    device: (u32, String),
    checked: Instant,
    h: HWAVEIN,
    buf: Box<[[i16; FRAME]]>,
    hdr: Box<[WAVEHDR]>,
    count: usize,
    index: usize,
    seen: Instant,
}
impl Drop for Input {
    fn drop(&mut self) {
        unsafe {
            waveInReset(self.h);
            for w in self.hdr.iter_mut().take(self.count) {
                waveInUnprepareHeader(self.h, w, size_of::<WAVEHDR>() as u32);
            }
            waveInClose(self.h);
        }
    }
}
impl Input {
    unsafe fn open() -> Fallible<Self> {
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
        let device = mic().ok_or("Waiting for a microphone")?;
        if waveInOpen(Some(&mut h), device.0, &fmt, None, None, CALLBACK_NULL) != 0 {
            return Err("Default microphone unavailable".into());
        }
        let mut m = Self {
            h,
            buf: vec![[0; FRAME]; 8].into_boxed_slice(),
            hdr: vec![WAVEHDR::default(); 8].into_boxed_slice(),
            count: 0,
            index: 0,
            seen: Instant::now(),
            device,
            checked: Instant::now(),
        };
        let size = size_of::<WAVEHDR>() as u32;
        for i in 0..8 {
            let hdr = &mut m.hdr[i];
            hdr.lpData = PSTR(m.buf[i].as_mut_ptr().cast());
            hdr.dwBufferLength = (FRAME * 2) as u32;
            if waveInPrepareHeader(h, hdr, size) != 0 {
                return Err("Mic preparation failed".into());
            }
            m.count += 1;
            if waveInAddBuffer(h, hdr, size) != 0 {
                return Err("Mic buffer failed".into());
            }
        }
        if waveInStart(h) != 0 {
            return Err("Mic start failed".into());
        }
        Ok(m)
    }
}
pub struct Wake {
    input: Input,
    detector: Detector,
    pub peak: f32,
    pub score: f32,
    pub best: f32,
}
impl Wake {
    pub unsafe fn open() -> Fallible<Self> {
        if mic().is_none() {
            return Err("Waiting for USB microphone".into());
        }
        let detector = Detector::new(&super::voice::dir())?;
        Ok(Self {
            input: Input::open()?,
            detector,
            peak: 0.,
            score: 0.,
            best: 0.,
        })
    }
    pub unsafe fn heard(&mut self) -> Fallible<bool> {
        let m = &mut self.input;
        if m.checked.elapsed() > Duration::from_secs(3) {
            m.checked = Instant::now();
            if mic().as_ref() != Some(&m.device) {
                return Err("Microphone changed".into());
            }
        }
        let i = m.index;
        let hdr = &mut m.hdr[i];
        if std::ptr::addr_of!(hdr.dwFlags).read_volatile() & WHDR_DONE == 0 {
            if m.seen.elapsed() > Duration::from_secs(3) {
                return Err("Lost microphone".into());
            }
            thread::sleep(Duration::from_millis(25));
            return Ok(false);
        }
        m.seen = Instant::now();
        let block = m.buf[i];
        if waveInAddBuffer(m.h, hdr, size_of::<WAVEHDR>() as u32) != 0 {
            return Err("Input disconnected".into());
        }
        m.index = (i + 1) % 8;
        self.peak = block.iter().map(|x| x.unsigned_abs()).max().unwrap_or(0) as f32 / 32768.;
        let found = self.detector.frame(&block)?;
        self.score = self.detector.score;
        self.best = self.best.max(self.score);
        Ok(found)
    }
}
pub fn test_files() -> Fallible<()> {
    let mut d = Detector::new(&super::voice::dir())?;
    let mut log = String::new();
    for f in fs::read_dir("target/speech")? {
        let p = f?.path();
        let name = p.file_name().unwrap().to_string_lossy();
        if !name.starts_with("case-") && name != "wake.wav" {
            continue;
        }
        let bytes = fs::read(&p)?;
        let offset = bytes.windows(4).position(|w| w == b"data").unwrap() + 8;
        let mut samples = vec![0i16; FRAME * 22];
        samples.extend(
            bytes[offset..]
                .chunks_exact(2)
                .map(|b| i16::from_le_bytes([b[0], b[1]])),
        );
        samples.extend(vec![0; FRAME * 23]);
        d.active = 1000;
        d.frames = 0;
        d.prev = 0.;
        let mut hit = false;
        let mut peak = 0f32;
        for b in samples.chunks_exact(FRAME) {
            hit |= d.frame(b)?;
            peak = peak.max(d.score)
        }
        log += &format!("{name}  {hit}  {peak:.3}\n");
    }
    fs::write("target/wake-check.txt", log)?;
    Ok(())
}
