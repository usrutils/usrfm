# SPDX-FileCopyrightText: 2026 Arne K.
# SPDX-License-Identifier: EUPL-1.2
#
# Takes pictures of the installer and of usrfm on a build machine, because nobody looks at it. Then it
# checks that the installer cleans up behind itself.
#
# Usage: pictures.ps1 -Dist FOLDER -Out FOLDER

param([string]$Dist, [string]$Out)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
New-Item -ItemType Directory -Force $Out | Out-Null
$Out = (Resolve-Path $Out).Path

function Save-Screen([string]$Name) {
    $area = [System.Windows.Forms.SystemInformation]::VirtualScreen
    $image = New-Object System.Drawing.Bitmap $area.Width, $area.Height
    $canvas = [System.Drawing.Graphics]::FromImage($image)
    $canvas.CopyFromScreen($area.Location, [System.Drawing.Point]::Empty, $area.Size)
    $image.Save((Join-Path $Out "$Name.png"))
    $canvas.Dispose()
    $image.Dispose()
}

(New-Object -ComObject Shell.Application).MinimizeAll()
$setup = (Get-Item "$Dist\*-setup.exe").FullName

# Through the pages with the Enter key.
$program = Start-Process $setup -ArgumentList '/LANG=en', '/CURRENTUSER' -PassThru
Start-Sleep 6
Save-Screen 'setup-1'
foreach ($page in 2, 3) {
    [System.Windows.Forms.SendKeys]::SendWait('{ENTER}')
    Start-Sleep 3
    Save-Screen "setup-$page"
}
Start-Sleep 15
Save-Screen 'setup-4'
Get-Process | Where-Object { $_.ProcessName -like 'usrfm*' } | Stop-Process -Force -ErrorAction SilentlyContinue
Start-Sleep 2

$log = Join-Path $Out 'setup.log'
Start-Process $setup -ArgumentList '/VERYSILENT', '/SUPPRESSMSGBOXES', '/CURRENTUSER', "/LOG=`"$log`"" -Wait
$folder = Join-Path $env:LOCALAPPDATA 'Programs\usrfm'
$path = [Environment]::GetEnvironmentVariable('Path', 'User')
if ($path -notlike "*$folder*") { Write-Error 'The folder is not in PATH.' -ErrorAction Continue }
(Get-Item "$folder\usrfm.exe").VersionInfo | Format-List | Out-File (Join-Path $Out 'version.txt')
Get-ItemProperty 'HKCU:\Software\Classes\Directory\shell\usrfm\command' | Out-File -Append (Join-Path $Out 'version.txt')

foreach ($page in $env:USERPROFILE, '--settings') {
    $name = Split-Path -Leaf $page
    $program = Start-Process "$folder\usrfm.exe" -ArgumentList $page -PassThru -RedirectStandardError (Join-Path $Out "log-$name.txt")
    Start-Sleep 10
    Save-Screen "usrfm-$name"
    if ($program.HasExited) { Write-Error "usrfm has ended with $($program.ExitCode)." -ErrorAction Continue }
    else { $program | Stop-Process -Force }
}
$crashes = Join-Path $env:LOCALAPPDATA 'usrutils\usrfm\crashes'
if (Test-Path $crashes) { Copy-Item "$crashes\*" $Out }

Start-Process "$folder\unins000.exe" -ArgumentList '/VERYSILENT', '/SUPPRESSMSGBOXES' -Wait
Start-Sleep 5
if (Test-Path $folder) { Write-Error 'The folder is still there.' -ErrorAction Continue }
if ([Environment]::GetEnvironmentVariable('Path', 'User') -like "*$folder*") { Write-Error 'The folder is still in PATH.' -ErrorAction Continue }
