# Changelog

All notable changes to **VERIDEX** (*Executive Business Card & Relationship Index*) will be documented in this file.
Versioning follows `Major.Minor.Patch` (`메이저.마이너.그외사항`) starting at `0.0.1`.

## [1.2.7] - 2027-01-01
### 추가 · 변경 · 제거
- **명함 배경 이미지 적용 기능 제거** (`veridex-pc/src/card_visual.rs`, `crop_editor.rs`, `form_modal.rs`, `app.rs`, `onboarding.rs`)
  - 추출 품질 편차가 큰 `background.png` 배경 이미지 렌더링·저장·재추출 UI(`배경 그래픽 강조`, `배경 재추출`, `background.png` 미리보기)를 제거하고, 상세 헤더를 명함 주조색·보조색 기반 GPU 그라데이션 렌더링으로 단순화·고도화
  - 기존 `card.json` Schema v1 하위 호환성 유지(기존 `assets.background` 필드가 있어도 오류 없이 열람)
- **경량 파일 DB (암호화 SQLite 단일 파일 `.vdxdb` / `.sqlite`) 옵션 추가** (`veridex-sync/src/file_db.rs`, `secrets.rs`, `veridex-pc/src/settings_modal.rs`, `async_bus.rs`, `app.rs`)
  - **설정 → 저장 / 동기화** 탭에 기존 로컬 전용 / Google Drive 폴더 / Google Drive API와 함께 **`경량 파일 DB (암호화 SQLite 단일 파일 .vdxdb / .sqlite)`** 옵션 추가
  - **PBKDF2-HMAC-SHA256 (210,000회) + AES-256-GCM** 메모리 내 암호화/복호화 적용(`rusqlite` `serialize` 기능 사용 — 평문 임시 DB 파일을 디스크에 생성하지 않음, 헤더 `VDXSQL01`)
  - 최초 접속/생성 시 암호 입력·설정 모달 표시 후 **Windows 자격 증명 관리자(OS 보안 키체인)**에 경로 해시(`sqlite_file_db_pw_<hash>`)로 암호를 안전 저장해 이후 자동 접속 지원(`[암호 변경...]`, `[저장된 암호 삭제]` 제공)
- **최대 5개 디바이스 동기화 추적(`is_<Device>`) 및 6번째 디바이스 교체 UI 추가** (`veridex-core`, `veridex-sync/src/local_db.rs`, `sync_engine.rs`, `file_db.rs`, `veridex-pc`)
  - `sync_devices` 테이블 및 `card_device_sync` 동적 열(`is_PC`, `is_Mobile` 등, **최대 5개 열**)과 `card.json` / `index.json`의 `device_sync_flags`·`devices` 연동 (충돌 병합 시 논리 OR 합집합으로 동기화 체크 보존)
  - 6번째 디바이스가 동기화를 요청하면 기존 5개 디바이스 목록을 표시하고 삭제할 디바이스를 선택하게 하는 **`동기화 디바이스 한도 초과 (최대 5개)`** 모달 추가
  - 설정의 **`동기화 디바이스 관리`** 및 상세 보기 하단 **`동기화 디바이스: ☑ is_PC ...`** 배지 제공
- **로컬 우선 안전 저장 및 동기화 시 Google Drive 경로 탐색 강화** (`veridex-sync/src/gdrive.rs`, `folder_remote.rs`, `async_bus.rs`)
  - Google Drive / 경량 파일 DB 동기화를 사용하더라도 모든 명함은 항상 로컬 DB에 우선 안전 저장
  - 상단 **`[동기화]`** 버튼 클릭 시 Google Drive API 중첩 경로(`resolve_or_create_folder_path`, 예: `업무/Veridex`)를 탐색·해석하여 동기화하고, 로컬 폴더 모드에 **`[Google Drive 경로 자동 탐색]`** 버튼(`detect_google_drive_desktop_dir`) 추가
- 암호화 파일 DB 왕복·오암호·암호 변경, 최대 5개 디바이스 열 제한 및 6번째 디바이스 교체, `device_column_name`, `device_sync_flags` 합집합 병합 단위 테스트 추가
- `releases/v1.2.7/` 배포 파일(`setup.exe`, `portable.zip`, `SHA256SUMS.txt`) 갱신
- **안드로이드(Android) 앱 추가 (`VERIDEX-v1.2.7-android-arm64.apk`, Galaxy S23 Ultra 최적화)** (`crates/veridex-ffi/`, `android/`, `scripts/setup-android-env.ps1`, `scripts/build-android.ps1`)
  - **모노레포 공용 코어 + Kotlin/Jetpack Compose(Material 3) 하이브리드 아키텍처**: `crates/veridex-ffi/`를 통해 기존 Rust 코어(`veridex-core`, `veridex-vision`, `veridex-sync`)를 패닉 안전 JNI 브리지(`libveridex_ffi.so`, `arm64-v8a`)로 그대로 공유하여 PC `v1.2.7`과 `.vdxdb` 암호화 SQLite, `card.json`/`index.json`, `is_<Device>` 5개 디바이스 열, 검색·병합·내보내기 100% 호환
  - **핵심 화면 및 모바일 UX 완비**:
    - **명함 목록**: FTS5·한글 초성(`ㅎㄱㄷ`)·전화번호·메모 통합 검색, 복합 필터(중요 메모/회사/태그/색상), 정렬, `[로고]+[회사명]` 동시 출력, **길게 누르기(Long-press) 하단 액션 시트**(PC 우클릭 메뉴 대응: 편집/원본 보기/영역·테마 보정/앞·뒷면 재추출/vCard·CSV 공유/연락처 복사/A4 인쇄·PDF/삭제)
    - **상세 열람**: `background.png` 제거 후 깔끔한 GPU 테마 그라데이션 헤더, 전역/개별 오버레이 슬라이더(`0%~85%`), 한국어↔외국어 토글, `is_<Device>` 동기화 디바이스 배지, 13+ 확장 필드 원탭 전화/문자/이메일/웹/복사/연락처 앱 저장, 앞·뒷면 대형 원본 미리보기, 인적사항 아래 누적 메모 & 중요 체크박스(**Bold** + 앰버 강조 바)
    - **등록·편집·촬영**: Galaxy S23 Ultra용 **CameraX** 고화질 촬영(9:5 가이드 프레임, 탭 초점, 플래시, 앞/뒷면 전환, EXIF 자동 회전), 갤러리/PDF(`PdfRenderer`), `ACTION_SEND`/`ACTION_SEND_MULTIPLE` 공유 인텐트 수신, **Gemini Helium AI + 온디바이스 Google ML Kit 한국어·영문 OCR 자동 폴백**, 중복 감지·병합 모달
    - **일괄 스캔·PDF**: 복수 이미지/다중 페이지 PDF 지원, **`일괄 처리 정밀 모드 (AI 시트 정밀 분할·추출)`** 토글 및 로컬 최대 12장 자동 분할 폴백, 90° 회전 후 재추출, 뒷면 첨부
    - **원본 뷰어 및 영역·테마 보정**: 핀치 줌(`1x~3.5x`), 90° 회전 저장, 로고·인물 수동 영역 이동/크기 조정, 투명 로고 배경 제거, 스포이트 색상 추출, 자동 투시·수평 보정(단색/그라디언트 스타일)
    - **설정·동기화·보안**: **`[외부 AI 연결 확인]`** 진단 카드, **Android Keystore(`EncryptedSharedPreferences`)** 기반 API 키·OAuth 토큰·`.vdxdb` 암호 보안 저장, 로컬 우선 저장 보장, SAF(`content://`) 경량 암호화 파일 DB(`.vdxdb`/`.sqlite`) 스테이징·원자적 되쓰기 동기화, 최대 5개 디바이스 슬롯 및 6번째 디바이스 교체 다이얼로그, 전역 오버레이 투명도 설정(`0%~85%` + 일괄 기록), CSV/vCard/ZIP 백업·복원 및 A4 HTML 인쇄/PDF(`WebView` + `PrintManager`)
  - **빌드·검증**: `veridex-vision` Android 미사용 임포트 경고 정리(`#[cfg(windows)]`), `veridex-sync` 데스크톱 전용 의존성(`keyring`, `tiny_http`, `open`) 조건부 분리, `scripts/build-android.ps1` 임시 ASCII `subst` 드라이브 자동 매핑(Windows NDK `ld.lld` 한글 경로 우회), 서명 APK 및 SHA-256 체크섬(`VERIDEX-v1.2.7-android-arm64-SHA256SUMS.txt`) 산출

