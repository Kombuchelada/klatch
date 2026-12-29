//! What the UI shows: one row per chat and one per message, ready to paint.

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Datelike, Local, NaiveDate};
use linkify::{LinkFinder, LinkKind};
use serde::Serialize;

use crate::{
    api::ApiAttachment,
    codes,
    store::{
        Category, Contact, Hit, MATCH_END, MATCH_START, Sending, StoredChat, StoredMessage,
        address_key, full_address,
    },
};

pub type Contacts = HashMap<String, Contact>;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ChatRow {
    pub guid: String,
    pub title: String,
    pub preview: String,
    pub time: String,
    /// The time of the last message in milliseconds, for a chat.
    pub date: i64,
    pub avatar: String,
    pub is_group: bool,
    pub unread: i64,
    pub muted: bool,
    /// While searching, what kind of result this is.
    pub section: &'static str,
    /// The message this row stands for, when it's a search result rather than a chat.
    pub message: String,
    /// The preview as HTML with the matching words in bold, for search results.
    pub html: String,
}

impl ChatRow {
    pub fn key(&self) -> &str {
        if self.message.is_empty() {
            &self.guid
        } else {
            &self.message
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Notification {
    pub chat: String,
    pub title: String,
    /// HTML.
    pub body: String,
    pub avatar: String,
    /// The one-time code in it, for copying.
    pub code: String,
    pub can_reply: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct MessageRow {
    pub guid: String,
    /// A line about the chat ("Ana left the conversation") rather than something someone said.
    pub is_event: bool,
    pub from_me: bool,
    pub text: String,
    /// The text as HTML when it contains links, otherwise empty.
    pub html: String,
    pub big_emoji: bool,
    pub sender: String,
    pub avatar: String,
    /// First and last message of a run by the same person.
    pub first_in_run: bool,
    pub last_in_run: bool,
    /// Shown above the message when the day changes.
    pub day: String,
    pub time: String,
    pub status: String,
    pub failed: bool,
    /// What went wrong, for the curious.
    pub error: String,
    /// Still on its way out.
    pub pending: bool,
    pub can_retry: bool,
    /// Only exists in this app, so it can be thrown away.
    pub can_discard: bool,
    pub reactions: String,
    pub reaction_names: String,
    /// What I reacted with, by the name the server uses, or empty.
    pub my_reaction: String,
    pub reply_to: String,
    /// JSON list of [`AttachmentView`].
    pub attachments: String,
    pub bookmarked: bool,
    /// In milliseconds, because a message can only be edited or unsent for a while.
    pub date: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct AttachmentView {
    pub guid: String,
    pub kind: &'static str,
    pub name: String,
    pub size: String,
    pub width: u32,
    pub height: u32,
    /// Local file, once downloaded.
    pub path: String,
    pub error: String,
}

fn local(ms: i64) -> DateTime<Local> {
    DateTime::from_timestamp_millis(ms)
        .unwrap_or_default()
        .with_timezone(&Local)
}

fn clock(t: &DateTime<Local>) -> String {
    t.format("%-I:%M %p").to_string()
}

fn day_name(day: NaiveDate, today: NaiveDate) -> String {
    match (today - day).num_days() {
        0 => "Today".into(),
        1 => "Yesterday".into(),
        2..7 => day.format("%A").to_string(),
        _ if day.year() == today.year() => day.format("%A, %B %-d").to_string(),
        _ => day.format("%B %-d, %Y").to_string(),
    }
}

fn short_when(t: DateTime<Local>, today: NaiveDate) -> String {
    let day = t.date_naive();
    match (today - day).num_days() {
        ..=0 => clock(&t),
        1 => "Yesterday".into(),
        2..7 => day.format("%a").to_string(),
        _ if day.year() == today.year() => day.format("%b %-d").to_string(),
        _ => day.format("%-m/%-d/%y").to_string(),
    }
}

/// `+15551234567` as `(555) 123-4567`; anything unfamiliar is left alone.
fn pretty_address(address: &str) -> String {
    match address.strip_prefix("+1") {
        Some(n) if n.len() == 10 && n.bytes().all(|b| b.is_ascii_digit()) => {
            format!("({}) {}-{}", &n[..3], &n[3..6], &n[6..])
        }
        _ => address.to_owned(),
    }
}

pub fn person(address: &str, contacts: &Contacts) -> Contact {
    contacts
        .get(&address_key(address))
        .filter(|c| !c.name.is_empty())
        .cloned()
        .unwrap_or_else(|| Contact {
            name: pretty_address(address),
            ..Default::default()
        })
}

fn first_name(address: &str, contacts: &Contacts) -> String {
    match contacts.get(&address_key(address)) {
        Some(c) if !c.name.is_empty() => c
            .name
            .split_whitespace()
            .next()
            .unwrap_or(&c.name)
            .to_owned(),
        _ => pretty_address(address),
    }
}

pub fn chat_title(chat: &StoredChat, contacts: &Contacts) -> String {
    if !chat.name.is_empty() && (chat.is_group || chat.participants.is_empty()) {
        return chat.name.clone();
    }
    match chat.participants.as_slice() {
        [] => chat.guid.rsplit(';').next().unwrap_or("Unknown").to_owned(),
        [one] => person(one, contacts).name,
        many => many
            .iter()
            .map(|a| first_name(a, contacts))
            .collect::<Vec<_>>()
            .join(", "),
    }
}

/// Text without the placeholder character Messages puts where attachments go.
pub fn clean(text: &str) -> &str {
    text.trim_matches(|c: char| c == '\u{fffc}' || c == '\u{fffd}' || c.is_whitespace())
}

/// The attachments worth showing.
pub fn visible(all: &[ApiAttachment]) -> impl Iterator<Item = &ApiAttachment> {
    let has_size = |a: &ApiAttachment| a.width.unwrap_or(0.0) > 0.0;
    all.iter().enumerate().filter_map(move |(i, a)| {
        let internal = a.hide_attachment
            || a.transfer_name
                .as_deref()
                .unwrap_or("")
                .ends_with(".pluginPayloadAttachment");
        // Messages can list a photo twice: a preview, then the original it hasn't downloaded.
        // The original has no size and can't be fetched.
        let missing_original = i > 0
            && kind(a) == "image"
            && !has_size(a)
            && has_size(&all[i - 1])
            && all[i - 1].transfer_name == a.transfer_name;
        (!internal && !missing_original).then_some(a)
    })
}

fn kind(a: &ApiAttachment) -> &'static str {
    match a.mime_type.as_deref().unwrap_or("").split('/').next() {
        Some("image") => "image",
        Some("video") => "video",
        Some("audio") => "audio",
        // What an iPhone records comes without a type.
        _ if a.transfer_name.as_deref().unwrap_or("").ends_with(".caf") => "audio",
        _ => "file",
    }
}

fn balloon_label(balloon: &str) -> &'static str {
    if balloon.contains("PeerPayment") {
        "Apple Cash"
    } else if balloon.contains("findmy") {
        "Shared location"
    } else if balloon.contains("Handwriting") || balloon.contains("DigitalTouch") {
        "Drawing"
    } else if balloon.contains("polls") {
        "Poll"
    } else {
        "iMessage app content"
    }
}

/// What a message says in a single line.
fn summary(m: &StoredMessage) -> String {
    if m.is_unsent() {
        return "Unsent message".into();
    }
    let text = clean(&m.text);
    if !text.is_empty() {
        return text.split_whitespace().collect::<Vec<_>>().join(" ");
    }
    match visible(&m.attachments).next().map(kind) {
        Some("image") => "Photo".into(),
        Some("video") => "Video".into(),
        Some("audio") => "Audio message".into(),
        Some(_) => "File".into(),
        None if !m.balloon.is_empty() => balloon_label(&m.balloon).into(),
        None => String::new(),
    }
}

pub fn chat_row(chat: &StoredChat, contacts: &Contacts) -> ChatRow {
    let last = chat.last.clone().unwrap_or_default();
    let mut preview = summary(&last);
    let draft = clean(&chat.draft);
    if chat.unsent {
        preview = "A message wasn't sent".into();
    } else if !draft.is_empty() {
        let draft: Vec<&str> = draft.split_whitespace().collect();
        preview = format!("Draft: {}", draft.join(" "));
    } else if last.from_me {
        preview = format!("You: {preview}");
    } else if chat.is_group && !last.sender.is_empty() {
        preview = format!("{}: {preview}", first_name(&last.sender, contacts));
    }
    ChatRow {
        guid: chat.guid.clone(),
        title: chat_title(chat, contacts),
        preview: preview.chars().take(160).collect(),
        time: short_when(local(last.date), Local::now().date_naive()),
        date: last.date,
        avatar: match chat.participants.as_slice() {
            [one] => person(one, contacts).avatar,
            _ => String::new(),
        },
        is_group: chat.is_group,
        unread: chat.unread,
        muted: chat.muted,
        ..Default::default()
    }
}

/// A search result: a message, shown like a chat.
pub fn hit_row(hit: &Hit, chat: &StoredChat, contacts: &Contacts) -> ChatRow {
    let who = if hit.from_me {
        "You: ".to_owned()
    } else if chat.is_group && !hit.sender.is_empty() {
        format!("{}: ", first_name(&hit.sender, contacts))
    } else {
        String::new()
    };
    let words: Vec<&str> = clean(&hit.excerpt).split_whitespace().collect();
    let line = who + &around_match(&words);
    let mut html = String::new();
    escape(&line, &mut html);
    ChatRow {
        section: "Messages",
        message: hit.guid.clone(),
        preview: line.replace([MATCH_START, MATCH_END], ""),
        html: html.replace(MATCH_START, "<b>").replace(MATCH_END, "</b>"),
        time: short_when(local(hit.date), Local::now().date_naive()),
        unread: 0,
        ..chat_row(chat, contacts)
    }
}

/// Leaves out what comes long before the first match, which has to fit in the narrow list.
fn around_match(words: &[&str]) -> String {
    let first = words.iter().position(|w| w.contains(MATCH_START));
    let mut start = first.unwrap_or(0);
    let mut room = 16;
    while start > 0 && words[start - 1].chars().count() < room {
        start -= 1;
        room -= words[start].chars().count() + 1;
    }
    let cut = if start > 0 { "…" } else { "" };
    cut.to_owned() + &words[start..].join(" ")
}

/// Bookmarked messages, shown like search results.
pub fn bookmark_row(m: &StoredMessage, chat: &StoredChat, contacts: &Contacts) -> ChatRow {
    let hit = Hit {
        guid: m.guid.clone(),
        chat: chat.guid.clone(),
        date: m.date,
        from_me: m.from_me,
        sender: m.sender.clone(),
        excerpt: summary(m).chars().take(160).collect(),
    };
    hit_row(&hit, chat, contacts)
}

/// Who a message can go to: chats, then people from the contacts without one, then whatever
/// address was typed. `prefix` starts the id of a chat that doesn't exist yet.
pub fn recipients(
    query: &str,
    chats: &[StoredChat],
    contacts: &Contacts,
    prefix: &str,
) -> Vec<ChatRow> {
    let query = query.trim().to_lowercase();
    let digits: String = query.chars().filter(char::is_ascii_digit).collect();
    let is_number = !digits.is_empty() && !query.contains(char::is_alphabetic);
    let matches = |name: &str, address: &str| {
        name.to_lowercase().contains(&query)
            || address.to_lowercase().contains(&query)
            || is_number && address.contains(&digits)
    };
    let mut have = HashSet::new();
    let mut rows = Vec::new();
    for chat in chats.iter().filter(|c| c.category != Category::Spam) {
        let row = chat_row(chat, contacts);
        let people = &chat.participants;
        if let ([one], false) = (people.as_slice(), chat.is_group) {
            have.insert(address_key(one));
        }
        if matches(&row.title, "") || people.iter().any(|p| matches(&person(p, contacts).name, p)) {
            let who = match people.as_slice() {
                [one] => pretty_address(one),
                many => many
                    .iter()
                    .map(|p| first_name(p, contacts))
                    .collect::<Vec<_>>()
                    .join(", "),
            };
            rows.push(ChatRow {
                section: "Chats",
                preview: who,
                time: String::new(),
                unread: 0,
                ..row
            });
        }
    }
    // Someone's own chat comes before the groups they are in.
    rows.sort_by_key(|r| !r.title.to_lowercase().contains(&query));
    let new = |address: &str, title: &str, avatar: &str, section| ChatRow {
        guid: format!("{prefix}{address}"),
        title: title.to_owned(),
        preview: pretty_address(address),
        avatar: avatar.to_owned(),
        section,
        ..Default::default()
    };
    let mut people: Vec<(&String, &Contact)> = contacts
        .iter()
        .filter(|(key, c)| {
            !c.address.is_empty() && !have.contains(*key) && matches(&c.name, &c.address)
        })
        .collect();
    people.sort_by_cached_key(|(_, c)| (c.name.to_lowercase(), c.address.clone()));
    let typed = full_address(&query).filter(|a| {
        let key = address_key(a);
        !have.contains(&key) && contacts.get(&key).is_none_or(|c| c.address != *a)
    });
    rows.extend(
        people
            .into_iter()
            .map(|(_, c)| new(&c.address, &c.name, &c.avatar, "Contacts")),
    );
    rows.extend(typed.map(|a| new(&a, &pretty_address(&a), "", "New Address")));
    rows
}

/// The people in a chat as a JSON list of `[name, address]`.
pub fn people(chat: &StoredChat, contacts: &Contacts) -> String {
    let people: Vec<[String; 2]> = chat
        .participants
        .iter()
        .map(|p| [person(p, contacts).name, p.clone()])
        .collect();
    serde_json::to_string(&people).expect("plain data serializes")
}

/// Everything known about a message, as a JSON list of `[label, text]`.
pub fn message_info(m: &StoredMessage, contacts: &Contacts) -> String {
    let who = person(&m.sender, contacts).name;
    let address = pretty_address(&m.sender);
    let when = |ms: i64| {
        local(ms)
            .format("%A, %B %-d, %Y at %-I:%M:%S %p")
            .to_string()
    };
    let mut lines: Vec<(&str, String)> = vec![(
        "From",
        match (m.from_me, who == address) {
            (true, _) => "You".into(),
            (false, true) => address,
            (false, false) => format!("{who}, {address}"),
        },
    )];
    let mut time = |label, at: Option<i64>| lines.extend(at.map(|at| (label, when(at))));
    time(if m.from_me { "Sent" } else { "Received" }, Some(m.date));
    time("Delivered", m.date_delivered.filter(|_| m.from_me));
    time(if m.from_me { "Read" } else { "Read by you" }, m.date_read);
    time("Edited", m.date_edited);
    for a in visible(&m.attachments).map(attachment_view) {
        lines.push(("Attachment", format!("{} ({})", a.name, a.size)));
    }
    if m.error != 0 {
        lines.push(("Problem", format!("Not delivered (error {})", m.error)));
    }
    lines.push(("Message ID", m.guid.clone()));
    serde_json::to_string(&lines).expect("strings serialize")
}

/// How far back searching reaches while the history is still being downloaded.
pub fn searched_back(oldest: Option<i64>) -> String {
    match oldest {
        Some(ms) => format!(
            "Searched back to {}. Older messages are still downloading.",
            local(ms).format("%B %Y")
        ),
        None => "Only recent messages so far. Older ones are still to be downloaded.".into(),
    }
}

/// A notification about a new message. The body is markup, because that is what the desktop
/// takes it for.
pub fn notification(chat: &StoredChat, m: &StoredMessage, contacts: &Contacts) -> Notification {
    let mut body = String::new();
    if chat.is_group {
        escape(&first_name(&m.sender, contacts), &mut body);
        body.push_str(": ");
    }
    let text: String = summary(m).chars().take(300).collect();
    escape(&text, &mut body);
    Notification {
        chat: chat.guid.clone(),
        title: chat_title(chat, contacts),
        body,
        avatar: person(&m.sender, contacts).avatar,
        code: codes::find(&m.text).unwrap_or_default(),
        // A stranger only gets a notification for a code, and that wants no answer.
        can_reply: chat.category == Category::Known,
    }
}

pub fn not_sent_notification(chat: &StoredChat, contacts: &Contacts) -> Notification {
    let mut body = String::new();
    escape(&chat_title(chat, contacts), &mut body);
    Notification {
        chat: chat.guid.clone(),
        title: "A message wasn't sent".into(),
        body: format!("To {body}"),
        ..Default::default()
    }
}

fn escape(text: &str, out: &mut String) {
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\n' => out.push_str("<br/>"),
            c => out.push(c),
        }
    }
}

/// HTML with clickable links, or nothing when there are none. Message text is untrusted, so
/// only the anchors written here can ever be markup.
fn linked(text: &str) -> String {
    let mut finder = LinkFinder::new();
    finder.kinds(&[LinkKind::Url]);
    let mut out = String::new();
    let mut any = false;
    for span in finder.spans(text) {
        let url = span.as_str();
        if span.kind().is_some() && (url.starts_with("http://") || url.starts_with("https://")) {
            any = true;
            out.push_str("<a href=\"");
            escape(url, &mut out);
            out.push_str("\">");
            escape(url, &mut out);
            out.push_str("</a>");
        } else {
            escape(url, &mut out);
        }
    }
    if any {
        format!("<span style=\"white-space: pre-wrap\">{out}</span>")
    } else {
        String::new()
    }
}

fn is_emoji(c: char) -> bool {
    matches!(c as u32, 0x1F000..=0x1FAFF | 0x2190..=0x2BFF | 0x3030 | 0x303D | 0x3297 | 0x3299 | 0xE0020..=0xE007F)
}

fn is_emoji_glue(c: char) -> bool {
    matches!(c, '\u{fe0f}' | '\u{200d}')
}

fn only_emoji(text: &str) -> bool {
    let shown: Vec<char> = text.chars().filter(|c| !c.is_whitespace()).collect();
    (1..=12).contains(&shown.len())
        && shown.iter().any(|c| is_emoji(*c))
        && shown.iter().all(|c| is_emoji(*c) || is_emoji_glue(*c))
}

/// The reactions every Apple device knows, by the names the server uses.
pub const REACTIONS: [&str; 6] = ["love", "like", "dislike", "laugh", "emphasize", "question"];

/// The symbol for a reaction and whether it is being taken back.
fn reaction_symbol(m: &StoredMessage) -> Option<(String, bool)> {
    let (removed, name) = match m.reaction.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, m.reaction.as_str()),
    };
    let symbol = match name {
        "love" => "❤️",
        "like" => "👍",
        "dislike" => "👎",
        "laugh" => "😂",
        "emphasize" => "‼️",
        "question" => "❓",
        // Any-emoji reactions. The server passes the number through, and the emoji only
        // appears inside the fallback sentence, whose wording depends on the Mac's language.
        "2006" | "3006" => {
            let emoji = m
                .text
                .split(['“', '"', '«', '„'])
                .next()?
                .split_whitespace()
                .find(|w| w.chars().any(is_emoji))?;
            return Some((emoji.to_owned(), name == "3006"));
        }
        _ => return None,
    };
    Some((symbol.to_owned(), removed))
}

