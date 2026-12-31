//! GPU texture cache for business card images with LRU eviction and invalidation.

use std::collections::{HashMap, VecDeque};
use std::path::Path;

use egui::{ColorImage, Context, TextureHandle, TextureOptions};

const DEFAULT_MAX_TEXTURES: usize = 160;

/// Bounded LRU cache storing decoded image assets as GPU `TextureHandle`s.
pub struct TextureCache {
    entries: HashMap<String, TextureHandle>,
    order: VecDeque<String>,
    max_entries: usize,
}

impl Default for TextureCache {
    fn default() -> Self {
        Self::new(DEFAULT_MAX_TEXTURES)
    }
}

impl TextureCache {
    pub fn new(max_entries: usize) -> Self {
        Self {
            entries: HashMap::new(),
            order: VecDeque::new(),
            max_entries: max_entries.max(8),
        }
    }

    /// Loads or retrieves a cached texture for `(card_id, filename)`.
    pub fn get_or_load_path(
        &mut self,
        ctx: &Context,
        key: &str,
        path: &Path,
    ) -> Option<TextureHandle> {
        if let Some(handle) = self.entries.get(key).cloned() {
            self.touch(key);
            return Some(handle);
        }

        let img = image::open(path).ok()?;
        let handle = upload_dynamic_image(ctx, key, &img);
        self.insert(key.to_string(), handle.clone());
        Some(handle)
    }

    /// Uploads an in-memory `DynamicImage` under `key`, replacing any prior version.
    #[allow(dead_code)]
    pub fn put_image(
        &mut self,
        ctx: &Context,
        key: &str,
        img: &image::DynamicImage,
    ) -> TextureHandle {
        let handle = upload_dynamic_image(ctx, key, img);
        self.insert(key.to_string(), handle.clone());
        handle
    }

    /// Returns a cached texture without touching disk.
    #[allow(dead_code)]
    pub fn get(&mut self, key: &str) -> Option<TextureHandle> {
        let handle = self.entries.get(key)?.clone();
        self.touch(key);
        Some(handle)
    }

    /// Invalidates all cached textures belonging to `card_id`.
    pub fn invalidate_card(&mut self, card_id: &str) {
        let prefix = format!("{card_id}::");
        self.entries.retain(|k, _| !k.starts_with(&prefix));
        self.order.retain(|k| !k.starts_with(&prefix));
    }

    /// Removes a specific cache entry.
    pub fn remove(&mut self, key: &str) {
        self.entries.remove(key);
        self.order.retain(|k| k != key);
    }

    /// Clears all cached textures (e.g., after remote sync updates assets).
    pub fn clear(&mut self) {
        self.entries.clear();
        self.order.clear();
    }

    fn insert(&mut self, key: String, handle: TextureHandle) {
        if self.entries.contains_key(&key) {
            self.order.retain(|k| k != &key);
        } else if self.entries.len() >= self.max_entries {
            if let Some(evicted) = self.order.pop_front() {
                self.entries.remove(&evicted);
            }
        }
        self.order.push_back(key.clone());
        self.entries.insert(key, handle);
    }

    fn touch(&mut self, key: &str) {
        if self.order.back().map(String::as_str) != Some(key) {
            self.order.retain(|k| k != key);
            self.order.push_back(key.to_string());
        }
    }
}

/// Converts a `DynamicImage` into a GPU `TextureHandle`, capping max dimension to 1600px.
pub fn upload_dynamic_image(ctx: &Context, name: &str, img: &image::DynamicImage) -> TextureHandle {
    let max_dim = 1600u32;
    let scaled = if img.width() > max_dim || img.height() > max_dim {
        img.resize(max_dim, max_dim, image::imageops::FilterType::Triangle)
    } else {
        img.clone()
    };
    let rgba = scaled.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    let color_image = ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
    ctx.load_texture(name.to_owned(), color_image, TextureOptions::LINEAR)
}

/// Builds a canonical cache key for a card's asset file.
pub fn card_asset_key(card_id: &str, filename: &str) -> String {
    format!("{card_id}::{filename}")
}

/// Encodes a `DynamicImage` into PNG bytes in memory.
pub fn encode_png(img: &image::DynamicImage) -> Option<Vec<u8>> {
    let mut cursor = std::io::Cursor::new(Vec::new());
    img.write_to(&mut cursor, image::ImageFormat::Png).ok()?;
    Some(cursor.into_inner())
}
