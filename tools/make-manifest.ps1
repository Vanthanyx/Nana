param(
    [Parameter(Mandatory)][string]$PackDir,
    [Parameter(Mandatory)][string]$Version,
    [Parameter(Mandatory)][string]$Minecraft,
    [Parameter(Mandatory)][string]$Fabric,
    [string]$ServerName = "BananaSandwich",
    [string]$ServerAddress = "bananasandwich.us",
    [string]$Repo = "Vanthanyx/Nana-Releases",
    [string]$OutDir,
    [switch]$SkipModrinth
)
$ErrorActionPreference = "Stop"

$root = (Resolve-Path $PackDir).Path.TrimEnd('\')
$sources = @()
foreach ($folder in @("mods", "resourcepacks", "shaderpacks")) {
    $dir = Join-Path $root $folder
    if (-not (Test-Path $dir -PathType Container)) { continue }
    $sources += @(Get-ChildItem $dir -Recurse -File | Where-Object { $_.Name -notmatch '\.(part|tmp|disabled)$' } | ForEach-Object {
        $rel = $_.FullName.Substring($root.Length + 1) -replace '\\', '/'
        [pscustomobject]@{ File = $_; Rel = $rel; Asset = $rel -replace '[^A-Za-z0-9._-]', '.'; Url = $null; Sha256 = $null; Sha1 = $null }
    })
}
if ($sources.Count -eq 0) { throw "No files found in mods, resourcepacks or shaderpacks under $root" }
if (-not $OutDir) { $OutDir = "$root-release-v$Version" }

foreach ($s in $sources) {
    $s.Sha256 = (Get-FileHash $s.File.FullName -Algorithm SHA256).Hash.ToLower()
    $s.Sha1 = (Get-FileHash $s.File.FullName -Algorithm SHA1).Hash.ToLower()
}

if (-not $SkipModrinth) {
    [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
    $body = ConvertTo-Json -Compress -InputObject ([ordered]@{ hashes = @($sources | ForEach-Object { $_.Sha1 }); algorithm = "sha1" })
    try {
        $found = Invoke-RestMethod -Method Post -Uri "https://api.modrinth.com/v2/version_files" -Body $body -ContentType "application/json" -UserAgent "Vanthanyx/Nana-Releases (make-manifest)"
    } catch {
        throw "The Modrinth lookup failed: $($_.Exception.Message). Check your connection or pass -SkipModrinth to upload everything."
    }
    foreach ($s in $sources) {
        $prop = $found.PSObject.Properties[$s.Sha1]
        if (-not $prop) { continue }
        foreach ($f in @($prop.Value.files)) {
            if ($f.hashes.sha1 -eq $s.Sha1 -and $f.url -like "https://cdn.modrinth.com/*") {
                $s.Url = $f.url
                break
            }
        }
    }
}

$uploads = @($sources | Where-Object { -not $_.Url })
$dupes = @($uploads | Group-Object Asset | Where-Object Count -gt 1)
if ($dupes.Count -gt 0) {
    $clash = ($dupes | ForEach-Object { $_.Group | ForEach-Object { $_.Rel } }) -join ", "
    throw "These files map to the same release asset name: $clash. Rename one."
}
if (Test-Path $OutDir) { throw "$OutDir already exists. Delete it or pass -OutDir." }

New-Item -ItemType Directory $OutDir | Out-Null
foreach ($u in $uploads) {
    Copy-Item $u.File.FullName (Join-Path $OutDir $u.Asset)
    $u.Url = "https://github.com/$Repo/releases/download/v$Version/$([uri]::EscapeDataString($u.Asset))"
}

$files = @($sources | ForEach-Object {
    [ordered]@{
        path   = $_.Rel
        size   = $_.File.Length
        sha256 = $_.Sha256
        url    = $_.Url
    }
})

$manifest = [ordered]@{
    version   = $Version
    minecraft = $Minecraft
    fabric    = $Fabric
    server    = [ordered]@{ name = $ServerName; address = $ServerAddress }
    files     = $files
}
$utf8 = New-Object System.Text.UTF8Encoding($false)
[IO.File]::WriteAllText((Join-Path (Resolve-Path $OutDir).Path "manifest.json"), ($manifest | ConvertTo-Json -Depth 6), $utf8)

Write-Host "Files from Modrinth: $($sources.Count - $uploads.Count)"
Write-Host "Files to upload: $($uploads.Count)"
Write-Host "Ready: $OutDir"
Write-Host "Create a release tagged v$Version in $Repo, upload every file in that folder, and keep 'Set as the latest release' checked."
