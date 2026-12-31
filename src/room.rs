use aes::cipher::{BlockEncryptMut, KeyIvInit, block_padding::Pkcs7};
use base64::{Engine, engine::general_purpose::STANDARD};
use md5::{Digest, Md5};
use serde_json::{Value, json};
use std::{
    fs,
    io::{Read, Write},
    net::{SocketAddr, TcpStream},
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
type Res<T> = Result<T, Box<dyn std::error::Error>>;
pub static BUSY: AtomicBool = AtomicBool::new(false);
pub static STATUS: Mutex<&str> = Mutex::new("Room lights");
fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64()
}
fn statefile() -> std::path::PathBuf {
    super::path().with_file_name("room.json")
}
pub fn config() -> Res<Value> {
    let p = std::path::PathBuf::from(std::env::var("APPDATA")?)
        .join("eWeLinkLightController/config.json");
    let mut c: Value = serde_json::from_slice(&fs::read(&p)?)?;
    if !c["state"].is_object()
        || c["modes"]
            .as_array()
            .is_none_or(|m| m.is_empty() || m.len() > 64)
    {
        return Err("Missing modes".into());
    }
    let q = statefile();
    if q.exists() && q.metadata()?.modified()? > p.metadata()?.modified()? {
        let state: Value = serde_json::from_slice(&fs::read(q)?)?;
        if state.is_object() {
            c["state"] = state
        }
    }
    Ok(c)
}
fn address(c: &Value) -> Res<SocketAddr> {
    let ip: std::net::Ipv4Addr = c["device"]["ip"].as_str().ok_or("IP")?.trim().parse()?;
    if !ip.is_private() {
        return Err("LAN address required".into());
    }
    Ok(SocketAddr::new(
        ip.into(),
        c["device"]["port"].as_u64().unwrap_or(8081).try_into()?,
    ))
}
fn payload(c: &Value, data: Value) -> Res<String> {
    let d = &c["device"];
    let id = d["deviceId"].as_str().ok_or("ID")?.trim();
    let key = d["deviceKey"].as_str().ok_or("key")?.trim();
    if id.is_empty() || key.is_empty() {
        return Err("Missing configuration".into());
    }
    let mut iv = [0u8; 16];
    getrandom::fill(&mut iv).map_err(|_| "RNG")?;
    let enc = cbc::Encryptor::<aes::Aes128>::new(&Md5::digest(key.as_bytes()), &iv.into());
    let bytes = enc.encrypt_padded_vec_mut::<Pkcs7>(data.to_string().as_bytes());
    Ok(json!({"sequence":((now()*1000.) as u64).to_string(),"deviceid":id,"selfApikey":"123","encrypt":true,"iv":STANDARD.encode(iv),"data":STANDARD.encode(bytes)}).to_string())
}
fn request(c: &Value, path: &str, data: Value) -> Res<()> {
    let addr = address(c)?;
    let body = payload(c, data)?;
    exchange(c, path, addr, &body)
}
fn exchange(c: &Value, path: &str, addr: SocketAddr, body: &str) -> Res<()> {
    let timeout = Duration::from_secs_f64(setting(c, "timeout", 3.).clamp(0.5, 10.));
    let mut sock = TcpStream::connect_timeout(&addr, timeout)?;
    sock.set_read_timeout(Some(timeout))?;
    sock.set_write_timeout(Some(timeout))?;
    sock.write_all(format!("POST /zeroconf/{path} HTTP/1.1\r\nHost: {addr}\r\nUser-Agent: GlowTray/0.1\r\nAccept: */*\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).as_bytes())?;
    let mut buf = [0; 4096];
    let mut all = Vec::new();
    while all.len() < 65536 {
        let n = sock.read(&mut buf)?;
        if n == 0 {
            break;
        }
        all.extend_from_slice(&buf[..n]);
        if let Some(i) = all.windows(4).position(|a| a == b"\r\n\r\n") {
            let body = &all[i + 4..];
            if let Some(start) = body.iter().position(|&b| b == b'{') {
                if let Some(Ok(v)) = serde_json::Deserializer::from_slice(&body[start..])
                    .into_iter::<Value>()
                    .next()
                {
                    if v["error"] == 0 {
                        return Ok(());
                    }
                    return Err(format!("Switch code {}", v["error"].as_i64().unwrap_or(-1)).into());
                }
            }
        }
    }
    Err(format!(
        "Response size {}, HTTP {:?}",
        all.len(),
        all.get(9..12)
            .and_then(|s| std::str::from_utf8(s).ok())
            .and_then(|s| s.parse::<u16>().ok())
    )
    .into())
}
pub fn probe() -> Res<()> {
    let c = config()?;
    let a = address(&c)?;
    let _ = TcpStream::connect_timeout(&a, Duration::from_secs(3))?;
    Ok(())
}
fn setting(c: &Value, k: &str, d: f64) -> f64 {
    c["timing"][k].as_f64().unwrap_or(d).clamp(0., 30.)
}
fn sleep(t: f64) {
    thread::sleep(Duration::from_secs_f64(t))
}
fn save(c: &Value) -> Res<()> {
    let p = statefile();
    fs::create_dir_all(p.parent().unwrap())?;
    let temp = p.with_extension("tmp");
    fs::write(&temp, c["state"].to_string())?;
    fs::rename(temp, p)?;
    Ok(())
}
fn power(c: &mut Value, on: bool) -> Res<()> {
    let v = if on { "on" } else { "off" };
    let data =
        json!({"switches":[{"switch":v,"outlet":c["device"]["outlet"].as_u64().unwrap_or(0)}]});
    request(c, "switches", data)?;
    if !on {
        c["state"]["lastOffAt"] = json!(now());
    } else if c["state"]["power"] == "off" {
        let n = c["modes"].as_array().unwrap().len() as u64;
        let elapsed = now() - c["state"]["lastOffAt"].as_f64().unwrap_or(0.);
        c["state"]["currentMode"] = if elapsed >= setting(c, "resetThreshold", 2.) {
            json!(0)
        } else {
            json!(c["state"]["currentMode"].as_u64().map(|m| (m % n + 1) % n))
        };
    }
    c["state"]["power"] = json!(v);
    Ok(())
}
fn route(cur: Option<usize>, target: usize, n: usize, step: f64, reset: f64) -> (bool, usize) {
    if let Some(i) = cur {
        let k = (target + n - i % n) % n;
        if k as f64 * step <= reset + target as f64 * step {
            return (false, k);
        }
    }
    (true, target)
}
fn act(c: &mut Value, id: usize) -> Res<()> {
    let off = c["state"]["power"] == "off";
    let n = c["modes"].as_array().unwrap().len();
    let gap = setting(c, "offGap", 0.3);
    let settle = setting(c, "stepSettle", 0.2);
    let reset = setting(c, "resetWait", 3.).max(setting(c, "resetThreshold", 2.));
    let target = match id {
        100 => return power(c, true),
        101 => return power(c, false),
        102 => return power(c, off),
        103 => {
            if off {
                0
            } else {
                c["state"]["currentMode"]
                    .as_u64()
                    .map_or(0, |m| (m as usize % n + 1) % n)
            }
        }
        104 => 0,
        110.. if id < 110 + n => id - 110,
        _ => return Err("Mode".into()),
    };
    if off && id != 104 {
        power(c, true)?;
        sleep(settle)
    }
    let cur = if id == 104 {
        None
    } else {
        c["state"]["currentMode"].as_u64().map(|i| i as usize)
    };
    let (restart, count) = route(cur, target, n, gap + settle, reset);
    if restart {
        power(c, false)?;
        sleep(reset);
        power(c, true)?;
        sleep(settle)
    }
    for _ in 0..count {
        power(c, false)?;
        sleep(gap);
        power(c, true)?;
        sleep(settle)
    }
    if c["state"]["currentMode"] != target {
        return Err("Mode timing".into());
    }
    Ok(())
}
pub fn run(id: usize) {
    if BUSY.swap(true, Ordering::SeqCst) {
        return;
    }
    *STATUS.lock().unwrap() = "Room lights • working…";
    thread::spawn(move || {
        let result = config().and_then(|mut c| {
            let r = act(&mut c, id);
            if r.is_err() {
                c["state"]["currentMode"] = Value::Null;
            }
            save(&c)?;
            r
        });
        *STATUS.lock().unwrap() = if result.is_ok() {
            "Room lights • sent"
        } else {
            "Room lights • check connection"
        };
        BUSY.store(false, Ordering::SeqCst);
    });
}
#[test]
fn routes() {
    assert_eq!(route(Some(8), 0, 9, 0.5, 3.), (false, 1));
    assert_eq!(route(Some(1), 0, 9, 0.5, 3.), (true, 0));
    assert_eq!(route(None, 3, 9, 0.5, 3.), (true, 3));
}
#[test]
fn encrypted_message() {
    let c = json!({"device":{"deviceId":"demo","deviceKey":"test"}});
    let data = json!({"switches":[{"switch":"off","outlet":0}]});
    let p = payload(&c, data.clone()).unwrap();
    assert!(!p.contains("switches"));
    assert_ne!(p, payload(&c, data).unwrap());
}

#[test]
fn local_switch() {
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = server.local_addr().unwrap();
    let t = thread::spawn(move || {
        let (mut client, _) = server.accept().unwrap();
        client
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let mut req = Vec::new();
        let mut block = [0u8; 512];
        loop {
            let n = client.read(&mut block).unwrap();
            assert!(n > 0);
            req.extend_from_slice(&block[..n]);
            if req.ends_with(b"}") {
                break;
            }
        }
        let text = String::from_utf8(req).unwrap();
        assert!(text.starts_with("POST /zeroconf/switches HTTP/1.1"));
        let p: Value = serde_json::from_str(text.split_once("\r\n\r\n").unwrap().1).unwrap();
        use aes::cipher::BlockDecryptMut;
        let iv = STANDARD.decode(p["iv"].as_str().unwrap()).unwrap();
        let dec =
            cbc::Decryptor::<aes::Aes128>::new_from_slices(&Md5::digest(b"demo"), &iv).unwrap();
        let data = dec
            .decrypt_padded_vec_mut::<Pkcs7>(&STANDARD.decode(p["data"].as_str().unwrap()).unwrap())
            .unwrap();
        let data: Value = serde_json::from_slice(&data).unwrap();
        assert_eq!(data["switches"][0]["switch"], "on");
        client
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 11\r\n\r\n{\"error\":0}")
            .unwrap();
    });
    let c = json!({"device":{"deviceId":"demo","deviceKey":"demo"}});
    exchange(
        &c,
        "switches",
        addr,
        &payload(&c, json!({"switches":[{"switch":"on","outlet":0}]})).unwrap(),
    )
    .unwrap();
    t.join().unwrap();
}
