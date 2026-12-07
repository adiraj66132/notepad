; Inno Setup script for Notepad.
;
; Produces a classic Windows install wizard (Welcome / Select folder /
; Ready / Install / Finish) with Start Menu shortcuts, uninstaller and
; file icon. Run after packaging the release executable:
;
;   powershell -ExecutionPolicy Bypass -File scripts/package.ps1
;   iscc packaging\notepad.iss
;
; The output setup is dist\NotepadSetup-<version>.exe.

#ifndef MyAppVersion
  #define MyAppVersion "0.1.0"
#endif
#ifndef MyAppExeName
  #define MyAppExeName "notepad.exe"
#endif

[Setup]
AppId={{8F2A3C11-2E4A-4B6D-9F1E-3C4D5E6F7A8B}
AppName=Notepad
AppVersion={#MyAppVersion}
AppVerName=Notepad {#MyAppVersion}
AppPublisher=Notepad contributors
AppLicensesFile=..\LICENSE
DefaultDirName={autopf}\Notepad
DefaultGroupName=Notepad
AllowNoIcons=yes
OutputDir=..\dist
OutputBaseFilename=NotepadSetup-{#MyAppVersion}
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
UninstallDisplayIcon={app}\{#MyAppExeName}
SetupIconFile=..\assets\notepad.ico
VersionInfoVersion={#MyAppVersion}
VersionInfoCompany=Notepad contributors
VersionInfoDescription=Notepad - a small, fast text editor
VersionInfoCopyright=Copyright (c) 2026 Notepad contributors

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "..\target\release\{#MyAppExeName}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\Notepad"; Filename: "{app}\{#MyAppExeName}"
Name: "{group}\Notepad (README)"; Filename: "{app}\README.md"
Name: "{autodesktop}\Notepad"; Filename: "{app}\{#MyAppExeName}"; Tasks: desktopicon
Name: "{userappdata}\Microsoft\Internet Explorer\Quick Launch\Notepad"; Filename: "{app}\{#MyAppExeName}"; Tasks: desktopicon

[Registry]
Root: HKCU; Subkey: "Software\Classes\notepad"; ValueType: none; ValueName: ""; ValueData: ""; Flags: uninsdeletekey

[Run]
Filename: "{app}\{#MyAppExeName}"; Description: "{cm:LaunchProgram,Notepad}"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
Type: filesandordirs; Name: "{userappdata}\Notepad"
