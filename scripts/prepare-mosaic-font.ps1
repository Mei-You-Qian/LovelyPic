# Optional local build input, also used by the Windows release job.
# Keep the original font in the ignored target directory, never in the source tree.
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$out = Join-Path $root 'target\mosaic-font'
$null = New-Item -ItemType Directory -Force -Path $out
$font = Join-Path $out 'MiSans-Medium.ttf'
$expected = '93528275EE67039C1DAEB2EF700625BCF72ABAB2D3F97E1B6AFAE6273B579FC1'
if (!(Test-Path -LiteralPath $font) -or (Get-FileHash -LiteralPath $font).Hash -ne $expected) {
    $zip = Join-Path $out 'MiSans.zip'
    $archiveHash = '38BDEC9525024EE9CE1EE56EBC5A32A37EFAECF86B385EC3DA71898708DAD7F6'
    if (!(Test-Path -LiteralPath $zip) -or (Get-FileHash -LiteralPath $zip).Hash -ne $archiveHash) {
        curl.exe -fsSL --retry 3 --max-time 160 'https://cdn.cnbj1.fds.api.mi-img.com/vipmlmodel/font/MiSans/MiSans.zip' -o $zip
        if ($LASTEXITCODE -ne 0 -or (Get-FileHash -LiteralPath $zip).Hash -ne $archiveHash) {
            throw 'Could not verify the MiSans archive.'
        }
    }
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $archive = [System.IO.Compression.ZipFile]::OpenRead($zip)
    try {
        $entries = @($archive.Entries | Where-Object Name -eq 'MiSans-Medium.ttf')
        if ($entries.Count -ne 1) { throw 'Unexpected font archive layout.' }
        [System.IO.Compression.ZipFileExtensions]::ExtractToFile($entries[0], $font, $true)
    } finally {
        $archive.Dispose()
    }
    if ((Get-FileHash -LiteralPath $font).Hash -ne $expected) { throw 'Unexpected MiSans font.' }
}
$env:MISANS_TTF = $font
if ($env:GITHUB_ENV) { "MISANS_TTF=$font" | Out-File -LiteralPath $env:GITHUB_ENV -Encoding utf8 -Append }