## [1.2.6] - 2027-01-01
### 추가 및 개선
- **명함 오버레이 투명도 전역 설정 옵션 추가** (`veridex-pc/src/card_visual.rs`, `settings_modal.rs`, `app.rs`)
  - `resolve_effective_overlay_opacity()` / `MAX_OVERLAY_OPACITY (0.85)` / `DEFAULT_GLOBAL_OVERLAY_OPACITY (0.25)` 헬퍼 추가 및 `render_executive_card_header()`에 전역 오버라이드 연동 (`배경 그래픽 강조` 체크 시 항상 `0.0` 적용 유지)
  - **설정 → 테마 및 관리** 탭에 **`명함 오버레이 투명도 (전역 설정)`** 카드 추가:
    - `모든 명함에 전역 오버레이 투명도 일괄 적용` 체크박스 (SQLite `app_settings` 영구 저장: `global_overlay_enabled`, `global_overlay_opacity`)
    - 실시간 슬라이더(`0%~85%`), 백분율 표시, 빠른 프리셋 버튼(`0%`, `25%`, `45%`, `65%`, `85%`)
    - **`[저장된 모든 명함에 현재 값 일괄 기록]`** 버튼: 전역 해제 및 동기화 시에도 유지되도록 모든 명함의 `visual_theme.overlay_opacity`에 현재 값을 직접 기록
  - **상세 보기 오버레이 슬라이더 연동**: 전역 적용 시 `오버레이 (전역 XX%)`로 표시되며 조절 시 즉시 전역 값 저장·반영, 해제 시 `오버레이 (XX%)`로 선택 명함 개별 조정(범위 `0.0..=0.85` 통일)
  - 전역 오버레이 우선순위/클램핑 및 설정 파싱/폴백 단위 테스트 2건 추가
- `releases/v1.2.6/` 배포 파일(`setup.exe`, `portable.zip`, `SHA256SUMS.txt`) 갱신

## [1.2.5] - 2027-01-01
### 버그 수정 및 개선
- **우측 상단 닫기(`×`) 버튼 종료 지연 원인 해결** (`veridex-pc/src/async_bus.rs`, `app.rs`)
  - **원인**: `eframe 0.31.1`(`glow_integration::save_and_destroy`)은 OS 창이 화면에 남아 있는 상태에서 앱을 드롭하며, 기존 `AsyncBus`가 `tokio::runtime::Runtime`을 직접 소유해 드롭 시 `shutdown_timeout(Duration::MAX)`로 모든 `spawn_blocking` 스레드와 진행 중인 OCR/HTTP(최대 90초)/OAuth 대기(180초) 작업 종료를 무한 대기하여 창이 늦게 닫히는 현상 발생
  - **수정**: `AsyncBus::shutdown_fast()`를 추가해 워커 채널에 `Shutdown`을 보낸 뒤 `Runtime::shutdown_background()`로 비차단 종료(`< 1 ms`)하고, `close_requested()` 및 `eframe::App::on_exit()`에서 즉시 호출(`self.textures.clear()` 포함)하도록 개선(로컬 SQLite DB는 정상 드롭으로 안전하게 플러시 유지)
  - 활성 블로킹 작업 중에도 `shutdown_fast()`가 200ms 이내에 즉시 반환됨을 검증하는 단위 테스트 추가
- **외부 AI 연결 확인 버튼 및 진단 카드 추가** (`veridex-vision/src/ai_ocr.rs`, `lib.rs`, `veridex-pc/src/async_bus.rs`, `settings_modal.rs`, `app.rs`)
  - `test_ai_connection()` / `AiConnectionTestReport` 추가: 15초 타임아웃·재시도 없음·API 키 노출 방지 스크러빙(`***`)이 적용된 경량 단일 테스트 요청으로 외부 AI 연결·인증·모델·결제 상태를 즉시 점검
  - **HTTP 상태별 한국어 진단 안내**: `402`(결제·크레딧 소진 및 `aistudio.google.com/billing` 안내), `401/403`(인증 실패), `404`(모델/엔드포인트 오류), `429`(호출 한도 초과), `5xx`(서버 오류), URL 형식 오류, API 키 미등록, 타임아웃 구분
  - **설정 → 추출 / AI** 탭에 **`[외부 AI 연결 확인]`** 버튼(입력란에 미저장 키가 있으면 우선 사용, 없으면 OS 보안 키체인 키 사용), 진행 스피너, 결과 진단 카드(`✓`/`✕`, 응답 시간 ms, 모델·엔드포인트) 추가
  - HTTP 오류 분류 및 빈 키/잘못된 URL 검증 단위 테스트 추가
