//! Cross-format image loader with Windows WIC fallback for scanner TIFFs (e.g., JPEG-in-TIFF YCbCr).

use std::path::Path;

use image::DynamicImage;

use crate::types::{Result, VisionError};

/// Loads an image file from disk.
///
/// Tries the pure-Rust `image` crate first; on Windows, falls back to Windows Imaging Component
/// (WIC) when a format variant is unsupported (such as YCbCr JPEG-in-TIFF produced by office MFPs).
pub fn load_image_file(path: &Path) -> Result<DynamicImage> {
    match image::open(path) {
        Ok(img) => Ok(img),
        Err(primary_err) => {
            #[cfg(windows)]
            {
                match decode_file_with_wic(path) {
                    Ok(img) => Ok(img),
                    Err(wic_err) => Err(VisionError::Image(format!(
                        "이미지 디코딩 실패 ({}): {primary_err} / WIC: {wic_err}",
                        path.display()
                    ))),
                }
            }
            #[cfg(not(windows))]
            {
                Err(VisionError::Image(format!(
                    "이미지 디코딩 실패 ({}): {primary_err}",
                    path.display()
                )))
            }
        }
    }
}

/// Loads an image from raw encoded bytes in memory.
///
/// Tries the pure-Rust `image` crate first; on Windows, falls back to Windows Imaging Component
/// (WIC) when a format variant is unsupported.
pub fn load_image_bytes(bytes: &[u8]) -> Result<DynamicImage> {
    match image::load_from_memory(bytes) {
        Ok(img) => Ok(img),
        Err(primary_err) => {
            #[cfg(windows)]
            {
                match decode_bytes_with_wic(bytes) {
                    Ok(img) => Ok(img),
                    Err(wic_err) => Err(VisionError::Image(format!(
                        "메모리 이미지 디코딩 실패: {primary_err} / WIC: {wic_err}"
                    ))),
                }
            }
            #[cfg(not(windows))]
            {
                Err(VisionError::Image(format!(
                    "메모리 이미지 디코딩 실패: {primary_err}"
                )))
            }
        }
    }
}

#[cfg(windows)]
struct ComGuard(bool);

#[cfg(windows)]
impl ComGuard {
    fn init() -> Self {
        use std::sync::Once;
        use windows::Win32::Foundation::{RPC_E_CHANGED_MODE, S_FALSE, S_OK};
        use windows::Win32::System::Com::{
            CoIncrementMTAUsage, CoInitializeEx, COINIT_MULTITHREADED,
        };

        // Keep the process MTA alive so dropping a worker thread's COM apartment never tears down
        // concurrent WinRT `Windows.Media.Ocr` async operations.
        static MTA_ANCHOR: Once = Once::new();
        MTA_ANCHOR.call_once(|| unsafe {
            let _ = CoIncrementMTAUsage();
        });

        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if hr == S_OK || hr == S_FALSE {
            Self(true)
        } else if hr == RPC_E_CHANGED_MODE {
            // COM is already initialized on this thread in another apartment; do not uninitialize.
            Self(false)
        } else {
            Self(false)
        }
    }
}

#[cfg(windows)]
impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe {
                windows::Win32::System::Com::CoUninitialize();
            }
        }
    }
}

#[cfg(windows)]
fn decode_file_with_wic(path: &Path) -> Result<DynamicImage> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Graphics::Imaging::{
        CLSID_WICImagingFactory, IWICImagingFactory, WICDecodeMetadataCacheOnLoad,
    };
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};

    const GENERIC_READ: u32 = 0x8000_0000;

    let _com = ComGuard::init();
    let wide: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    unsafe {
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)
                .map_err(|e| VisionError::Image(format!("WIC factory creation failed: {e}")))?;
        let decoder = factory
            .CreateDecoderFromFilename(
                PCWSTR(wide.as_ptr()),
                None,
                windows::Win32::Foundation::GENERIC_ACCESS_RIGHTS(GENERIC_READ),
                WICDecodeMetadataCacheOnLoad,
            )
            .map_err(|e| VisionError::Image(format!("WIC open failed: {e}")))?;
        decode_wic_frame0(&factory, &decoder)
    }
}

#[cfg(windows)]
fn decode_bytes_with_wic(bytes: &[u8]) -> Result<DynamicImage> {
    use windows::Win32::Graphics::Imaging::{
        CLSID_WICImagingFactory, IWICImagingFactory, WICDecodeMetadataCacheOnLoad,
    };
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};

    if bytes.is_empty() {
        return Err(VisionError::Image("empty image buffer".into()));
    }

    let _com = ComGuard::init();
    unsafe {
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)
                .map_err(|e| VisionError::Image(format!("WIC factory creation failed: {e}")))?;
        let stream = factory
            .CreateStream()
            .map_err(|e| VisionError::Image(format!("WIC stream creation failed: {e}")))?;
        // WIC expects a mutable slice pointer even though decoding only reads from the buffer.
        let owned = bytes.to_vec();
        stream
            .InitializeFromMemory(&owned)
            .map_err(|e| VisionError::Image(format!("WIC stream init failed: {e}")))?;
        let decoder = factory
            .CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnLoad)
            .map_err(|e| VisionError::Image(format!("WIC stream decode failed: {e}")))?;
        let img = decode_wic_frame0(&factory, &decoder);
        drop(decoder);
        drop(stream);
        drop(owned);
        img
    }
}

