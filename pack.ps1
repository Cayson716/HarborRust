# Builds the setup file people download, and the same program under the name running copies update themselves with.
#   .\pack.ps1 -Version 0.2.0 -Repo owner/name
param([Parameter(Mandatory)][ValidatePattern('^\d+\.\d+\.\d+$')][string]$Version, [string]$Repo = '', [string]$Out = '')
if (!$Out) { $Out = Join-Path $PSScriptRoot 'dist' }      # not a default above: Windows PowerShell doesn't know the script's folder there yet
$env:HARBOR_VERSION = $Version; $env:HARBOR_REPO = $Repo
# keeps the builder's own folder names out of the program
$flags = @("'--remap-path-prefix=$HOME=home'", "'--remap-path-prefix=$PSScriptRoot=harbor'") -join ','
$conf = Join-Path ([IO.Path]::GetTempPath()) "harbor-pack-$PID.toml"; [IO.File]::WriteAllText($conf, "[target.x86_64-pc-windows-msvc]`nrustflags = [$flags]`n")
Push-Location $PSScriptRoot
try { cargo +stable-x86_64-pc-windows-msvc build --release --locked --message-format short --config $conf; if ($LASTEXITCODE -ne 0) { throw 'Build failed' } } finally { Pop-Location; Remove-Item $conf, Env:HARBOR_VERSION, Env:HARBOR_REPO -ErrorAction SilentlyContinue }
New-Item -ItemType Directory -Force $Out | Out-Null; $file = Join-Path $Out 'HarborRust-win-x64.exe'
Copy-Item "$PSScriptRoot\target\x86_64-pc-windows-msvc\release\HarborRust.exe" $file -Force
Copy-Item $file (Join-Path $Out 'HarborRust-Setup.exe') -Force      # its name is what makes it open as an installer
foreach ($f in $file, (Join-Path $Out 'HarborRust-Setup.exe')) { "{0}  {1:N1} MB  sha256:{2}" -f $f, ((Get-Item $f).Length / 1MB), (Get-FileHash $f -Algorithm SHA256).Hash.ToLower() }
