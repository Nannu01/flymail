//! Mail domain types shared by the store, the providers and the app commands.

use serde::{Deserialize, Serialize};
use specta::Type;

/// A mailbox: `"Mario Rossi" <mario@example.com>`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct Address {
    pub name: Option<String>,
    pub email: String,
}

impl Address {
    #[must_use]
    pub fn domain(&self) -> &str {
        self.email.rsplit_once('@').map_or("", |(_, d)| d)
    }
}

/// What the user wants of an account.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Services {
    pub mail: bool,
    pub calendar: bool,
    pub contacts: bool,
}

impl Default for Services {
    fn default() -> Self {
        Self {
            mail: true,
            calendar: true,
            contacts: true,
        }
    }
}

impl Services {
    #[must_use]
    pub fn any(self) -> bool {
        self.mail || self.calendar || self.contacts
    }
}

/// Smart Inbox categories (`docs/UI_SPEC.md` §4.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum Category {
    People,
    Communications,
    Notifications,
    Newsletters,
}

impl Category {
    pub const ALL: [Self; 4] = [
        Self::People,
        Self::Communications,
        Self::Notifications,
        Self::Newsletters,
    ];

    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::People => "people",
            Self::Communications => "communications",
            Self::Notifications => "notifications",
            Self::Newsletters => "newsletters",
        }
    }

    /// The database spelling, plus the Italian names accepted by the search operator
    /// `categoria:`.
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s.to_lowercase().as_str() {
            "people" | "persone" => Self::People,
            "communications" | "comunicazioni" => Self::Communications,
            "notifications" | "notifiche" => Self::Notifications,
            "newsletters" | "newsletter" => Self::Newsletters,
            _ => return None,
        })
    }
}

/// Where a message's category comes from, strongest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum CategorySource {
    User,
    Rule,
    Provider,
    Heuristic,
}

impl CategorySource {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Rule => "rule",
            Self::Provider => "provider",
            Self::Heuristic => "heuristic",
        }
    }

    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "user" => Self::User,
            "rule" => Self::Rule,
            "provider" => Self::Provider,
            "heuristic" => Self::Heuristic,
            _ => return None,
        })
    }
}

/// Attachment kinds and their tiles (`docs/UI_SPEC.md` §6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum AttachmentKind {
    Pdf,
    Document,
    Spreadsheet,
    Presentation,
    Image,
    Video,
    Audio,
    Archive,
    Code,
    Text,
    Calendar,
    Contact,
    Signed,
    Executable,
    Other,
}

impl AttachmentKind {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pdf => "pdf",
            Self::Document => "document",
            Self::Spreadsheet => "spreadsheet",
            Self::Presentation => "presentation",
            Self::Image => "image",
            Self::Video => "video",
            Self::Audio => "audio",
            Self::Archive => "archive",
            Self::Code => "code",
            Self::Text => "text",
            Self::Calendar => "calendar",
            Self::Contact => "contact",
            Self::Signed => "signed",
            Self::Executable => "executable",
            Self::Other => "other",
        }
    }

    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.as_str() == s)
    }

    pub const ALL: [Self; 15] = [
        Self::Pdf,
        Self::Document,
        Self::Spreadsheet,
        Self::Presentation,
        Self::Image,
        Self::Video,
        Self::Audio,
        Self::Archive,
        Self::Code,
        Self::Text,
        Self::Calendar,
        Self::Contact,
        Self::Signed,
        Self::Executable,
        Self::Other,
    ];

    fn by_extension(ext: &str) -> Option<Self> {
        const TABLE: &[(AttachmentKind, &str)] = &[
            (AttachmentKind::Pdf, "pdf"),
            (AttachmentKind::Document, "doc docx odt pages rtf"),
            (AttachmentKind::Spreadsheet, "xls xlsx ods numbers csv tsv"),
            (AttachmentKind::Presentation, "ppt pptx odp key"),
            (
                AttachmentKind::Image,
                "jpg jpeg png heic heif gif webp svg bmp tif tiff",
            ),
            (AttachmentKind::Video, "mp4 mov mkv avi webm m4v"),
            (AttachmentKind::Audio, "mp3 m4a wav aac flac ogg opus"),
            (AttachmentKind::Archive, "zip rar 7z tar gz tgz bz2 xz"),
            (
                AttachmentKind::Code,
                "js ts tsx jsx py java c h cpp rs go json xml html css yaml yml toml sql sh",
            ),
            (AttachmentKind::Text, "txt md log"),
            (AttachmentKind::Calendar, "ics"),
            (AttachmentKind::Contact, "vcf"),
            (AttachmentKind::Signed, "p7m p7s asc gpg pgp sig"),
            (
                AttachmentKind::Executable,
                "exe msi dmg pkg app bat cmd com scr ps1 command apk jar",
            ),
        ];
        TABLE
            .iter()
            .find(|(_, exts)| exts.split(' ').any(|e| e == ext))
            .map(|(k, _)| *k)
    }

    /// Kind from the declared name and MIME type. Same rules as the frontend's `kindOf`:
    /// an executable extension always wins, so a misleading MIME type cannot hide it.
    #[must_use]
    pub fn classify(filename: &str, mime: &str) -> Self {
        let ext = filename
            .rsplit_once('.')
            .filter(|(stem, _)| !stem.is_empty())
            .map(|(_, e)| e.to_lowercase())
            .unwrap_or_default();
        let by_ext = Self::by_extension(&ext);
        if by_ext == Some(Self::Executable) {
            return Self::Executable;
        }
        let mime = mime.to_lowercase();
        if mime == "application/pdf" {
            Self::Pdf
        } else if mime.starts_with("image/") {
            Self::Image
        } else if mime.starts_with("video/") {
            Self::Video
        } else if mime.starts_with("audio/") {
            Self::Audio
        } else if mime == "text/calendar" {
            Self::Calendar
        } else {
            by_ext.unwrap_or(Self::Other)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_follow_the_frontend_rules() {
        assert_eq!(
            AttachmentKind::classify("Relazione.PDF", ""),
            AttachmentKind::Pdf
        );
        assert_eq!(
            AttachmentKind::classify("fattura.pdf.exe", "application/pdf"),
            AttachmentKind::Executable
        );
        assert_eq!(
            AttachmentKind::classify("x", "image/png"),
            AttachmentKind::Image
        );
        assert_eq!(
            AttachmentKind::classify(".bashrc", ""),
            AttachmentKind::Other
        );
        assert_eq!(
            AttachmentKind::classify("dati.xlsx", ""),
            AttachmentKind::Spreadsheet
        );
        for kind in AttachmentKind::ALL {
            assert_eq!(AttachmentKind::parse(kind.as_str()), Some(kind));
        }
    }

    #[test]
    fn categories_accept_italian_names() {
        assert_eq!(Category::parse("Notifiche"), Some(Category::Notifications));
        assert_eq!(Category::parse("newsletter"), Some(Category::Newsletters));
        assert_eq!(Category::parse("spam"), None);
    }
}