- `releases/v1.2.5/` 배포 파일(`setup.exe`, `portable.zip`, `SHA256SUMS.txt`) 갱신

## [1.2.4] - 2027-01-01
### 추가 및 개선
- **좌측 명함 목록 우클릭 컨텍스트 메뉴 추가** (`veridex-pc/src/app.rs`)
  - 저장된 명함 목록 항목에 마우스 오른쪽 버튼 클릭 시 해당 명함을 자동 선택하고 다음 작업을 즉시 실행할 수 있는 팝업 메뉴 제공:
    - **편집·열람**: `편집...`, `원본 명함 크게 보기`, `영역·테마 정밀 보정`
    - **추출**: `앞면 정보 다시 추출 (OCR/AI)`, `뒷면 외국어 다시 추출 (OCR/AI)`, `vCard (.vcf)로 추출...`, `CSV (.csv)로 추출...`, `연락처 텍스트 복사`
    - **출력**: `명함 출력 (인쇄)...`, `출력용 문서 저장 (.html)...`
    - **삭제**: `항목 삭제` (안전 삭제 확인 모달 연동)
  - `format_card_clipboard_summary` 확장 필드 클립보드 요약 포맷터 및 단위 테스트 추가
- **A4 인쇄 최적화 자립형 HTML 명함 출력 엔진** (`veridex-sync/src/export.rs`)
  - `render_printable_card_html` / `export_printable_card_html` 추가: 로고·인물 사진·원본 앞/뒷면 이미지를 Base64로 내장하고 모든 텍스트를 HTML 이스케이프 처리하며, 명함 대표 색상 헤더·확장 인적사항·외국어 신상명세·중요 강조 누적 메모를 A4 `@media print` 레이아웃으로 출력
  - `[명함 출력 (인쇄)...]` 선택 시 시스템 브라우저에서 인쇄 대화상자를 즉시 호출해 프린터 출력 및 PDF 저장 지원
  - HTML 이스케이프·에셋 내장·중요 메모 강조·자동 인쇄 스크립트 단위 테스트 추가
- `releases/v1.2.4/` 배포 파일(`setup.exe`, `portable.zip`, `SHA256SUMS.txt`) 갱신

## [1.2.3] - 2027-01-01
### 추가 및 개선
- **일괄 처리 정밀 모드 옵션 추가** (`veridex-pc/src/batch_modal.rs`, `settings_modal.rs`, `app.rs`)
  - 일괄 등록 창에 **`☑ 일괄 처리 정밀 모드 (AI 시트 정밀 분할·추출)`** 토글 및 **환경 설정 → 추출 / AI** 기본값 저장 옵션(`batch_precision_mode`) 추가 (초기값은 현재 AI 듀얼 모드 설정 연동)
  - 다중 파일(`이미지/PDF 여러 장...`), 폴더(`폴더 선택...`), 다중 페이지 PDF, 탐색기 복수 파일 드래그 앤 드롭, 다중 명함 이미지 드롭/`Ctrl+V` 붙여넣기 모두 정밀 모드 활성화 시 **Google Gemini Helium AI 시트 정밀 분할·추출 대기열**(`VecDeque`)로 순차 처리 (키 미등록·오류·빈 응답 시 로컬 분할/추출로 투명 자동 폴백)
  - **`[AI 시트 정밀 분할 (Helium)...]`** 버튼이 **복수 파일·다중 페이지 PDF 동시 선택**을 지원하도록 확장
  - 시트 단위 AI 정밀 분할 진행률 표시(`시트 n/m · 추출된 명함 k건`), `정밀 모드 ON · AI 우선 + 로컬 자동 폴백` 상태 배지, 전체 대기열 취소(`cancel_all`) 지원
  - `[로컬 시트 분할 (최대 12장)...]` 버튼은 정밀 모드 설정과 무관하게 항상 즉시 오프라인 로컬 분할 실행
  - 정밀 모드 다중 시트 대기열 순차 디스패치/폴백/취소 및 로컬 모드 우회 단위 테스트 2건 추가
- `releases/v1.2.3/` 배포 파일(`setup.exe`, `portable.zip`, `SHA256SUMS.txt`) 갱신

## [1.2.2] - 2027-01-01
### 추가 및 개선
- **네이티브 PDF 스캔 파일 지원 (`Windows.Data.Pdf`)** (`veridex-vision/src/io.rs`, `batch_modal.rs`, `form_modal.rs`, `app.rs`)
  - 평판 스캐너가 출력한 단일·다중 페이지 **`.pdf` 파일**을 별도 변환 없이 Windows WinRT `Windows.Data.Pdf`로 고해상도(긴 변 기준 ~2,600px) 렌더링하여 불러오기·일괄 분할·드래그 앤 드롭·AI 시트 분할에 통합 지원
  - 합성 PDF 렌더링 단위 테스트 추가(`winrt_renders_synthetic_single_page_pdf`)
- **실무 명함 정보 항목 대폭 확대 (Schema v1 하위 호환 유지)** (`veridex-core`, `veridex-sync`, `veridex-vision`, `veridex-pc`)
  - `ContactProfile`에 `name_hanja`(한자 성명), `credentials`(학위·자격·면허), `secondary_affiliations`(겸임 소속·겸직), `direct_phones`(직통·내선전화), `postal_code`(우편번호), `sns_links`(SNS·유튜브·QR), `business_areas`(주요 업무·사업분야·진료과목), `career_history`(주요 경력·약력), `certifications`(인증·지정 마크), `slogan`(기관 슬로건·표어) 필드 추가 (`#[serde(default)]`로 기존 `card.json` 완벽 호환)
  - `ForeignProfile`에도 학위·자격, 겸임 소속, 직통전화, 우편번호, SNS, 주요 업무, 주요 경력, 슬로건 추가
  - SQLite **FTS5 검색 인덱스**, **한글 초성 검색**, **전화번호 숫자 정규화 검색**, **중복 감지/비파괴 병합**, **CSV(UTF-8 BOM)**, **vCard 3.0(`.vcf`)** 내보내기 전체 연동
  - **AI 비전(Gemini Helium) 및 로컬 파서** 확장: 전 항목 자동 추출 프롬프트·JSON 매핑·로컬 정규식/토큰 보강 및 시트 `maxOutputTokens` `49152` 상향
  - AI `extra_fields` 응답에 객체(`{"label","value"}`)와 문자열이 혼재되어 반환되어도 안전하게 파싱하는 `#[serde(untagged)] enum` 유연 파서 적용
