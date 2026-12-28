# SPDX-FileCopyrightText: 2026 Arne K.
# SPDX-License-Identifier: EUPL-1.2
#
# Uses the mouse on a build machine to check what no unit test can: moving, maximizing and restoring
# the window, and dragging a file into Explorer and back into usrfm.
#
# Usage: window-test.ps1 -Program usrfm.exe -Out FOLDER

param([string]$Program, [string]$Out)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class Win {
    public struct Rect { public int Left, Top, Right, Bottom; }
    public struct Spot { public int X, Y; }
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr window, out Rect rect);
    [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr window, out Rect rect);
    [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr window, ref Spot spot);
    [DllImport("user32.dll")] public static extern bool IsZoomed(IntPtr window);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr window);
    [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr window, IntPtr after, int x, int y, int width, int height, uint flags);
    [DllImport("user32.dll")] public static extern void keybd_event(byte key, byte scan, uint flags, UIntPtr extra);
    [DllImport("user32.dll")] public static extern void mouse_event(uint flags, int x, int y, uint data, UIntPtr extra);
}
'@
New-Item -ItemType Directory -Force $Out | Out-Null
$Out = (Resolve-Path $Out).Path
$Program = (Resolve-Path $Program).Path
$failed = 0

function Save-Screen([string]$Name) {
    $area = [System.Windows.Forms.SystemInformation]::VirtualScreen
    $image = New-Object System.Drawing.Bitmap $area.Width, $area.Height
    $canvas = [System.Drawing.Graphics]::FromImage($image)
    $canvas.CopyFromScreen($area.Location, [System.Drawing.Point]::Empty, $area.Size)
    $image.Save((Join-Path $Out "$Name.png"))
    $canvas.Dispose()
    $image.Dispose()
}
function Test-That([string]$What, [bool]$Good) {
    if ($Good) { Write-Host "ok      $What" }
    else { Write-Host "FAILED  $What"; $script:failed++ }
    Save-Screen ("{0:00} {1}" -f ++$script:step, $What)
}
function Move-To([int]$X, [int]$Y) {
    $screen = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
    $across = [int][Math]::Ceiling($X * 65536 / $screen.Width)
    $down = [int][Math]::Ceiling($Y * 65536 / $screen.Height)
    [Win]::mouse_event(0x8001, $across, $down, 0, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 40
}
function Press { [Win]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 60 }
function Release { [Win]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 60 }
function Slide([int[]]$From, [int[]]$To) {
    foreach ($part in 1..15) {
        Move-To ($From[0] + ($To[0] - $From[0]) * $part / 15) ($From[1] + ($To[1] - $From[1]) * $part / 15)
    }
}
function Drag([int[]]$From, [int[]]$To) {
    Move-To $From[0] $From[1]
    Press
    Slide $From $To
    Start-Sleep -Milliseconds 300
    Release
    Start-Sleep 1
}
# A place inside the window. Negative numbers count from the right.
function Get-Place([int]$X, [int]$Y) {
    $size = New-Object Win+Rect
    [Win]::GetClientRect($window, [ref]$size) | Out-Null
    if ($X -lt 0) { $X += $size.Right }
    $spot = New-Object Win+Spot
    $spot.X = $X
    $spot.Y = $Y
    [Win]::ClientToScreen($window, [ref]$spot) | Out-Null
    $spot.X, $spot.Y
}
function Click([int[]]$At, [int]$Times = 1) {
    Move-To $At[0] $At[1]
    foreach ($time in 1..$Times) { Press; Release }
    Start-Sleep 1
}
function Get-Frame {
    $rect = New-Object Win+Rect
    [Win]::GetWindowRect($window, [ref]$rect) | Out-Null
    $rect
}
function Test-Near($One, $Other) {
    [Math]::Abs($One.Left - $Other.Left) -le 6 -and [Math]::Abs($One.Top - $Other.Top) -le 6 -and
    [Math]::Abs($One.Right - $Other.Right) -le 6 -and [Math]::Abs($One.Bottom - $Other.Bottom) -le 6
}

$base = Join-Path $env:TEMP "usrfm-window-test-$PID"
$from = Join-Path $base 'from'
$to = Join-Path $base 'to'
New-Item -ItemType Directory -Force "$from\inner", $to | Out-Null
Set-Content "$from\one.txt" 'one'
Set-Content "$from\three.txt" 'three'
Set-Content "$from\two.txt" 'two'

(New-Object -ComObject Shell.Application).MinimizeAll()
Start-Process explorer.exe $to
Start-Sleep 5
$explorer = (New-Object -ComObject Shell.Application).Windows() | Where-Object { $_.LocationURL -like '*usrfm-window-test*' } | Select-Object -First 1
[Win]::SetWindowPos([IntPtr]$explorer.HWND, [IntPtr]::Zero, 300, 0, 720, 700, 0) | Out-Null

# A debug build opens a console, and that covers Explorer. This is the place in the file that says so.
$bytes = [IO.File]::ReadAllBytes($Program)
$bytes[[BitConverter]::ToInt32($bytes, 0x3C) + 0x5C] = 2
$Program = Join-Path $base 'usrfm.exe'
[IO.File]::WriteAllBytes($Program, $bytes)

$process = Start-Process $Program -ArgumentList $from -PassThru -RedirectStandardError (Join-Path $Out 'window-log.txt')
Start-Sleep 10
$process.Refresh()
$window = $process.MainWindowHandle
[Win]::SetForegroundWindow($window) | Out-Null
[Win]::SetWindowPos([IntPtr]$explorer.HWND, [IntPtr]::Zero, 300, 0, 720, 700, 0) | Out-Null
[Win]::SetWindowPos($window, [IntPtr]::Zero, 10, 40, 740, 560, 0) | Out-Null
Start-Sleep 2
Save-Screen '00 start'

# Between the logo and the back button, and the middle one of the three buttons.
$bar = 190, 22
$maximize = -60, 22

$before = Get-Frame
$at = Get-Place @bar
Drag $at @(($at[0] + 60), ($at[1] + 50))
$after = Get-Frame
Write-Host "moved by $($after.Left - $before.Left), $($after.Top - $before.Top)"
Test-That 'the title bar moves the window' ([Math]::Abs($after.Left - $before.Left - 60) -le 8 -and [Math]::Abs($after.Top - $before.Top - 50) -le 8)

$before = Get-Frame
Click (Get-Place @maximize)
Test-That 'the button maximizes' ([Win]::IsZoomed($window))
Click (Get-Place @maximize)
Test-That 'the button restores' (-not [Win]::IsZoomed($window) -and (Test-Near $before (Get-Frame)))

Click (Get-Place @bar) 2
Test-That 'a double click maximizes' ([Win]::IsZoomed($window))
Click (Get-Place @bar) 2
Test-That 'a double click restores' (-not [Win]::IsZoomed($window) -and (Test-Near $before (Get-Frame)))

if (-not [Win]::IsZoomed($window)) { Click (Get-Place @maximize) }
$at = Get-Place @bar
Drag $at @(($at[0] + 40), ($at[1] + 120))
Test-That 'dragging a maximized window restores it' (-not [Win]::IsZoomed($window))

# The folder is first, then the files. Only selected files can be dragged.
[Win]::SetWindowPos($window, [IntPtr]::Zero, 10, 40, 740, 560, 4) | Out-Null
Start-Sleep 1
Click (Get-Place 330 145)
Drag (Get-Place 330 145) @(900, 480)
Start-Sleep 3
Test-That 'a file goes to Explorer' ((Test-Path "$to\one.txt") -and -not (Test-Path "$from\one.txt"))

# Out of the window, and back into the folder. Explorer is in front now, but not over the sidebar.
function Drag-Back([string]$Name, [switch]$Control) {
    Click (Get-Place 120 500)
    $file = Get-Place 330 145
    Click $file
    Press
    Slide $file @(900, 480)
    Start-Sleep 1
    Save-Screen "$Name outside"
    if ($Control) { [Win]::keybd_event(0x11, 0, 0, [UIntPtr]::Zero) }
    Slide @(900, 480) (Get-Place 330 111)
    Start-Sleep 1
    Save-Screen "$Name inside"
    Release
    if ($Control) { [Win]::keybd_event(0x11, 0, 2, [UIntPtr]::Zero) }
    Start-Sleep 3
}
Drag-Back 'copy' -Control
Test-That 'Ctrl copies a file that comes back' ((Test-Path "$from\inner\three.txt") -and (Test-Path "$from\three.txt"))
Remove-Item "$from\three.txt"
Start-Sleep 3
Drag-Back 'move'
Test-That 'a file that comes back is moved' ((Test-Path "$from\inner\two.txt") -and -not (Test-Path "$from\two.txt"))

# From Explorer into the empty part of the list, which is a copy without a key.
# The file is still selected, and one more click would rename it.
Click @(700, 20)
Drag @(530, 180) @(280, 480)
Start-Sleep 3
Test-That 'a file comes from Explorer' ((Test-Path "$from\one.txt") -and (Test-Path "$to\one.txt"))
Get-ChildItem -Recurse $base | ForEach-Object { Write-Host "        $($_.FullName.Substring($base.Length))" }

$file = Get-Place 330 111
Click $file
Test-That 'usrfm still runs' (-not $process.HasExited -and $process.Responding)
$process | Stop-Process -Force -ErrorAction SilentlyContinue
$explorer.Quit()
Start-Sleep 1
Remove-Item -Recurse -Force $base -ErrorAction SilentlyContinue
if ($failed) { Write-Host "$failed failed"; exit 1 }
