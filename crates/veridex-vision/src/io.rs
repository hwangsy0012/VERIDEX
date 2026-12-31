//! Cross-format image and PDF loader with Windows WIC and `Windows.Data.Pdf` support.

use std::path::Path;

use image::DynamicImage;

use crate::types::{Result, VisionError};

fn is_pdf_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"))
}

fn is_pdf_bytes(bytes: &[u8]) -> bool {
    bytes.starts_with(b"%PDF-")
}

/// Loads all pages from a supported image or PDF document file.
///
/// PDFs are rendered natively via Windows WinRT `Windows.Data.Pdf` (multi-page supported).
/// Standard raster formats (including scanner JPEG-in-TIFF) return a single-element vector.
pub fn load_document_pages(path: &Path) -> Result<Vec<DynamicImage>> {
    if is_pdf_path(path) {
        let bytes = std::fs::read(path).map_err(|e| {
            VisionError::Image(format!("PDF 파일 읽기 실패 ({}): {e}", path.display()))
        })?;
        return load_pdf_bytes(&bytes);
    }
    Ok(vec![load_image_file_non_pdf(path)?])
}

/// Renders every page of a PDF byte buffer into high-resolution `DynamicImage` frames.
pub fn load_pdf_bytes(bytes: &[u8]) -> Result<Vec<DynamicImage>> {
    if bytes.is_empty() {
        return Err(VisionError::Image("빈 PDF 데이터입니다.".into()));
    }
    #[cfg(windows)]
    {
        render_pdf_bytes_winrt(bytes)
    }
    #[cfg(not(windows))]
    {
        Err(VisionError::Image(
            "PDF 렌더링은 현재 Windows 환경에서 지원됩니다.".into(),
        ))
    }
}

/// Loads an image file (or the first page of a PDF file) from disk.
///
/// Tries the pure-Rust `image` crate first; on Windows, falls back to Windows Imaging Component
/// (WIC) when a format variant is unsupported (such as YCbCr JPEG-in-TIFF produced by office MFPs).
pub fn load_image_file(path: &Path) -> Result<DynamicImage> {
    if is_pdf_path(path) {
        return load_document_pages(path)?
            .into_iter()
            .next()
            .ok_or_else(|| VisionError::Image("PDF에 페이지가 없습니다.".into()));
    }
    load_image_file_non_pdf(path)
}

