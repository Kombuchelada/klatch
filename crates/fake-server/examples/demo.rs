//! A server full of invented conversations on http://127.0.0.1:4321.
//! `scripts/demo` starts the app against it. A new message arrives every few seconds.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::{Engine, engine::general_purpose::STANDARD};
use klatch_fake_server::Server;
use serde_json::json;

const MIN: i64 = 60_000;
const DAY: i64 = 24 * 60 * MIN;

/// A lake in the evening, drawn here so that no photo has to be shipped.
fn lake(x: f32, y: f32) -> [u8; 3] {
    let mix = |a: [f32; 3], b: [f32; 3], t: f32| {
        [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t.clamp(0.0, 1.0))
    };
    let shore = 0.62;
    let land = |x: f32, y: f32| {
        let far = 0.40 + 0.05 * (x * 7.0).sin() + 0.03 * (x * 17.0 + 1.0).sin();
        let near = 0.53 + 0.04 * (x * 5.0 + 2.0).sin() + 0.008 * (x * 90.0).sin();
        let sun = ((x - 0.68) * 1.5).hypot(y - 0.34);
        let sky = mix([72.0, 104.0, 158.0], [250.0, 190.0, 140.0], y / 0.5);
        let sky = mix([255.0, 226.0, 180.0], sky, sun * 3.2);
        if y > near {
            [38.0, 62.0, 66.0]
        } else if y > far {
            mix([92.0, 108.0, 140.0], [142.0, 134.0, 150.0], (y - far) * 6.0)
        } else if sun < 0.055 {
            [255.0, 246.0, 220.0]
        } else {
            sky
        }
    };
    let color = if y < shore {
        land(x, y)
    } else {
        // The far side again, upside down, darker and broken up by ripples.
        let depth = (y - shore) / (1.0 - shore);
        let ripple = 0.012 * (y * 240.0 / (0.4 + depth)).sin() * (0.3 + depth);
        let mirrored = land(x + ripple, shore - (y - shore) * 1.3 + ripple);
        mix(mirrored, [28.0, 48.0, 72.0], 0.25 + 0.35 * depth)
    };
    color.map(|c| c as u8)
}

/// Written by hand to avoid an image library.
fn png(w: u32, h: u32) -> Vec<u8> {
    let crc = |data: &[u8]| {
        !data.iter().fold(!0u32, |mut c, b| {
            c ^= u32::from(*b);
            (0..8).for_each(|_| {
                c = if c & 1 == 1 {
                    0xEDB8_8320 ^ (c >> 1)
                } else {
                    c >> 1
                }
            });
            c
        })
    };
    let mut raw = Vec::new();
    for y in 0..h {
        raw.push(0);
        for x in 0..w {
            raw.extend(lake(x as f32 / w as f32, y as f32 / h as f32));
        }
    }
    let (mut a, mut b) = (1u32, 0u32);
    for v in &raw {
        a = (a + u32::from(*v)) % 65521;
        b = (b + a) % 65521;
    }
    let mut z = vec![0x78, 0x01];
    let blocks: Vec<&[u8]> = raw.chunks(65535).collect();
    for (i, block) in blocks.iter().enumerate() {
        let len = block.len() as u16;
        z.push(u8::from(i + 1 == blocks.len()));
        z.extend(len.to_le_bytes());
        z.extend((!len).to_le_bytes());
        z.extend(*block);
    }
    z.extend((b << 16 | a).to_be_bytes());
    let mut header = [w.to_be_bytes(), h.to_be_bytes()].concat();
    header.extend([8, 2, 0, 0, 0]);
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    for (name, data) in [(b"IHDR", header), (b"IDAT", z), (b"IEND", vec![])] {
        out.extend((data.len() as u32).to_be_bytes());
        let body = [name.as_slice(), &data].concat();
        out.extend(&body);
        out.extend(crc(&body).to_be_bytes());
    }
    out
}

