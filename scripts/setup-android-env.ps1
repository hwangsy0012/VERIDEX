# Provisions an isolated, repo-local Android build toolchain inside .android-env/
# Installs: OpenJDK 17, Android cmdline-tools, SDK platform-tools, android-35, build-tools 35.0.0,
#           NDK 27.2.12479018, Gradle 8.11.1, Rust target aarch64-linux-android, and release keystore.
$ErrorActionPreference = "Stop"

$RepoRoot = Split-Path -Parent $PSScriptRoot
$EnvRoot = Join-Path $RepoRoot ".android-env"
$DlDir = Join-Path $EnvRoot "downloads"
$JdkDir = Join-Path $EnvRoot "jdk-17"
$SdkDir = Join-Path $EnvRoot "sdk"
$CmdlineLatest = Join-Path $SdkDir "cmdline-tools\latest"
$GradleDir = Join-Path $EnvRoot "gradle-8.11.1"
$GradleHome = Join-Path $EnvRoot "gradle-home"
$KeystorePath = Join-Path $EnvRoot "veridex-release.jks"
$KeystorePropsPath = Join-Path $EnvRoot "keystore.properties"

New-Item -ItemType Directory -Force -Path $EnvRoot, $DlDir, $SdkDir, $GradleHome | Out-Null

function Download-File {
    param([string]$Url, [string]$OutFile)
    if ((Test-Path $OutFile) -and (Get-Item $OutFile).Length -gt 1024) {
        Write-Host "  [cached] $(Split-Path -Leaf $OutFile)"
        return
    }
    Write-Host "  [download] $Url"
    & curl.exe -fL --retry 3 --retry-delay 2 -o $OutFile $Url
    if ($LASTEXITCODE -ne 0) { throw "Failed to download $Url" }
}

Write-Host "[1/6] Checking OpenJDK 17..."
if (-not (Test-Path (Join-Path $JdkDir "bin\java.exe"))) {
    $jdkZip = Join-Path $DlDir "temurin-jdk17-win-x64.zip"
    Download-File "https://api.adoptium.net/v3/binary/latest/17/ga/windows/x64/jdk/hotspot/normal/eclipse" $jdkZip
    $tmpJdk = Join-Path $EnvRoot "tmp_jdk"
    if (Test-Path $tmpJdk) { Remove-Item -Recurse -Force $tmpJdk }
    Expand-Archive -Path $jdkZip -DestinationPath $tmpJdk -Force
    $extracted = Get-ChildItem -Path $tmpJdk -Directory | Select-Object -First 1
    if (-not $extracted) { throw "JDK zip extraction failed" }
    if (Test-Path $JdkDir) { Remove-Item -Recurse -Force $JdkDir }
    Move-Item -Path $extracted.FullName -Destination $JdkDir
    Remove-Item -Recurse -Force $tmpJdk
}
Write-Host "  -> JAVA_HOME=$JdkDir"

Write-Host "[2/6] Checking Android command-line tools..."
if (-not (Test-Path (Join-Path $CmdlineLatest "bin\sdkmanager.bat"))) {
    $cmdZip = Join-Path $DlDir "commandlinetools-win-11076708_latest.zip"
    Download-File "https://dl.google.com/android/repository/commandlinetools-win-11076708_latest.zip" $cmdZip
    $tmpCmd = Join-Path $EnvRoot "tmp_cmd"
    if (Test-Path $tmpCmd) { Remove-Item -Recurse -Force $tmpCmd }
    Expand-Archive -Path $cmdZip -DestinationPath $tmpCmd -Force
    New-Item -ItemType Directory -Force -Path (Join-Path $SdkDir "cmdline-tools") | Out-Null
    if (Test-Path $CmdlineLatest) { Remove-Item -Recurse -Force $CmdlineLatest }
    Move-Item -Path (Join-Path $tmpCmd "cmdline-tools") -Destination $CmdlineLatest
    Remove-Item -Recurse -Force $tmpCmd
}
Write-Host "  -> cmdline-tools=$CmdlineLatest"

