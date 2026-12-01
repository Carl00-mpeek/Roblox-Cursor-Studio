; RBX Cursor Studio — Windows kurulum betiği (Inno Setup 6)
;
; Kullanıcı başına kurulum yapar (yönetici izni istemez): %LOCALAPPDATA%\Programs\RBX Cursor Studio
; Başlat menüsü kısayolu, isteğe bağlı masaüstü kısayolu, .rbxcursor dosya ilişkilendirmesi ve
; "Programlar ve Özellikler"den kaldırma ekler. Kullanıcı verileri (%APPDATA%\RBXCursorStudio)
; kaldırırken SİLİNMEZ; paketler ve ayarlar korunur.
;
; Derleme (sürüm ve exe yolu dışarıdan verilir):
;   cargo build --release -p rbxcs-app
;   iscc /DMyAppVersion=6.0.0 /DSourceExe=..\target\release\rbx-cursor-studio.exe installer\setup.iss
; Çıktı: installer\Output\RBX Cursor Studio Setup <sürüm>.exe
; (Ad, uygulamanın güncelleme denetleyicisinin aradığı biçimdedir.)
;
; Rust derlemesi "rbx-cursor-studio.exe" adını taşır; kurulumda önceki sürümlerle aynı ad
; (RBXCursorStudio.exe) korunur ki kısayollar, dosya ilişkilendirmesi ve "başlangıçta aç"
; kaydı güncellemeden sonra da çalışsın. Ek çalışma zamanı gerekmez (tek exe).

#ifndef MyAppVersion
  #define MyAppVersion "0.0.0"
#endif
#ifndef SourceExe
  #define SourceExe "..\target\release\rbx-cursor-studio.exe"
#endif

#define MyAppName "RBX Cursor Studio"
#define MyAppExe "RBXCursorStudio.exe"
#define MyAppPublisher "Demhat Dayan"
#define MyAppUrl "https://github.com/Carl00-mpeek/Roblox-Cursor-Studio"

[Setup]
AppId={{6B876C94-F80A-4BFE-A310-F7F13BFCAC90}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppVerName={#MyAppName} {#MyAppVersion}
AppPublisher={#MyAppPublisher}
AppPublisherURL={#MyAppUrl}
AppSupportURL={#MyAppUrl}/issues
AppUpdatesURL={#MyAppUrl}/releases
AppCopyright=Copyright (c) 2026 Demhat Dayan
VersionInfoVersion={#MyAppVersion}
DefaultDirName={autopf}\{#MyAppName}
DefaultGroupName={#MyAppName}
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
OutputDir=Output
OutputBaseFilename={#MyAppName} Setup {#MyAppVersion}
SetupIconFile=..\assets\backgrounds\logo.ico
UninstallDisplayIcon={app}\{#MyAppExe}
UninstallDisplayName={#MyAppName}
LicenseFile=..\LICENSE.md
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
; Uygulama açıksa (ör. güncelleme sırasında) kapatılıp kurulumdan sonra yeniden açılır.
CloseApplications=yes
RestartApplications=no
ChangesAssociations=yes
; Rust'ın Windows hedefi ve arayüzün OpenGL çizimi Windows 10 ve üstünü destekler.
MinVersion=10.0

[Languages]
Name: "turkish"; MessagesFile: "compiler:Languages\Turkish.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

[CustomMessages]
turkish.PackFileType=RBX Cursor Studio Paketi
english.PackFileType=RBX Cursor Studio Pack

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "{#SourceExe}"; DestDir: "{app}"; DestName: "{#MyAppExe}"; Flags: ignoreversion

[Icons]
Name: "{group}\{#MyAppName}"; Filename: "{app}\{#MyAppExe}"
Name: "{group}\{cm:UninstallProgram,{#MyAppName}}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExe}"; Tasks: desktopicon

[Registry]
; .rbxcursor dosya ilişkilendirmesi (kullanıcı başına)
Root: HKCU; Subkey: "Software\Classes\.rbxcursor"; ValueType: string; ValueName: ""; ValueData: "RBXCursorStudio.Pack"; Flags: uninsdeletevalue
Root: HKCU; Subkey: "Software\Classes\RBXCursorStudio.Pack"; ValueType: string; ValueName: ""; ValueData: "{cm:PackFileType}"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\RBXCursorStudio.Pack\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: """{app}\{#MyAppExe}"",0"
Root: HKCU; Subkey: "Software\Classes\RBXCursorStudio.Pack\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#MyAppExe}"" ""%1"""
; Uygulamanın kendisinin eklediği "Windows başlangıcında aç" kaydı kaldırırken temizlensin
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "{#MyAppName}"; Flags: uninsdeletevalue

[Run]
Filename: "{app}\{#MyAppExe}"; Description: "{cm:LaunchProgram,{#MyAppName}}"; Flags: nowait postinstall skipifsilent
