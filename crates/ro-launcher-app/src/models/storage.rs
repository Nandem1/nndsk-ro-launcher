#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StorageNoticeSource {
    Servers,
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StorageNoticeKind {
    Migrated,
    Recovered,
}

#[derive(Debug, Clone)]
pub struct StorageNotice {
    pub source: StorageNoticeSource,
    pub kind: StorageNoticeKind,
    pub message: String,
}
