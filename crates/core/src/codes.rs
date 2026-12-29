//! Finds the one-time code in a message like "Your code is 482913". It is a guess, and a wrong one
//! is worse than none: it decides whether a stranger's message gets a notification.

/// What a message about a code calls it.
const WORDS: [&str; 9] = [
    "code",
    "codes",
    "passcode",
    "otp",
    "pin",
    "password",
    "2fa",
    "verification",
    "verify",
];
/// Words that make "code" mean something else.
const OTHER_CODES: [&str; 6] = ["zip", "area", "postal", "country", "dress", "source"];
/// In characters, between the number and the word. Longer than any "is your <company> verification".
const NEAR: usize = 80;

/// Where the text speaks of a code.
fn mentions(text: &str) -> Vec<usize> {
    let mut found = Vec::new();
    let (mut at, mut before) = (0, "");
    for word in text.split(|c: char| !c.is_ascii_alphanumeric()) {
        if WORDS.contains(&word) && !OTHER_CODES.contains(&before) {
            found.push(at);
        }
        at += word.len() + 1;
        if !word.is_empty() {
            before = word;
        }
    }
    found
}

/// The digits of the code, without the space or dash some are written with.
pub fn find(text: &str) -> Option<String> {
    // One plain character for each of the text's, because only digits come out of here.
    let text: String = text
        .chars()
        .map(|c| match c {
            c if c.is_ascii() => c.to_ascii_lowercase(),
            '£' | '€' | '¥' | '₹' => '$',
            c if c.is_alphanumeric() => 'x',
            _ => ' ',
        })
        .collect();
    let bytes = text.as_bytes();
    let mentions = mentions(&text);
    let digit = |i: usize| bytes.get(i).is_some_and(u8::is_ascii_digit);
    let mut best: Option<(usize, String)> = None;
    let mut at = 0;
    while at < bytes.len() {
        if !digit(at) {
            at += 1;
            continue;
        }
        // Everything a phone number or a date would be written with belongs to the same number.
        let start = at;
        while digit(at) || (matches!(bytes.get(at), Some(b' ' | b'-')) && digit(at + 1)) {
            at += 1;
        }
        let number = &text[start..at];
        let groups: Vec<&str> = number.split([' ', '-']).collect();
        let shaped = match groups[..] {
            [one] => (4..=8).contains(&one.len()) && !is_year(one),
            [a, b] => a.len() == b.len() && (3..=4).contains(&a.len()),
            _ => false,
        };
        let part_of_more = joined_before(&bytes[..start]) || joined_after(&bytes[at..]);
        if !shaped || part_of_more {
            continue;
        }
        let Some(distance) = mentions.iter().map(|m| m.abs_diff(start)).min() else {
            continue;
        };
        if distance <= NEAR && best.as_ref().is_none_or(|(d, _)| distance < *d) {
            best = Some((distance, groups.concat()));
        }
    }
    best.map(|(_, code)| code)
}

/// Whether what comes before a number makes it a price, a time, an address and so on.
fn joined_before(before: &[u8]) -> bool {
    match before {
        // "G-123456" is how Google writes them.
        [.., b, letter, b'-'] if letter.is_ascii_alphabetic() => b.is_ascii_alphanumeric(),
        [letter, b'-'] if letter.is_ascii_alphabetic() => false,
        [.., b, b':'] => b.is_ascii_digit(),
        [.., b] => b.is_ascii_alphanumeric() || b"$#/.,+-*_=&?".contains(b),
        [] => false,
    }
}

fn joined_after(after: &[u8]) -> bool {
    match after {
        [b'.' | b',', b, ..] => b.is_ascii_digit(),
        [b, ..] => b.is_ascii_alphanumeric() || b"/:%_=&".contains(b),
        [] => false,
    }
}

fn is_year(number: &str) -> bool {
    number.len() == 4 && (number.starts_with("19") || number.starts_with("20"))
}

#[cfg(test)]
mod tests {
    use super::find;

    #[test]
    fn finds_the_code_and_nothing_else() {
        let cases = [
            ("Your verification code is 482913.", Some("482913")),
            ("Your code is:482913", Some("482913")),
            ("G-482913 is your Google verification code.", Some("482913")),
            ("482 913 is your one-time passcode", Some("482913")),
            ("Security code: 0042-1187", Some("00421187")),
            ("Use 9374 to verify your account", Some("9374")),
            (
                "Order 48291 is ready. Your pickup PIN is 7731",
                Some("7731"),
            ),
            ("Código: 482913. Never share this code.", Some("482913")),
            ("“482913” is your code", Some("482913")),
            (
                "Your code is 482913. Questions? 800-555-0199",
                Some("482913"),
            ),
            ("See you at 7:15, the gate code is on the fridge", None),
            ("Your order 48291 has shipped", None),
            ("The zip code is 94110", None),
            ("Call 800-555-0199 to get your code", None),
            ("Use code SAVE20 for $5000 off", None),
            ("Your code is worth £5000", None),
            ("Password changed on 12/29/2026", None),
            ("Verify at https://example.com/v/482913", None),
            ("New code of conduct for 2027", None),
            ("Your balance is 1,482,913. Verify it online", None),
        ];
        for (text, code) in cases {
            assert_eq!(find(text).as_deref(), code, "{text}");
        }
    }
}