#[cfg(windows)]
unsafe fn decode_wic_frame0(
    factory: &windows::Win32::Graphics::Imaging::IWICImagingFactory,
    decoder: &windows::Win32::Graphics::Imaging::IWICBitmapDecoder,
) -> Result<DynamicImage> {
    use image::RgbaImage;
    use windows::Win32::Graphics::Imaging::{
        GUID_WICPixelFormat32bppRGBA, WICBitmapDitherTypeNone, WICBitmapPaletteTypeCustom,
    };

    let frame = decoder
        .GetFrame(0)
        .map_err(|e| VisionError::Image(format!("WIC GetFrame(0) failed: {e}")))?;
    let converter = factory
        .CreateFormatConverter()
        .map_err(|e| VisionError::Image(format!("WIC CreateFormatConverter failed: {e}")))?;
    converter
        .Initialize(
            &frame,
            &GUID_WICPixelFormat32bppRGBA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )
        .map_err(|e| VisionError::Image(format!("WIC converter init failed: {e}")))?;

    let mut w = 0u32;
    let mut h = 0u32;
    converter
        .GetSize(&mut w, &mut h)
        .map_err(|e| VisionError::Image(format!("WIC GetSize failed: {e}")))?;
    if w == 0 || h == 0 {
        return Err(VisionError::Image("WIC decoded empty image".into()));
    }

    let stride = w
        .checked_mul(4)
        .ok_or_else(|| VisionError::Image("image stride overflow".into()))?;
    let buf_len = (stride as usize)
        .checked_mul(h as usize)
        .ok_or_else(|| VisionError::Image("image buffer overflow".into()))?;
    let mut buf = vec![0u8; buf_len];
    converter
        .CopyPixels(std::ptr::null(), stride, &mut buf)
        .map_err(|e| VisionError::Image(format!("WIC CopyPixels failed: {e}")))?;

    let rgba = RgbaImage::from_raw(w, h, buf).ok_or_else(|| {
        VisionError::Image("failed to construct RgbaImage from WIC buffer".into())
    })?;
    Ok(DynamicImage::ImageRgba8(rgba))
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageFormat, Rgba, RgbaImage};
    use std::io::Cursor;

    fn make_test_image() -> DynamicImage {
        let mut img = RgbaImage::new(32, 20);
        for y in 0..20 {
            for x in 0..32 {
                img.put_pixel(x, y, Rgba([x as u8 * 7, y as u8 * 12, 180, 255]));
            }
        }
        DynamicImage::ImageRgba8(img)
    }

    #[test]
    fn loads_synthetic_png_from_file_and_bytes() {
        let src = make_test_image();
        let mut buf = Vec::new();
        src.write_to(&mut Cursor::new(&mut buf), ImageFormat::Png)
            .expect("encode png");

        let from_bytes = load_image_bytes(&buf).expect("load_image_bytes");
        assert_eq!(from_bytes.width(), 32);
        assert_eq!(from_bytes.height(), 20);

        let tmp = std::env::temp_dir().join(format!("veridex_io_test_{}.png", std::process::id()));
        std::fs::write(&tmp, &buf).expect("write temp png");
        let from_file = load_image_file(&tmp).expect("load_image_file");
        let _ = std::fs::remove_file(&tmp);

        assert_eq!(from_file.to_rgba8(), src.to_rgba8());
    }

    #[cfg(windows)]
    #[test]
    fn wic_decodes_png_identically_from_file_and_bytes() {
        let src = make_test_image();
        let mut buf = Vec::new();
        src.write_to(&mut Cursor::new(&mut buf), ImageFormat::Png)
            .expect("encode png");

        let via_bytes = decode_bytes_with_wic(&buf).expect("decode_bytes_with_wic");
        assert_eq!(via_bytes.to_rgba8(), src.to_rgba8());

        let tmp = std::env::temp_dir().join(format!("veridex_wic_test_{}.png", std::process::id()));
        std::fs::write(&tmp, &buf).expect("write temp png");
        let via_file = decode_file_with_wic(&tmp).expect("decode_file_with_wic");
        let _ = std::fs::remove_file(&tmp);

        assert_eq!(via_file.to_rgba8(), src.to_rgba8());
    }

    #[test]
    fn rejects_corrupt_bytes() {
        let err = load_image_bytes(b"not-an-image-at-all");
        assert!(err.is_err());
    }
}
