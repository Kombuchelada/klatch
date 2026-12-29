//! The chat list and the open conversation as Qt list models.
//!
//! The only hand-written `unsafe` in the project is here: Qt requires begin/end calls around every change,
//! and the compiler can't check that they match up.
#![allow(unsafe_code)]

use std::pin::Pin;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{
    QByteArray, QHash, QHashPair_i32_QByteArray, QList, QModelIndex, QString, QStringList, QVariant,
};
use klatch_core::{
    diff::{Op, diff},
    engine::UiEvent,
    rows::{ChatRow, MessageRow},
};

use crate::hub;

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++Qt" {
        include!(<QtCore/QAbstractListModel>);
        #[qobject]
        type QAbstractListModel;
    }

    unsafe extern "C++" {
        include!("cxx-qt-lib/qhash_i32_QByteArray.h");
        type QHash_i32_QByteArray = cxx_qt_lib::QHash<cxx_qt_lib::QHashPair_i32_QByteArray>;
        include!("cxx-qt-lib/qvariant.h");
        type QVariant = cxx_qt_lib::QVariant;
        include!("cxx-qt-lib/qmodelindex.h");
        type QModelIndex = cxx_qt_lib::QModelIndex;
        include!("cxx-qt-lib/core/qlist/qlist_i32.h");
        type QList_i32 = cxx_qt_lib::QList<i32>;
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qstringlist.h");
        type QStringList = cxx_qt_lib::QStringList;
    }

    extern "RustQt" {
        /// Set `kind` to "chats", "messages" or "recipients".
        #[qobject]
        #[base = QAbstractListModel]
        #[qml_element]
        #[qproperty(QString, kind)]
        #[qproperty(i32, count)]
        type RowModel = super::RowModelRust;

        #[qinvokable]
        fn listen(self: Pin<&mut Self>);

        /// The row with this id, or -1.
        #[qinvokable]
        #[cxx_name = "indexOf"]
        fn index_of(&self, guid: &QString) -> i32;

        /// What these messages say, in the order they were written.
        #[qinvokable]
        #[cxx_name = "textOf"]
        fn text_of(&self, guids: &QStringList) -> QString;

        #[qinvokable]
        #[cxx_override]
        fn data(&self, index: &QModelIndex, role: i32) -> QVariant;
        #[qinvokable]
        #[cxx_override]
        #[cxx_name = "roleNames"]
        fn role_names(&self) -> QHash_i32_QByteArray;
        #[qinvokable]
        #[cxx_override]
        #[cxx_name = "rowCount"]
        fn row_count(&self, parent: &QModelIndex) -> i32;
    }

    unsafe extern "RustQt" {
        #[inherit]
        #[qsignal]
        #[cxx_name = "dataChanged"]
        fn data_changed(
            self: Pin<&mut RowModel>,
            first: &QModelIndex,
            last: &QModelIndex,
            roles: &QList_i32,
        );
        #[inherit]
        fn index(self: &RowModel, row: i32, column: i32, parent: &QModelIndex) -> QModelIndex;
    }

    extern "RustQt" {
        #[inherit]
        #[cxx_name = "beginInsertRows"]
        unsafe fn begin_insert_rows(
            self: Pin<&mut RowModel>,
            parent: &QModelIndex,
            first: i32,
            last: i32,
        );
        #[inherit]
        #[cxx_name = "endInsertRows"]
        unsafe fn end_insert_rows(self: Pin<&mut RowModel>);
        #[inherit]
        #[cxx_name = "beginRemoveRows"]
        unsafe fn begin_remove_rows(
            self: Pin<&mut RowModel>,
            parent: &QModelIndex,
            first: i32,
            last: i32,
        );
        #[inherit]
        #[cxx_name = "endRemoveRows"]
        unsafe fn end_remove_rows(self: Pin<&mut RowModel>);
        #[inherit]
        #[cxx_name = "beginMoveRows"]
        unsafe fn begin_move_rows(
            self: Pin<&mut RowModel>,
            from_parent: &QModelIndex,
            first: i32,
            last: i32,
            to_parent: &QModelIndex,
            to: i32,
        ) -> bool;
        #[inherit]
        #[cxx_name = "endMoveRows"]
        unsafe fn end_move_rows(self: Pin<&mut RowModel>);
        #[inherit]
        #[cxx_name = "beginResetModel"]
        unsafe fn begin_reset_model(self: Pin<&mut RowModel>);
        #[inherit]
        #[cxx_name = "endResetModel"]
        unsafe fn end_reset_model(self: Pin<&mut RowModel>);
    }

    impl cxx_qt::Threading for RowModel {}
}

