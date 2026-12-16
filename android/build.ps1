param(
    [switch]$Install,
    [string]$Device = ""
)

# Builds the ForwardClash Sync companion APK with the Android SDK directly
# (aapt2 + javac + d8 + zipalign + apksigner), so no Gradle is required.

$ErrorActionPreference = 'Stop'

$root = Split-Path -Parent $MyInvocation.MyCommand.Path
$sdk = $env:ANDROID_HOME
if (-not $sdk) { $sdk = $env:ANDROID_SDK_ROOT }
if (-not $sdk -or -not (Test-Path $sdk)) {
    foreach ($candidate in @('E:\Development\AndroidSDK', 'C:\Android\android-sdk', (Join-Path $env:LOCALAPPDATA 'Android\Sdk'))) {
        if (Test-Path $candidate) { $sdk = $candidate; break }
    }
}
if (-not $sdk -or -not (Test-Path $sdk)) { throw "Android SDK not found. Set ANDROID_HOME." }

$buildTools = Join-Path $sdk 'build-tools/35.0.0'
$androidJar = Join-Path $sdk 'platforms/android-35/android.jar'
foreach ($required in @($androidJar) + @('aapt2.exe', 'd8.bat', 'zipalign.exe', 'apksigner.bat')) {
    $file = if ([IO.Path]::IsPathRooted($required)) { $required } else { Join-Path $buildTools $required }
    if (-not (Test-Path -LiteralPath $file -PathType Leaf)) {
        throw "Missing $file. Install platforms;android-35 and build-tools;35.0.0 with sdkmanager."
    }
}

$out = Join-Path $root 'build'
$gen = Join-Path $out 'gen'
$classes = Join-Path $out 'classes'
$dex = Join-Path $out 'dex'
$unsigned = Join-Path $out 'app-unsigned.apk'
$aligned = Join-Path $out 'app-aligned.apk'
$final = Join-Path $out 'ForwardClashSync.apk'

Write-Host "SDK      : $sdk"
Write-Host "Tools    : 35.0.0"
Write-Host "Platform : android-35"

Remove-Item $out -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force $out, $gen, $classes, $dex | Out-Null

# 1. Compile resources and link them into a base APK.
& (Join-Path $buildTools 'aapt2.exe') compile --dir (Join-Path $root 'res') -o (Join-Path $out 'res.zip')
if ($LASTEXITCODE) { throw 'aapt2 compile failed' }

& (Join-Path $buildTools 'aapt2.exe') link `
    -o $unsigned `
    -I $androidJar `
    --manifest (Join-Path $root 'AndroidManifest.xml') `
    --java $gen `
    --min-sdk-version 29 `
    --target-sdk-version 33 `
    --version-code 12 `
    --version-name '0.6.0' `
    (Join-Path $out 'res.zip')
if ($LASTEXITCODE) { throw 'aapt2 link failed' }

# 2. Compile Java against the platform stubs.
$sources = @()
$sources += Get-ChildItem -Recurse -Filter *.java (Join-Path $root 'src') | ForEach-Object FullName
$sources += Get-ChildItem -Recurse -Filter *.java $gen | ForEach-Object FullName

# Windows PowerShell 5.1 turns native stderr into an error record, which would
# stop this script on harmless deprecation notes before the exit code below is
# checked. Keep the notes quiet on success and only print them on failure.
$previousPreference = $ErrorActionPreference
$ErrorActionPreference = 'Continue'
$javacOutput = & javac -encoding UTF-8 -source 8 -target 8 -Xlint:-options -classpath $androidJar -d $classes @sources 2>&1
$javacExit = $LASTEXITCODE
$ErrorActionPreference = $previousPreference
if ($javacExit) {
    $javacOutput | ForEach-Object { Write-Host $_ }
    throw 'javac failed'
}

# 3. Turn the classes into dex and add it to the APK.
$classFiles = Get-ChildItem -Recurse -Filter *.class $classes | ForEach-Object FullName
$classFiles | Set-Content (Join-Path $out 'classes.txt')
& (Join-Path $buildTools 'd8.bat') --lib $androidJar --min-api 29 --output $dex @classFiles
if ($LASTEXITCODE) { throw 'd8 failed' }

Add-Type -AssemblyName System.IO.Compression
Add-Type -AssemblyName System.IO.Compression.FileSystem
$zip = [System.IO.Compression.ZipFile]::Open($unsigned, 'Update')
[System.IO.Compression.ZipFileExtensions]::CreateEntryFromFile(
    $zip, (Join-Path $dex 'classes.dex'), 'classes.dex') | Out-Null
$zip.Dispose()

# 4. Align and sign with the checked-in debug key, so every build (local or
#    CI) has the same signature and updates install over each other.
& (Join-Path $buildTools 'zipalign.exe') -f -p 4 $unsigned $aligned
if ($LASTEXITCODE) { throw 'zipalign failed' }

$keystore = Join-Path $root 'debug.keystore'
if (-not (Test-Path $keystore)) {
    & keytool -genkeypair -keystore $keystore -storepass android -keypass android `
        -alias androiddebugkey -dname 'CN=Android Debug,O=Android,C=US' `
        -keyalg RSA -keysize 2048 -validity 10000 -noprompt 2>&1 | Out-Null
    if ($LASTEXITCODE) { throw 'keytool failed' }
}

& (Join-Path $buildTools 'apksigner.bat') sign `
    --ks $keystore --ks-pass pass:android --key-pass pass:android `
    --out $final $aligned
if ($LASTEXITCODE) { throw 'apksigner failed' }

$hash = (Get-FileHash $final -Algorithm SHA256).Hash.ToLower()
Write-Host ""
Write-Host "APK     : $final"
Write-Host "SHA-256 : $hash"

if ($Install) {
    if ($Device) {
        & adb -s $Device install -r $final
    } else {
        & adb install -r $final
    }
    if ($LASTEXITCODE) { throw 'adb install failed' }
}

exit 0
