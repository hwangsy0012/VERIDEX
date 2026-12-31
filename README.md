# VERIDEX (베리덱스)

> **Executive Business Card & Relationship Index** *(프로페셔널 명함·인물 기록 원장)*

**VERIDEX**는 실물 명함 사진으로부터 **인적사항(텍스트)**, **인물 사진**, **회사 로고**, **바탕색 및 특수 무늬/배경 그래픽**을 함께 추출·보존하고, **구글 드라이브의 지정 폴더**를 통해 PC와 모바일 양쪽에서 열람·편집할 수 있는 Rust 기반 크로스플랫폼 명함관리 프로그램입니다.

## 주요 특징
- **순수 Rust 네이티브 PC GUI (`eframe`/`egui`)**: 빠른 실행 속도, GPU 가속 그래픽 카드 렌더링, 오프라인 완벽 동작
- **듀얼 모드 OCR 및 이미지 요소 추출**: 기본 로컬 OCR(`Windows.Media.Ocr` 한국어/영문) + 설정에서 API 키 등록 시 AI 비전(Gemini Vision / OpenAI 호환) 고정밀 추출
- **시각적 원형 보존**: 추출된 회사 로고 이미지와 텍스트 회사명 동시 출력, 명함 바탕색·그라데이션·특수 무늬 그래픽 반영, WCAG 2.1 자동 명도 대비 보정
- **인적사항 별 누적 메모 & 중요 강조**: 인적사항 바로 아래에 누적 메모를 함께 열람하고, 각 메모 앞 중요 체크박스(`[✓]`) 체크 시 **실제 Bold 한글 글꼴**과 강조 바로 즉시 표시
- **통합 검색 & 한글 초성 검색**: SQLite FTS5 기반 인적사항·메모 본문·초성(`ㅎㄱㄷ`)·전화번호 숫자 정규화 검색
- **구글 드라이브 표준 동기화**: `index.json` + `cards/<uuid>/{card.json, original.png, logo.png, portrait.png, background.png}` 규격으로 PC·모바일 간 무손실 양방향 병합

## 프로젝트 구조 (Cargo Workspace)
```text
├── Cargo.toml                  # Workspace 루트 (버전 단일 관리)
├── rust-toolchain.toml         # Rust 1.100.0 고정
├── scripts/
│   ├── activate-rust-env.ps1   # 격리 Rust 가상환경 활성화
│   └── cargo-env.ps1           # 비대화형 격리 Cargo 래퍼
└── crates/
    ├── veridex-core/           # 도메인 모델, Schema v1, 색상·초성·병합 코어
    ├── veridex-vision/         # 원근 보정, CIELAB 팔레트, 로고·사진·배경 추출, 듀얼 OCR
    ├── veridex-sync/           # SQLite 캐시/FTS5, 에셋 저장소, Google Drive 동기화, 내보내기
    └── veridex-pc/             # eframe/egui Windows 데스크톱 GUI
```

## 격리 Rust 가상환경 사용법 (Windows PowerShell)
```powershell
# 대화형 활성화
. .\scripts\activate-rust-env.ps1

# 또는 단발 실행 래퍼 사용
.\scripts\cargo-env.ps1 run -p veridex-pc
.\scripts\cargo-env.ps1 test --workspace
```

모든 Cargo 캐시(`CARGO_HOME`), 빌드 산출물(`CARGO_TARGET_DIR`), 로컬 데이터(`VERIDEX_DATA_DIR`)는 프로젝트 내부 `.rust-env/`에 격리됩니다.

## 상세 문서
- [USER_GUIDE.md](USER_GUIDE.md) — **v1.0.0 사용자 가이드** (설치·등록·OCR·메모·검색·동기화·백업·단축키)
- [명함관리_프로그램_기획서_및_작성계획.md](명함관리_프로그램_기획서_및_작성계획.md) — 전체 기획서 및 로드맵 (완료: `v1.0.0`)
- [CHANGELOG.md](CHANGELOG.md) — 버전별 변경 이력 (`v0.0.1` ~ `v1.0.0`)

## 다운로드 및 배포 파일 (`releases/v1.2.1/`)
- **설치 버전 (Setup)**: `releases/v1.2.1/VERIDEX-v1.2.1-windows-x64-setup.exe` — 순수 Rust 네이티브 GUI 설치 마법사(바로가기·시작 메뉴·제거기 `uninstall.exe` 포함)
- **포터블 버전 (Portable)**: `releases/v1.2.1/VERIDEX-v1.2.1-windows-x64-portable.zip` — 무설치 USB/폴더 휴대 실행판(`portable.flag` 포함, 모든 데이터는 `.\data\`에 저장)
- **무결성 체크섬**: `releases/v1.2.1/VERIDEX-v1.2.1-windows-x64-SHA256SUMS.txt`

## 릴리스 빌드 패키징
```powershell
.\scripts\build-release.ps1
```
실행 시 `dist/` 및 `releases/v1.2.1/`에 `setup.exe`, `portable.zip`, `SHA256SUMS.txt`가 자동 생성됩니다.