/// The lake again, drifting by. Its colours are cut down to 6 x 7 x 3 levels, and it isn't
/// compressed: a clear code comes before the codes would get longer.
fn gif(w: u16, h: u16, frames: u16) -> Vec<u8> {
    let mut out = b"GIF89a".to_vec();
    out.extend([w.to_le_bytes(), h.to_le_bytes()].concat());
    out.extend([0xF6, 0, 0]);
    for i in 0..128u16 {
        out.extend([i / 21 * 51, i / 3 % 7 * 42, i % 3 * 127].map(|c| c.min(255) as u8));
    }
    out.extend(b"\x21\xFF\x0BNETSCAPE2.0\x03\x01\0\0\0");
    for frame in 0..frames {
        out.extend([0x21, 0xF9, 4, 0, 12, 0, 0, 0, 0x2C, 0, 0, 0, 0]);
        out.extend([w.to_le_bytes(), h.to_le_bytes()].concat());
        out.extend([0, 7]);
        let mut codes = Vec::new();
        for i in 0..u32::from(w) * u32::from(h) {
            if i % 120 == 0 {
                codes.push(128);
            }
            let (x, y) = (i % u32::from(w), i / u32::from(w));
            let drift = f32::from(frame) / f32::from(frames) * 0.3;
            let [r, g, b] = lake(x as f32 / f32::from(w) + drift, y as f32 / f32::from(h));
            codes.push((r / 51).min(5) * 21 + (g / 42).min(6) * 3 + (b / 86).min(2));
        }
        codes.push(129);
        for block in codes.chunks(255) {
            out.push(block.len() as u8);
            out.extend(block);
        }
        out.push(0);
    }
    out.push(0x3B);
    out
}

/// A falling and rising tone, as a WAV file.
fn voice(seconds: u32) -> Vec<u8> {
    let (rate, len) = (8000u32, 8000 * seconds);
    let mut out = b"RIFF".to_vec();
    out.extend((36 + len).to_le_bytes());
    out.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    out.extend([rate.to_le_bytes(), rate.to_le_bytes()].concat());
    out.extend(b"\x01\0\x08\0data");
    out.extend(len.to_le_bytes());
    out.extend((0..len).map(|i| {
        let t = i as f32 / rate as f32;
        (128.0 + 30.0 * (t * 1400.0 + 60.0 * (t * 3.0).sin()).sin()) as u8
    }));
    out
}

const LIVE: [&str; 6] = [
    "The door code is 4821, the owner says",
    "Has anybody seen the tent pegs?",
    "Found them",
    "These are not our tent pegs",
    "The forecast says sun all weekend",
    "I'm packing the raincoats anyway",
];

