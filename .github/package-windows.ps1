# Run from the repository root. Keep the build output tied to this exact invocation.
param(
    [Parameter(Mandatory)][ValidatePattern('^v\d+\.\d+\.\d+(-preview\.\d+)?$')][string]$Tag,
    # Local rebuilds may reuse the exact offline component from a validated package.
    [string]$SpeechWorker
)
$ErrorActionPreference = 'Stop'
# Nested crates and the sherpa-onnx build script resolve relative paths from
# different working directories. Keep both binaries in the same target tree.
$targetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'target' }
$env:CARGO_TARGET_DIR = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($targetDir)
$records = cargo build --bin LineSum --release --locked --message-format=json-render-diagnostics
if ($LASTEXITCODE -ne 0) { throw 'Windows build failed' }

# Do not guess Cargo's intermediate directory layout or select stale icons
# left behind by a different toolchain. The build script reports its OUT_DIR.
$exe = $null
$icon = $null
foreach ($line in $records) {
    if ($line -notmatch 'build-script-executed|LineSum\.exe') { continue }
    $record = ConvertFrom-Json -InputObject $line
    if ($record.reason -eq 'build-script-executed') {
        $candidate = Join-Path $record.out_dir 'LineSum.ico'
        if (Test-Path -LiteralPath $candidate -PathType Leaf) {
            $icon = Get-Item -LiteralPath $candidate
        }
    } elseif ($record.reason -eq 'compiler-artifact' -and $record.target.name -ceq 'LineSum' -and $record.executable) {
        $exe = Get-Item -LiteralPath $record.executable
    }
}
if (!$exe) { throw 'Missing LineSum executable' }
if ("v$($exe.VersionInfo.ProductVersion)" -cne $Tag) {
    throw "Expected $Tag, got $($exe.VersionInfo.ProductVersion)"
}
if (!$icon) { throw 'Missing LineSum application icon' }

if (!$SpeechWorker) {
    $records = cargo build --manifest-path speech-engine/Cargo.toml --bin LineSumSpeech --release --locked --message-format=json-render-diagnostics
    if ($LASTEXITCODE -ne 0) { throw 'Offline speech engine build failed' }
    foreach ($line in $records) {
        if ($line -notmatch 'LineSumSpeech\.exe') { continue }
        $record = ConvertFrom-Json -InputObject $line
        if ($record.reason -eq 'compiler-artifact' -and $record.target.name -ceq 'LineSumSpeech' -and $record.executable) {
            $SpeechWorker = $record.executable
        }
    }
}
if (!$SpeechWorker) { throw 'Missing offline speech engine' }
$worker = Get-Item -LiteralPath $SpeechWorker
if ($worker.Name -cne 'LineSumSpeech.exe' -or !$worker.Length) { throw 'Invalid speech worker' }

# Never include an autosaved notebook or an older archive from dist.
$files = @(
    $exe
    $icon
    Get-Item -LiteralPath (Join-Path $icon.DirectoryName 'LineSum-document.ico')
    Get-Item -LiteralPath 'README.zh-CN.md', 'LICENSE'
)
$components = @(
    $worker
    Get-Item -LiteralPath 'speech-engine/notices/sherpa-onnx.txt',
        'speech-engine/notices/onnxruntime.txt', 'speech-engine/notices/onnxruntime-thirdparty.txt'
)
$output = Join-Path $exe.DirectoryName "LineSum-$Tag-windows-x64.zip"
$archive = [System.IO.Compression.ZipArchive]::new([System.IO.File]::Create($output), 'Create')
try {
    foreach ($file in $files) {
        [void][System.IO.Compression.ZipFileExtensions]::CreateEntryFromFile(
            $archive, $file.FullName, $file.Name)
    }
    foreach ($file in $components) {
        [void][System.IO.Compression.ZipFileExtensions]::CreateEntryFromFile(
            $archive, $file.FullName, "speech/$($file.Name)")
    }
} finally {
    $archive.Dispose()
}
Get-FileHash -LiteralPath $exe.FullName, $output
