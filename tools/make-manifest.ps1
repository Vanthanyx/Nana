param(
    [Parameter(Mandatory)][string]$BuildDir,
    [Parameter(Mandatory)][string]$Version,
    [Parameter(Mandatory)][string]$Repo,
    [string]$Exe = "BananaSandwich.exe",
    [string]$OutDir
)
$ErrorActionPreference = "Stop"

$root = (Resolve-Path $BuildDir).Path.TrimEnd('\')
if (-not $OutDir) { $OutDir = "$root-release-v$Version" }
if (Test-Path $OutDir) { throw "$OutDir already exists. Delete it or pass -OutDir." }
New-Item -ItemType Directory $OutDir | Out-Null

$files = @(Get-ChildItem $root -Recurse -File | ForEach-Object {
    $rel = $_.FullName.Substring($root.Length + 1) -replace '\\', '/'
    $asset = $rel -replace '[/ ]', '.'
    Copy-Item $_.FullName (Join-Path $OutDir $asset)
    [ordered]@{
        path   = $rel
        size   = $_.Length
        sha256 = (Get-FileHash $_.FullName -Algorithm SHA256).Hash.ToLower()
        url    = "https://github.com/$Repo/releases/download/v$Version/$([uri]::EscapeDataString($asset))"
    }
})

if (-not ($files | Where-Object { $_.path -eq $Exe })) {
    throw "$Exe was not found in $root. Pass -Exe with the game's file name."
}
$assets = $files | ForEach-Object { $_.url.Split('/')[-1] }
if (($assets | Sort-Object -Unique).Count -ne $assets.Count) {
    throw "Two files map to the same release asset name. Rename one of them."
}

$manifest = [ordered]@{ version = $Version; exe = $Exe; files = $files }
[IO.File]::WriteAllText((Join-Path (Resolve-Path $OutDir) "manifest.json"), ($manifest | ConvertTo-Json -Depth 4))

Write-Host "Ready: $OutDir"
Write-Host "Create a release tagged v$Version in $Repo and upload every file in that folder."
