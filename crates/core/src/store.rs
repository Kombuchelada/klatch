//! The local copy of chats and messages.
//!
//! Invariant the engine relies on: once a catch-up has finished, what is stored for a chat has
//! no gaps between its oldest stored message and now. History is only ever extended backwards
//! from the oldest stored message.

use std::{
    collections::{BTreeSet, HashMap},
    path::Path,
};

use rusqlite::{Connection, OptionalExtension, Result, Row, named_params, params};

use crate::api::{ApiAttachment, ApiChat, ApiMessage};

/// Changes since the first schema, applied in order. The database's `user_version` says how many
/// it already has.
const UPGRADES: [&str; 5] = [
    // Messages could be stored without their sender. They are only a copy, so the next sync
    // fetches them again; chats stay because they hold what has been read here.
    "DELETE FROM messages; DELETE FROM meta WHERE key IN ('cursor', 'full_refresh');",
    // Filters, drafts, muting and sending. The refresh fills in who is a known sender.
    "ALTER TABLE chats ADD COLUMN filtered INTEGER NOT NULL DEFAULT 0;
     ALTER TABLE chats ADD COLUMN spam INTEGER NOT NULL DEFAULT 0;
     ALTER TABLE chats ADD COLUMN muted INTEGER NOT NULL DEFAULT 0;
     ALTER TABLE chats ADD COLUMN draft TEXT NOT NULL DEFAULT '';
     CREATE TABLE outbox (
        temp_guid TEXT PRIMARY KEY, chat TEXT NOT NULL, date INTEGER NOT NULL,
        text TEXT NOT NULL, file TEXT NOT NULL, state INTEGER NOT NULL, error TEXT NOT NULL
     ) STRICT;
     DELETE FROM meta WHERE key = 'full_refresh';",
    // Searching. The index holds no text of its own; triggers keep it in step. Without `prefix`,
    // the excerpts of common beginnings such as "th" take a second to put together.
    "CREATE VIRTUAL TABLE search USING fts5(
        text, content = 'messages', tokenize = 'unicode61 remove_diacritics 2',
        prefix = '1 2 3 4');
     CREATE TRIGGER search_insert AFTER INSERT ON messages BEGIN
        INSERT INTO search (rowid, text) VALUES (new.rowid, new.text);
     END;
     CREATE TRIGGER search_delete AFTER DELETE ON messages BEGIN
        INSERT INTO search (search, rowid, text) VALUES ('delete', old.rowid, old.text);
     END;
     CREATE TRIGGER search_update AFTER UPDATE OF text ON messages WHEN old.text != new.text BEGIN
        INSERT INTO search (search, rowid, text) VALUES ('delete', old.rowid, old.text);
        INSERT INTO search (rowid, text) VALUES (new.rowid, new.text);
     END;
     INSERT INTO search (search) VALUES ('rebuild');",
    // Bookmarks and deleted messages are by id, because messages are only a copy and may be fetched
    // again. The refresh fills in the contacts' full addresses.
    "CREATE TABLE bookmarks (guid TEXT PRIMARY KEY) STRICT;
     CREATE TABLE hidden (guid TEXT PRIMARY KEY) STRICT;
     ALTER TABLE contacts ADD COLUMN full_address TEXT NOT NULL DEFAULT '';
     ALTER TABLE outbox ADD COLUMN sms INTEGER NOT NULL DEFAULT 0;
     DELETE FROM meta WHERE key = 'full_refresh';",
    // Replies to a particular message.
    "ALTER TABLE outbox ADD COLUMN reply_to TEXT NOT NULL DEFAULT '';",
];

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value TEXT NOT NULL) STRICT;
CREATE TABLE IF NOT EXISTS chats (
    guid TEXT PRIMARY KEY, name TEXT NOT NULL, is_group INTEGER NOT NULL,
    archived INTEGER NOT NULL, last_read INTEGER NOT NULL
) STRICT;
CREATE TABLE IF NOT EXISTS participants (
    chat TEXT NOT NULL, position INTEGER NOT NULL, address TEXT NOT NULL,
    PRIMARY KEY (chat, position)
) STRICT;
CREATE TABLE IF NOT EXISTS handles (rowid INTEGER PRIMARY KEY, address TEXT NOT NULL) STRICT;
CREATE TABLE IF NOT EXISTS contacts (
    address TEXT PRIMARY KEY, name TEXT NOT NULL, avatar TEXT NOT NULL
) STRICT;
CREATE TABLE IF NOT EXISTS messages (
    guid TEXT PRIMARY KEY, server_rowid INTEGER NOT NULL, chat TEXT NOT NULL,
    date INTEGER NOT NULL, from_me INTEGER NOT NULL, sender TEXT NOT NULL,
    other_handle INTEGER NOT NULL, text TEXT NOT NULL, attachments TEXT NOT NULL,
    error INTEGER NOT NULL, date_read INTEGER, date_delivered INTEGER, date_edited INTEGER,
    date_retracted INTEGER, item_type INTEGER NOT NULL, group_action INTEGER NOT NULL,
    group_title TEXT NOT NULL, balloon TEXT NOT NULL, target TEXT NOT NULL,
    reaction TEXT NOT NULL, thread TEXT NOT NULL
) STRICT;
CREATE INDEX IF NOT EXISTS messages_by_chat ON messages (chat, date DESC, server_rowid DESC);
CREATE INDEX IF NOT EXISTS reactions_by_target ON messages (target) WHERE target != '';
";