- **원본 명함 이미지 대형화 및 가독성 대폭 개선** (`app.rs`, `batch_modal.rs`, `viewer_modal.rs`)
  - 등록/편집 모달을 **좌·우 2분할 레이아웃**(좌측 대형 원본 앞/뒷면 미리보기 + 맞춤/확대 슬라이더 + 큰 뷰어 버튼, 우측 스크롤 입력 폼)으로 개편하고 기존 카드 편집 시 저장된 원본 이미지를 자동 로드
  - 상세 화면 `[원본 명함 비교]` 및 하단 `저장된 명함 원본 이미지` 크기를 대폭 확대하고 클릭 시 앞/뒷면 해당 면으로 확대 뷰어 즉시 오픈
  - 일괄 등록 검수 화면의 앞/뒷면 원본 미리보기를 우측 패널 전체 폭으로 확대하고 `[큰 창으로 확대 보기]` 지원
  - 원본 확대/회전 뷰어를 **`창에 맞춤` 기본값**, `100% / 150% / 200% / 300%` 프리셋, `Ctrl + 마우스 휠` 확대로 고도화
- **리사이징 비정상 동작 근본 수정** (`app.rs`, `viewer_modal.rs`, `batch_modal.rs`, `crop_editor.rs`, `settings_modal.rs`, `theme.rs`)
  - 크기 조정 가능한 모든 모달 창에서 `.anchor(CENTER_CENTER)`를 제거하고 `responsive_window_rect` 기반 초기 중앙 배치 + 고정 `.id(...)` + `.min_size(...)` + `.constrain_to(...)` 적용
  - 고정 `ScrollArea::max_height(430/580)` 및 고정 입력창 폭(`desired_width`)을 동적 레이아웃으로 전환하고 하단 저장/취소 푸터를 고정 배치
- **예시(샘플) 명함 입력 기능 완전 삭제** (`samples.rs` 삭제, `app.rs`, `main.rs`, `onboarding.rs`)
  - 상단 `[샘플 명함 추가]` 버튼, 온보딩 체크박스 및 안내 문구 제거
- `releases/v1.2.2/` 배포 파일(`setup.exe`, `portable.zip`, `SHA256SUMS.txt`) 갱신

## [1.2.1] - 2026-12-31
### 추가 및 개선
- **Google Gemini Helium 기본 온라인 AI 모드 적용** (`veridex-vision/src/ocr.rs`, `ai_ocr.rs`)
  - 기본 추출 모드를 **듀얼 모드 (`Google Gemini Helium` 우선 + 로컬 자동 폴백)** 로 전환 (`default_model = "gemini-helium"`)
  - API 키 미등록·네트워크 오류·오프라인 환경에서는 기존 로컬 OCR/비전 엔진으로 즉시 투명 폴백
  - 인증 키를 URL 쿼리 대신 **`x-goog-api-key` HTTP 헤더**로 안전하게 전송하고, JPEG 리사이즈 인코딩·재시도 백오프(최대 3회, 90초 타임아웃) 적용
  - Gemini 사고(thinking) 모델 응답의 `thought` 파트를 분리해 순수 JSON만 파싱하며, `thinkingConfig.thinkingBudget`(`1024` / 시트 `2048`) 및 충분한 `maxOutputTokens`(`16384` / 시트 `32768`)로 응답 절단을 방지
  - 토큰 사용량 통계(`AiUsageStats`: prompt / candidates / thoughts / total) 구조체 추가
- **단일 API 호출 기반 다중 명함 AI 시트 정밀 분할·추출** (`extract_sheet_with_ai`)
  - 평판 스캔 시트(최대 12장)를 Gemini Vision 1회 호출로 검출·개별 회전(`0/90/180/270°`)·인적사항/로고/인물사진/배경 테마까지 동시 추출
  - 일괄 등록 모달에 **`[AI 시트 정밀 분할 (Helium)...]`** 버튼 추가(실패 시 로컬 시트 분할로 자동 전환)
- **설정 및 온보딩 UI 개선** (`settings_modal.rs`, `onboarding.rs`)
  - Gemini 모델 프리셋 버튼(`gemini-helium (기본)`, `gemini-4-helium`, `gemini-2.5-flash`) 추가 및 온보딩 2단계 안내 문구 갱신
- `releases/v1.2.1/` 배포 파일(`setup.exe`, `portable.zip`, `SHA256SUMS.txt`) 갱신

## [1.2.0] - 2026-12-31
### 개선 및 추가
- **Windows 네이티브 스캐너 이미지(TIFF 등) 호환성 확대** (`veridex-vision/src/io.rs`)
  - 순수 Rust `image` 디코딩 실패 시 Windows Imaging Component(WIC) 폴백 디코더를 자동 호출하여, 복합기 스캔 YCbCr JPEG-in-TIFF 등 특수 TIFF 포맷을 별도 변환 없이 직접 열람·추출
  - 멀티스레드 환경에서 WIC와 WinRT OCR(`Windows.Media.Ocr`)이 동시에 안전하게 동작하도록 `CoIncrementMTAUsage` 프로세스 MTA 앵커 적용
  - 단일 등록·일괄 등록·드래그 앤 드롭·텍스처 캐시 전체 경로를 `load_image_file`/`load_image_bytes`로 통합하고 파일 선택 필터에 `tif`, `tiff` 추가
- **다중 명함 스캔 시트 분할 엔진 고도화** (`veridex-vision/src/sheet.rs`)
  - 1px 제로 패딩 기반 외곽선 검출로 스캔 가장자리에 걸친 명함 분할 지원
  - 듀얼 스케일 Canny 엣지·그림자 마스크 및 **재귀 XY-Cut 잉크 아일랜드·화이트 거터 복구** 큐 추가
  - 축별 단일 카드 가드, 빈 스캐너 베젤/그림자 스트립 필터, 넓은 공백 우선 절단 규칙 및 부분 크롭 확장/병합 다각형 억제 로직 추가
- **단일 명함 자동 원근 보정 안전 가드** (`veridex-vision/src/preprocess.rs`)
  - 이미 크롭된 명함 내부의 컬러 띠/박스를 외곽선으로 오인해 잘라내는 현상을 방지(`area >= 0.24`, 내부 엣지 포함률 `>= 80%`)
