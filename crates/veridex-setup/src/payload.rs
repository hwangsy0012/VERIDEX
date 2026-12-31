//! Embedded ZIP payload trailer reader and safe extractor for `veridex-setup.exe`.
//!
//! Binary layout of the packaged installer executable:
//! `[stub veridex-setup.exe bytes][payload.zip bytes][zip_len: u64 LE][b"VDXSETUP"]`

use std::io::{Cursor, Read, Seek, SeekFrom};
use std::path::Path;

use zip::ZipArchive;

pub const PAYLOAD_MAGIC: &[u8; 8] = b"VDXSETUP";
pub const FOOTER_LEN: u64 = 16; // 8-byte u64 LE length + 8-byte magic

/// Decoded trailer extracted from the running setup executable.
#[derive(Debug, Clone)]
pub struct PayloadInfo {
    pub stub_size: u64,
    pub zip_bytes: Vec<u8>,
}

/// Reads the appended payload ZIP from `exe_path` if present.
pub fn read_embedded_payload(exe_path: &Path) -> Result<PayloadInfo, String> {
    let mut file =
        std::fs::File::open(exe_path).map_err(|e| format!("실행 파일 열기 실패: {e}"))?;
    let total_len = file
        .metadata()
        .map_err(|e| format!("파일 메타데이터 확인 실패: {e}"))?
        .len();
    if total_len < FOOTER_LEN {
        return Err("설치 패키지가 손상되었거나 페이로드가 포함되어 있지 않습니다.".into());
    }

    file.seek(SeekFrom::End(-(FOOTER_LEN as i64)))
        .map_err(|e| format!("파일 탐색 실패: {e}"))?;
    let mut footer = [0u8; FOOTER_LEN as usize];
    file.read_exact(&mut footer)
        .map_err(|e| format!("푸터 읽기 실패: {e}"))?;

    if &footer[8..16] != PAYLOAD_MAGIC {
        return Err("유효한 VERIDEX 설치 패키지 서명이 아닙니다.".into());
    }

    let zip_len = u64::from_le_bytes([
        footer[0], footer[1], footer[2], footer[3], footer[4], footer[5], footer[6], footer[7],
    ]);
    if zip_len == 0 || zip_len + FOOTER_LEN > total_len {
        return Err("설치 패키지 페이로드 크기가 올바르지 않습니다.".into());
    }

    let stub_size = total_len - FOOTER_LEN - zip_len;
    file.seek(SeekFrom::Start(stub_size))
        .map_err(|e| format!("페이로드 위치 탐색 실패: {e}"))?;
    let mut zip_bytes = vec![0u8; zip_len as usize];
    file.read_exact(&mut zip_bytes)
        .map_err(|e| format!("페이로드 읽기 실패: {e}"))?;

    Ok(PayloadInfo {
        stub_size,
        zip_bytes,
    })
}

/// Extracts all files inside `zip_bytes` into `target_dir`, rejecting path traversal.
pub fn extract_payload_to(zip_bytes: &[u8], target_dir: &Path) -> Result<Vec<String>, String> {
    std::fs::create_dir_all(target_dir).map_err(|e| format!("설치 폴더 생성 실패: {e}"))?;
    let cursor = Cursor::new(zip_bytes);
    let mut archive =
        ZipArchive::new(cursor).map_err(|e| format!("설치 패키지 압축 해제 오류: {e}"))?;
    let mut extracted = Vec::new();

    for idx in 0..archive.len() {
        let mut entry = archive
            .by_index(idx)
            .map_err(|e| format!("압축 항목 읽기 실패: {e}"))?;
        let raw_name = entry.name().replace('\\', "/");
        if raw_name.is_empty()
            || raw_name.contains("..")
            || raw_name.starts_with('/')
            || raw_name.contains(':')
        {
            return Err(format!("허용되지 않은 압축 경로: {raw_name}"));
        }
        let dest = target_dir.join(&raw_name);
        if entry.is_dir() {
            std::fs::create_dir_all(&dest).map_err(|e| format!("하위 폴더 생성 실패: {e}"))?;
            continue;
        }
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("하위 폴더 생성 실패: {e}"))?;
        }
        let mut buf = Vec::new();
        entry
            .read_to_end(&mut buf)
            .map_err(|e| format!("파일 읽기 실패 ({raw_name}): {e}"))?;
        atomic_write(&dest, &buf).map_err(|e| format!("파일 쓰기 실패 ({raw_name}): {e}"))?;
        extracted.push(raw_name);
    }

    Ok(extracted)
}

fn atomic_write(target: &Path, bytes: &[u8]) -> Result<(), String> {
    let tmp = target.with_extension("veridex-setup.tmp");
    std::fs::write(&tmp, bytes).map_err(|e| e.to_string())?;
    if std::fs::rename(&tmp, target).is_err() {
        if target.exists() {
            std::fs::remove_file(target).map_err(|e| e.to_string())?;
        }
        std::fs::rename(&tmp, target).map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use tempfile::TempDir;
    use zip::write::SimpleFileOptions;
    use zip::{CompressionMethod, ZipWriter};

    use super::*;

    #[test]
    fn trailer_roundtrip_and_safe_extraction() {
        let tmp = TempDir::new().unwrap();
        let fake_stub = b"FAKE-SETUP-STUB-BYTES-1234";

        // Build payload zip in memory
        let mut zip_buf = Vec::new();
        {
            let mut writer = ZipWriter::new(Cursor::new(&mut zip_buf));
            let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
            writer.start_file("veridex.exe", opts).unwrap();
            writer.write_all(b"MOCK-EXE-DATA").unwrap();
            writer.start_file("README.md", opts).unwrap();
            writer.write_all(b"# VERIDEX").unwrap();
            writer.finish().unwrap();
        }

        // Write combined setup binary
        let pkg_path = tmp.path().join("setup.exe");
        let mut combined = Vec::new();
        combined.extend_from_slice(fake_stub);
        combined.extend_from_slice(&zip_buf);
        combined.extend_from_slice(&(zip_buf.len() as u64).to_le_bytes());
        combined.extend_from_slice(PAYLOAD_MAGIC);
        std::fs::write(&pkg_path, &combined).unwrap();

        let info = read_embedded_payload(&pkg_path).unwrap();
        assert_eq!(info.stub_size, fake_stub.len() as u64);
        assert_eq!(info.zip_bytes, zip_buf);

        let dest = tmp.path().join("installed");
        let files = extract_payload_to(&info.zip_bytes, &dest).unwrap();
        assert_eq!(files.len(), 2);
        assert_eq!(
            std::fs::read(dest.join("veridex.exe")).unwrap(),
            b"MOCK-EXE-DATA"
        );
        assert_eq!(std::fs::read(dest.join("README.md")).unwrap(), b"# VERIDEX");
    }

    #[test]
    fn rejects_path_traversal_zip_entry() {
        let tmp = TempDir::new().unwrap();
        let mut zip_buf = Vec::new();
        {
            let mut writer = ZipWriter::new(Cursor::new(&mut zip_buf));
            let opts = SimpleFileOptions::default();
            writer.start_file("../evil.exe", opts).unwrap();
            writer.write_all(b"BAD").unwrap();
            writer.finish().unwrap();
        }
        assert!(extract_payload_to(&zip_buf, tmp.path()).is_err());
    }
}
