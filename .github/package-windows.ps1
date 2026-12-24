# Run from the repository root. Keep the build output tied to this exact invocation.
param([Parameter(Mandatory)][ValidatePattern('^v\d+\.\d+\.\d+$')][string]$Tag)
$ErrorActionPreference = 'Stop'
$records = cargo build --release --locked --message-format=json-render-diagnostics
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

# Never include an autosaved notebook or an older archive from dist.
$files = @(
    $exe
    $icon
    Get-Item -LiteralPath (Join-Path $icon.DirectoryName 'LineSum-document.ico')
    Get-Item -LiteralPath 'README.zh-CN.md', 'LICENSE'
)
$output = Join-Path $exe.DirectoryName "LineSum-$Tag-windows-x64.zip"
$archive = [System.IO.Compression.ZipArchive]::new([System.IO.File]::Create($output), 'Create')
try {
    foreach ($file in $files) {
        [void][System.IO.Compression.ZipFileExtensions]::CreateEntryFromFile(
            $archive, $file.FullName, $file.Name)
    }
} finally {
    $archive.Dispose()
}
Get-FileHash -LiteralPath $exe.FullName, $output
