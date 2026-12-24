# Run from the repository root after cargo build --release --locked.
param([Parameter(Mandatory)][ValidatePattern('^v\d+\.\d+\.\d+$')][string]$Tag)
$ErrorActionPreference = 'Stop'
$exe = Get-Item -LiteralPath 'target/release/LineSum.exe'
if ("v$($exe.VersionInfo.ProductVersion)" -cne $Tag) {
    throw "Expected $Tag, got $($exe.VersionInfo.ProductVersion)"
}
$icon = Get-ChildItem 'target/release/build/linesum-*/out/LineSum.ico' |
    Sort-Object LastWriteTime -Descending | Select-Object -First 1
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