/// Reactions per message as `(symbols, "❤️ Ana, You")`.
fn reactions(messages: &[StoredMessage], contacts: &Contacts) -> HashMap<String, (String, String)> {
    // Each person has at most one reaction per message; the latest wins. Oldest first here.
    let mut latest: HashMap<&str, Vec<(String, String)>> = HashMap::new();
    for m in messages.iter().rev().filter(|m| !m.target.is_empty()) {
        let Some((symbol, removed)) = reaction_symbol(m) else {
            continue;
        };
        let who = if m.from_me {
            "You".to_owned()
        } else {
            first_name(&m.sender, contacts)
        };
        let on = latest.entry(&m.target).or_default();
        on.retain(|(name, _)| *name != who);
        if !removed {
            on.push((who, symbol));
        }
    }
    latest
        .into_iter()
        .filter(|(_, on)| !on.is_empty())
        .map(|(target, on)| {
            let mut groups: Vec<(String, Vec<String>)> = Vec::new();
            for (who, symbol) in on {
                match groups.iter_mut().find(|(s, _)| *s == symbol) {
                    Some((_, names)) => names.push(who),
                    None => groups.push((symbol, vec![who])),
                }
            }
            let symbols = groups
                .iter()
                .map(|(s, n)| {
                    if n.len() > 1 {
                        format!("{s} {}", n.len())
                    } else {
                        s.clone()
                    }
                })
                .collect::<Vec<_>>()
                .join(" ");
            let names = groups
                .iter()
                .map(|(s, n)| format!("{s} {}", n.join(", ")))
                .collect::<Vec<_>>()
                .join("\n");
            (target.to_owned(), (symbols, names))
        })
        .collect()
}

