#ifndef MyAppVersion
  #define MyAppVersion "0.3.1"
#endif

[Setup]
AppId={{8D6B5F4E-9B2A-4C3D-9E7F-1A2B3C4D5E6F}
AppName=RustAudio
AppVersion={#MyAppVersion}
AppPublisher=cutbypham
AppPublisherURL=https://github.com/cutbypham/RustAudio
AppSupportURL=https://github.com/cutbypham/RustAudio/issues
AppUpdatesURL=https://github.com/cutbypham/RustAudio/releases
DefaultDirName={localappdata}\Programs\RustAudio
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
OutputDir=..\dist
OutputBaseFilename=RustAudio-Setup
SetupIconFile=..\assets\rustaudio.ico
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes
RestartApplications=yes
UninstallDisplayIcon={app}\RustAudio.exe

[Tasks]
Name: "autostart"; Description: "Start RustAudio automatically when Windows starts"; Flags: checkedonce

[Files]
Source: "..\target\release\RustAudio.exe"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\RustAudio"; Filename: "{app}\RustAudio.exe"

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "RustAudio"; ValueData: """{app}\RustAudio.exe"""; Flags: uninsdeletevalue; Tasks: autostart

[Run]
Filename: "{app}\RustAudio.exe"; Description: "Launch RustAudio"; Flags: nowait postinstall skipifsilent

[UninstallRun]
Filename: "taskkill.exe"; Parameters: "/F /IM RustAudio.exe"; Flags: runhidden; RunOnceId: "KillRustAudio"