- **이중 언어 OCR 병합·자동 회전 및 로고 검출 개선** (`veridex-vision/src/local_ocr.rs`, `assets.rs`)
  - 2D 겹침 기반 `en-US` 보조 패스 병합으로 연락처 숫자(한자/한글 오인식 방지), 이메일, URL(`www.`, `.go.kr`, `.or.kr`, `.co.kr`, `.ac.kr`, `.re.kr`) 복구력 향상
  - 90°/270° 회전 감지 비율 완화(`1.05`) 및 저신뢰 카드 180° 반전 재시도 추가
  - 다중 요소 엠블럼/로고 병합(형태학적 닫기, `ΔE > 15.0`) 및 인물 사진 오탐 방지(피부톤·분산 조건 정교화)
- **한국어·영문 명함 텍스트 파서 전면 개편** (`veridex-vision/src/parser.rs`)
  - 공백으로 구분된 다중 연락처(`Tel`, `Fax`, `Mobile`, `CP`, `HP`) 좌→우 토큰 스캐너, OCR 오타/구두점 정규화 및 주소 뒤 연락처 접미사 분리
  - 공공기관·연구원·대학·테크노파크·지자체 마커 대폭 확충 및 `연구원`(기관명) vs 직함 충돌 해소
  - 슬로건/홍보 문구/깨진 OCR 잡음 필터, 복합 행(`부서/직책 성명`, `성명 부서/직책`, `직책+성명(한자)`, `기관+부서`, `직책/학위`) 분리, 주소/도메인 기반 공공기관 추론 추가
- `releases/v1.2.0/` 배포 파일(`setup.exe`, `portable.zip`, `SHA256SUMS.txt`) 갱신

## [1.1.1] - 2026-12-31
### 추가
- **앞·뒷면 양면 원본 명함 이미지 저장 및 병렬 표시**
  - 단일 등록/편집 모달 및 일괄 등록 검수 화면(`[뒷면 사진 추가...]`)에서 뒷면 이미지 첨부 시 `original_back.png`로 함께 저장
  - 상세 화면 하단 `저장된 명함 원본 이미지` 및 `[원본 명함 비교]` 헤더에서 앞면·뒷면 원본을 나란히 표시 (클릭 시 확대/회전 뷰어)
- **뒷면 외국어 신상명세 모델·자동 추출·FTS5 검색 (`ForeignProfile`)**
  - `veridex-core/src/model.rs`: `ForeignProfile` 구조체 및 기존 `name_sub`/`company_sub` 호환 폴백 추가
  - `veridex-sync/src/local_db.rs`: 외국어 성명·회사·부서·직책·주소·원본 OCR을 FTS5 인덱스에 포함
  - `async_bus.rs` / `app.rs`: 뒷면 이미지 불러오기 시 비동기 외국어 OCR 자동 추출(`ExtractBackCard`) 및 폼 모달 2탭(`한국어 신상명세 (앞면)` | `외국어 신상명세 (뒷면)`) 편집기 추가
- **한국어 기본 표시 + 외국어 신상명세 토글 버튼**
  - 상세 화면은 항상 한국어 신상명세를 기본으로 표시하며, 외국어 정보가 있는 명함에 **`[외국어 신상명세 보기]`** ↔ **`[외국어 표시 중 (한국어로 전환)]`** 토글 버튼 제공 (명함 이동 시 자동으로 한국어 기본 복귀)
- 샘플 명함 #1에 영문 `ForeignProfile` 및 뒷면 원본 이미지(`original_back.png`) 기본 포함
- `releases/v1.1.1/` 배포 파일(`setup.exe`, `portable.zip`, `SHA256SUMS.txt`) 갱신

## [1.1.0] - 2026-12-31
### 추가
- **평판 스캔 1장당 최대 12장 다중 명함 자동 분할 인식** (`veridex-vision/src/sheet.rs`)
  - 이중 마스크 세그멘테이션: CIELAB 배경 거리 마스크(컬러/어두운/아이보리 명함) + Canny 엣지·그림자 마스크(흰 바탕 위 흰 명함)
  - 볼록 껍질(Convex Hull) + 최소 면적 회전 사각형(`min_area_rect`) + 점수 순 NMS 중복 제거 + 노이즈 필터링 + 읽기 순서(좌→우, 위→아래) 정렬 + 개별 원근 보정
  - `render_sheet_preview`로 번호가 매겨진 분할 영역 미리보기 제공
  - 최대 12장 캡핑·4×3 세로 A4·3×4 가로·단일 명함 오분할 방지·흰 명함 그림자 단위 테스트 5건 추가
- **옆으로 누운 명함 자동 정방향 회전** (`veridex-vision/src/local_ocr.rs`): 세로 비율 명함에 대해 0° / 90° / 270° 수평 텍스트 점수를 비교해 자동 보정
- **UI 통합** (`batch_modal.rs`, `app.rs`):
  - `[스캔 시트 분할 (최대 12장)...]` 버튼, `다중 명함 시트 자동 분할 (1장당 최대 12장)` 체크박스, `시트 분할 영역 보기` 미리보기, `↻ 90° 회전 후 재추출` 버튼
  - 다중 파일 드래그 앤 드롭 및 단일 다중 스캔 이미지 드롭/`Ctrl+V` 붙여넣기 시 자동 분할 대기열 진입
- `releases/v1.1.0/` 배포 파일(`setup.exe`, `portable.zip`, `SHA256SUMS.txt`) 갱신

## [1.0.1] - 2026-12-31
### 추가
- Windows 네이티브 GUI 설치/제거 프로그램(`crates/veridex-setup`) 추가
  - 자체 페이로드 내장형 단일 설치 파일 `VERIDEX-v1.0.1-windows-x64-setup.exe`
  - 관리자 권한 불필요 사용자 설치(`%LOCALAPPDATA%\Programs\VERIDEX`), 바탕화면·시작 메뉴 바로가기(COM `IShellLinkW`), `HKCU` 제거 레지스트리 및 경량 `uninstall.exe` 지원
  - `--silent`, `--uninstall`, `--dir`, `--no-shortcuts`, `--no-registry` CLI 옵션 지원
