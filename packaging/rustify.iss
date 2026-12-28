; Windows installer, built with Inno Setup 6. See "Windows installer" in the README.
; Needs /DVersion=... and /DFiles=<folder with the program and THIRD-PARTY.txt>.

[Setup]
AppId={{6B0E1D0C-7C1B-4E57-9B7C-2F5A8E3D9A41}
AppName=Rustify
AppVersion={#Version}
AppPublisher=The Rustify contributors
AppPublisherURL=https://github.com/RustifyMusic/Rustify
AppSupportURL=https://github.com/RustifyMusic/Rustify/issues
VersionInfoVersion={#Version}
; For the current user only, so no administrator rights are needed.
PrivilegesRequired=lowest
DefaultDirName={autopf}\Rustify
DisableProgramGroupPage=yes
DisableDirPage=auto
LicenseFile=..\LICENSE
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
OutputDir=..\dist
OutputBaseFilename=Rustify-Setup-{#Version}
SetupIconFile=..\assets\icon.ico
UninstallDisplayIcon={app}\rustify.exe
UninstallDisplayName=Rustify
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
CloseApplications=yes

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "tr"; MessagesFile: "compiler:Languages\Turkish.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[Files]
Source: "{#Files}\rustify.exe"; DestDir: "{app}"; Flags: ignoreversion
; Only builds with the GNU toolchain need this file.
Source: "{#Files}\WebView2Loader.dll"; DestDir: "{app}"; Flags: ignoreversion skipifsourcedoesntexist
Source: "{#Files}\THIRD-PARTY.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Rustify"; Filename: "{app}\rustify.exe"
Name: "{autodesktop}\Rustify"; Filename: "{app}\rustify.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\rustify.exe"; Description: "{cm:LaunchProgram,Rustify}"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
; The player's cache. Settings stay, in case the user installs Rustify again.
Type: filesandordirs; Name: "{localappdata}\rustify\data\webview"