/// A sentence for the entries Messages shows in small print between bubbles.
fn event_text(m: &StoredMessage, contacts: &Contacts, other: Option<String>) -> Option<String> {
    let who = if m.from_me || m.sender.is_empty() {
        "You".to_owned()
    } else {
        first_name(&m.sender, contacts)
    };
    let other = other.map_or_else(|| "someone".to_owned(), |a| first_name(&a, contacts));
    Some(match (m.item_type, m.group_action) {
        (0, _) if m.is_unsent() => format!("{who} unsent a message"),
        (1, 0) => format!("{who} added {other}"),
        (1, _) => format!("{who} removed {other}"),
        (2, _) if m.group_title.is_empty() => format!("{who} removed the conversation name"),
        (2, _) => format!("{who} named the conversation “{}”", m.group_title),
        (3, 0) => format!("{who} left the conversation"),
        (3, 1) => format!("{who} changed the group photo"),
        (3, 2) => format!("{who} removed the group photo"),
        (3, _) => format!("{who} changed the conversation background"),
        (4, _) => "Location sharing changed".to_owned(),
        (5, _) => format!("{who} kept an audio message"),
        (6, _) => "FaceTime call".to_owned(),
        _ => return None,
    })
}

pub struct Lookups<'a> {
    pub contacts: &'a Contacts,
    pub is_group: bool,
    pub handle: &'a dyn Fn(i64) -> Option<String>,
    pub message: &'a dyn Fn(&str) -> Option<StoredMessage>,
    pub attachment: &'a dyn Fn(&ApiAttachment) -> AttachmentView,
}

