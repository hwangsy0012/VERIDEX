# VERIDEX (베리덱스)

> **Executive Business Card & Relationship Index** *(프로페셔널 명함·인물 기록 원장)*

**VERIDEX**는 실물 명함 사진으로부터 **인적사항(텍스트)**, **인물 사진**, **회사 로고**, **바탕색 및 특수 무늬/배경 그래픽**을 함께 추출·보존하고, **구글 드라이브의 지정 폴더**를 통해 PC와 모바일 양쪽에서 열람·편집할 수 있는 Rust 기반 크로스플랫폼 명함관리 프로그램입니다.

## 주요 특징
- **순수 Rust 네이티브 PC GUI (`eframe`/`egui`) & Android 앱 (`Kotlin + Jetpack Compose + Rust JNI`)**: 빠른 실행 속도, GPU 가속 그래픽 카드 렌더링, 오프라인 완벽 동작 (Galaxy S23 Ultra `arm64-v8a` 최적화)
- **듀얼 모드 OCR 및 PDF/TIFF 스캔 지원**: 기본 온라인 AI(`Google Gemini Helium`) 우선 + 로컬 OCR(`Windows.Media.Ocr`) 자동 폴백, **`.pdf`(Windows.Data.Pdf)** 및 **`.tif`/`.tiff`(WIC)** 스캔 파일 네이티브 지원
- **확장 명함 정보 수용**: 성명·한자 성명·학위/자격/면허·겸임 소속·휴대폰/유선/직통전화/팩스·우편번호·다중 주소·SNS/유튜브/QR·주요 업무/사업분야·주요 경력·인증/지정 마크·기관 슬로건·양면 외국어 프로필까지 구조화 관리
- **시각적 원형 보존 & 대형 원본 열람**: 회사 로고 이미지와 텍스트 회사명 동시 출력, 배경 그래픽 반영, 등록·편집·일괄검수·상세보기 전역 대형 원본 이미지 및 `창에 맞춤`/`Ctrl+휠` 확대/회전 뷰어 제공
- **인적사항 별 누적 메모 & 중요 강조**: 인적사항 바로 아래에 누적 메모를 함께 열람하고, 각 메모 앞 중요 체크박스(`[✓]`) 체크 시 **실제 Bold 한글 글꼴**과 강조 바로 즉시 표시
- **통합 검색 & 한글 초성 검색**: SQLite FTS5 기반 인적사항·메모 본문·초성(`ㅎㄱㄷ`)·전화번호 숫자 정규화 검색
- **구글 드라이브 표준 동기화**: `index.json` + `cards/<uuid>/{card.json, original.png, logo.png, portrait.png, background.png}` 규격으로 PC·모바일 간 무손실 양방향 병합

## 프로젝트 구조 (Cargo Workspace)
```text
├── Cargo.toml                  # Workspace 루트 (버전 단일 관리)
├── rust-toolchain.toml         # Rust 1.100.0 고정
├── scripts/
│   ├── activate-rust-env.ps1   # 격리 Rust 가상환경 활성화
│   ├── cargo-env.ps1           # 비대화형 격리 Cargo 래퍼
│   ├── setup-android-env.ps1   # 격리 Android SDK/NDK/Gradle 환경 구성
│   └── build-android.ps1       # Android .so 크로스 컴파일 + 테스트·Lint·APK 빌드
├── android/                    # Android 앱 (Kotlin + Jetpack Compose, Galaxy S23 Ultra 최적화)
└── crates/
    ├── veridex-core/           # 도메인 모델, Schema v1, 색상·초성·병합 코어
    ├── veridex-vision/         # 원근 보정, CIELAB 팔레트, 로고·사진 추출, 듀얼 OCR
    ├── veridex-sync/           # SQLite 캐시/FTS5, 암호화 .vdxdb, Google Drive 동기화, 내보내기
    ├── veridex-ffi/            # 모바일 공용 JSON 커맨드 엔진 & 패닉 안전 JNI 브리지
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
- [USER_GUIDE.md](USER_GUIDE.md) — **v1.2.7 사용자 가이드** (설치·등록·PDF/TIFF·일괄 정밀모드·목록 우클릭 메뉴·인쇄·외부 AI 연결 확인·전역 오버레이 투명도·암호화 경량 파일 DB·최대 5개 디바이스 동기화·OCR·메모·검색·백업·단축키)
- [명함관리_프로그램_기획서_및_작성계획.md](명함관리_프로그램_기획서_및_작성계획.md) — 전체 기획서 및 로드맵
- [CHANGELOG.md](CHANGELOG.md) — 버전별 변경 이력 (`v0.0.1` ~ `v1.2.7`)

## 다운로드 및 배포 파일 (`releases/v1.2.7/`)
- **설치 버전 (Setup)**: `releases/v1.2.7/VERIDEX-v1.2.7-windows-x64-setup.exe` — 순수 Rust 네이티브 GUI 설치 마법사(바로가기·시작 메뉴·제거기 `uninstall.exe` 포함)
- **포터블 버전 (Portable)**: `releases/v1.2.7/VERIDEX-v1.2.7-windows-x64-portable.zip` — 무설치 USB/폴더 휴대 실행판(`portable.flag` 포함, 모든 데이터는 `.\data\`에 저장)
- **무결성 체크섬 (Windows)**: `releases/v1.2.7/VERIDEX-v1.2.7-windows-x64-SHA256SUMS.txt`
- **안드로이드 앱 (Android `arm64-v8a`, Galaxy S23 Ultra 최적화)**: `releases/v1.2.7/VERIDEX-v1.2.7-android-arm64.apk` (`minSdk 29`, `targetSdk 35`)
- **무결성 체크섬 (Android)**: `releases/v1.2.7/VERIDEX-v1.2.7-android-arm64-SHA256SUMS.txt`

## 릴리스 빌드 패키징
```powershell
# Windows PC (setup.exe, portable.zip)
.\scripts\build-release.ps1

# Android APK (최초 1회 setup-android-env.ps1 실행 후)
.\scripts\setup-android-env.ps1
.\scripts\build-android.ps1
```
실행 시 `releases/v1.2.7/`에 Windows 배포 파일(`setup.exe`, `portable.zip`, `SHA256SUMS.txt`) 및 서명된 Android APK(`VERIDEX-v1.2.7-android-arm64.apk`, `VERIDEX-v1.2.7-android-arm64-SHA256SUMS.txt`)가 자동 생성됩니다.
