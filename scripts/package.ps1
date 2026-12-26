param(
    [ValidateSet("windows-x64","linux-x64")][string]$Platform = "windows-x64",
    [string]$Binary
)
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$target = Join-Path $root "target/packages"
$executable = if ($Platform -eq "windows-x64") {"aio-rpc.exe"} else {"aio-rpc"}
if (!$Binary) { $Binary = Join-Path $root "target/release/$executable" }
$stage = Join-Path $target ([guid]::NewGuid().ToString())
New-Item -ItemType Directory -Path $stage | Out-Null
Copy-Item -LiteralPath $Binary -Destination (Join-Path $stage $executable)
foreach ($name in @("README.md","config.example.toml","integrations")) {
    Copy-Item -LiteralPath (Join-Path $root $name) -Destination $stage -Recurse
}
$extensions = Join-Path $stage "extension/.output"
New-Item -ItemType Directory -Path $extensions | Out-Null
foreach ($name in @("chrome-mv3","firefox-mv3")) {
    Copy-Item -LiteralPath (Join-Path $root "extension/.output/$name") -Destination $extensions -Recurse
}
$archive = Join-Path $target "AIO-RPC-$Platform.zip"
[System.IO.Compression.ZipFile]::CreateFromDirectory($stage,"$stage.zip")
Copy-Item -LiteralPath "$stage.zip" -Destination $archive -Force
$zip = [System.IO.Compression.ZipFile]::OpenRead($archive)
try {
    foreach ($expected in @($executable, "README.md", "config.example.toml", "integrations/hook.mjs", "extension/.output/chrome-mv3/manifest.json","extension/.output/firefox-mv3/manifest.json")) {
        if (!$zip.GetEntry($expected)) { throw "Missing $expected" }
    }
} finally { $zip.Dispose() }
Get-Item -LiteralPath $archive | Select-Object FullName,Length