/// Builds rows from messages ordered newest first; the rows keep that order.
pub fn message_rows(messages: &[StoredMessage], look: &Lookups) -> Vec<MessageRow> {
    const RUN_GAP_MS: i64 = 10 * 60 * 1000;
    let contacts = look.contacts;
    let today = Local::now().date_naive();
    let mut reactions = reactions(messages, contacts);
    // Newest first, so the first one found is the one that counts.
    let mut mine: HashMap<&str, &str> = HashMap::new();
    for m in messages
        .iter()
        .filter(|m| m.from_me && !m.target.is_empty())
    {
        mine.entry(&m.target).or_insert(&m.reaction);
    }

    let mut rows: Vec<(MessageRow, &StoredMessage)> = Vec::new();
    for m in messages.iter().filter(|m| m.reaction.is_empty()) {
        let text = clean(&m.text);
        let shown: Vec<AttachmentView> = visible(&m.attachments)
            .map(|a| (look.attachment)(a))
            .collect();
        let event = event_text(m, contacts, (look.handle)(m.other_handle));
        let is_event = event.is_some();
        let text = match event {
            Some(event) => event,
            None if m.item_type != 0 => continue,
            None if text.is_empty() && shown.is_empty() => {
                if m.balloon.is_empty() {
                    continue;
                }
                balloon_label(&m.balloon).to_owned()
            }
            None => text.to_owned(),
        };
        let who = person(&m.sender, contacts);
        let (symbols, names) = reactions.remove(&m.guid).unwrap_or_default();
        let row = MessageRow {
            guid: m.guid.clone(),
            is_event,
            from_me: m.from_me,
            html: if is_event {
                String::new()
            } else {
                linked(&text)
            },
            big_emoji: !is_event && only_emoji(&text),
            text,
            time: clock(&local(m.date)),
            failed: m.error != 0,
            can_retry: m.error != 0 && m.from_me && shown.is_empty(),
            reactions: symbols,
            reaction_names: names,
            my_reaction: mine
                .get(m.guid.as_str())
                .filter(|r| REACTIONS.contains(r))
                .map_or_else(String::new, |r| (*r).to_owned()),
            reply_to: if m.thread.is_empty() {
                String::new()
            } else {
                (look.message)(&m.thread).map_or_else(|| "Earlier message".into(), |t| summary(&t))
            },
            attachments: if shown.is_empty() || is_event {
                String::new()
            } else {
                serde_json::to_string(&shown).expect("plain data serializes")
            },
            sender: if m.from_me || !look.is_group {
                String::new()
            } else {
                who.name
            },
            avatar: if m.from_me { String::new() } else { who.avatar },
            bookmarked: m.bookmarked,
            date: m.date,
            ..Default::default()
        };
        rows.push((row, m));
    }

    // Positions depend on neighbours: index + 1 is the older one.
    let joined = |newer: &(MessageRow, &StoredMessage), older: &(MessageRow, &StoredMessage)| {
        !newer.0.is_event
            && !older.0.is_event
            && newer.1.from_me == older.1.from_me
            && newer.1.sender == older.1.sender
            && newer.1.date - older.1.date < RUN_GAP_MS
            && local(newer.1.date).date_naive() == local(older.1.date).date_naive()
    };
    let layout: Vec<(bool, bool, String)> = (0..rows.len())
        .map(|i| {
            let day = local(rows[i].1.date).date_naive();
            let older = rows.get(i + 1);
            let new_day = older.is_none_or(|o| local(o.1.date).date_naive() != day);
            (
                older.is_none_or(|o| !joined(&rows[i], o)),
                i == 0 || !joined(&rows[i - 1], &rows[i]),
                if new_day {
                    day_name(day, today)
                } else {
                    String::new()
                },
            )
        })
        .collect();
    let mut status_shown = false;
    rows.into_iter()
        .zip(layout)
        .map(|((mut row, m), (first, last, day))| {
            row.first_in_run = first;
            row.last_in_run = last;
            row.day = day;
            // Only the newest message of mine says how far it got, like Messages does.
            if let Some(sending) = &m.sending {
                row.pending = *sending == Sending::Pending;
                row.failed = !row.pending;
                row.can_retry = row.failed;
                row.can_discard = row.failed;
                (row.status, row.error) = match sending {
                    Sending::Pending => ("Sending…".into(), String::new()),
                    Sending::Failed(e) => ("Not sent".into(), e.clone()),
                    Sending::Unconfirmed(e) => ("May not have been sent".into(), e.clone()),
                };
            } else if row.failed {
                row.status = "Not delivered".into();
            } else if row.from_me && !row.is_event && !status_shown {
                status_shown = true;
                row.status = match (m.date_read, m.date_delivered) {
                    (Some(t), _) => format!("Read {}", short_when(local(t), today)),
                    (_, Some(_)) => "Delivered".into(),
                    _ => String::new(),
                };
            }
            if m.date_edited.is_some() && !row.is_event {
                row.time.push_str(" · Edited");
            }
            row
        })
        .collect()
}