#[derive(Clone, PartialEq)]
enum Row {
    Chat(ChatRow),
    Message(MessageRow),
}

impl Row {
    fn key(&self) -> &str {
        match self {
            Self::Chat(c) => c.key(),
            Self::Message(m) => &m.guid,
        }
    }

    /// Order matches [`ROLES`].
    fn value(&self, role: usize) -> QVariant {
        let s = |s: &String| QVariant::from(&QString::from(s));
        let b = |b: &bool| QVariant::from(b);
        match self {
            Self::Chat(c) => match role {
                0 => s(&c.guid),
                1 => s(&c.title),
                2 => s(&c.preview),
                3 => s(&c.time),
                4 => s(&c.avatar),
                5 => b(&c.is_group),
                6 => QVariant::from(&(c.unread as i32)),
                22 => b(&c.muted),
                10 => s(&c.html),
                27 => QVariant::from(&QString::from(c.section)),
                28 => s(&c.message),
                _ => QVariant::default(),
            },
            Self::Message(m) => match role {
                0 => s(&m.guid),
                3 => s(&m.time),
                4 => s(&m.avatar),
                7 => b(&m.is_event),
                8 => b(&m.from_me),
                9 => s(&m.text),
                10 => s(&m.html),
                11 => b(&m.big_emoji),
                12 => s(&m.sender),
                13 => b(&m.first_in_run),
                14 => b(&m.last_in_run),
                15 => s(&m.day),
                16 => s(&m.status),
                17 => b(&m.failed),
                18 => s(&m.reactions),
                19 => s(&m.reaction_names),
                20 => s(&m.reply_to),
                21 => s(&m.attachments),
                23 => s(&m.error),
                24 => b(&m.pending),
                25 => b(&m.can_retry),
                26 => b(&m.can_discard),
                29 => b(&m.bookmarked),
                30 => s(&m.my_reaction),
                31 => QVariant::from(&(m.date as f64)),
                _ => QVariant::default(),
            },
        }
    }
}

const ROLES: [&str; 32] = [
    "guid",
    "title",
    "preview",
    "time",
    "avatar",
    "isGroup",
    "unread",
    "isEvent",
    "fromMe",
    "body",
    "html",
    "bigEmoji",
    "sender",
    "firstInRun",
    "lastInRun",
    "day",
    "status",
    "failed",
    "reactions",
    "reactionNames",
    "replyTo",
    "attachments",
    "muted",
    "error",
    "pending",
    "canRetry",
    "canDiscard",
    "section",
    "message",
    "bookmarked",
    "myReaction",
    "date",
];
/// Qt::UserRole + 1
const FIRST_ROLE: i32 = 257;

#[derive(Default)]
pub struct RowModelRust {
    kind: QString,
    count: i32,
    rows: Vec<Row>,
    /// The chat the rows belong to, or what was searched for. Rows that belong to something else
    /// are a new list rather than a change to this one.
    chat: String,
}