#[derive(Debug, Clone, Default)]
pub struct StoredMessage {
    pub guid: String,
    pub date: i64,
    pub from_me: bool,
    pub sender: String,
    pub other_handle: i64,
    pub text: String,
    pub attachments: Vec<ApiAttachment>,
    pub error: i64,
    pub date_read: Option<i64>,
    pub date_delivered: Option<i64>,
    pub date_edited: Option<i64>,
    pub date_retracted: Option<i64>,
    pub item_type: i64,
    pub group_action: i64,
    pub group_title: String,
    pub balloon: String,
    /// The message a reaction applies to.
    pub target: String,
    pub reaction: String,
    /// The message this one replies to.
    pub thread: String,
    pub bookmarked: bool,
    /// Set while this is only a message from the outbox.
    pub sending: Option<Sending>,
}

impl StoredMessage {
    /// macOS doesn't mark these: it empties the message, and calls that an edit.
    pub fn is_unsent(&self) -> bool {
        self.date_retracted.is_some()
            || self.date_edited.is_some()
                && self.text.trim().is_empty()
                && self.attachments.is_empty()
    }
}

/// How far sending a message from this computer has got.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Sending {
    /// Handed to the server, or waiting for the one before it.
    Pending,
    /// It certainly never left.
    Failed(String),
    /// No answer either way. Sending again could deliver it twice.
    Unconfirmed(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Outgoing {
    pub temp_guid: String,
    pub chat: String,
    pub date: i64,
    pub text: String,
    /// A file to send instead of text, or empty.
    pub file: String,
    pub state: Sending,
    /// Start the chat with a text message instead of an iMessage.
    pub sms: bool,
    /// The message this answers, or empty.
    pub reply_to: String,
}

/// The same split as in Messages: strangers and spam are kept out of the main list.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Category {
    #[default]
    Known,
    Unknown,
    Spam,
}

#[derive(Debug, Clone, Default)]
pub struct StoredChat {
    pub guid: String,
    pub name: String,
    pub is_group: bool,
    pub participants: Vec<String>,
    pub last: Option<StoredMessage>,
    pub unread: i64,
    pub category: Category,
    /// No notifications. Only known to this app.
    pub muted: bool,
    pub draft: String,
    /// Something in the outbox needs attention.
    pub unsent: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Contact {
    pub name: String,
    pub avatar: String,
    /// The address as [`full_address`] writes it, or empty if it isn't complete.
    pub address: String,
}

/// A message found by searching.
#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    pub guid: String,
    pub chat: String,
    pub date: i64,
    pub from_me: bool,
    pub sender: String,
    /// The part around the match, with each matching word between [`MATCH_START`] and
    /// [`MATCH_END`].
    pub excerpt: String,
}

pub const MATCH_START: char = '\u{2}';
pub const MATCH_END: char = '\u{3}';

pub struct Store {
    db: Connection,
}

/// Phone numbers arrive formatted in many ways; the last ten digits identify one well enough.
pub fn address_key(address: &str) -> String {
    if address.contains('@') {
        return address.trim().to_lowercase();
    }
    let digits: String = address.chars().filter(char::is_ascii_digit).collect();
    if digits.is_empty() {
        return address.trim().to_lowercase();
    }
    digits[digits.len().saturating_sub(10)..].to_owned()
}

/// An address the way Messages writes it, or nothing when it isn't certain whom it would reach.
/// Without a country code only North American numbers are understood.
pub fn full_address(text: &str) -> Option<String> {
    let text = text.trim();
    if let Some((user, host)) = text.split_once('@') {
        let plain = |s: &str| {
            !s.is_empty()
                && s.chars()
                    .all(|c| c.is_ascii_alphanumeric() || ".-_".contains(c))
        };
        return (plain(user) && plain(host) && host.trim_matches('.').contains('.'))
            .then(|| text.to_lowercase());
    }
    // Letters mean an extension or a spelled-out number, and (0) is only dialled at home.
    if text.contains(char::is_alphabetic) || text.contains("(0)") {
        return None;
    }
    let digits: String = text.chars().filter(char::is_ascii_digit).collect();
    let international = text
        .find(|c: char| c == '+' || c.is_ascii_digit())
        .is_some_and(|i| text[i..].starts_with('+'));
    let american = |n: &str| n.len() == 10 && !n.starts_with(['0', '1']);
    match digits.strip_prefix('1') {
        Some(n) => american(n).then(|| format!("+{digits}")),
        None if international => (8..=15)
            .contains(&digits.len())
            .then(|| format!("+{digits}")),
        None => american(&digits).then(|| format!("+1{digits}")),
    }
}

