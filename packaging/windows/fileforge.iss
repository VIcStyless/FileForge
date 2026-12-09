; FileForge — Inno Setup installer (per-user or all users, x64).
; Built by .github/workflows/build.yml:  iscc /DAppVersion=x.y.z /DSourceDir=<bundle> fileforge.iss
; Integrates with Explorer: "Open with" for supported types and a
; "Convertir con FileForge" entry in every file's context menu.

#ifndef AppVersion
  #define AppVersion "0.1.0"
#endif
#ifndef SourceDir
  #define SourceDir "..\..\app\build\windows\x64\runner\Release"
#endif

[Setup]
AppId={{9C3B1E52-7A0E-4B7A-9B44-2B9F6F1D0F21}
AppName=FileForge
AppVersion={#AppVersion}
AppPublisher=FileForge contributors
AppPublisherURL=https://github.com/VIcStyless/FileForge
DefaultDirName={autopf}\FileForge
DefaultGroupName=FileForge
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputBaseFilename=FileForge-{#AppVersion}-windows-x64-setup
OutputDir=..\..\dist
SetupIconFile=..\..\app\windows\runner\resources\app_icon.ico
UninstallDisplayIcon={app}\FileForge.exe
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
ChangesAssociations=yes
CloseApplications=yes
LicenseFile=..\..\LICENSE

[Languages]
Name: "es"; MessagesFile: "compiler:Languages\Spanish.isl"
Name: "en"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"
Name: "contextmenu"; Description: "Añadir ""Convertir con FileForge"" al menú contextual del Explorador"; GroupDescription: "Integración:"
Name: "openwith"; Description: "Mostrar FileForge en ""Abrir con"" para imágenes, audio, vídeo, PDF y archivos comprimidos"; GroupDescription: "Integración:"

[Files]
Source: "{#SourceDir}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{autoprograms}\FileForge"; Filename: "{app}\FileForge.exe"; AppUserModelID: "FileForge.FileForge.Desktop"
Name: "{autodesktop}\FileForge"; Filename: "{app}\FileForge.exe"; Tasks: desktopicon

[Registry]
; Application registration (used by "Open with" and Default Apps)
Root: HKA; Subkey: "Software\Classes\Applications\FileForge.exe"; ValueType: string; ValueName: "FriendlyAppName"; ValueData: "FileForge"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\Applications\FileForge.exe\shell\open\command"; ValueType: string; ValueData: """{app}\FileForge.exe"" ""%1"""
Root: HKA; Subkey: "Software\Classes\FileForge.File"; ValueType: string; ValueData: "Archivo para FileForge"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\FileForge.File\DefaultIcon"; ValueType: string; ValueData: "{app}\FileForge.exe,0"
Root: HKA; Subkey: "Software\Classes\FileForge.File\shell\open\command"; ValueType: string; ValueData: """{app}\FileForge.exe"" ""%1"""
; Context menu for every file and folder
Root: HKA; Subkey: "Software\Classes\*\shell\FileForge"; ValueType: string; ValueData: "Convertir con FileForge"; Tasks: contextmenu; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\*\shell\FileForge"; ValueType: string; ValueName: "Icon"; ValueData: "{app}\FileForge.exe,0"; Tasks: contextmenu
Root: HKA; Subkey: "Software\Classes\*\shell\FileForge"; ValueType: string; ValueName: "MultiSelectModel"; ValueData: "Player"; Tasks: contextmenu
Root: HKA; Subkey: "Software\Classes\*\shell\FileForge\command"; ValueType: string; ValueData: """{app}\FileForge.exe"" ""%1"""; Tasks: contextmenu
Root: HKA; Subkey: "Software\Classes\Directory\shell\FileForge"; ValueType: string; ValueData: "Comprimir con FileForge"; Tasks: contextmenu; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\Directory\shell\FileForge"; ValueType: string; ValueName: "Icon"; ValueData: "{app}\FileForge.exe,0"; Tasks: contextmenu
Root: HKA; Subkey: "Software\Classes\Directory\shell\FileForge\command"; ValueType: string; ValueData: """{app}\FileForge.exe"" ""%1"""; Tasks: contextmenu
; "Open with" entries (OpenWithProgids) for supported extensions
#define Ext(E) 'Root: HKA; Subkey: "Software\Classes\.' + E + '\OpenWithProgids"; ValueType: none; ValueName: "FileForge.File"; Flags: uninsdeletevalue; Tasks: openwith'
#emit Ext("png")
#emit Ext("jpg")
#emit Ext("jpeg")
#emit Ext("webp")
#emit Ext("bmp")
#emit Ext("gif")
#emit Ext("tif")
#emit Ext("tiff")
#emit Ext("ico")
#emit Ext("pdf")
#emit Ext("mp4")
#emit Ext("mkv")
#emit Ext("mov")
#emit Ext("avi")
#emit Ext("webm")
#emit Ext("mp3")
#emit Ext("wav")
#emit Ext("flac")
#emit Ext("ogg")
#emit Ext("m4a")
#emit Ext("zip")
#emit Ext("gz")
#emit Ext("tgz")
#emit Ext("tar")
#emit Ext("csv")
#emit Ext("json")
#emit Ext("md")

[Run]
Filename: "{app}\FileForge.exe"; Description: "{cm:LaunchProgram,FileForge}"; Flags: nowait postinstall skipifsilent