impl qobject::RowModel {
    fn listen(self: Pin<&mut Self>) {
        let kind = self.kind().to_string();
        let thread = self.qt_thread();
        hub::listen(move |event| {
            let (chat, rows): (_, Vec<Row>) = match event {
                UiEvent::Chats(rows) if kind == "chats" => {
                    (String::new(), rows.iter().cloned().map(Row::Chat).collect())
                }
                UiEvent::Recipients(query, rows) if kind == "recipients" => {
                    (query.clone(), rows.iter().cloned().map(Row::Chat).collect())
                }
                UiEvent::Conversation(c) if kind == "messages" => (
                    c.guid.clone(),
                    c.rows.iter().cloned().map(Row::Message).collect(),
                ),
                _ => return,
            };
            // Queueing only fails once the window is gone.
            _ = thread.queue(move |this| this.show(chat, rows));
        });
    }

    fn index_of(&self, guid: &QString) -> i32 {
        let guid = guid.to_string();
        let found = self.rows.iter().position(|r| r.key() == guid);
        found.map_or(-1, |i| i as i32)
    }

    fn text_of(&self, guids: &QStringList) -> QString {
        let guids: Vec<String> = guids.iter().map(QString::to_string).collect();
        let texts: Vec<&str> = self
            .rows
            .iter()
            .rev()
            .filter_map(|r| match r {
                Row::Message(m) if !m.text.is_empty() && guids.contains(&m.guid) => {
                    Some(m.text.as_str())
                }
                _ => None,
            })
            .collect();
        QString::from(&texts.join("\n"))
    }

    fn show(mut self: Pin<&mut Self>, chat: String, rows: Vec<Row>) {
        if self.chat == chat {
            for op in diff(&self.rows, &rows, Row::key) {
                self.as_mut().apply(op);
            }
        } else {
            // SAFETY: begin and end are paired around the only change.
            unsafe {
                self.as_mut().begin_reset_model();
                let mut this = self.as_mut().rust_mut();
                this.rows = rows;
                this.chat = chat;
                self.as_mut().end_reset_model();
            }
        }
        let count = self.rows.len() as i32;
        self.set_count(count);
    }

    fn apply(mut self: Pin<&mut Self>, op: Op<Row>) {
        let root = QModelIndex::default();
        // SAFETY: every begin is followed by the change it announces and the matching end, and
        // `diff` only yields positions inside the list.
        unsafe {
            match op {
                Op::Remove { at, count } => {
                    self.as_mut()
                        .begin_remove_rows(&root, at as i32, (at + count - 1) as i32);
                    self.as_mut().rust_mut().rows.drain(at..at + count);
                    self.end_remove_rows();
                }
                Op::Insert { at, rows } => {
                    self.as_mut()
                        .begin_insert_rows(&root, at as i32, (at + rows.len() - 1) as i32);
                    self.as_mut().rust_mut().rows.splice(at..at, rows);
                    self.end_insert_rows();
                }
                Op::Move { from, to } => {
                    if self.as_mut().begin_move_rows(
                        &root,
                        from as i32,
                        from as i32,
                        &root,
                        to as i32,
                    ) {
                        self.as_mut().rust_mut().rows[to..=from].rotate_right(1);
                        self.end_move_rows();
                    }
                }
                Op::Update { at, row } => {
                    self.as_mut().rust_mut().rows[at] = row;
                    let index = self.index(at as i32, 0, &root);
                    self.data_changed(&index, &index, &QList::default());
                }
            }
        }
    }

    fn data(&self, index: &QModelIndex, role: i32) -> QVariant {
        match (
            usize::try_from(index.row()),
            usize::try_from(role - FIRST_ROLE),
        ) {
            (Ok(row), Ok(role)) => self
                .rows
                .get(row)
                .map_or_else(QVariant::default, |r| r.value(role)),
            _ => QVariant::default(),
        }
    }

    fn role_names(&self) -> QHash<QHashPair_i32_QByteArray> {
        let mut names = QHash::<QHashPair_i32_QByteArray>::default();
        for (i, name) in ROLES.iter().enumerate() {
            names.insert(FIRST_ROLE + i as i32, QByteArray::from(*name));
        }
        names
    }

    fn row_count(&self, _parent: &QModelIndex) -> i32 {
        self.rows.len() as i32
    }
}