/// Reactions point at `p:0/<guid>` or `bp:<guid>`; the part number isn't used yet.
fn bare_guid(target: &str) -> &str {
    target
        .rsplit_once('/')
        .map_or_else(|| target.strip_prefix("bp:").unwrap_or(target), |(_, g)| g)
}

fn json(list: &impl serde::Serialize) -> String {
    serde_json::to_string(list).expect("strings serialize")
}

const MESSAGE_COLUMNS: &str =
    "messages.guid, date, from_me, sender, other_handle, text, attachments, error,
    date_read, date_delivered, date_edited, date_retracted, item_type, group_action, group_title,
    balloon, target, reaction, thread,
    EXISTS (SELECT 1 FROM bookmarks b WHERE b.guid = messages.guid)";

fn read_message(r: &Row) -> Result<StoredMessage> {
    Ok(StoredMessage {
        guid: r.get(0)?,
        date: r.get(1)?,
        from_me: r.get(2)?,
        sender: r.get(3)?,
        other_handle: r.get(4)?,
        text: r.get(5)?,
        attachments: serde_json::from_str(&r.get::<_, String>(6)?).unwrap_or_default(),
        error: r.get(7)?,
        date_read: r.get(8)?,
        date_delivered: r.get(9)?,
        date_edited: r.get(10)?,
        date_retracted: r.get(11)?,
        item_type: r.get(12)?,
        group_action: r.get(13)?,
        group_title: r.get(14)?,
        balloon: r.get(15)?,
        target: r.get(16)?,
        reaction: r.get(17)?,
        thread: r.get(18)?,
        bookmarked: r.get(19)?,
        sending: None,
    })
}

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        let db = Connection::open(path)?;
        db.pragma_update(None, "journal_mode", "WAL")?;
        db.pragma_update(None, "synchronous", "NORMAL")?;
        db.execute_batch(SCHEMA)?;
        let version: i64 = db.pragma_query_value(None, "user_version", |r| r.get(0))?;
        for (i, upgrade) in UPGRADES.iter().enumerate().skip(version as usize) {
            db.execute_batch(&format!(
                "BEGIN; {upgrade} PRAGMA user_version = {}; COMMIT;",
                i + 1
            ))?;
        }
        // Whatever was on its way when the app stopped may or may not have arrived.
        db.execute(
            "UPDATE outbox SET state = 2, error = ? WHERE state = 0",
            ["The app closed before the server answered."],
        )?;
        Ok(Self { db })
    }

    pub fn meta(&self, key: &str) -> Result<Option<String>> {
        self.db
            .query_row("SELECT value FROM meta WHERE key = ?", [key], |r| r.get(0))
            .optional()
    }

    pub fn set_meta(&self, key: &str, value: &str) -> Result<()> {
        self.db
            .execute("INSERT OR REPLACE INTO meta VALUES (?, ?)", [key, value])?;
        Ok(())
    }

    /// Forgets everything. Used when the app is pointed at a different server.
    pub fn clear(&self) -> Result<()> {
        self.db.execute_batch(
            "DELETE FROM meta; DELETE FROM chats; DELETE FROM participants; DELETE FROM handles;
             DELETE FROM contacts; DELETE FROM messages; DELETE FROM outbox;
             DELETE FROM bookmarks; DELETE FROM hidden;",
        )
    }

    /// `read_until` applies to chats seen for the first time.
    pub fn upsert_chats(&mut self, chats: &[ApiChat], read_until: i64) -> Result<()> {
        let tx = self.db.transaction()?;
        for chat in chats {
            let name = chat.display_name.as_deref().unwrap_or("").trim();
            tx.execute(
                "INSERT INTO chats (guid, name, is_group, archived, last_read, filtered)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6) ON CONFLICT (guid) DO UPDATE SET
                 name = ?2, is_group = ?3, archived = ?4, filtered = ?6,
                 spam = CASE WHEN ?6 THEN spam ELSE 0 END",
                params![
                    chat.guid,
                    name,
                    chat.style == 43,
                    chat.is_archived,
                    read_until,
                    chat.is_filtered
                ],
            )?;
            // Some one-to-one chats come without participants; the identifier is the address.
            let mut addresses: Vec<&str> = chat
                .participants
                .iter()
                .map(|p| p.address.as_str())
                .collect();
            if addresses.is_empty() && chat.style != 43 {
                addresses.extend(chat.chat_identifier.as_deref());
            }
            if !addresses.is_empty() {
                tx.execute("DELETE FROM participants WHERE chat = ?", [&chat.guid])?;
                for (i, address) in addresses.iter().enumerate() {
                    tx.execute(
                        "INSERT INTO participants VALUES (?, ?, ?)",
                        params![chat.guid, i as i64, address],
                    )?;
                }
            }
            for p in &chat.participants {
                tx.execute(
                    "INSERT OR REPLACE INTO handles VALUES (?, ?)",
                    params![p.rowid, p.address],
                )?;
            }
        }
        tx.commit()
    }

    pub fn replace_contacts(&mut self, contacts: &HashMap<String, Contact>) -> Result<()> {
        let tx = self.db.transaction()?;
        tx.execute("DELETE FROM contacts", [])?;
        for (address, c) in contacts {
            tx.execute(
                "INSERT INTO contacts VALUES (?, ?, ?, ?)",
                params![address, c.name, c.avatar, c.address],
            )?;
        }
        tx.commit()
    }

    pub fn contacts(&self) -> Result<HashMap<String, Contact>> {
        let mut q = self
            .db
            .prepare("SELECT address, name, avatar, full_address FROM contacts")?;
        q.query_map([], |r| {
            Ok((
                r.get(0)?,
                Contact {
                    name: r.get(1)?,
                    avatar: r.get(2)?,
                    address: r.get(3)?,
                },
            ))
        })?
        .collect()
    }

    pub fn handle_address(&self, rowid: i64) -> Result<Option<String>> {
        self.db
            .query_row(
                "SELECT address FROM handles WHERE rowid = ?",
                [rowid],
                |r| r.get(0),
            )
            .optional()
    }

    /// Stores messages and returns the chats they belong to. `chat` is for messages that don't
    /// name one themselves. Safe to repeat, and an older copy never undoes a newer one.
    pub fn upsert_messages(
        &mut self,
        messages: &[ApiMessage],
        chat: Option<&str>,
    ) -> Result<BTreeSet<String>> {
        let mut touched = BTreeSet::new();
        let tx = self.db.transaction()?;
        for m in messages {
            let known: Option<String> = tx
                .query_row("SELECT chat FROM messages WHERE guid = ?", [&m.guid], |r| {
                    r.get(0)
                })
                .optional()?;
            let own = m.chat().map(str::to_owned);
            let Some(chat) = own.or(known).or_else(|| chat.map(str::to_owned)) else {
                continue;
            };
            let Some(date) = m.date_created else { continue };
            if let Some(h) = m.handle.as_ref().filter(|h| h.rowid > 0) {
                tx.execute(
                    "INSERT OR REPLACE INTO handles VALUES (?, ?)",
                    params![h.rowid, h.address],
                )?;
            }
            let sender = match &m.handle {
                Some(h) => h.address.clone(),
                None if m.is_from_me => String::new(),
                None => tx
                    .query_row(
                        "SELECT address FROM handles WHERE rowid = ?",
                        [m.handle_id],
                        |r| r.get(0),
                    )
                    .optional()?
                    .unwrap_or_default(),
            };
            let attachments = serde_json::to_string(m.attachments.as_deref().unwrap_or_default())
                .expect("plain data serializes");
            let text = match (m.subject.as_deref(), m.text.as_deref()) {
                (Some(s), Some(t)) if !s.is_empty() => format!("{s}\n{t}"),
                (_, t) => t.unwrap_or("").to_owned(),
            };
            tx.execute(
                "INSERT INTO messages VALUES (:guid, :rowid, :chat, :date, :from_me, :sender,
                    :other, :text, :attachments, :error, :read, :delivered, :edited, :retracted,
                    :item, :action, :title, :balloon, :target, :reaction, :thread)
                 ON CONFLICT (guid) DO UPDATE SET
                    server_rowid = max(server_rowid, excluded.server_rowid),
                    chat = excluded.chat,
                    sender = CASE WHEN excluded.sender = '' THEN sender ELSE excluded.sender END,
                    text = CASE WHEN coalesce(excluded.date_edited, 0) >= coalesce(date_edited, 0)
                        THEN excluded.text ELSE text END,
                    attachments = CASE WHEN excluded.attachments = '[]'
                        THEN attachments ELSE excluded.attachments END,
                    error = excluded.error,
                    date_read = coalesce(excluded.date_read, date_read),
                    date_delivered = coalesce(excluded.date_delivered, date_delivered),
                    date_edited = nullif(max(coalesce(excluded.date_edited, 0), coalesce(date_edited, 0)), 0),
                    date_retracted = coalesce(excluded.date_retracted, date_retracted)",
                named_params! {
                    ":guid": m.guid, ":rowid": m.rowid, ":chat": chat, ":date": date,
                    ":from_me": m.is_from_me,
                    ":sender": sender,
                    ":other": m.other_handle, ":text": text, ":attachments": attachments,
                    ":error": m.error, ":read": m.date_read, ":delivered": m.date_delivered,
                    ":edited": m.date_edited, ":retracted": m.date_retracted,
                    ":item": m.item_type, ":action": m.group_action_type,
                    ":title": m.group_title.as_deref().unwrap_or(""),
                    ":balloon": m.balloon_bundle_id.as_deref().unwrap_or(""),
                    ":target": m.associated_message_type.as_ref()
                        .and(m.associated_message_guid.as_deref()).map_or("", bare_guid),
                    ":reaction": m.associated_message_type.as_deref().unwrap_or(""),
                    ":thread": m.thread_originator_guid.as_deref().unwrap_or(""),
                },
            )?;
            // Answering a chat, or reading it on another device, reads it here too.
            if m.is_from_me || m.date_read.is_some() {
                tx.execute(
                    "UPDATE chats SET last_read = max(last_read, ?) WHERE guid = ?",
                    params![date, chat],
                )?;
            }
            touched.insert(chat);
        }
        tx.commit()?;
        Ok(touched)
    }

    /// Local only: the server is never told.
    pub fn mark_read(&self, chat: &str) -> Result<()> {
        self.db.execute(
            "UPDATE chats SET last_read = max(last_read,
                (SELECT coalesce(max(date), 0) FROM messages WHERE chat = ?1)) WHERE guid = ?1",
            [chat],
        )?;
        Ok(())
    }

    /// Marks exactly these chats as spam.
    pub fn set_spam(&self, chats: &BTreeSet<String>) -> Result<()> {
        self.db.execute(
            "UPDATE chats SET spam = guid IN (SELECT value FROM json_each(?))",
            [json(chats)],
        )?;
        Ok(())
    }

    /// Catches up with what was read on other devices. `unread` is everything the Mac considers
    /// unread in `[from, until)`, so any other message from that time has been read, and reading a
    /// message reads everything before it.
    ///
    /// Chats read only in this app stay read, except with `adopt`, which takes over the Mac's
    /// view entirely.
    pub fn sync_unread(
        &mut self,
        unread: &[ApiMessage],
        from: i64,
        until: i64,
        adopt: bool,
    ) -> Result<()> {
        let guids = json(&unread.iter().map(|m| m.guid.as_str()).collect::<Vec<_>>());
        let tx = self.db.transaction()?;
        tx.execute(
            "UPDATE chats SET last_read = max(last_read, coalesce((
                SELECT max(date) FROM messages m WHERE m.chat = chats.guid AND from_me = 0
                    AND item_type = 0 AND reaction = '' AND date >= ? AND date < ?
                    AND m.guid NOT IN (SELECT value FROM json_each(?))), 0))",
            params![from, until, guids],
        )?;
        if adopt {
            let mut oldest: HashMap<&str, i64> = HashMap::new();
            for m in unread {
                if let (Some(chat), Some(date)) = (m.chat(), m.date_created) {
                    let d = oldest.entry(chat).or_insert(date);
                    *d = date.min(*d);
                }
            }
            for (chat, date) in oldest {
                tx.execute(
                    "UPDATE chats SET last_read = max(?2, coalesce((
                        SELECT max(date) FROM messages m WHERE m.chat = ?1 AND item_type = 0
                            AND reaction = '' AND m.guid NOT IN (SELECT value FROM json_each(?3))
                        ), 0)) WHERE guid = ?1",
                    params![chat, date - 1, guids],
                )?;
            }
        }
        tx.commit()
    }

    pub fn set_muted(&self, chat: &str, muted: bool) -> Result<()> {
        self.db.execute(
            "UPDATE chats SET muted = ? WHERE guid = ?",
            params![muted, chat],
        )?;
        Ok(())
    }

    pub fn set_draft(&self, chat: &str, draft: &str) -> Result<()> {
        let stored = self.db.execute(
            "UPDATE chats SET draft = ? WHERE guid = ?",
            params![draft, chat],
        )?;
        if stored == 0 {
            // A chat that doesn't exist until something is sent.
            self.set_meta(&format!("draft {chat}"), draft)?;
        }
        Ok(())
    }

    /// The draft for a chat that doesn't exist yet.
    pub fn early_draft(&self, chat: &str) -> Result<String> {
        Ok(self.meta(&format!("draft {chat}"))?.unwrap_or_default())
    }

    /// Local only, like everything about bookmarks and deleting.
    pub fn set_bookmarked(&self, messages: &[String], on: bool) -> Result<()> {
        self.db.execute(
            if on {
                "INSERT OR IGNORE INTO bookmarks SELECT value FROM json_each(?)"
            } else {
                "DELETE FROM bookmarks WHERE guid IN (SELECT value FROM json_each(?))"
            },
            [json(&messages)],
        )?;
        Ok(())
    }

    /// Hidden messages stay stored, so that the copy has no gaps and hiding can be undone.
    pub fn set_hidden(&self, messages: &[String], hidden: bool) -> Result<()> {
        self.db.execute(
            if hidden {
                "INSERT OR IGNORE INTO hidden SELECT value FROM json_each(?)"
            } else {
                "DELETE FROM hidden WHERE guid IN (SELECT value FROM json_each(?))"
            },
            [json(&messages)],
        )?;
        Ok(())
    }

    /// Bookmarked messages with their chats, newest first.
    pub fn bookmarks(&self) -> Result<Vec<(String, StoredMessage)>> {
        let mut q = self.db.prepare_cached(&format!(
            "SELECT {MESSAGE_COLUMNS}, messages.chat FROM bookmarks
             JOIN messages ON messages.guid = bookmarks.guid
             WHERE messages.guid NOT IN (SELECT guid FROM hidden) ORDER BY date DESC"
        ))?;
        q.query_map([], |r| Ok((r.get(20)?, read_message(r)?)))?
            .collect()
    }

    /// Whether any message in a chat got through, in either direction.
    pub fn is_established(&self, chat: &str) -> Result<bool> {
        self.db.query_row(
            "SELECT EXISTS (SELECT 1 FROM messages WHERE chat = ? AND error = 0 AND item_type = 0)",
            [chat],
            |r| r.get(0),
        )
    }

    /// What this Mac puts before the address in the id of a one-to-one chat.
    pub fn chat_prefix(&self) -> Result<&'static str> {
        let any: bool = self.db.query_row(
            "SELECT EXISTS (SELECT 1 FROM chats WHERE guid LIKE 'any;%')",
            [],
            |r| r.get(0),
        )?;
        Ok(if any { "any;-;" } else { "iMessage;-;" })
    }

    /// Adds to the outbox, or records how sending something in it went.
    pub fn put_outgoing(&self, o: &Outgoing) -> Result<()> {
        let (state, error) = match &o.state {
            Sending::Pending => (0, ""),
            Sending::Failed(e) => (1, e.as_str()),
            Sending::Unconfirmed(e) => (2, e.as_str()),
        };
        self.db.execute(
            "INSERT INTO outbox VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT (temp_guid) DO UPDATE SET date = ?3, state = ?6, error = ?7",
            params![
                o.temp_guid,
                o.chat,
                o.date,
                o.text,
                o.file,
                state,
                error,
                o.sms,
                o.reply_to
            ],
        )?;
        Ok(())
    }

    pub fn remove_outgoing(&self, temp_guid: &str) -> Result<()> {
        self.db
            .execute("DELETE FROM outbox WHERE temp_guid = ?", [temp_guid])?;
        Ok(())
    }

    /// Forgets something that wasn't sent. What is on its way can't be called back.
    pub fn discard_outgoing(&self, temp_guid: &str) -> Result<()> {
        self.db.execute(
            "DELETE FROM outbox WHERE temp_guid = ? AND state != 0",
            [temp_guid],
        )?;
        Ok(())
    }

    /// Hands what is still waiting over to a group that now exists.
    pub fn move_outbox(&self, from: &str, to: &str) -> Result<()> {
        self.db
            .execute("UPDATE outbox SET chat = ? WHERE chat = ?", [to, from])?;
        self.db
            .execute("DELETE FROM meta WHERE key = ?", [format!("draft {from}")])?;
        Ok(())
    }

    /// Whether the Mac has a message with this text from this chat, sent at `date` or later.
    pub fn sent_since(&self, chat: &str, date: i64, text: &str) -> Result<bool> {
        self.db.query_row(
            "SELECT EXISTS (SELECT 1 FROM messages WHERE chat = ? AND date >= ? AND from_me = 1
                AND error = 0 AND trim(text) = ?)",
            params![chat, date, text],
            |r| r.get(0),
        )
    }

    /// What is waiting or stuck for a chat, in the order it was written.
    pub fn outbox(&self, chat: &str) -> Result<Vec<Outgoing>> {
        let mut q = self.db.prepare_cached(
            "SELECT temp_guid, chat, date, text, file, state, error, sms, reply_to
             FROM outbox
             WHERE chat = ? ORDER BY rowid",
        )?;
        q.query_map([chat], |r| {
            Ok(Outgoing {
                temp_guid: r.get(0)?,
                chat: r.get(1)?,
                date: r.get(2)?,
                text: r.get(3)?,
                file: r.get(4)?,
                state: match r.get(5)? {
                    0 => Sending::Pending,
                    1 => Sending::Failed(r.get(6)?),
                    _ => Sending::Unconfirmed(r.get(6)?),
                },
                sms: r.get(7)?,
                reply_to: r.get(8)?,
            })
        })?
        .collect()
    }

    /// Whether this is a chat with a known sender. Not so for chats that aren't stored yet.
    pub fn is_known(&self, guid: &str) -> Result<bool> {
        self.db.query_row(
            "SELECT EXISTS (SELECT 1 FROM chats WHERE guid = ? AND filtered = 0)",
            [guid],
            |r| r.get(0),
        )
    }

    pub fn has_chat(&self, guid: &str) -> Result<bool> {
        self.db.query_row(
            "SELECT EXISTS (SELECT 1 FROM chats WHERE guid = ?)",
            [guid],
            |r| r.get(0),
        )
    }

    pub fn oldest(&self, chat: &str) -> Result<Option<i64>> {
        self.db.query_row(
            "SELECT min(date) FROM messages WHERE chat = ?",
            [chat],
            |r| r.get(0),
        )
    }

    /// The newest `limit` messages, newest first, reactions included.
    pub fn messages(&self, chat: &str, limit: usize) -> Result<Vec<StoredMessage>> {
        let mut q = self.db.prepare_cached(&format!(
            "SELECT {MESSAGE_COLUMNS} FROM messages WHERE chat = ?
                AND guid NOT IN (SELECT guid FROM hidden)
             ORDER BY date DESC, server_rowid DESC LIMIT ?"
        ))?;
        q.query_map(params![chat, limit as i64], read_message)?
            .collect()
    }

    pub fn message(&self, guid: &str) -> Result<Option<StoredMessage>> {
        let mut q = self.db.prepare_cached(&format!(
            "SELECT {MESSAGE_COLUMNS} FROM messages WHERE guid = ?"
        ))?;
        q.query_row([guid], read_message).optional()
    }

    /// Like [`Self::message`], unless it was deleted here.
    pub fn visible_message(&self, guid: &str) -> Result<Option<StoredMessage>> {
        let hidden: bool = self.db.query_row(
            "SELECT EXISTS (SELECT 1 FROM hidden WHERE guid = ?)",
            [guid],
            |r| r.get(0),
        )?;
        if hidden { Ok(None) } else { self.message(guid) }
    }

    /// The newest messages containing words that start with each word of `text`.
    pub fn search(&self, text: &str, limit: usize) -> Result<Vec<Hit>> {
        // Only letters and digits get through, so nothing in here can be search syntax.
        let words: Vec<String> = text
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .map(|w| format!("\"{w}\"*"))
            .collect();
        if words.iter().all(|w| w.chars().count() < 5) {
            // Single letters match nearly everything.
            return Ok(vec![]);
        }
        let mut q = self.db.prepare_cached(
            "WITH newest AS MATERIALIZED (
                SELECT m.rowid AS id FROM search JOIN messages m ON m.rowid = search.rowid
                WHERE search MATCH ?1 AND m.item_type = 0 AND m.reaction = ''
                    AND m.date_retracted IS NULL AND m.guid NOT IN (SELECT guid FROM hidden)
                ORDER BY m.date DESC LIMIT ?2)
             SELECT m.guid, m.chat, m.date, m.from_me, m.sender,
                snippet(search, 0, char(2), char(3), '…', 24)
             FROM search JOIN messages m ON m.rowid = search.rowid
             WHERE search MATCH ?1 AND search.rowid IN (SELECT id FROM newest)
             ORDER BY m.date DESC",
        )?;
        q.query_map(params![words.join(" "), limit as i64], |r| {
            Ok(Hit {
                guid: r.get(0)?,
                chat: r.get(1)?,
                date: r.get(2)?,
                from_me: r.get(3)?,
                sender: r.get(4)?,
                excerpt: r.get(5)?,
            })
        })?
        .collect()
    }

    /// How many of a chat's messages are at least as new as this one.
    pub fn depth(&self, chat: &str, guid: &str) -> Result<usize> {
        self.db.query_row(
            "SELECT count(*) FROM messages WHERE chat = ?1
                AND date >= (SELECT date FROM messages WHERE guid = ?2)",
            [chat, guid],
            |r| r.get::<_, i64>(0).map(|n| n as usize),
        )
    }

    /// Chats with at least one message, most recent first.
    pub fn chats(&self) -> Result<Vec<StoredChat>> {
        let mut people: HashMap<String, Vec<String>> = HashMap::new();
        let mut q = self
            .db
            .prepare_cached("SELECT chat, address FROM participants ORDER BY position")?;
        for row in q.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get(1)?)))? {
            let (chat, address) = row?;
            people.entry(chat).or_default().push(address);
        }
        // Reactions and group housekeeping don't reorder the list or become the preview.
        let mut q = self.db.prepare_cached(&format!(
            "SELECT {MESSAGE_COLUMNS}, chats.guid, chats.name, is_group,
                (SELECT count(*) FROM messages u WHERE u.chat = chats.guid AND u.date > last_read
                    AND u.from_me = 0 AND u.date_read IS NULL AND u.item_type = 0 AND u.reaction = ''),
                filtered, spam, muted, draft,
                EXISTS (SELECT 1 FROM outbox o WHERE o.chat = chats.guid AND o.state != 0),
                messages.guid IN (SELECT guid FROM hidden)
             FROM chats JOIN messages ON messages.guid = (
                SELECT guid FROM messages l WHERE l.chat = chats.guid
                ORDER BY l.guid IN (SELECT guid FROM hidden),
                    l.item_type = 0 AND l.reaction = '' DESC, l.date DESC, l.server_rowid DESC LIMIT 1)
             WHERE archived = 0 ORDER BY messages.date DESC"
        ))?;
        q.query_map([], |r| {
            let guid: String = r.get(20)?;
            let mut last = read_message(r)?;
            if r.get(29)? {
                // Everything in it was deleted here. It keeps its place, but shows nothing.
                last = StoredMessage {
                    date: last.date,
                    ..Default::default()
                };
            }
            Ok(StoredChat {
                participants: people.remove(&guid).unwrap_or_default(),
                guid,
                name: r.get(21)?,
                is_group: r.get(22)?,
                last: Some(last),
                unread: r.get(23)?,
                category: match (r.get(24)?, r.get(25)?) {
                    (_, true) => Category::Spam,
                    (true, false) => Category::Unknown,
                    (false, false) => Category::Known,
                },
                muted: r.get(26)?,
                draft: r.get(27)?,
                unsent: r.get(28)?,
            })
        })?
        .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::ApiHandle;

    fn message(text: &str, edited: Option<i64>, attachments: usize) -> ApiMessage {
        ApiMessage {
            guid: "m1".into(),
            text: Some(text.into()),
            date_created: Some(1_000),
            date_edited: edited,
            attachments: Some(vec![ApiAttachment::default(); attachments]),
            ..Default::default()
        }
    }

    #[test]
    fn an_address_is_only_completed_when_it_is_certain() {
        for (written, full) in [
            ("(212) 555-0177", Some("+12125550177")),
            ("1 212 555 0177", Some("+12125550177")),
            ("+44 20 7946 0958", Some("+442079460958")),
            ("+1 212 555 017", None),
            ("020 7946 0958", None),
            ("+44 (0)20 7946 0958", None),
            ("555-0177", None),
            ("212 555 0177 ext 4", None),
            ("Ana@Example.com ", Some("ana@example.com")),
            ("ana;any;-;+1@example.com", None),
            ("ana@", None),
        ] {
            assert_eq!(full_address(written).as_deref(), full, "{written}");
        }
    }

    #[test]
    fn the_sender_is_kept_from_whichever_copy_names_them() {
        // The chat list sends a copy of each newest message with only the sender's number.
        let ana = || ApiHandle {
            rowid: 7,
            address: "ana@example.com".into(),
        };
        let full = || ApiMessage {
            handle: Some(ana()),
            handle_id: 7,
            ..message("hi", None, 0)
        };
        let nameless = || ApiMessage {
            handle_id: 7,
            ..message("hi", None, 0)
        };
        let chat = ApiChat {
            guid: "c".into(),
            participants: vec![ana()],
            ..Default::default()
        };
        let cases = [
            ("named later", false, vec![nameless(), full()]),
            ("named earlier", false, vec![full(), nameless()]),
            (
                "only the number, but a known participant",
                true,
                vec![nameless()],
            ),
        ];
        for (name, know_participants, copies) in cases {
            let dir = tempfile::tempdir().unwrap();
            let mut store = Store::open(&dir.path().join("t.db")).unwrap();
            if know_participants {
                store.upsert_chats(std::slice::from_ref(&chat), 0).unwrap();
            }
            for copy in copies {
                store.upsert_messages(&[copy], Some("c")).unwrap();
            }
            assert_eq!(
                store.message("m1").unwrap().unwrap().sender,
                "ana@example.com",
                "{name}"
            );
        }
    }

    #[test]
    fn a_late_older_copy_does_not_undo_a_newer_one() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(&dir.path().join("t.db")).unwrap();
        store
            .upsert_messages(&[message("first draft", None, 1)], Some("c"))
            .unwrap();
        store
            .upsert_messages(&[message("edited", Some(2_000), 0)], None)
            .unwrap();
        store
            .upsert_messages(&[message("first draft", None, 0)], None)
            .unwrap();

        let stored = store.message("m1").unwrap().unwrap();
        assert_eq!(stored.text, "edited");
        assert_eq!(stored.date_edited, Some(2_000));
        assert_eq!(
            stored.attachments.len(),
            1,
            "events without attachments must not drop them"
        );
    }
}
