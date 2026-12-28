; Windows installer for StickGo (Inno Setup 6 or 7). Built by scripts\build-windows.ps1, which passes:
;   /DAppVersion=1.2.3  /DAppDir=<dist-win\StickGo>  /DRoot=<project folder>  /DOutDir=<dist-win>
; Installs for the current user only (AppData\Local\Programs\StickGo): no administrator rights.

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif

[Setup]
AppId={{06DFC403-669E-47A7-857C-6993BD44F142}
AppName=StickGo
AppVersion={#AppVersion}
AppVerName=StickGo {#AppVersion}
AppPublisher=Gnar1yBastard
AppPublisherURL=https://github.com/Gnar1yBastard/StickGo
AppSupportURL=https://github.com/Gnar1yBastard/StickGo/issues
AppUpdatesURL=https://github.com/Gnar1yBastard/StickGo/releases
PrivilegesRequired=lowest
MinVersion=10.0
DefaultDirName={autopf}\StickGo
DisableProgramGroupPage=yes
DisableDirPage=auto
DisableReadyPage=yes
UninstallDisplayIcon={app}\stickgo.exe
UninstallDisplayName=StickGo
SetupIconFile={#Root}\assets\icon.ico
OutputDir={#OutDir}
OutputBaseFilename=StickGo-{#AppVersion}-setup
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
CloseApplications=yes
RestartApplications=no
VersionInfoVersion={#AppVersion}
VersionInfoProductName=StickGo

[Languages]
Name: "russian"; MessagesFile: "compiler:Languages\Russian.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "{#AppDir}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{autoprograms}\StickGo"; Filename: "{app}\stickgo.exe"
Name: "{autodesktop}\StickGo"; Filename: "{app}\stickgo.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\stickgo.exe"; Description: "{cm:LaunchProgram,StickGo}"; Flags: nowait postinstall skipifsilent
