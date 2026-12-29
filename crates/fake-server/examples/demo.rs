//! A server full of invented conversations on http://127.0.0.1:4321.
//! `scripts/demo` starts the app against it. A new message arrives every few seconds.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::{Engine, engine::general_purpose::STANDARD};
use kbubbles_fake_server::Server;
use serde_json::json;

const MIN: i64 = 60_000;
const DAY: i64 = 24 * 60 * MIN;

/// A gradient to stand in for a photo, written by hand to avoid an image library.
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
            raw.extend([
                (60 + 120 * x / w) as u8,
                (90 + 100 * y / h) as u8,
                (200 - 80 * x / w) as u8,
            ]);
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

#[tokio::main]
async fn main() {
    let s = Server::start(&format!(
        "127.0.0.1:{}",
        std::env::args().nth(1).as_deref().unwrap_or("4321")
    ))
    .await;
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

    for i in 0..400 {
        let from = if i % 3 == 0 { None } else { Some(ana) };
        let long = "This one runs a little longer so that it wraps over a few lines, the way real messages do when somebody has a lot to say. ".repeat(1 + i % 3);
        let text = if i % 7 == 0 {
            long
        } else {
            format!("Older message number {i}")
        };
        say(
            a,
            from,
            now - 9 * DAY + i as i64 * 20 * MIN,
            &text,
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
        "Perfect. Directions are here https://example.com/map?from=home&to=lake and <b>parking</b> is free",
        json!({}),
    );
    let q = say(
        a,
        Some(ana),
        now - 49 * MIN,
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
        {"guid": "photo-1", "mimeType": "image/png", "transferName": "cooler.png", "totalBytes": 1_600_000, "width": 900, "height": 600}]}),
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

    // Listed, but not on the server's disk.
    say(
        g,
        Some(cleo),
        now - 99 * MIN,
        "\u{fffc}",
        json!({"attachments": [
        {"guid": "gone", "mimeType": "image/jpeg", "transferName": "IMG_20261227_194205461.jpg", "totalBytes": 3_572_843, "width": 4032, "height": 3024}]}),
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
    let names = [
        "Dana Whitfield",
        "Élodie Marchand",
        "Farid Haddad",
        "Grace Lindqvist",
        "Hiro Tanaka",
        "Ines Castellanos",
        "Jonas",
        "Keiko Mori",
    ];
    for (i, name) in names.into_iter().enumerate() {
        let i = i as i64;
        let phone = format!("+1212555{:04}", 200 + i);
        let guid = format!("any;-;{phone}");
        s.add_contact(name, &phone);
        s.add_chat(&guid, "", &[&phone]);
        say(
            &guid,
            Some(&phone),
            now - (1 + i) * DAY,
            "Sounds good, see you then",
            json!({}),
        );
    }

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
            &format!("Live message {}", i + 1),
            json!({}),
        );
        s.emit("new-message", m);
    }
}
