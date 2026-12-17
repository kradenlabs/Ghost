#ifndef AppBuild
  #define AppBuild "1.0.0"
#endif

[Setup]
AppId={{B33940DB-1576-4C65-BC02-4B1F78E1E1F2}
AppName=Ghost
AppVersion={#AppBuild}
AppPublisher=Kraden Labs
AppPublisherURL=https://github.com/kradenlabs/ghost
DefaultDirName={localappdata}\Programs\Ghost
DefaultGroupName=Ghost
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=target\installer
OutputBaseFilename=Ghost-Setup-{#AppBuild}
SetupIconFile=ghost.ico
UninstallDisplayIcon={app}\Ghost.exe
Compression=lzma2
SolidCompression=yes
WizardStyle=modern

[Files]
Source: "target\release\Ghost.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "target\release\WebView2Loader.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "docs\Inter-LICENSE.txt"; DestDir: "{app}"; Flags: ignoreversion

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; Flags: unchecked

[Icons]
Name: "{group}\Ghost"; Filename: "{app}\Ghost.exe"
Name: "{autodesktop}\Ghost"; Filename: "{app}\Ghost.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\Ghost.exe"; Description: "Launch Ghost"; Flags: nowait postinstall skipifsilent