Write-Host "[3/6] Checking Gradle 8.11.1..."
if (-not (Test-Path (Join-Path $GradleDir "bin\gradle.bat"))) {
    $grZip = Join-Path $DlDir "gradle-8.11.1-bin.zip"
    Download-File "https://services.gradle.org/distributions/gradle-8.11.1-bin.zip" $grZip
    $tmpGr = Join-Path $EnvRoot "tmp_gr"
    if (Test-Path $tmpGr) { Remove-Item -Recurse -Force $tmpGr }
    Expand-Archive -Path $grZip -DestinationPath $tmpGr -Force
    $extractedGr = Get-ChildItem -Path $tmpGr -Directory | Select-Object -First 1
    if (-not $extractedGr) { throw "Gradle zip extraction failed" }
    if (Test-Path $GradleDir) { Remove-Item -Recurse -Force $GradleDir }
    Move-Item -Path $extractedGr.FullName -Destination $GradleDir
    Remove-Item -Recurse -Force $tmpGr
}
Write-Host "  -> GRADLE_HOME=$GradleDir"

$env:JAVA_HOME = $JdkDir
$env:ANDROID_HOME = $SdkDir
$env:ANDROID_SDK_ROOT = $SdkDir
$env:GRADLE_USER_HOME = $GradleHome
$env:PATH = "$JdkDir\bin;$CmdlineLatest\bin;$SdkDir\platform-tools;$GradleDir\bin;$env:PATH"

Write-Host "[4/6] Installing Android SDK packages (platform-tools, android-35, build-tools;35.0.0, ndk;27.2.12479018)..."
$sdkmanager = Join-Path $CmdlineLatest "bin\sdkmanager.bat"
$licensesDir = Join-Path $SdkDir "licenses"
New-Item -ItemType Directory -Force -Path $licensesDir | Out-Null
# Feed 'y' responses to accept official Android SDK licenses non-interactively
$yesInput = (1..40 | ForEach-Object { "y" }) -join "`r`n"
$yesInput | & $sdkmanager --sdk_root="$SdkDir" --licenses | Out-Null
if ($LASTEXITCODE -ne 0) {
    Write-Warning "sdkmanager --licenses returned $LASTEXITCODE (continuing to install packages)"
}
& $sdkmanager --sdk_root="$SdkDir" "platform-tools" "platforms;android-35" "build-tools;35.0.0" "ndk;27.2.12479018"
if ($LASTEXITCODE -ne 0) { throw "sdkmanager install failed ($LASTEXITCODE)" }

Write-Host "[5/6] Adding Rust target aarch64-linux-android..."
& rustup target add aarch64-linux-android
if ($LASTEXITCODE -ne 0) { throw "rustup target add failed ($LASTEXITCODE)" }

Write-Host "[6/6] Checking local release signing keystore..."
if (-not (Test-Path $KeystorePath)) {
    $randBytes = New-Object byte[] 24
    [System.Security.Cryptography.RandomNumberGenerator]::Create().GetBytes($randBytes)
    $storePass = [Convert]::ToBase64String($randBytes) -replace '[+/=]', 'x'
    $alias = "veridex-release"
    & (Join-Path $JdkDir "bin\keytool.exe") -genkeypair -v `
        -keystore $KeystorePath `
        -storetype PKCS12 `
        -alias $alias `
        -keyalg RSA -keysize 2048 -validity 10000 `
        -storepass $storePass -keypass $storePass `
        -dname "CN=VERIDEX Mobile, O=VERIDEX, C=KR"
    if ($LASTEXITCODE -ne 0) { throw "keytool failed ($LASTEXITCODE)" }
    $propsContent = @(
        "storeFile=../.android-env/veridex-release.jks"
        "storePassword=$storePass"
        "keyAlias=$alias"
        "keyPassword=$storePass"
    ) -join "`n"
    [System.IO.File]::WriteAllText($KeystorePropsPath, $propsContent + "`n", [System.Text.UTF8Encoding]::new($false))
    Write-Host "  -> Generated local release keystore (excluded from Git): $KeystorePath"
} else {
    Write-Host "  -> Using existing local keystore: $KeystorePath"
}

Write-Host "=== VERIFYING TOOLCHAIN ==="
& (Join-Path $JdkDir "bin\java.exe") -version
& (Join-Path $GradleDir "bin\gradle.bat") --version | Select-String -Pattern "Gradle|JVM"
& $sdkmanager --sdk_root="$SdkDir" --list_installed
$ndkClang = Join-Path $SdkDir "ndk\27.2.12479018\toolchains\llvm\prebuilt\windows-x86_64\bin\aarch64-linux-android29-clang.cmd"
Write-Host ("NDK clang exists: {0} ({1})" -f (Test-Path $ndkClang), $ndkClang)
& rustup target list --installed
Write-Host "=== ANDROID ENV READY ==="
