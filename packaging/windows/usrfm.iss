; SPDX-FileCopyrightText: 2026 Arne K.
; SPDX-License-Identifier: EUPL-1.2
;
; The installer for Windows, made with Inno Setup 6.7 or newer. packaging/archive.sh calls it:
;   ISCC /DVersion=13.1-rwx /DNumber=13.1.0.0 /DSource=FOLDER /DOut=FOLDER usrfm.iss
; FOLDER of the source has usrfm.exe and the licenses.
;
; It installs for the current user, without administrator rights, to the same place as install.ps1.

[Setup]
; Never change this, Windows finds the older version with it.
AppId={{6E1D6C0B-6B0A-4C39-9E0E-2F7E1B2A9D54}
AppName=usrfm
AppVersion={#Version}
AppVerName=usrfm {#Version}
AppPublisher=Arne K.
AppPublisherURL=https://fm.usrutils.org
AppSupportURL=https://github.com/usrutils/usrfm/issues
AppUpdatesURL=https://github.com/usrutils/usrfm/releases
AppCopyright=Copyright © 2026 Arne K.
VersionInfoVersion={#Number}
VersionInfoProductTextVersion={#Version}

ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
PrivilegesRequired=lowest
DefaultDirName={autopf}\usrfm
DisableDirPage=auto
DisableProgramGroupPage=yes
DisableReadyPage=yes
DisableWelcomePage=no
UninstallDisplayIcon={app}\usrfm.exe
UninstallDisplayName=usrfm
ChangesEnvironment=yes
ChangesAssociations=yes
CloseApplications=yes

OutputDir={#Out}
OutputBaseFilename=usrfm-{#Version}-windows-x86_64-setup
Compression=lzma2/ultra64
SolidCompression=yes

; Black and green like usrfm itself.
SetupIconFile=..\..\assets\windows\usrfm.ico
WizardStyle=modern dark hidebevels includetitlebar
WizardBackColor=#0C0C0C
WizardImageFile=side.png
WizardImageBackColor=#0C0C0C
WizardSmallImageFile=corner.png

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "de"; MessagesFile: "compiler:Languages\German.isl"

[Messages]
en.WelcomeLabel1=Welcome to usrfm
en.WelcomeLabel2=A fast file manager that looks and works the same on every system.%n%nThis installs version {#Version} for you. It needs no administrator rights.
en.FinishedHeadingLabel=usrfm is ready
en.FinishedLabel=You find it in the start menu.
en.ClickFinish=
de.WelcomeLabel1=Willkommen bei usrfm
de.WelcomeLabel2=Ein schneller Dateimanager, der auf jedem System gleich aussieht und funktioniert.%n%nVersion {#Version} wird nur für dich installiert. Administratorrechte sind nicht nötig.
de.FinishedHeadingLabel=usrfm ist bereit
de.FinishedLabel=Du findest es im Startmenü.
de.ClickFinish=

[CustomMessages]
en.Desktop=Put an icon on the desktop
en.Menu=Add "Open in usrfm" to the right-click menu of folders
en.Path=Make the command "usrfm" work in a terminal
en.Open=Open usrfm
en.OpenIn=Open in usrfm
de.Desktop=Symbol auf den Desktop legen
de.Menu="In usrfm öffnen" ins Rechtsklickmenü von Ordnern aufnehmen
de.Path=Den Befehl "usrfm" im Terminal verfügbar machen
de.Open=usrfm öffnen
de.OpenIn=In usrfm öffnen

[Tasks]
Name: "desktop"; Description: "{cm:Desktop}"; Flags: unchecked
Name: "menu"; Description: "{cm:Menu}"
Name: "path"; Description: "{cm:Path}"

[Files]
Source: "{#Source}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs

[Icons]
Name: "{autoprograms}\usrfm"; Filename: "{app}\usrfm.exe"
Name: "{autodesktop}\usrfm"; Filename: "{app}\usrfm.exe"; Tasks: desktop

[Registry]
; Not for drives: the path D:\ ends with a backslash, which swallows the quote after it.
Root: HKA; Subkey: "Software\Classes\Directory\shell\usrfm"; ValueType: string; ValueData: "{cm:OpenIn}"; Flags: uninsdeletekey; Tasks: menu
Root: HKA; Subkey: "Software\Classes\Directory\shell\usrfm"; ValueType: string; ValueName: "Icon"; ValueData: "{app}\usrfm.exe"; Tasks: menu
Root: HKA; Subkey: "Software\Classes\Directory\shell\usrfm\command"; ValueType: string; ValueData: """{app}\usrfm.exe"" ""%1"""; Tasks: menu

[Run]
Filename: "{app}\usrfm.exe"; Description: "{cm:Open}"; Flags: nowait postinstall skipifsilent

[Code]
const
  Environment = 'Environment';

{ PATH of the user without our folder. }
function PathWithout(Folder: String): String;
var
  Old, Part: String;
  Position: Integer;
begin
  Result := '';
  if not RegQueryStringValue(HKCU, Environment, 'Path', Old) then
    Exit;
  while Old <> '' do begin
    Position := Pos(';', Old);
    if Position = 0 then
      Position := Length(Old) + 1;
    Part := Copy(Old, 1, Position - 1);
    Delete(Old, 1, Position);
    if (Part <> '') and (CompareText(RemoveBackslash(Part), Folder) <> 0) then begin
      if Result <> '' then
        Result := Result + ';';
      Result := Result + Part;
    end;
  end;
end;

procedure SetPath(Add: Boolean);
var
  Old, New: String;
begin
  if not RegQueryStringValue(HKCU, Environment, 'Path', Old) then
    Old := '';
  New := PathWithout(ExpandConstant('{app}'));
  if Add then begin
    if New <> '' then
      New := New + ';';
    New := New + ExpandConstant('{app}');
  end;
  if New <> Old then
    RegWriteExpandStringValue(HKCU, Environment, 'Path', New);
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssPostInstall then
    SetPath(WizardIsTaskSelected('path'));
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usPostUninstall then
    SetPath(False);
end;
