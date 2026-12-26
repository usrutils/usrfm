# SPDX-FileCopyrightText: 2026 Arne K.
# SPDX-License-Identifier: EUPL-1.2
#
# Installs usrfm from a GitHub release for the current user, without administrator rights.
#
#   irm https://github.com/usrutils/usrfm/raw/main/packaging/install.ps1 | iex
#
# With options:
#
#   & ([scriptblock]::Create((irm https://github.com/usrutils/usrfm/raw/main/packaging/install.ps1))) -Version 13.1-rwx
#
# Run it again to update. It writes the program to %LOCALAPPDATA%\Programs\usrfm, adds that folder
# to your PATH, and makes an entry in the start menu.

param(
    # Install this version, for example 13.1-rwx. Without it: the newest rwx, else rw, else r.
    [string]$Version,
    # Remove usrfm. Your settings stay.
    [switch]$Uninstall
)

# In a block of its own, so that iex leaves nothing behind in the session.
& {
    $ErrorActionPreference = 'Stop'
    # The progress bar makes downloads slow in Windows PowerShell.
    $ProgressPreference = 'SilentlyContinue'
    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12

    $repo = 'usrutils/usrfm'
    $form = '^[1-9][0-9]*(\.[1-9][0-9]*)?-(r|rw|rwx)$'

    if ($PSVersionTable.PSEdition -eq 'Core' -and -not $IsWindows) {
        throw 'This script is for Windows. For Linux and macOS there is install.sh.'
    }
    $dir = Join-Path $env:LOCALAPPDATA 'Programs\usrfm'
    $shortcut = Join-Path ([Environment]::GetFolderPath('Programs')) 'usrfm.lnk'

    # The raw text, because reading PATH as usual replaces variables like %USERPROFILE% in it.
    function Update-UserPath([bool]$Add) {
        $key = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Environment', $true)
        try {
            $old = [string]$key.GetValue('Path', '', 'DoNotExpandEnvironmentNames')
            $parts = @($old -split ';' | Where-Object { $_ -and $_ -ne $dir })
            if ($Add) { $parts += $dir }
            $new = $parts -join ';'
            if ($new -ne $old) { $key.SetValue('Path', $new, 'ExpandString') }
        }
        finally {
            $key.Dispose()
        }
        # Tells open programs that a variable has changed.
        [Environment]::SetEnvironmentVariable('USRFM_INSTALL', $null, 'User')
    }

    if ($Uninstall) {
        if (-not (Test-Path $dir)) {
            Write-Host 'usrfm is not installed.'
            return
        }
        Remove-Item -Recurse -Force $dir
        if (Test-Path $shortcut) { Remove-Item -Force $shortcut }
        Update-UserPath $false
        Write-Host 'Removed usrfm. Your settings are still in %APPDATA%\usrutils\usrfm.'
        return
    }

    # On ARM, Windows 11 also runs programs for x86_64.
    if (-not [Environment]::Is64BitOperatingSystem) {
        throw 'There is no usrfm for 32-bit Windows.'
    }

    if ($Version) {
        if ($Version -cnotmatch $form) {
            throw "$Version is not a version of usrfm. They look like 13-rw or 13.1-rwx."
        }
    }
    else {
        # The newest one is first.
        $releases = Invoke-RestMethod "https://api.github.com/repos/$repo/releases?per_page=100"
        $tags = @($releases | ForEach-Object { $_.tag_name } | Where-Object { $_ -cmatch $form })
        foreach ($letters in 'rwx', 'rw', 'r') {
            $Version = $tags | Where-Object { $_.EndsWith("-$letters") } | Select-Object -First 1
            if ($Version) { break }
        }
        if (-not $Version) { throw 'There is no release of usrfm yet.' }
    }

    $name = "usrfm-$Version-windows-x86_64"
    $from = "https://github.com/$repo/releases/download/$Version"
    $tmp = Join-Path ([IO.Path]::GetTempPath()) ('usrfm-' + [Guid]::NewGuid())
    New-Item -ItemType Directory $tmp | Out-Null
    try {
        Write-Host "Downloading usrfm $Version"
        Invoke-WebRequest -UseBasicParsing "$from/$name.zip" -OutFile "$tmp\usrfm.zip"
        Invoke-WebRequest -UseBasicParsing "$from/SHA256SUMS" -OutFile "$tmp\SHA256SUMS"
        $wanted = Get-Content "$tmp\SHA256SUMS" |
            ForEach-Object { , ($_ -split '\s+\*?', 2) } |
            Where-Object { $_[1] -eq "$name.zip" } |
            ForEach-Object { $_[0] } |
            Select-Object -First 1
        if (-not $wanted) { throw "SHA256SUMS has no line for $name.zip." }
        if ((Get-FileHash -Algorithm SHA256 "$tmp\usrfm.zip").Hash -ne $wanted) {
            throw "The checksum of $name.zip is wrong, so nothing was installed. Please try again."
        }

        Expand-Archive "$tmp\usrfm.zip" $tmp
        New-Item -ItemType Directory -Force $dir | Out-Null
        # Windows does not replace a running program, but it can be renamed.
        $old = Join-Path $dir 'usrfm.old.exe'
        if (Test-Path $old) { Remove-Item -Force $old -ErrorAction SilentlyContinue }
        $program = Join-Path $dir 'usrfm.exe'
        if (Test-Path $program) { Move-Item -Force $program $old }
        Copy-Item -Recurse -Force "$tmp\$name\*" $dir
        Remove-Item -Force $old -ErrorAction SilentlyContinue

        $shell = New-Object -ComObject WScript.Shell
        $link = $shell.CreateShortcut($shortcut)
        $link.TargetPath = $program
        $link.Save()
        Update-UserPath $true
    }
    finally {
        Remove-Item -Recurse -Force $tmp -ErrorAction SilentlyContinue
    }
    Write-Host "Installed usrfm $Version to $dir"
    Write-Host 'Open a new terminal to use the command usrfm.'
}
