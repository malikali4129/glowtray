#[derive(Debug, PartialEq, Clone, Copy)]
pub struct Request {
    pub target: u8,
    pub strip: usize,
    pub room: usize,
    pub level: Option<u8>,
    pub color: Option<u32>,
}
fn normalize(raw: &str) -> String {
    let mut t = raw
        .to_lowercase()
        .replace("do no batt", "dono batt")
        .replace("ban kar", "band kar")
        .replace("light strip", "strip")
        .replace("l.e.d.", "led")
        .replace("l e d", "led");
    for (s, w) in [
        ("نہ ", " cancel "),
        ("ایل ای ڈی", " led "),
        ("ایل ایڈی", " led "),
        ("اسکرین", " screen "),
        ("سکرین", " screen "),
        ("بند", " off "),
        ("چالو", " on "),
        ("کھول", " on "),
        ("جلاؤ", " on "),
        ("جلادو", " on "),
        ("بند نہ", " cancel "),
        ("آن", " on "),
        ("آف", " off "),
        ("پٹی", " strip "),
        ("کمرے", " room "),
        ("کمرہ", " room "),
        ("روم", " room "),
        ("سٹرپ", " strip "),
        ("اسٹرپ", " strip "),
        ("سٹرِپ", " strip "),
        ("سٹِرپ", " strip "),
        ("دونوں", " both "),
        ("ساری", " both "),
        ("تمام", " both "),
        ("سب", " both "),
        ("نیلی", " blue "),
        ("نیلا", " blue "),
        ("بلیو", " blue "),
        ("سرخ", " red "),
        ("لال", " red "),
        ("ریڈ", " red "),
        ("ہرا", " green "),
        ("ہری", " green "),
        ("سبز", " green "),
        ("گرین", " green "),
        ("سفید", " white "),
        ("وائٹ", " white "),
        ("پیلا", " yellow "),
        ("پیلی", " yellow "),
        ("گلابی", " pink "),
        ("پنک", " pink "),
        ("جامنی", " purple "),
        ("رینبو", " rainbow "),
        ("میوزک", " music "),
        ("اگلا", " next "),
        ("اگلی", " next "),
        ("پچاس", " 50 "),
        ("سو فیصد", " 100 "),
        ("فیصد", " percent "),
        ("برائٹنس", " brightness "),
        ("برائٹ نیس", " brightness "),
        ("روشنی", " brightness "),
        ("کم کرو", " dim "),
        ("زیادہ کرو", " brighter "),
        ("بڑھا", " brighter "),
        ("لائٹ", " light "),
        ("بتی", " light "),
        ("نہیں", " cancel "),
        ("مت", " cancel "),
        ("منسوخ", " cancel "),
    ] {
        t = t.replace(s, w);
    }
    t.chars()
        .map(|c| {
            if ('۰'..='۹').contains(&c) {
                (b'0' + (c as u32 - 0x6f0) as u8) as char
            } else if c.is_alphanumeric() {
                c
            } else {
                ' '
            }
        })
        .collect::<String>()
        .split_whitespace()
        .map(|s| match s {
            "band" | "bund" | "bnd" => "off",
            "jala" | "jaladu" | "jalado" | "chalao" | "chalu" => "on",
            "dono" | "donon" | "sari" | "saari" | "sab" => "both",
            "kamre" | "kamray" | "kamra" | "kamrey" => "room",
            "neela" | "neeli" | "nila" => "blue",
            "hara" | "sabz" | "hari" => "green",
            "laal" | "lal" => "red",
            "safed" | "safaid" => "white",
            "gulabi" => "pink",
            "peela" => "yellow",
            "pachas" | "pachaas" => "50",
            "fifty" => "50",
            "twenty" => "20",
            "thirty" => "30",
            "forty" => "40",
            "sixty" => "60",
            "seventy" => "70",
            "eighty" => "80",
            "ninety" => "90",
            "ten" => "10",
            "hundred" => "100",
            "roshni" => "brightness",
            "agla" => "next",
            "leds" | "led" | "strips" => "strip",
            _ => s,
        })
        .collect::<Vec<_>>()
        .join(" ")
}
pub fn language(raw: &str) -> &'static str {
    let t = raw.to_lowercase();
    let words: Vec<_> = t.split(|c: char| !c.is_alphabetic()).collect();
    let ur = t.chars().any(|c| ('\u{600}'..='\u{6ff}').contains(&c))
        || words.iter().any(|s| {
            [
                "ki", "ko", "ka", "batti", "jaladu", "battia", "kardu", "karo", "kar", "kamray",
                "kamre", "kardo", "band", "dono", "kr",
            ]
            .contains(s)
        });
    if !ur {
        "en"
    } else if words.iter().any(|s| {
        [
            "strip",
            "led",
            "screen",
            "music",
            "brightness",
            "percent",
            "room",
            "lights",
            "light",
            "red",
            "green",
            "blue",
            "on",
            "off",
            "pink",
            "yellow",
            "purple",
            "cyan",
            "white",
            "rainbow",
            "sync",
            "flash",
            "reset",
            "color",
            "next",
            "orange",
            "solid",
        ]
        .contains(s)
    }) || [
        "ایل ای",
        "برائٹ",
        "سٹرپ",
        "ٹرپ",
        "بلیو",
        "گرین",
        "روم",
        "میوزک",
        "ریڈ",
    ]
    .iter()
    .any(|w| t.contains(w))
    {
        "mix"
    } else {
        "ur"
    }
}
fn has(t: &str, list: &str) -> bool {
    t.split_whitespace()
        .any(|w| list.split_whitespace().any(|s| s == w))
}
pub fn target(raw: &str) -> u8 {
    let t = normalize(raw);
    if has(&t, "cancel never not nahi mat don dont no") {
        return 0;
    }
    if has(&t, "both all") {
        return 3;
    }
    u8::from(has(&t, "strip ribbon")) + 2 * u8::from(has(&t, "room ceiling"))
}
pub fn parse(raw: &str, brightness: u8) -> Option<Request> {
    let t = normalize(raw);
    let h = |s| has(&t, s);
    if (h("on") && h("off")) || h("thank thanks goodbye subscribe youtube") {
        return None;
    }
    if h("cancel never not dont don nahi mat no") || (h("stop") && !t.contains("stop effect")) {
        return None;
    }
    let mut r = Request {
        target: target(raw),
        strip: 0,
        room: 0,
        level: None,
        color: None,
    };
    let actions = [
        ("off", 2, 101),
        ("on", 1, 100),
        ("rainbow", 4, 0),
        ("music pulse", 6, 0),
        ("screen ambilight", 5, 0),
        ("solid", 1, 0),
        ("reconnect relink", 7, 0),
        ("next", 0, 103),
        ("reset", 0, 104),
        ("flash", 0, 111),
        ("smooth", 0, 112),
    ];
    let mut count = 0;
    if !h("on off")
        && (h("brightness percent brighter dim darker increase decrease") || raw.contains('%'))
    {
        let nums = t
            .split_whitespace()
            .filter_map(|v| v.parse::<u16>().ok())
            .collect::<Vec<_>>();
        let level = match nums.as_slice() {
            [n] if *n <= 100 => *n as u8,
            [1, 100] => 100,
            [] if h("brighter increase") => brightness.saturating_add(10).min(100),
            [] if h("dim darker decrease") => brightness.saturating_sub(10).max(1),
            _ => return None,
        };
        r.strip = if level == 0 { 2 } else { 1 };
        r.level = Some(level);
        count += 1;
    }
    for (names, c, id) in [
        ("red", 0xff0000, 115),
        ("green", 0x00ff00, 114),
        ("blue", 0x0000ff, 113),
        ("cyan", 0x00ffff, 116),
        ("pink rose", 0xff1469, 117),
        ("yellow", 0xffff00, 118),
        ("white", 0xffffff, 110),
        ("purple violet", 0x8700ff, 0),
        ("orange", 0xff8000, 0),
        ("mint", 0x00ff95, 0),
        ("ice", 0x28ceff, 0),
        ("warm", 0xffae65, 0),
    ] {
        if h(names) && !(names == "white" && h("warm reset")) {
            r.strip = 1;
            r.color = Some(c);
            r.room = id;
            count += 1;
        }
    }
    if t.contains("stop effect") {
        r.strip = 1;
        count += 1;
    }
    for (name, a, b) in actions {
        if h(name) && !(name == "on" && (count > 0 || h("music rainbow screen flash smooth"))) {
            count += 1;
            r.strip = a;
            r.room = b;
        }
    }
    if count != 1 || t.split_whitespace().count() > 20 {
        return None;
    }
    if r.target == 0 {
        if r.strip == 0 {
            r.target = 2
        } else if r.room == 0 {
            r.target = 1
        }
    }
    if !r.supports(r.target) {
        return None;
    }
    Some(r)
}
impl Request {
    pub fn supports(self, t: u8) -> bool {
        (t & 1 == 0 || self.strip != 0) && (t & 2 == 0 || self.room != 0)
    }
}
#[test]
fn commands() {
    for (s, t, a, b) in [
        ("strip ko blue kar do", 1, 1, 113),
        ("کمرے کی روشنی بند کرو", 2, 2, 101),
        ("ساری لائٹس بند کر دو", 3, 2, 101),
        ("Make it blue", 0, 1, 113),
        ("room reset white", 2, 0, 104),
        ("enable screen sync", 1, 5, 0),
        ("both lights on", 3, 1, 100),
    ] {
        let r = parse(s, 50).unwrap_or_else(|| panic!("{}", s));
        assert_eq!((r.target, r.strip, r.room), (t, a, b))
    }
    assert_eq!(
        parse("LED ki brightness fifty percent kar do", 90)
            .unwrap()
            .level,
        Some(50)
    );
    for t in [
        "don't turn off",
        "both purple",
        "blue red",
        "room brightness 40",
        "turn on and off",
        "thank you",
        "",
    ] {
        assert_eq!(parse(t, 50), None, "{}", t)
    }
}

#[test]
fn bilingual() {
    assert_eq!(language("Kamre ki batti band kar do"), "ur");
    assert_eq!(language("LED strip ko blue kar do"), "mix");
    assert_eq!(language("turn off both lights"), "en");
    assert_eq!(target("دونوں"), 3);
    assert_eq!(target("room"), 2);
    assert_eq!(
        parse("LED strip ko blue kar do", 40).unwrap().color,
        Some(255)
    );
    assert_eq!(parse("Kamre ki batti band kar do", 40).unwrap().target, 2);
    assert_eq!(parse("Jarvis", 40), None);
}
