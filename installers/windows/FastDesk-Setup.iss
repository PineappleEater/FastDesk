#define AppName "FastDesk"
#define AppVersion "0.1.0"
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
OutputDir=..\..\dist-release
OutputBaseFilename=FastDesk-Setup-{#AppVersion}-x64
SetupIconFile=..\..\apps\desktop\src-tauri\icons\icon.ico

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "创建桌面快捷方式"; GroupDescription: "附加选项:"
Name: "enablehost"; Description: "将本机配置为被控主机 (安装虚拟屏驱动、Sidecar 服务并允许内网/P2P 接入)"; GroupDescription: "附加选项:"

[Files]
Source: "..\..\target\release\fastdesk-desktop.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\target\release\fastdesk-sidecar.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "bootstrap_host.ps1"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#AppExeName}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExeName}"; Tasks: desktopicon

[Run]
Filename: "powershell.exe"; Parameters: "-NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File ""{app}\bootstrap_host.ps1"" -InstallDir ""{app}"""; Tasks: enablehost; StatusMsg: "正在初始化 FastDesk 被控端与虚拟屏驱动..."; Flags: runhidden waituntilterminated
Filename: "{app}\{#AppExeName}"; Description: "立即启动 FastDesk"; Flags: nowait postinstall skipifsilent
