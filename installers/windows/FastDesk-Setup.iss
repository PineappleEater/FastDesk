#define AppName "FastDesk"
#define AppVersion "0.2.4"
#define AppPublisher "FastDesk"
#define AppExeName "fastdesk-desktop.exe"

[Setup]
AppId={{8E9B7D10-4A31-48F7-9C30-6C9A5E2B7F10}
AppName={#AppName}
AppVersion={#AppVersion}
AppPublisher={#AppPublisher}
DefaultDirName={autopf}\{#AppName}
DefaultGroupName={#AppName}
UninstallDisplayIcon={app}\{#AppExeName}
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
PrivilegesRequired=admin
CloseApplications=force
OutputDir=..\..\dist-release
OutputBaseFilename=FastDesk-Setup-{#AppVersion}-x64
SetupIconFile=..\..\apps\desktop\src-tauri\icons\icon.ico

[Dirs]
Name: "{app}"; Permissions: users-modify
Name: "{commonappdata}\FastDesk"; Permissions: users-modify

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; GroupDescription: "Additional tasks:"
Name: "enablehost"; Description: "Enable host mode on this PC (install Apollo virtual display driver and Sidecar service)"; GroupDescription: "Additional tasks:"

[Files]
Source: "..\..\dist-win-stage\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#AppExeName}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExeName}"; Tasks: desktopicon

[Run]
Filename: "powershell.exe"; Parameters: "-NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File ""{app}\bootstrap_host.ps1"" -InstallDir ""{app}"""; Tasks: enablehost; StatusMsg: "Configuring FastDesk host Sidecar and virtual display driver..."; Flags: runhidden waituntilterminated
Filename: "{app}\{#AppExeName}"; Description: "Launch FastDesk"; Flags: nowait postinstall skipifsilent