#[tokio::main]
async fn main() {
    let s = Server::start(&format!(
        "127.0.0.1:{}",
        std::env::args().nth(1).as_deref().unwrap_or("4321")
    ))
    .await;
    s.set_private_api(true);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("after 1970")
        .as_millis() as i64;
    let (ana, ben, cleo) = ("+12125550101", "+12125550102", "+12125550103");
    for (name, phone) in [
        ("Ana Ribeiro", ana),
        ("Ben Okafor", ben),
        ("Cleo Martin", cleo),
        // Nobody has written to these two yet.
        ("Luca Moretti", "+39 02 1234 5678"),
        ("Maya Stein", "(212) 555-0188"),
    ] {
        s.add_contact(name, phone);
    }
    s.add_photo("Ben Okafor", &STANDARD.encode(png(300, 200)));
    let (a, g) = ("any;-;+12125550101", "any;+;chat100");
    s.add_chat(a, "", &[ana]);
    s.add_chat(g, "Lake weekend", &[ana, ben, cleo]);
    let mut n = 0;
    let mut say =
        |chat: &str, from: Option<&str>, at: i64, text: &str, extra: serde_json::Value| {
            n += 1;
            s.add_message(chat, &format!("demo-{n}"), from, at, text, extra);
            format!("demo-{n}")
        };

    let older = [
        (true, "Morning! Did the kayak rack ever turn up?"),
        (false, "It did, two weeks late and in three separate boxes"),
        (true, "Naturally"),
        (
            false,
            "The instructions are for a different rack, so I'm going by the picture on the lid. \
             If it falls off somewhere on the motorway, remember that I was optimistic about it.",
        ),
        (true, "I'll bring the good straps"),
        (true, "And a camera"),
        (false, "Very supportive"),
        (true, "Lunch on Thursday?"),
        (false, "Thursday works. The noodle place?"),
        (
            true,
            "Yes, but early. Last time we stood outside for forty minutes, in the rain, while \
             Cleo explained the rules of cricket to somebody who hadn't asked.",
        ),
        (false, "I was the somebody"),
    ];
    for (i, (hers, text)) in older.iter().cycle().take(400).enumerate() {
        say(
            a,
            hers.then_some(ana),
            now - 9 * DAY + i as i64 * 20 * MIN,
            text,
            json!({}),
        );
    }
    say(
        a,
        Some(ana),
        now - DAY - 40 * MIN,
        "Did the library email you back?",
        json!({}),
    );
    say(
        a,
        None,
        now - DAY - 38 * MIN,
        "Yes! The code is 482913, it works until Friday",
        json!({"dateRead": now - DAY}),
    );
    say(
        a,
        Some(ana),
        now - 50 * MIN,
        "Perfect. Directions are here https://example.com/map?from=home&to=lake and parking is free",
        json!({}),
    );
    let q = say(
        a,
        Some(ana),
        now - 47 * MIN,
        "Should I bring the big cooler or the small one?",
        json!({}),
    );
    s.add_file("photo-1", "image/png", png(900, 600));
    say(
        a,
        Some(ana),
        now - 48 * MIN,
        "\u{fffc}",
        json!({"attachments": [
        {"guid": "photo-1", "mimeType": "image/png", "transferName": "lake.png", "totalBytes": 1_600_000, "width": 900, "height": 600}]}),
    );
    say(
        a,
        None,
        now - 20 * MIN,
        "The big one. We're six people\nand Ben eats for two",
        json!({"threadOriginatorGuid": q, "dateDelivered": now - 20 * MIN, "dateEdited": now - 19 * MIN}),
    );
    say(
        a,
        Some(ana),
        now - 19 * MIN,
        "Loved it",
        json!({"associatedMessageGuid": format!("p:0/{q}"), "associatedMessageType": "love"}),
    );
    say(a, Some(ana), now - 18 * MIN, "😂😂", json!({}));

    say(
        g,
        Some(ben),
        now - 3 * DAY,
        "",
        json!({"itemType": 2, "groupTitle": "Lake weekend"}),
    );
    let plan = say(
        g,
        Some(ben),
        now - 2 * 60 * MIN,
        "Leaving at 8 sharp on Saturday",
        json!({}),
    );
    say(
        g,
        Some(cleo),
        now - 119 * MIN,
        "8 as in 8, or 8 as in 9:15?",
        json!({}),
    );
    say(
        g,
        Some(cleo),
        now - 118 * MIN,
        "Asking for a friend",
        json!({}),
    );
    say(
        g,
        None,
        now - 117 * MIN,
        "I'll drive the second car",
        json!({"error": 22}),
    );
    for (who, kind, text) in [
        (ana, "like", ""),
        (cleo, "2006", "Reacted 🔥 to “Leaving at 8 sharp”"),
    ] {
        say(
            g,
            Some(who),
            now - 116 * MIN,
            text,
            json!({"associatedMessageGuid": format!("p:0/{plan}"), "associatedMessageType": kind}),
        );
    }
    s.add_file("doc-1", "application/pdf", b"%PDF-1.4\n%demo\n".to_vec());
    say(
        g,
        Some(ben),
        now - 100 * MIN,
        "\u{fffc}",
        json!({"attachments": [
        {"guid": "doc-1", "mimeType": "application/pdf", "transferName": "Cabin rental.pdf", "totalBytes": 184_000}]}),
    );

    say(
        g,
        Some(ben),
        now - 98 * MIN,
        "I'm already out $150 on drum heads",
        json!({}),
    );

    let ben_chat = "any;-;+12125550102";
    s.add_chat(ben_chat, "", &[ben]);
    let unread = say(
        ben_chat,
        Some(ben),
        now - 3 * 60 * MIN,
        "Did you see the forecast?",
        json!({}),
    );
    s.set_unread(&unread, true);
    s.add_file("voice-1", "audio/mp3", voice(7));
    s.add_file("gif-1", "image/gif", gif(240, 160, 24));
    // A recorded message has no type.
    for (id, file) in [
        (
            "voice-1",
            json!({"transferName": "Audio Message.caf", "totalBytes": 56_044}),
        ),
        (
            "gif-1",
            json!({"transferName": "lake.gif", "mimeType": "image/gif", "totalBytes": 926_000, "width": 240, "height": 160}),
        ),
    ] {
        let mut file = file;
        file["guid"] = json!(id);
        say(
            ben_chat,
            Some(ben),
            now - 181 * MIN,
            "\u{fffc}",
            json!({"attachments": [file]}),
        );
    }
    let names = [
        ("Dana Whitfield", "Sounds good, see you then"),
        ("Élodie Marchand", "I found your umbrella"),
        ("Farid Haddad", "Can you send me that recipe?"),
        ("Grace Lindqvist", "Happy birthday!! 🎂"),
        ("Hiro Tanaka", "Just landed, what a flight"),
        ("Ines Castellanos", "The keys are with the neighbour"),
        ("Jonas", "ok"),
        ("Keiko Mori", "Thank you for yesterday"),
    ];
    let lakes = [
        "Is the lake warm enough to swim yet?",
        "We could rent the cabin by the lake again",
        "The road around the lake is closed until June",
        "Pictures from the lake are in the album",
        "No signal at the lake, I'll call tonight",
        "Whoever pushed me into the lake owes me a phone",
        "lake?",
        "Next year a lake without mosquitoes, please",
    ];
    for (i, (name, text)) in names.into_iter().enumerate() {
        let i = i as i64;
        let phone = format!("+1212555{:04}", 200 + i);
        let guid = format!("any;-;{phone}");
        s.add_contact(name, &phone);
        s.add_chat(&guid, "", &[&phone]);
        say(
            &guid,
            (i % 3 > 0).then_some(&phone),
            now - (20 + 9 * i) * DAY,
            lakes[i as usize],
            json!({}),
        );
        say(&guid, Some(&phone), now - (1 + i) * DAY, text, json!({}));
    }

    // Listed, but not on the server's disk.
    say(
        "any;-;+12125550200",
        Some("+12125550200"),
        now - DAY - MIN,
        "\u{fffc}",
        json!({"attachments": [
        {"guid": "gone", "mimeType": "image/jpeg", "transferName": "IMG_20261227_194205461.jpg", "totalBytes": 3_572_843, "width": 4032, "height": 3024}]}),
    );

    for i in 0..40 {
        let phone = format!("+1646555{:04}", 100 + i);
        let guid = format!("any;-;{phone}");
        s.add_chat(&guid, "", &[&phone]);
        let id = say(
            &guid,
            Some(&phone),
            now - (4 + i) * DAY,
            "Your appointment is confirmed.",
            json!({}),
        );
        s.set_filtered(&guid, if i % 5 == 0 { 2 } else { 1 });
        s.set_unread(&id, i < 3);
    }

    // Seconds between new messages.
    let pause = std::env::args()
        .nth(2)
        .and_then(|a| a.parse().ok())
        .unwrap_or(8);
    for i in 0..i32::MAX {
        tokio::time::sleep(Duration::from_secs(pause)).await;
        let at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("after 1970")
            .as_millis() as i64;
        let m = s.add_message(
            g,
            &format!("live-{i}"),
            Some(ben),
            at,
            LIVE[i as usize % LIVE.len()],
            json!({}),
        );
        s.emit("new-message", m);
    }
}