fn load_image_file_non_pdf(path: &Path) -> Result<DynamicImage> {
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

/// Loads an image (or the first page of a PDF) from raw encoded bytes in memory.
///
/// Tries the pure-Rust `image` crate first; on Windows, falls back to Windows Imaging Component
/// (WIC) when a format variant is unsupported.
pub fn load_image_bytes(bytes: &[u8]) -> Result<DynamicImage> {
    if is_pdf_bytes(bytes) {
        return load_pdf_bytes(bytes)?
            .into_iter()
            .next()
            .ok_or_else(|| VisionError::Image("PDF에 페이지가 없습니다.".into()));
    }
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

#[cfg(windows)]
fn render_pdf_bytes_winrt(bytes: &[u8]) -> Result<Vec<DynamicImage>> {
    use windows::Data::Pdf::{PdfDocument, PdfPageRenderOptions};
    use windows::Storage::Streams::{DataReader, DataWriter, InMemoryRandomAccessStream};

    const TARGET_LONG_EDGE_PX: f64 = 2600.0;

    let _com = ComGuard::init();

    let input_stream = InMemoryRandomAccessStream::new()
        .map_err(|e| VisionError::Image(format!("PDF 스트림 생성 실패: {e}")))?;
    let writer = DataWriter::CreateDataWriter(&input_stream)
        .map_err(|e| VisionError::Image(format!("PDF DataWriter 생성 실패: {e}")))?;
    writer
        .WriteBytes(bytes)
        .map_err(|e| VisionError::Image(format!("PDF 바이트 쓰기 실패: {e}")))?;
    writer
        .StoreAsync()
        .map_err(|e| VisionError::Image(format!("PDF StoreAsync 실패: {e}")))?
        .get()
        .map_err(|e| VisionError::Image(format!("PDF Store 대기 실패: {e}")))?;
    writer
        .FlushAsync()
        .map_err(|e| VisionError::Image(format!("PDF FlushAsync 실패: {e}")))?
        .get()
        .map_err(|e| VisionError::Image(format!("PDF Flush 대기 실패: {e}")))?;
    writer
        .DetachStream()
        .map_err(|e| VisionError::Image(format!("PDF DetachStream 실패: {e}")))?;
    input_stream
        .Seek(0)
        .map_err(|e| VisionError::Image(format!("PDF 스트림 시크 실패: {e}")))?;

    let doc = PdfDocument::LoadFromStreamAsync(&input_stream)
        .map_err(|e| VisionError::Image(format!("PDF 열기 요청 실패: {e}")))?
        .get()
        .map_err(|e| VisionError::Image(format!("PDF 문서 디코딩 실패: {e}")))?;

    let page_count = doc
        .PageCount()
        .map_err(|e| VisionError::Image(format!("PDF 페이지 수 조회 실패: {e}")))?;
    if page_count == 0 {
        return Err(VisionError::Image("PDF에 페이지가 없습니다.".into()));
    }

    let mut pages = Vec::with_capacity(page_count as usize);
    for idx in 0..page_count {
        let page = doc
            .GetPage(idx)
            .map_err(|e| VisionError::Image(format!("PDF 페이지 {} 로드 실패: {e}", idx + 1)))?;
        let size = page
            .Size()
            .map_err(|e| VisionError::Image(format!("PDF 페이지 크기 조회 실패: {e}")))?;
        let w = f64::from(size.Width).max(1.0);
        let h = f64::from(size.Height).max(1.0);
        let long_edge = w.max(h);
        let scale = (TARGET_LONG_EDGE_PX / long_edge).clamp(1.0, 5.0);
        let dest_w = (w * scale).round().max(1.0) as u32;
        let dest_h = (h * scale).round().max(1.0) as u32;

        let opts = PdfPageRenderOptions::new()
            .map_err(|e| VisionError::Image(format!("PDF 렌더 옵션 생성 실패: {e}")))?;
        opts.SetDestinationWidth(dest_w)
            .map_err(|e| VisionError::Image(format!("PDF 너비 설정 실패: {e}")))?;
        opts.SetDestinationHeight(dest_h)
            .map_err(|e| VisionError::Image(format!("PDF 높이 설정 실패: {e}")))?;

        let out_stream = InMemoryRandomAccessStream::new()
            .map_err(|e| VisionError::Image(format!("PDF 출력 스트림 생성 실패: {e}")))?;
        page.RenderWithOptionsToStreamAsync(&out_stream, &opts)
            .map_err(|e| VisionError::Image(format!("PDF 렌더 시작 실패: {e}")))?
            .get()
            .map_err(|e| VisionError::Image(format!("PDF 페이지 {} 렌더 실패: {e}", idx + 1)))?;

        let out_len = out_stream
            .Size()
            .map_err(|e| VisionError::Image(format!("PDF 출력 크기 조회 실패: {e}")))?;
        if out_len == 0 || out_len > usize::MAX as u64 {
            return Err(VisionError::Image("PDF 렌더 출력이 비어 있습니다.".into()));
        }
        out_stream
            .Seek(0)
            .map_err(|e| VisionError::Image(format!("PDF 출력 시크 실패: {e}")))?;
        let reader = DataReader::CreateDataReader(&out_stream)
            .map_err(|e| VisionError::Image(format!("PDF DataReader 생성 실패: {e}")))?;
        reader
            .LoadAsync(out_len as u32)
            .map_err(|e| VisionError::Image(format!("PDF 출력 읽기 시작 실패: {e}")))?
            .get()
            .map_err(|e| VisionError::Image(format!("PDF 출력 읽기 실패: {e}")))?;
        let mut png_buf = vec![0u8; out_len as usize];
        reader
            .ReadBytes(&mut png_buf)
            .map_err(|e| VisionError::Image(format!("PDF 출력 바이트 복사 실패: {e}")))?;
        reader
            .DetachStream()
            .map_err(|e| VisionError::Image(format!("PDF Reader Detach 실패: {e}")))?;

        let img = image::load_from_memory(&png_buf)
            .map_err(|e| VisionError::Image(format!("PDF 렌더 이미지 디코딩 실패: {e}")))?;
        pages.push(img);
    }

    Ok(pages)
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

    #[cfg(windows)]
    #[test]
    fn winrt_renders_synthetic_single_page_pdf() {
        // Minimal valid 1-page blank PDF (200x120pt) with valid xref offsets
        let pdf_parts: [&[u8]; 5] = [
            b"%PDF-1.4\n",
            b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n",
            b"2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n",
            b"3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 120] /Contents 4 0 R >>\nendobj\n",
            b"4 0 obj\n<< /Length 29 >>\nstream\n0.1 0.2 0.4 rg 10 10 180 100 re f\nendstream\nendobj\n",
        ];
        let mut pdf = Vec::new();
        let mut offsets = Vec::new();
        for (i, part) in pdf_parts.iter().enumerate() {
            if i > 0 {
                offsets.push(pdf.len());
            }
            pdf.extend_from_slice(part);
        }
        let xref_pos = pdf.len();
        pdf.extend_from_slice(
            format!("xref\n0 {}\n0000000000 65535 f \n", offsets.len() + 1).as_bytes(),
        );
        for off in offsets {
            pdf.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
        }
        pdf.extend_from_slice(
            format!(
                "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_pos}\n%%EOF\n",
                pdf_parts.len()
            )
            .as_bytes(),
        );

        let pages = load_pdf_bytes(&pdf).expect("render synthetic pdf");
        assert_eq!(pages.len(), 1);
        assert!(pages[0].width() >= 200);
        assert!(pages[0].height() >= 120);

        let err = load_pdf_bytes(b"%PDF-1.4\nnot-valid-pdf");
        assert!(err.is_err());
    }
}
