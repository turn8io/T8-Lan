<#
    release-signed.ps1 - ondertekende release-build van T8-Lan (Azure Trusted Signing).

    Stappen:
      1. `tauri build`                -> T8-Lan.exe en T8-Lan-hulp.exe + gegenereerde NSIS-script
      1b. geheimencontrole.py: weigert als er iets in zit dat niet openbaar hoort
      2. beide programma's ondertekenen (het hulpdeel werkt alleen voor een getekend T8-Lan)
      3. NSIS opnieuw draaien met de getekende programma's en een `!uninstfinalize` die de
         uninstaller ondertekent
      4. de installer ondertekenen en als T8-Lan-v<major.minor>-setup.exe neerzetten
      5. alle handtekeningen controleren

    Waarom niet Tauri's `bundle.windows.signCommand`: die hook faalt in onze opzet
    ("program not found" bij het spawnen), dit script doet exact hetzelfde expliciet.

    Vereist: het Signing-pakket in ..\Signing (lokaal, niet in git) en een geldige
    `az login` bij de organisatie van het certificaat.

    Gebruik:  .\scripts\release-signed.ps1 [-SkipBuild] [-Notes "wijzigingen"]
#>
param([switch] $SkipBuild, [string] $Notes)
# 'Continue' i.p.v. 'Stop': native tools (node/tauri, signtool, makensis) schrijven
# voortgang naar stderr, wat PowerShell 5.1 anders als terminerende fout ziet. Fouten
# vangen we expliciet op via $LASTEXITCODE.
$ErrorActionPreference = 'Continue'
$root = Split-Path $PSScriptRoot -Parent
$sign = Join-Path $PSScriptRoot 'sign.cmd'
foreach ($dir in 'C:\Program Files\Microsoft SDKs\Azure\CLI2\wbin',
                 'C:\Program Files (x86)\Microsoft SDKs\Azure\CLI2\wbin') {
    if ((Test-Path $dir) -and ($env:PATH -notlike "*$dir*")) { $env:PATH = "$dir;$env:PATH" }
}

Set-Location $root
# Een uitgave komt geheel uit de vastgelegde versie, ook het venster (Adviseur 28-12). .release wijzigt dit script zelf.
$dirty = @(git status --porcelain -- . ':!.release')
if ($LASTEXITCODE -ne 0) { throw 'git status faalde' }
if ($dirty) { throw "de werkmap is niet gelijk aan de vastgelegde versie: $($dirty -join ', ')" }
$commit = git rev-parse HEAD
$builtFrom = Join-Path $root 'src-tauri\target\release\gebouwd-uit.txt'
if ($SkipBuild -and (Get-Content $builtFrom -ErrorAction SilentlyContinue) -ne $commit) { throw 'de bouw die er staat is niet van deze versie; draai zonder -SkipBuild' }
if (-not $SkipBuild) {
    Remove-Item $builtFrom, (Join-Path $root 'dist') -Recurse -Force -ErrorAction SilentlyContinue
    Write-Host '== 1. tauri build (ongetekend) =='
    # Laat de map van het Windows-account weg uit de exe.
    $env:RUSTFLAGS = "--remap-path-prefix=$env:USERPROFILE\.cargo=cargo"
    npx tauri build
    if ($LASTEXITCODE -ne 0) { throw "tauri build faalde ($LASTEXITCODE)" }
    Set-Content $builtFrom $commit
}

$exes = 'T8-Lan.exe', 'T8-Lan-hulp.exe' | ForEach-Object { Join-Path $root "src-tauri\target\release\$_" }
# Voor het inpakken, want in de installer zelf is niets meer te lezen. `dist` gaat apart mee: de exe bevat
# het scherm alleen ingepakt.
Write-Host '== 1b. staat er niets in dat niet openbaar hoort? =='
python (Join-Path $PSScriptRoot 'geheimencontrole.py') @exes (Join-Path $root 'dist') (Join-Path $root 'src-tauri\installer') (Join-Path $root 'src-tauri\icons\icon.ico')
if ($LASTEXITCODE -ne 0) { throw 'niet openbaar materiaal gevonden (of niet te controleren): er wordt niets getekend' }

Write-Host '== 2. programma''s ondertekenen =='
foreach ($exe in $exes) {
    & $sign $exe
    if ($LASTEXITCODE -ne 0) { throw "ondertekenen faalde: $exe" }
}

