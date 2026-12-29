; Snapforge's Windows installer (Inno Setup 6.3 or later). See README.md here.
;   iscc /DAppVersion=1.4.3 "/DSourceDir=C:\path\to\files" snapforge.iss

#ifndef AppVersion
  #error Pass the version: /DAppVersion=1.4.3
#endif
#ifndef SourceDir
  #error Pass the full path of the folder with the files: /DSourceDir=C:\path\to\files
#endif

[Setup]
; Never change AppId: an update finds the installed copy by it.
AppId=Snapforge
AppName=Snapforge
AppVersion={#AppVersion}
AppPublisher=Snapforge Contributors
; Per user, so Windows never asks for an administrator.
PrivilegesRequired=lowest
DefaultDirName={autopf}\Snapforge
DisableProgramGroupPage=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
; Windows 10 2004, the first that can leave Snapforge's own windows out of a recording.
MinVersion=10.0.19041
LicenseFile={#SourceDir}\Licenses\LICENSE.txt
UninstallDisplayIcon={app}\snapforge.exe
SourceDir={#SourceDir}
OutputDir={#SourceDir}\..
OutputBaseFilename=Snapforge-{#AppVersion}-windows-x64-setup
SolidCompression=yes
WizardStyle=modern

[Tasks]
Name: startup; Description: "Start Snapforge when I sign in to Windows"; Flags: unchecked

[InstallDelete]
; An update with the box cleared turns the start at sign-in off again.
Type: files; Name: "{autostartup}\Snapforge.lnk"; Tasks: not startup

[Files]
Source: "snapforge.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "ffmpeg.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "Licenses\*"; DestDir: "{app}\Licenses"; Flags: ignoreversion recursesubdirs

; Uninstalling removes only what is listed in this file. The settings, history and
; log (%APPDATA%\snapforge) and the pictures are left alone on purpose, so there is
; no [UninstallDelete] section.
[Icons]
Name: "{autoprograms}\Snapforge"; Filename: "{app}\snapforge.exe"
Name: "{autostartup}\Snapforge"; Filename: "{app}\snapforge.exe"; Tasks: startup

[Run]
Filename: "{app}\snapforge.exe"; Description: "Start Snapforge"; Flags: nowait postinstall skipifsilent
