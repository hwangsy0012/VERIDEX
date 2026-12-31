//! Application state, toast notification queue, and sync indicator model.

use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    Success,
    #[allow(dead_code)]
    Warning,
    Error,
}

#[derive(Debug, Clone)]
pub struct Toast {
    pub message: String,
    pub kind: ToastKind,
    pub created_at: Instant,
    pub ttl: Duration,
}

impl Toast {
    pub fn is_expired(&self) -> bool {
        self.created_at.elapsed() >= self.ttl
    }
}

#[derive(Debug, Clone)]
pub struct ToastQueue {
    items: Vec<Toast>,
}

impl Default for ToastQueue {
    fn default() -> Self {
        Self::new()
    }
}

impl ToastQueue {
    pub fn new() -> Self {
        Self { items: Vec::new() }
    }

    pub fn push(&mut self, kind: ToastKind, message: impl Into<String>) {
        self.items.push(Toast {
            message: message.into(),
            kind,
            created_at: Instant::now(),
            ttl: Duration::from_secs(3),
        });
        if self.items.len() > 4 {
            self.items.remove(0);
        }
    }

    pub fn prune(&mut self) {
        self.items.retain(|t| !t.is_expired());
    }

    pub fn items(&self) -> &[Toast] {
        &self.items
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyncStatus {
    LocalOnly {
        dirty_count: usize,
    },
    #[allow(dead_code)]
    Synced,
}

impl SyncStatus {
    pub fn label(&self) -> String {
        match self {
            Self::LocalOnly { dirty_count: 0 } => "로컬 저장소 준비됨".to_string(),
            Self::LocalOnly { dirty_count } => format!("로컬 저장 (미동기화 {dirty_count}건)"),
            Self::Synced => "Google Drive 동기화 완료".to_string(),
        }
    }
}
