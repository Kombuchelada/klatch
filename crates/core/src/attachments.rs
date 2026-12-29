//! Downloaded files. Names come from the attachment id, never from the sender, and the type is
//! decided by looking at the content.

use std::{
    collections::HashMap,
    fs,
    io::Read,
    path::{Path, PathBuf},
};

use crate::{
    api::{Api, ApiAttachment, ApiError, file_name},
    rows::{AttachmentView, attachment_view},
};

const MAX_BYTES: u64 = 200 * 1024 * 1024;

pub struct Files {
    dir: PathBuf,
    /// Local copies found so far, with the display size of images.
    known: HashMap<String, (PathBuf, u32, u32)>,
    errors: HashMap<String, String>,
}

fn stem(guid: &str) -> String {
    guid.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// The extension to store a file under. The sender's extension is only trusted for a few media
/// and document types, so nothing downloaded can pass for a program or a launcher.
fn extension(content: &[u8], name: &str) -> &'static str {
    match content {
        [0xFF, 0xD8, 0xFF, ..] => "jpg",
        [0x89, b'P', b'N', b'G', ..] => "png",
        [b'G', b'I', b'F', b'8', ..] => "gif",
        [b'%', b'P', b'D', b'F', ..] => "pdf",
        // The server turns recorded messages into MP3 and keeps their old name.
        [b'I', b'D', b'3', ..] | [0xFF, 0xFB | 0xF3 | 0xF2, ..] => "mp3",
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'E',
            b'B',
            b'P',
            ..,
        ] => "webp",
        _ => {
            let wanted = name.rsplit('.').next().unwrap_or("").to_lowercase();
            [
                "mp4", "mov", "m4a", "mp3", "caf", "wav", "amr", "txt", "vcf", "ics", "zip",
                "docx", "xlsx", "pptx",
            ]
            .into_iter()
            .find(|e| *e == wanted)
            .unwrap_or("bin")
        }
    }
}

/// Image size as displayed, i.e. after any rotation stored by the camera.
fn display_size(path: &Path) -> (u32, u32) {
    let Ok(size) = imagesize::size(path) else {
        return (0, 0);
    };
    let turned = fs::File::open(path)
        .ok()
        .and_then(|f| {
            exif::Reader::new()
                .read_from_container(&mut std::io::BufReader::new(f))
                .ok()
        })
        .and_then(|e| {
            e.get_field(exif::Tag::Orientation, exif::In::PRIMARY)?
                .value
                .get_uint(0)
        })
        .is_some_and(|o| (5..=8).contains(&o));
    let (w, h) = (size.width as u32, size.height as u32);
    if turned { (h, w) } else { (w, h) }
}

pub async fn download(api: Api, dir: PathBuf, a: ApiAttachment) -> Result<PathBuf, ApiError> {
    let partial = dir.join(format!("{}.part", stem(&a.guid)));
    let result = api.download(&a.guid, &partial, MAX_BYTES).await;
    let finish = || -> std::io::Result<PathBuf> {
        let mut head = Vec::new();
        fs::File::open(&partial)?.take(16).read_to_end(&mut head)?;
        let ext = extension(&head, a.transfer_name.as_deref().unwrap_or(""));
        let path = dir.join(format!("{}.{ext}", stem(&a.guid)));
        fs::rename(&partial, &path)?;
        Ok(path)
    };
    let result = result.and_then(|()| finish().map_err(|e| ApiError::Other(e.to_string())));
    if result.is_err() {
        _ = fs::remove_file(&partial);
    }
    result
}

/// A file on this computer that is being sent.
pub fn local_view(guid: &str, path: &Path) -> AttachmentView {
    let (width, height) = display_size(path);
    let bytes = fs::metadata(path).map_or(0, |m| m.len());
    let mut view = attachment_view(&ApiAttachment {
        guid: guid.into(),
        mime_type: (width > 0).then(|| "image/".into()),
        transfer_name: Some(file_name(path)),
        total_bytes: bytes as i64,
        ..Default::default()
    });
    (view.width, view.height) = (width, height);
    view.path = path.to_string_lossy().into_owned();
    view
}

impl Files {
    pub fn open(cache: &Path) -> std::io::Result<Self> {
        let dir = cache.join("attachments");
        fs::create_dir_all(&dir)?;
        let mut files = Self {
            dir,
            known: HashMap::new(),
            errors: HashMap::new(),
        };
        for entry in fs::read_dir(&files.dir)?.flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|e| e == "part") {
                _ = fs::remove_file(path);
            } else if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                let (stem, (w, h)) = (stem.to_owned(), display_size(&path));
                files.known.insert(stem, (path, w, h));
            }
        }
        Ok(files)
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn path(&self, guid: &str) -> Option<&Path> {
        self.known.get(&stem(guid)).map(|(p, ..)| p.as_path())
    }

    /// A downloaded file under the name it was sent with, for sending it on.
    pub fn named(&self, a: &ApiAttachment) -> std::io::Result<PathBuf> {
        let path = self.path(&a.guid).ok_or(std::io::ErrorKind::NotFound)?;
        let sent_as = file_name(Path::new(a.transfer_name.as_deref().unwrap_or("")));
        let mut name = PathBuf::from(sent_as);
        // The server converts some pictures, so the content decides the ending, if it is known.
        if let Some(ext) = path.extension().filter(|e| *e != "bin") {
            name.set_extension(ext);
        }
        let dir = self.dir.with_file_name("forwarded").join(stem(&a.guid));
        fs::create_dir_all(&dir)?;
        let named = dir.join(name);
        if !named.exists() {
            fs::hard_link(path, &named).or_else(|_| fs::copy(path, &named).map(|_| ()))?;
        }
        Ok(named)
    }

    pub fn finished(&mut self, guid: &str, result: Result<PathBuf, ApiError>) {
        match result {
            Ok(path) => {
                let (w, h) = display_size(&path);
                self.errors.remove(guid);
                self.known.insert(stem(guid), (path, w, h));
            }
            Err(e) => _ = self.errors.insert(guid.to_owned(), e.to_string()),
        }
    }

    pub fn view(&self, a: &ApiAttachment) -> AttachmentView {
        let mut view = attachment_view(a);
        if let Some((path, w, h)) = self.known.get(&stem(&a.guid)) {
            view.path = path.to_string_lossy().into_owned();
            if *w > 0 {
                (view.width, view.height) = (*w, *h);
            }
        }
        view.error = self.errors.get(&a.guid).cloned().unwrap_or_default();
        view
    }
}