Write-Host '== 3. NSIS opnieuw inpakken met getekende exe + getekende uninstaller =='
$nsiDir = Join-Path $root 'src-tauri\target\release\nsis\x64'
$nsi = Get-Content (Join-Path $nsiDir 'installer.nsi') -Raw
# De template zet `!uninstfinalize` achter een `!if "${UNINSTALLERSIGNCOMMAND}" != ""`;
# aanhalingstekens in die define breken de !if. Daarom vervangen we het hele blok door
# een directe !uninstfinalize (NSIS vult %1 met het pad van de uninstaller).
$uninstCmd = '{0} "%1"' -f $sign   # pad zonder spaties; alleen %1 gequote
$pattern = '!if "\$\{UNINSTALLERSIGNCOMMAND\}" != ""\s*!uninstfinalize ''\$\{UNINSTALLERSIGNCOMMAND\}''\s*!endif'
if ($nsi -notmatch $pattern) { throw 'uninstfinalize-blok niet gevonden in installer.nsi' }
$nsi = [regex]::Replace($nsi, $pattern, "!uninstfinalize '$uninstCmd'")
$signedNsi = Join-Path $nsiDir 'installer-signed.nsi'
Set-Content $signedNsi $nsi -Encoding UTF8
$makensis = Join-Path $env:LOCALAPPDATA 'tauri\NSIS\makensis.exe'
if (-not (Test-Path $makensis)) { throw "makensis niet gevonden: $makensis (draai eerst tauri build)" }
Push-Location $nsiDir
try {
    & $makensis /V2 $signedNsi
    if ($LASTEXITCODE -ne 0) { throw "makensis faalde ($LASTEXITCODE)" }
} finally { Pop-Location }

Write-Host '== 4. installer ondertekenen =='
$conf = Get-Content (Join-Path $root 'src-tauri\tauri.conf.json') -Raw | ConvertFrom-Json
$mm = ($conf.version -split '\.')[0..1] -join '.'
$outDir = Join-Path $root 'src-tauri\target\release\bundle\nsis'
New-Item $outDir -ItemType Directory -Force | Out-Null
$setup = Join-Path $outDir "T8-Lan-v$mm-setup.exe"
Copy-Item (Join-Path $nsiDir 'nsis-output.exe') $setup -Force
# De Microsoft-timestampserver geeft af en toe een tijdelijke fout; een paar keer proberen.
$signed = $false
foreach ($attempt in 1..3) {
    & $sign $setup
    if ($LASTEXITCODE -eq 0) { $signed = $true; break }
    Write-Host "ondertekenen van de installer faalde (poging $attempt), opnieuw over 15 s..."
    Start-Sleep -Seconds 15
}
if (-not $signed) { throw 'ondertekenen van de installer faalde' }

Write-Host '== 5. controle =='
foreach ($f in $exes + $setup) {
    $s = Get-AuthenticodeSignature $f
    '{0,-24} {1,-10} {2}' -f (Split-Path $f -Leaf), $s.Status, $s.SignerCertificate.Subject
    if ($s.Status -ne 'Valid') { throw "handtekening ongeldig: $f" }
}

# Afspraak (skill release-map): de getekende installer staat als enige exe in .release,
# met RELEASE.txt erbij (nieuwste blok bovenaan). VÃ³Ã³r het publiceren.
Write-Host '== 6. .release vullen =='
$releaseDir = Join-Path $root '.release'
New-Item $releaseDir -ItemType Directory -Force | Out-Null
Get-ChildItem $releaseDir -Filter '*.exe' | Remove-Item -Force
Copy-Item $setup $releaseDir -Force
$sha = (Get-FileHash $setup -Algorithm SHA256).Hash.ToLower()
$releaseTxt = Join-Path $releaseDir 'RELEASE.txt'
if (-not $Notes) { $Notes = "Versie $($conf.version)" }
$entry = @(
    "Gebouwd:    $(Get-Date -Format 'yyyy-MM-dd HH:mm') (lokale tijd)"
    "Versie:     $($conf.version)"
    "Bestand:    $(Split-Path $setup -Leaf)"
    "SHA-256:    $sha"
    "Getekend:   Turn8.io BV (Azure Trusted Signing)"
    "Wijzigingen: $Notes"
    ''
) -join "`r`n"
$previous = if (Test-Path $releaseTxt) { Get-Content $releaseTxt -Raw } else { '' }
[IO.File]::WriteAllText($releaseTxt, $entry + "`r`n" + $previous, (New-Object Text.UTF8Encoding $false))
Write-Host "Klaar: $setup"