- 진정한 무설치 포터블 모드(`VERIDEX-v1.0.1-windows-x64-portable.zip`) 지원
  - 실행 파일 옆 `portable.flag` 또는 `VERIDEX_PORTABLE=1` 감지 시 `.\data\` 자동 사용 및 상단 `PORTABLE` 배지 표시
- 릴리스 빌드 최적화(`windows_subsystem = "windows"`, `opt-level = "s"`, `lto = "thin"`, `strip = true`)
- `scripts/build-release.ps1` 통합 패키징 및 `releases/v1.0.1/` GitHub 배포물 추가

## [1.0.0] - 2026-12-31
### 정식 릴리스
- 첫 실행 3단계 온보딩 마법사(`veridex-pc/src/onboarding.rs`) 추가 (건너뛰기 가능, 설정에서 재실행 지원)
- 한국어 사용자 가이드(`USER_GUIDE.md`) 작성
- Windows x64 릴리스 빌드·패키징 및 SHA-256 체크섬 스크립트(`scripts/build-release.ps1`) 추가
- 기획서(`v1.2`) 및 `README.md` 정식 `v1.0.0` 완료 반영
- 최종 품질 게이트 통과: 경고 0건, 단위/통합 테스트 47건 전수 통과, 릴리스 바이너리 GPU 스모크 정상 종료

## [0.9.2] - 2026-12-31
### 개선
- Cargo 워크스페이스 및 크레이트 매니페스트 경고 제로(0) 정리 (`anyhow`, `toml`, `egui_extras`, `veridex-core`의 `thiserror` 제거 및 `serde_json`을 `[dev-dependencies]`로 이동)
- `veridex-pc` 전체 런타임 `.unwrap()` 0건 확인(시작 시 DB/Tokio 초기화 2곳 `.expect()`만 유지)
- `TextureCache` 불필요 `#[allow(dead_code)]` 제거 및 단축키 툴팁(`Ctrl+N`, `Ctrl+E`) 보강

## [0.9.1] - 2026-12-31
### 검증
- 모바일(iOS/Android) 크로스플랫폼 호환성 통합 테스트(`veridex-sync/tests/mobile_cross_platform.rs`) 추가
  - 미지(future) 필드가 포함된 `card.json` v1 및 4종 PNG 에셋(원본/로고/사진/배경) SHA-256 무결성 검증
  - PC ↔ 모바일 동시 수정·중요 메모 체크·메모 추가·수렴 후 `index.json` 스키마 v1 유효성 검증

## [0.9.0] - 2026-12-31
### 개선
- 대용량(1,000+건) 명함 목록 가상화(`ScrollArea::show_rows`) 적용: 뷰포트에 보이는 행만 텍스처 로딩 및 렌더링
- GPU `TextureCache` 상한을 160개로 확대하여 스크롤 체감 성능 향상
- 1,200건 SQLite FTS5·초성·전화번호·복합 필터 통합 벤치마크 테스트 추가

## [0.8.2] - 2026-12-31
### 추가
- 중복 명함 감지 및 비파괴 병합 엔진(`veridex-core/src/dedup.rs`) 추가
  - 정규화 전화번호(8자리 이상), 이메일(대소문자 무시), 성명+회사명 완전 일치 탐지
  - 신규 저장 시 중복 감지 모달 제공 (`[기존 명함에 병합]` / `[별도 명함으로 저장]` / `[취소]`)
- 전역 키보드 단축키 지원 (`Ctrl+N` 새 명함, `Ctrl+F` 검색 포커스, `Ctrl+S` 저장/동기화, `Ctrl+E` 편집, `Esc` 모달 닫기, `↑`/`↓` 목록 탐색)

## [0.8.1] - 2026-12-31
### 추가
- 데이터 내보내기 및 전체 백업/복원 엔진(`veridex-sync/src/export.rs`) 추가
  - Excel 한글 깨짐 방지 UTF-8 BOM + RFC 4180 이스케이프 CSV 내보내기
  - vCard 3.0(`.vcf`) 개별/전체 내보내기 (휴대폰·Outlook 연락처 호환)
  - 전체 `.zip` 백업(Deflate 압축, `manifest.json` + `index.json` + 모든 명함 JSON·이미지) 및 경로 탐색 방지·무손실 병합 복원
- 환경 설정 **테마 및 관리** 탭에 CSV/vCard/ZIP 버튼 연동, 상세 화면 액션 바에 단일 명함 `[vCard]` 버튼 추가

## [0.8.0] - 2026-12-31
### 추가
- 명함 일괄 등록 및 순차 검수 모달(`veridex-pc/src/batch_modal.rs`) 추가
  - 다중 이미지 파일 선택 및 폴더 스캔(`.png/.jpg/.jpeg/.webp/.bmp`) 지원
  - Tokio 백그라운드 순차 추출 큐, 진행률 바, `job_id` 기반 안전한 취소 처리
  - 좌측 대기열 + 우측 원본·로고 썸네일 미리보기 및 인적사항 즉시 편집
  - `[◀ 이전]`, `[건너뛰기]`, `[저장 후 다음 ▶]`, `[미저장 항목 모두 일괄 저장]` 지원

## [0.7.3] - 2026-12-31
### 추가
- 실시간 비동기 클라우드 동기화 상태 UI 및 오프라인 큐 연동 (`state.rs`, `async_bus.rs`, `app.rs`)
  - `SyncStatus`: `로컬 전용` / `미동기화 변경 N건` / `동기화 중...` / `동기화 완료 (HH:MM)` / `동기화 오류 — 재시도`
  - 상단 툴바 `[동기화]` / `[재시도]` 버튼 및 `Ctrl+S` 단축키 지원
  - Google OAuth 2.0 Loopback PKCE 대화형 로그인(`ConnectGoogleDrive`) 및 원격 `Veridex` 폴더 자동 생성/연동
  - `spawn_blocking` 기반 격리 실행으로 SQLite I/O가 UI/Tokio 워커를 블로킹하지 않도록 처리
  - 동기화 완료 시 `TextureCache::clear()`를 호출하여 원격 갱신 이미지를 즉시 반영

## [0.7.2] - 2026-12-31
### 추가
- 양방향 델타 동기화 엔진(`veridex-sync/src/sync_engine.rs`) 구현
  - `sync_with_remote(&mut LocalRepository, &RemoteBackend) -> Result<SyncReport>`
  - 신규 로컬 카드 업로드, 신규 원격 카드 하이드레이션(모든 이미지 에셋 포함), 동시 수정 시 `merge_cards` 무손실 메모 ID 합집합 병합, 삭제(tombstone) 전파, 변경 없는 카드/에셋 스킵
