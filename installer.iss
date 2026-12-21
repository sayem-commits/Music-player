#define MyAppName "Aurora Music"
#define MyAppVersion "1.0.0"
#define MyAppPublisher "Aurora Music"
#define MyAppExeName "Aurora-Music.exe"

[Setup]
AppId={{88facedd-ebb3-4612-9bfb-82ff08ab1e84}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppPublisher={#MyAppPublisher}
DefaultDirName={localappdata}\Programs\Aurora Music
DefaultGroupName=Aurora Music
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
Uninstallable=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=dist
OutputBaseFilename=Aurora-Music-Setup
SetupIconFile=assets\aurora-music.ico
UninstallDisplayName=Aurora Music
UninstallDisplayIcon={app}\{#MyAppExeName}
LicenseFile=LICENSE
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
VersionInfoVersion=1.0.0.0
VersionInfoProductVersion=1.0.0

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; GroupDescription: "Additional shortcuts:"; Flags: unchecked

[Files]
Source: "dist\{#MyAppExeName}"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Aurora Music"; Filename: "{app}\{#MyAppExeName}"; WorkingDir: "{app}"
Name: "{autodesktop}\Aurora Music"; Filename: "{app}\{#MyAppExeName}"; WorkingDir: "{app}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#MyAppExeName}"; Description: "Launch Aurora Music"; Flags: postinstall nowait skipifsilent
