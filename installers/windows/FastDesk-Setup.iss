#define AppName "FastDesk"
#ifndef AppVersion
#define AppVersion "0.3.11"
#endif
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
; Never grant users-modify on {app} because FastDeskService runs binaries from {app} as LocalSystem.
Name: "{commonappdata}\FastDesk"; Permissions: users-modify

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; GroupDescription: "Additional tasks:"
Name: "autostart"; Description: "Start FastDesk silently on Windows logon (stays ready after reboot)"; GroupDescription: "Additional tasks:"
Name: "enablehost"; Description: "Allow this PC to be remotely controlled (starts FastDesk background host service)"; GroupDescription: "Additional tasks:"

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "FastDesk"; ValueData: """{app}\{#AppExeName}"" --background"; Tasks: autostart; Flags: uninsdeletevalue

[Files]
Source: "..\..\dist-win-stage\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[InstallDelete]
Type: files; Name: "{app}\FastDesk.exe"
Type: files; Name: "{app}\fastdesk-sidecar.exe.prev"

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#AppExeName}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExeName}"; Tasks: desktopicon

[Run]
Filename: "powershell.exe"; Parameters: "-NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File ""{app}\bootstrap_host.ps1"" -InstallDir ""{app}"""; Tasks: enablehost; StatusMsg: "Configuring FastDesk built-in remote desktop host service..."; Flags: runhidden waituntilterminated
Filename: "{app}\{#AppExeName}"; Description: "Launch FastDesk"; Flags: nowait postinstall skipifsilent

[UninstallRun]
Filename: "sc.exe"; Parameters: "stop FastDeskService"; Flags: runhidden waituntilterminated; RunOnceId: "FDStopService"
Filename: "sc.exe"; Parameters: "delete FastDeskService"; Flags: runhidden waituntilterminated; RunOnceId: "FDDeleteService"
Filename: "powershell.exe"; Parameters: "-NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -Command ""Remove-NetFirewallRule -DisplayName 'FastDesk P2P & Media','FastDesk Control TCP','FastDesk App Inbound','FastDesk Host Service Inbound' -ErrorAction SilentlyContinue; Remove-ItemProperty -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' -Name 'FastDesk' -ErrorAction SilentlyContinue"""; Flags: runhidden waituntilterminated; RunOnceId: "FDCleanupRules"

[Code]
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  ResultCode: Integer;
begin
  Result := '';
  Exec('sc.exe', 'stop FastDeskService', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  Sleep(600);
  Exec('taskkill.exe', '/F /IM fastdesk-desktop.exe', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  Exec('taskkill.exe', '/F /IM FastDesk.exe', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  Exec('taskkill.exe', '/F /IM fastdesk-sidecar.exe', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  Exec('taskkill.exe', '/F /IM fastdesk-engine.exe', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  Exec('taskkill.exe', '/F /IM sunshine.exe', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  Sleep(300);
end;