- PC ↔ `LocalFolderRemoteStorage` ↔ 모바일 시뮬레이션 통합 테스트 추가 (오프라인 분기 수정, 중요 메모 체크 동기화, 삭제 전파, 재동기화 스킵 검증)

## [0.7.1] - 2026-12-31
### Added
- Unified `RemoteBackend` (`GoogleDrive` / `LocalFolder`) in `veridex-sync/src/remote.rs` implementing standard `<TargetFolder>/index.json` + `cards/<uuid>/{card.json, *.png}` upload/download with SHA-256 skip-unchanged asset optimization.
- Async integration test verifying full PC upload and clean Mobile hydration of JSON and all 4 extracted images.

## [0.7.0] - 2026-12-31
### Added
- Google OAuth 2.0 Desktop Loopback PKCE authentication (`veridex-sync/src/oauth.rs`) using S256 challenge, ephemeral `tiny_http` callback server, and OS keyring refresh-token storage.
- Google Drive REST API v3 client (`gdrive.rs`) supporting folder lookup/creation, multipart upload, media patch update, and download.
- `LocalFolderRemoteStorage` (`folder_remote.rs`) implementing the identical `index.json` + `cards/<uuid>/` layout for Google Drive for Desktop folders and automated tests.

## [0.6.2] - 2026-12-31
### Added
- Multi-condition executive filter bar in the left panel (`★ 중요메모` toggle, company selector, memo tag selector, `ColorFamily` selector, and `[초기화]` reset).
- Unit test verifying compound SQL filter combinations.

## [0.6.1] - 2026-12-31
### Added
- Korean Unicode Choseong search module (`veridex-core/src/search.rs`) decomposing `가..힣` to `ㄱ..ㅎ` and normalizing phone digits.
- Automatic `choseong_text` SQLite column migration and SQL-level filtered `search_cards` so only matching cards deserialize (`<5ms` scale).
- Unit tests verifying `ㅎㄱㄷ` → `홍길동`, `ㅌㅋㄴ` → `테크노베이션`, `5678` / `0101234` → `010-1234-5678`.

## [0.6.0] - 2026-12-31
### Added
- SQLite `FTS5` virtual table (`cards_fts`) indexing profile, phone digits, emails, addresses, websites, cumulative memos, and raw OCR text (`veridex-sync/src/local_db.rs`).
- Punctuation-safe FTS5 query builder (`build_fts_query`) and `search_cards` returning `SearchHit` with `matched_in_memo` flag.
- Automatic FTS5 backfill on existing database upgrades and unit tests verifying memo-only keyword search and email/punctuation safety.

## [0.5.2] - 2026-12-31
### Added
- `[중요 메모만 보기]` filter toggle and per-field tag filter pills in the cumulative memo header.
- Local-timezone timestamps (`YYYY-MM-DD HH:MM`) with `(수정됨)` indicator on edited memos.

## [0.5.1] - 2026-12-31
### Added
- Warm executive amber left accent bar along checked important memos (`[✓]`) rendered with genuine Bold Korean TTF glyphs.
- Compact `[+메모]` quick-tag button next to every structured profile field (`회사명`, `부서/직책`, `휴대폰`, `유선전화`, `팩스`, `이메일`, `주소`, `웹사이트`) auto-selecting the matching tag and focusing/scrolling straight to the memo composer.

## [0.5.0] - 2026-12-31
### Added
- Dedicated cumulative memo panel (`memo_panel.rs`) rendered seamlessly directly below the contact profile section.
- Full memo composer (field tag dropdown, importance toggle, Enter-to-add shortcut), inline memo editing, and soft delete persisted via `LocalRepository`.

## [0.4.2] - 2026-12-31
### Added
- WCAG auto-contrast readability scrim layered between GPU background texture/gradient and card typography.
- Compact visual theme control bar beneath the card header: background type/color-family badge, persisted `[오버레이]` opacity slider, `[배경 그래픽 강조]` toggle, and `[원본 명함 비교]` toggle.

## [0.4.1] - 2026-12-31
### Added
- Custom GPU `egui::Mesh` triangle-fan renderers (`build_rounded_image_shape` and `build_rounded_gradient_shape`) in `card_visual.rs` rendering extracted `background.png` patterns/textures and directional gradients cleanly inside rounded card corners with zero layout jitter via `ShapeIdx` placeholders.

## [0.4.0] - 2026-12-31
### Added
- Dedicated executive card visual header module (`card_visual.rs`) enforcing dual **`[Logo Image] + [Company Text]`** output across the visual card header, profile detail row, and master list items.
- Framed extracted portrait photo rendering on the right side of the executive card header.

## [0.3.3] - 2026-12-31
### Added
- OS Credential Manager secret vault wrapper (`veridex-sync/src/secrets.rs` via `keyring`) for secure AI API key & OAuth token storage.
- Executive Settings modal (`settings_modal.rs`) supporting Local-Only vs Dual-Mode AI Vision configuration, provider/model/endpoint editing, masked API key save/delete, and theme toggle.
- Non-blocking background `ExtractCard` Tokio worker pipeline integrated directly into registration/edit modal (`[자동 추출 (OCR·로고·배경)]` + auto-run on import) with spinner and automatic fallback notifications.

## [0.3.2] - 2026-12-31
### Added
- Multimodal AI Vision extractor (`veridex-vision/src/ai_ocr.rs`) supporting Google Gemini Vision and OpenAI-compatible endpoints via `reqwest` (`rustls-tls`).
- Robust markdown-fence stripping, `[ymin, xmin, ymax, xmax]` 0..1000 vs 0..1 bounding box conversion, and hybrid fusion with local high-res logo/portrait cropping and background inpainting.
- Unified dual-mode orchestrator (`extract_business_card`) with automatic fallback to Local Mode on API error or missing API key.
- Unit tests for Gemini/OpenAI payload generation and fenced JSON parsing.

## [0.3.1] - 2026-12-31
### Added
- Pure-Rust Korean & English business card field parser (`veridex-vision/src/parser.rs`) extracting emails, websites, mobiles/phones/faxes, Korean/English addresses, corporate/legal/studio suffixes, departments, executive titles, spaced Hangul names (`홍 길 동` → `홍길동`), and English sub-names using bbox prominence.
- Connected `parse_ocr_lines` into `extract_local` pipeline.
- 8 comprehensive unit tests covering diverse Korean/English/mixed layouts.

