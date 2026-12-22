#define MyAppName "Aurora Music"
#define MyAppVersion "1.0.0"
#define MyAppPublisher "Aurora Music"
#define MyAppExeName "Aurora-Music.exe"
#define MyAppProgId "AuroraMusic.Audio"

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
ChangesAssociations=yes
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
VersionInfoVersion=1.0.0.0
VersionInfoProductVersion=1.0.0

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; GroupDescription: "Additional shortcuts:"; Flags: unchecked

[Files]
Source: "dist\{#MyAppExeName}"; DestDir: "{app}"; Flags: ignoreversion

[Registry]
; Publish the file handler without changing the user's current default.
Root: HKCU; Subkey: "Software\Classes\{#MyAppProgId}"; ValueType: string; ValueName: ""; ValueData: "Aurora Music Audio File"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\{#MyAppProgId}\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: """{app}\{#MyAppExeName}"",0"
Root: HKCU; Subkey: "Software\Classes\{#MyAppProgId}\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#MyAppExeName}"" ""%1"""
Root: HKCU; Subkey: "Software\Classes\{#MyAppProgId}\shell\open"; ValueType: string; ValueName: "MultiSelectModel"; ValueData: "Player"; Flags: uninsdeletevalue

Root: HKCU; Subkey: "Software\Aurora Music\Capabilities"; ValueType: string; ValueName: "ApplicationName"; ValueData: "{#MyAppName}"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Aurora Music\Capabilities"; ValueType: string; ValueName: "ApplicationDescription"; ValueData: "Play and manage your music library"
Root: HKCU; Subkey: "Software\Aurora Music\Capabilities"; ValueType: string; ValueName: "ApplicationIcon"; ValueData: """{app}\{#MyAppExeName}"",0"
Root: HKCU; Subkey: "Software\RegisteredApplications"; ValueType: string; ValueName: "{#MyAppName}"; ValueData: "Software\Aurora Music\Capabilities"; Flags: uninsdeletevalue

Root: HKCU; Subkey: "Software\Aurora Music\Capabilities\FileAssociations"; ValueType: string; ValueName: ".mp3"; ValueData: "{#MyAppProgId}"
Root: HKCU; Subkey: "Software\Aurora Music\Capabilities\FileAssociations"; ValueType: string; ValueName: ".wav"; ValueData: "{#MyAppProgId}"
Root: HKCU; Subkey: "Software\Aurora Music\Capabilities\FileAssociations"; ValueType: string; ValueName: ".flac"; ValueData: "{#MyAppProgId}"
Root: HKCU; Subkey: "Software\Aurora Music\Capabilities\FileAssociations"; ValueType: string; ValueName: ".m4a"; ValueData: "{#MyAppProgId}"
Root: HKCU; Subkey: "Software\Aurora Music\Capabilities\FileAssociations"; ValueType: string; ValueName: ".aac"; ValueData: "{#MyAppProgId}"
Root: HKCU; Subkey: "Software\Aurora Music\Capabilities\FileAssociations"; ValueType: string; ValueName: ".ogg"; ValueData: "{#MyAppProgId}"
Root: HKCU; Subkey: "Software\Aurora Music\Capabilities\FileAssociations"; ValueType: string; ValueName: ".oga"; ValueData: "{#MyAppProgId}"
Root: HKCU; Subkey: "Software\Aurora Music\Capabilities\FileAssociations"; ValueType: string; ValueName: ".aiff"; ValueData: "{#MyAppProgId}"
Root: HKCU; Subkey: "Software\Aurora Music\Capabilities\FileAssociations"; ValueType: string; ValueName: ".aif"; ValueData: "{#MyAppProgId}"
Root: HKCU; Subkey: "Software\Aurora Music\Capabilities\FileAssociations"; ValueType: string; ValueName: ".mp4"; ValueData: "{#MyAppProgId}"
Root: HKCU; Subkey: "Software\Aurora Music\Capabilities\FileAssociations"; ValueType: string; ValueName: ".alac"; ValueData: "{#MyAppProgId}"
Root: HKCU; Subkey: "Software\Aurora Music\Capabilities\FileAssociations"; ValueType: string; ValueName: ".mka"; ValueData: "{#MyAppProgId}"
Root: HKCU; Subkey: "Software\Aurora Music\Capabilities\FileAssociations"; ValueType: string; ValueName: ".mp2"; ValueData: "{#MyAppProgId}"
Root: HKCU; Subkey: "Software\Aurora Music\Capabilities\FileAssociations"; ValueType: string; ValueName: ".mp1"; ValueData: "{#MyAppProgId}"
Root: HKCU; Subkey: "Software\Aurora Music\Capabilities\FileAssociations"; ValueType: string; ValueName: ".caf"; ValueData: "{#MyAppProgId}"
Root: HKCU; Subkey: "Software\Aurora Music\Capabilities\FileAssociations"; ValueName: ".wave"; ValueType: string; ValueData: "{#MyAppProgId}"

; Make Aurora Music available in Open With, without taking over existing defaults.
Root: HKCU; Subkey: "Software\Classes\.mp3\OpenWithProgids"; ValueType: string; ValueName: "{#MyAppProgId}"; ValueData: ""; Flags: uninsdeletevalue
Root: HKCU; Subkey: "Software\Classes\.wav\OpenWithProgids"; ValueType: string; ValueName: "{#MyAppProgId}"; ValueData: ""; Flags: uninsdeletevalue
Root: HKCU; Subkey: "Software\Classes\.flac\OpenWithProgids"; ValueType: string; ValueName: "{#MyAppProgId}"; ValueData: ""; Flags: uninsdeletevalue
Root: HKCU; Subkey: "Software\Classes\.m4a\OpenWithProgids"; ValueType: string; ValueName: "{#MyAppProgId}"; ValueData: ""; Flags: uninsdeletevalue
Root: HKCU; Subkey: "Software\Classes\.aac\OpenWithProgids"; ValueType: string; ValueName: "{#MyAppProgId}"; ValueData: ""; Flags: uninsdeletevalue
Root: HKCU; Subkey: "Software\Classes\.ogg\OpenWithProgids"; ValueType: string; ValueName: "{#MyAppProgId}"; ValueData: ""; Flags: uninsdeletevalue
Root: HKCU; Subkey: "Software\Classes\.oga\OpenWithProgids"; ValueType: string; ValueName: "{#MyAppProgId}"; ValueData: ""; Flags: uninsdeletevalue
Root: HKCU; Subkey: "Software\Classes\.aiff\OpenWithProgids"; ValueType: string; ValueName: "{#MyAppProgId}"; ValueData: ""; Flags: uninsdeletevalue
Root: HKCU; Subkey: "Software\Classes\.aif\OpenWithProgids"; ValueType: string; ValueName: "{#MyAppProgId}"; ValueData: ""; Flags: uninsdeletevalue
Root: HKCU; Subkey: "Software\Classes\.mp4\OpenWithProgids"; ValueType: string; ValueName: "{#MyAppProgId}"; ValueData: ""; Flags: uninsdeletevalue
Root: HKCU; Subkey: "Software\Classes\.alac\OpenWithProgids"; ValueType: string; ValueName: "{#MyAppProgId}"; ValueData: ""; Flags: uninsdeletevalue
Root: HKCU; Subkey: "Software\Classes\.mka\OpenWithProgids"; ValueType: string; ValueName: "{#MyAppProgId}"; ValueData: ""; Flags: uninsdeletevalue
Root: HKCU; Subkey: "Software\Classes\.mp2\OpenWithProgids"; ValueType: string; ValueName: "{#MyAppProgId}"; ValueData: ""; Flags: uninsdeletevalue
Root: HKCU; Subkey: "Software\Classes\.mp1\OpenWithProgids"; ValueType: string; ValueName: "{#MyAppProgId}"; ValueData: ""; Flags: uninsdeletevalue
Root: HKCU; Subkey: "Software\Classes\.caf\OpenWithProgids"; ValueType: string; ValueName: "{#MyAppProgId}"; ValueData: ""; Flags: uninsdeletevalue
Root: HKCU; Subkey: "Software\Classes\.wave\OpenWithProgids"; ValueType: string; ValueName: "{#MyAppProgId}"; ValueData: ""; Flags: uninsdeletevalue

[Icons]
Name: "{autoprograms}\Aurora Music"; Filename: "{app}\{#MyAppExeName}"; WorkingDir: "{app}"
Name: "{autodesktop}\Aurora Music"; Filename: "{app}\{#MyAppExeName}"; WorkingDir: "{app}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#MyAppExeName}"; Description: "Launch Aurora Music"; Flags: postinstall nowait skipifsilent