pub fn attachment_view(a: &ApiAttachment) -> AttachmentView {
    let bytes = a.total_bytes.max(0) as f64;
    AttachmentView {
        guid: a.guid.clone(),
        kind: kind(a),
        name: a
            .transfer_name
            .clone()
            .unwrap_or_else(|| "Attachment".into()),
        size: if bytes >= 1e6 {
            format!("{:.1} MB", bytes / 1e6)
        } else {
            format!("{:.0} KB", (bytes / 1e3).ceil())
        },
        width: a.width.unwrap_or(0.0).max(0.0) as u32,
        height: a.height.unwrap_or(0.0).max(0.0) as u32,
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(messages: &[StoredMessage]) -> Vec<MessageRow> {
        message_rows(
            messages,
            &Lookups {
                contacts: &Contacts::new(),
                is_group: false,
                handle: &|_| None,
                message: &|_| None,
                attachment: &attachment_view,
            },
        )
    }

    fn message(guid: &str, text: &str) -> StoredMessage {
        StoredMessage {
            guid: guid.into(),
            text: text.into(),
            sender: "ana@example.com".into(),
            ..Default::default()
        }
    }

    fn reaction(kind: &str, text: &str, sender: &str) -> StoredMessage {
        StoredMessage {
            target: "m".into(),
            reaction: kind.into(),
            sender: sender.into(),
            ..message(kind, text)
        }
    }

    #[test]
    fn message_text_cannot_inject_markup() {
        let cases = [
            // No link: the UI shows `text` as plain text, so there must be no HTML at all.
            ("<img src='http://evil/x.png'> <b>hi</b>", true),
            (
                "see https://example.com/?a=1&b=\"><img src=x> <b>now</b>",
                false,
            ),
        ];
        for (text, plain) in cases {
            let row = &rows(&[message("m", text)])[0];
            assert_eq!(
                row.html.is_empty(),
                plain && !text.contains("http"),
                "{text}"
            );
            let markup = row
                .html
                .replace("<span style=\"white-space: pre-wrap\">", "")
                .replace("</span>", "");
            for tag in markup.split('<').skip(1) {
                assert!(
                    tag.starts_with("a href=\"http") || tag.starts_with("/a>"),
                    "{tag} from {text}"
                );
            }
        }
    }

    #[test]
    fn a_message_recorded_on_an_iphone_is_audio() {
        // As the server lists it: named, but without a type.
        let row = &rows(&[StoredMessage {
            attachments: vec![ApiAttachment {
                guid: "voice".into(),
                transfer_name: Some("Audio Message.caf".into()),
                ..Default::default()
            }],
            ..message("m", "")
        }])[0];
        assert!(
            row.attachments.contains(r#""kind":"audio""#),
            "{}",
            row.attachments
        );
    }

    #[test]
    fn a_photo_and_its_missing_original_show_once() {
        let photo = |name: &str, width: f64| ApiAttachment {
            guid: format!("{name}-{width}"),
            mime_type: Some("image/jpeg".into()),
            transfer_name: Some(name.into()),
            width: Some(width),
            ..Default::default()
        };
        let cases = [
            (
                "preview, missing original",
                vec![photo("a.jpg", 750.0), photo("a.jpg", 0.0)],
                1,
            ),
            (
                "two photos sharing a name",
                vec![photo("a.jpg", 750.0), photo("a.jpg", 900.0)],
                2,
            ),
            (
                "no preview to fall back on",
                vec![photo("a.jpg", 750.0), photo("b.jpg", 0.0)],
                2,
            ),
        ];
        for (name, attachments, expected) in cases {
            let row = &rows(&[StoredMessage {
                attachments,
                ..message("m", "")
            }])[0];
            assert_eq!(
                row.attachments.matches("\"guid\"").count(),
                expected,
                "{name}"
            );
        }
    }

    #[test]
    fn reactions_attach_to_their_message() {
        // Newest first, as the store returns them.
        let cases: &[(&str, &[StoredMessage], &str)] = &[
            (
                "same reaction twice",
                &[
                    reaction("love", "", "b@x.com"),
                    reaction("love", "", "a@x.com"),
                ],
                "❤️ 2",
            ),
            (
                "changed their mind",
                &[
                    reaction("like", "", "a@x.com"),
                    reaction("love", "", "a@x.com"),
                ],
                "👍",
            ),
            (
                "took it back",
                &[
                    reaction("-love", "", "a@x.com"),
                    reaction("love", "", "a@x.com"),
                ],
                "",
            ),
            (
                "any emoji",
                &[reaction("2006", "Reacted 🔥 to “lunch 🌮?”", "a@x.com")],
                "🔥",
            ),
            (
                "any emoji, Spanish",
                &[reaction("2006", "Se ❤️‍🔥 ha reaccionado a “hola”", "a@x.com")],
                "❤️‍🔥",
            ),
        ];
        for (name, reactions, expected) in cases {
            let mut all = reactions.to_vec();
            all.push(message("m", "hello"));
            let rows = rows(&all);
            assert_eq!(
                rows.len(),
                1,
                "{name}: reactions are not messages of their own"
            );
            assert_eq!(rows[0].reactions, *expected, "{name}");
        }
    }
}