## [0.3.0] - 2026-12-31
### Added
- Shared dual-mode OCR types (`OcrWord`, `OcrLine`, `ExtractionMode`, `AiProviderKind`, `AiProviderConfig`, `ExtractionResult`) (`ocr.rs`).
- Genuine in-memory Windows WinRT `Windows.Media.Ocr` engine (`local_ocr.rs`) supporting Korean (`ko`) primary + English (`en-US`) secondary pass with exact normalized word/line bounding boxes.
- End-to-end offline extraction pipeline (`extract_local`) integrating rectification, WinRT OCR, CIELAB theme analysis, and text-masked logo/portrait/background extraction.
- Deterministic WinRT OCR integration test on rendered bitmap text.

## [0.2.3] - 2026-12-31
### Added
- Interactive Graphic & Region Crop Inspector (`crop_editor.rs`) with drag-to-crop logo/portrait boxes, optional ΔE background-to-alpha logo transparency, one-click auto perspective rectification, background re-extraction, and pixel eyedropper color picker.
- Upgraded built-in sample cards (`samples.rs`) to generate real procedural `original.png`, `logo.png`, `portrait.png`, and patterned `background.png` assets.

## [0.2.2] - 2026-12-31
### Added
- Pure-Rust inward-marching diffusion mask-inpainting background extractor (`background.rs`) generating clean `background.png` textures preserving stripes, gradients, and motifs.
- Automatic company logo (`logo.png`) and portrait (`portrait.png`) extractor (`assets.rs`) supporting explicit AI/manual bounding boxes and local connected-component heuristics with ΔE background-to-alpha transparency cutout.
- Procedural executive sample card artwork generator (`generate_sample_artwork`) producing realistic logo, pattern background, portrait, and composite card previews.

## [0.2.1] - 2026-12-31
### Added
- Pure-Rust CIELAB (D65) color space conversion and ΔE76 perceptual distance (`veridex-vision/src/theme.rs`).
- Deterministic K-Means++ palette extractor (`primary`, `secondary`, `accent`, WCAG contrast `recommended_text_color`, `color_family`).
- Spatial gradient & edge-energy background classifier (`Solid`, `Gradient` with angle, `Pattern`, `Texture`) with unit tests.

## [0.2.0] - 2026-12-31
### Added
- `veridex-vision` geometry types (`Point2f`, `NormRect`, `VisionError`) (`types.rs`).
- Automatic business card boundary detection (`detect_card_quad`) using Gaussian blur, Canny edge detection, dilation, outer contour extraction, and aspect-ratio plausibility checks (`preprocess.rs`).
- 3x3 projective perspective warping (`rectify_perspective`) and 90-degree rotation helpers.
- Synthetic tilted-card unit tests proving accurate corner recovery and rectification.

## [0.1.2] - 2026-12-31
### Added
- Dynamic add/remove rows for phones, mobiles, faxes, emails, addresses, websites, and custom `extra_fields` (LinkedIn/SNS) in registration and edit forms.
- One-click `[복사]` clipboard copy on every contact field row and `[열기]` action for websites and email links (`open`).
- Inline form validation warnings (empty name/company, malformed email check with unit tests).

## [0.1.1] - 2026-12-31
### Added
- Drag-and-drop image import directly onto the VERIDEX window with translucent drop overlay.
- Clipboard image paste (`Ctrl+V` via `arboard`) opening card registration immediately.
- Original Front/Back card viewer modal (`viewer_modal.rs`) with zoom slider, pan, and 90-degree CW/CCW rotation save-back.

## [0.1.0] - 2026-12-31
### Added
- Full manual business card CRUD (`+ 새 명함 등록`, `편집`, `삭제 확인`) backed by SQLite + `card.json`.
- Native OS file dialog (`rfd`) for importing front and back card images with live preview.
- Bounded LRU GPU texture cache (`textures.rs`) for card image assets and thumbnails with automatic cache invalidation on edit/delete.

## [0.0.4] - 2026-12-31
### Added
- Executive 2-panel Master-Detail PC desktop shell (`app.rs`) connected to `LocalRepository`.
- Dedicated background `tokio` worker runtime bridge (`async_bus.rs`) for non-blocking future OCR/sync operations.
- Toast notification queue and sync status indicator (`state.rs`).
- Built-in `"샘플 명함 추가"` showcase generator with 3 realistic executive business cards (`samples.rs`).
- Persistent Light/Dark theme setting and live important-memo checkbox toggling with genuine Bold Korean glyphs.

## [0.0.3] - 2026-12-31
### Added
- `veridex-sync` atomic per-card `AssetStore` (`cards/<uuid>/{card.json, *.png}`) with SHA-256 content hashing and path-traversal validation (`assets.rs`).
- `LocalRepository` backed by bundled SQLite (WAL mode, foreign keys, `cards`, `memos`, `sync_state`, `app_settings` tables) with full CRUD, memo importance persistence, soft-delete tombstones, and settings storage (`local_db.rs`).
- Persistence, asset, and soft-delete unit tests using `tempfile`.

## [0.0.2] - 2026-12-31
### Added
- `veridex-core` domain models (`BusinessCard`, `ContactProfile`, `CardAssets`, `VisualTheme`, `CardMemo`, `MemoFieldTag`, `CloudIndex`, `SearchFilter`, `SortOrder`) matching `card.json` Schema v1.
- Forward-compatible JSON serialization/deserialization and `index.json` manifest structures.
- WCAG 2.1 luminance/contrast calculator, automatic text contrast recommender, and `ColorFamily` classifier (`color.rs`).
- Conflict-free deterministic `merge_cards` engine with lossless ID-union merging for cumulative memos and `is_important` flags (`merge.rs`).
- Unit tests for schema roundtrip, forward compatibility, WCAG contrast, color classification, and multi-device merge.

## [0.0.1] - 2026-12-31
### Added
- Isolated Rust virtual environment (`rust-toolchain.toml`, `.cargo/config.toml`, `scripts/activate-rust-env.ps1`, `scripts/cargo-env.ps1`).
- Cargo Workspace with 4 decoupled crates: `veridex-core`, `veridex-vision`, `veridex-sync`, `veridex-pc`.
- Windows Korean typography loader (`Regular`, genuine `Bold`, and `ExtraBold` font families).
- Executive Light Ivory & Dark Obsidian theme system for `eframe`/`egui`.
- Bootstrap desktop GUI window displaying `VERIDEX v0.0.1` and automated GPU smoke exit support (`VERIDEX_AUTO_EXIT_MS`).
- Initialized GitHub repository `hwangsy0012/VERIDEX`.
