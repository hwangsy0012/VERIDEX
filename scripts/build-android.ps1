$ErrorActionPreference = "Stop"

$OrigRoot = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path

# NDK ld.lld on Windows fails on non-ASCII (Korean) workspace paths via CP949 arg encoding.
# Temporarily map the workspace root to a free ASCII drive letter for the duration of the build.
$SubstDrive = $null
foreach ($letter in @('V', 'W', 'X', 'Y', 'Z', 'T', 'U', 'Q', 'R')) {
    $candidate = "${letter}:"
    if (-not (Test-Path "${candidate}\")) {
        & subst $candidate $OrigRoot | Out-Null
        if ($LASTEXITCODE -eq 0 -and (Test-Path "${candidate}\Cargo.toml")) {
            $SubstDrive = $candidate
            break
        }
    }
}
if (-not $SubstDrive) {
    throw "Could not allocate a temporary ASCII subst drive for Android NDK build."
}
Write-Host "Mapped ASCII build drive $SubstDrive -> $OrigRoot" -ForegroundColor DarkCyan

try {
    $Root = "$SubstDrive\"
    $AndroidEnv = Join-Path $Root ".android-env"
    $RustEnv = Join-Path $Root ".rust-env"

    if (-not (Test-Path $AndroidEnv)) {
        throw ".android-env not found. Run scripts/setup-android-env.ps1 first."
    }

    $env:JAVA_HOME = Join-Path $AndroidEnv "jdk-17"
    $env:ANDROID_HOME = Join-Path $AndroidEnv "sdk"
    $env:ANDROID_SDK_ROOT = $env:ANDROID_HOME
    $env:GRADLE_USER_HOME = Join-Path $AndroidEnv "gradle-home"
    $env:CARGO_HOME = Join-Path $RustEnv "cargo"
    $env:CARGO_TARGET_DIR = Join-Path $RustEnv "target"

    $NdkRoot = Join-Path $env:ANDROID_HOME "ndk\27.2.12479018"
    $LlvmBin = Join-Path $NdkRoot "toolchains\llvm\prebuilt\windows-x86_64\bin"
    $GradleBin = Join-Path $AndroidEnv "gradle-8.11.1\bin\gradle.bat"
    $BuildToolsDir = Join-Path $env:ANDROID_HOME "build-tools\35.0.0"

    $env:PATH = "$($env:JAVA_HOME)\bin;$($env:ANDROID_HOME)\platform-tools;$LlvmBin;$($env:PATH)"

    $env:CC_aarch64_linux_android = Join-Path $LlvmBin "aarch64-linux-android29-clang.cmd"
    $env:CXX_aarch64_linux_android = Join-Path $LlvmBin "aarch64-linux-android29-clang++.cmd"
    $env:AR_aarch64_linux_android = Join-Path $LlvmBin "llvm-ar.exe"
    $env:CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER = Join-Path $LlvmBin "aarch64-linux-android29-clang.cmd"
    $env:CARGO_TARGET_AARCH64_LINUX_ANDROID_AR = Join-Path $LlvmBin "llvm-ar.exe"
    $env:CFLAGS_aarch64_linux_android = "-D__ANDROID_MIN_SDK_VERSION__=29"

    Write-Host "=== 1/5 Building Rust JNI core (veridex-ffi, aarch64-linux-android, release) ===" -ForegroundColor Cyan
    Push-Location $Root
    try {
        & cargo build --release --target aarch64-linux-android -p veridex-ffi
        if ($LASTEXITCODE -ne 0) { throw "cargo build --target aarch64-linux-android failed ($LASTEXITCODE)" }
    } finally {
        Pop-Location
    }

    $SoSrc = Join-Path $env:CARGO_TARGET_DIR "aarch64-linux-android\release\libveridex_ffi.so"
    $JniDestDir = Join-Path $Root "android\app\src\main\jniLibs\arm64-v8a"
    $SoDest = Join-Path $JniDestDir "libveridex_ffi.so"
    if (-not (Test-Path $SoSrc)) { throw "Missing compiled library: $SoSrc" }
    New-Item -ItemType Directory -Force -Path $JniDestDir | Out-Null
    Copy-Item -Force $SoSrc $SoDest
    $SoSizeMB = [math]::Round((Get-Item $SoDest).Length / 1MB, 2)
    Write-Host "Copied libveridex_ffi.so ($SoSizeMB MB) -> $SoDest" -ForegroundColor Green

    # Write android/local.properties pointing to ASCII SDK path (gitignored)
    $SdkEscaped = $env:ANDROID_HOME.Replace('\', '\\').Replace(':', '\:')
    Set-Content -Path (Join-Path $Root "android\local.properties") -Value "sdk.dir=$SdkEscaped" -Encoding ASCII

    Write-Host "=== 2/5 Running Kotlin unit tests, lintDebug, and release APK build ===" -ForegroundColor Cyan
    & $GradleBin -p (Join-Path $Root "android") testDebugUnitTest lintDebug assembleRelease --no-daemon
    if ($LASTEXITCODE -ne 0) { throw "Gradle build/test/lint failed ($LASTEXITCODE)" }

    $ApkBuilt = Join-Path $Root "android\app\build\outputs\apk\release\app-release.apk"
    if (-not (Test-Path $ApkBuilt)) { throw "Missing release APK: $ApkBuilt" }

    Write-Host "=== 3/5 Verifying APK signature ===" -ForegroundColor Cyan
    $ApkSigner = Join-Path $BuildToolsDir "apksigner.bat"
    & $ApkSigner verify --verbose $ApkBuilt
    if ($LASTEXITCODE -ne 0) { throw "apksigner verification failed ($LASTEXITCODE)" }

    Write-Host "=== 4/5 Verifying native .so inside APK ===" -ForegroundColor Cyan
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $zip = [System.IO.Compression.ZipFile]::OpenRead($ApkBuilt)
    try {
        $soEntry = $zip.Entries | Where-Object { $_.FullName -eq "lib/arm64-v8a/libveridex_ffi.so" }
        if (-not $soEntry) { throw "APK is missing lib/arm64-v8a/libveridex_ffi.so!" }
        Write-Host "Verified entry: $($soEntry.FullName) ($([math]::Round($soEntry.Length / 1MB, 2)) MB)" -ForegroundColor Green
    } finally {
        $zip.Dispose()
    }

    Write-Host "=== 5/5 Publishing APK to releases/v1.2.7 ===" -ForegroundColor Cyan
    $RelDir = Join-Path $OrigRoot "releases\v1.2.7"
    New-Item -ItemType Directory -Force -Path $RelDir | Out-Null
    $ApkDest = Join-Path $RelDir "VERIDEX-v1.2.7-android-arm64.apk"
    Copy-Item -Force $ApkBuilt $ApkDest
    $ApkSizeMB = [math]::Round((Get-Item $ApkDest).Length / 1MB, 2)
    $ApkHash = (Get-FileHash -Algorithm SHA256 $ApkDest).Hash.ToLower()

    $ShaFile = Join-Path $RelDir "VERIDEX-v1.2.7-android-arm64-SHA256SUMS.txt"
    Set-Content -Path $ShaFile -Value "$ApkHash  VERIDEX-v1.2.7-android-arm64.apk" -Encoding ASCII

    Write-Host "=== ANDROID RELEASE BUILD READY ===" -ForegroundColor Green
    Write-Host "APK: $ApkDest ($ApkSizeMB MB)"
    Write-Host "SHA256: $ApkHash"
} finally {
    if ($SubstDrive) {
        & subst $SubstDrive /D | Out-Null
        Write-Host "Unmapped temporary drive $SubstDrive" -ForegroundColor DarkCyan
    }
}
