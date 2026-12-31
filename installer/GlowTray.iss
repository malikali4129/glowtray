#define AppName "GlowTray"
#ifndef AppVersion
  #define AppVersion "1.2.0"
#endif

#ifndef Payload
  #define Payload "..\release"
#endif

[Setup]
AppId=GlowTray
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
DefaultDirName={autopf}\GlowTray
DisableProgramGroupPage=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
PrivilegesRequired=admin
OutputDir=..\dist
OutputBaseFilename=GlowTray-Setup
SetupIconFile=..\glow.ico
UninstallDisplayIcon={app}\GlowTray.exe
Compression=lzma2/fast
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes
RestartApplications=no
AppMutex=Local\GlowTrayBJLED
AppendDefaultDirName=no
DisableDirPage=auto
VersionInfoVersion={#AppVersion}

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; Flags: unchecked
Name: "startup"; Description: "Start GlowTray in the tray at sign-in"; Flags: unchecked; Check: AllowStartup

[Files]
Source: "{#Payload}\GlowTray.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}\voice\*"; DestDir: "{app}\voice"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\GlowTray"; Filename: "{app}\GlowTray.exe"; WorkingDir: "{app}"
Name: "{autodesktop}\GlowTray"; Filename: "{app}\GlowTray.exe"; Tasks: desktopicon; WorkingDir: "{app}"
Name: "{userstartup}\GlowTray"; Filename: "{app}\GlowTray.exe"; Parameters: "--tray"; Tasks: startup; WorkingDir: "{app}"

[Run]
Filename: "{app}\GlowTray.exe"; Description: "Launch GlowTray and listen locally for Hey Jarvis"; Flags: nowait postinstall skipifsilent runasoriginaluser unchecked

[Code]
function AllowStartup: Boolean;
begin
  Result := not FileExists(ExpandConstant('{sys}\Tasks\GlowTray - sign-in'));
end;
