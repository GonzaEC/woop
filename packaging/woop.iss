; The setup program for Windows (ADR 0070): a wizard that installs Woop for
; the current user, with no administrator, and an uninstaller in the list of
; installed programs. Built by packaging/windows-setup.ps1:
;
;   pwsh packaging/windows-setup.ps1 -Version 0.2.0 -Program target/release/woop.exe -Out dist

#ifndef Version
  #error Pass the version: /DVersion=0.2.0
#endif
#ifndef Program
  #error Pass the program: /DProgram=path\to\woop.exe
#endif
#ifndef OutputDir
  #error Pass where the setup goes: /DOutputDir=dist
#endif

#define Root AddBackslash(SourcePath) + ".."

[Setup]
; The identity of Woop for the uninstaller and for updates. Never change it.
AppId={{5C4F64DB-6B79-40F7-B2BE-EB01B1EB52FA}
AppName=Woop
AppVersion={#Version}
AppVerName=Woop {#Version}
AppPublisher=Gonzalo Echeverria Crenna
AppPublisherURL=https://github.com/GonzaEC/woop
AppSupportURL=https://github.com/GonzaEC/woop/issues
AppUpdatesURL=https://github.com/GonzaEC/woop/releases
VersionInfoVersion={#Version}
; For the current user only: no administrator, nothing written outside the
; user's own folders and registry.
PrivilegesRequired=lowest
DefaultDirName={localappdata}\Programs\Woop
DisableDirPage=auto
DisableProgramGroupPage=yes
DefaultGroupName=Woop
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
WizardStyle=modern
SetupIconFile={#Root}\crates\woop-app\icons\woop.ico
UninstallDisplayIcon={app}\woop.exe
UninstallDisplayName=Woop
; Woop must be closed to be updated or removed; the wizard offers to close it.
CloseApplications=yes
RestartApplications=no
OutputDir={#OutputDir}
OutputBaseFilename=woop-{#Version}-windows-x86_64-setup
Compression=lzma2/max
SolidCompression=yes
ShowLanguageDialog=auto

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
Name: "spanish"; MessagesFile: "compiler:Languages\Spanish.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#Program}"; DestDir: "{app}"; DestName: "woop.exe"; Flags: ignoreversion
Source: "{#Root}\crates\woop-app\icons\woop.ico"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Root}\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion
Source: "{#Root}\crates\woop-app\fonts\Inter-LICENSE.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Root}\crates\woop-app\fonts\JetBrainsMono-LICENSE.txt"; DestDir: "{app}"; Flags: ignoreversion

[InstallDelete]
; What the installation script left, when it installed into this folder: the
; setup's own uninstaller takes its place.
Type: files; Name: "{app}\uninstall.ps1"; Check: ScriptInstalledHere

[Icons]
Name: "{userprograms}\Woop"; Filename: "{app}\woop.exe"; WorkingDir: "{%USERPROFILE}"; IconFilename: "{app}\woop.ico"; Comment: "Terminal"
Name: "{userdesktop}\Woop"; Filename: "{app}\woop.exe"; WorkingDir: "{%USERPROFILE}"; IconFilename: "{app}\woop.ico"; Comment: "Terminal"; Tasks: desktopicon

[Registry]
; The identity under which the system shows Woop's notifications, as the
; installation script registers it.
Root: HKCU; Subkey: "Software\Classes\AppUserModelId\Woop.Terminal"; ValueType: string; ValueName: "DisplayName"; ValueData: "Woop"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\AppUserModelId\Woop.Terminal"; ValueType: string; ValueName: "IconUri"; ValueData: "{app}\woop.ico"
; The entry of the installation script, when it installed into this folder,
; so that the list of installed programs shows Woop once.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Uninstall\Woop"; ValueType: none; Flags: deletekey; Check: ScriptInstalledHere

[Run]
Filename: "{app}\woop.exe"; Description: "{cm:LaunchProgram,Woop}"; WorkingDir: "{%USERPROFILE}"; Flags: nowait postinstall skipifsilent

[Code]
// Whether the installation script installed Woop into the chosen folder.
function ScriptInstalledHere(): Boolean;
var
  Location: String;
begin
  Result := RegQueryStringValue(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Uninstall\Woop',
    'InstallLocation', Location)
    and (CompareText(RemoveBackslashUnlessRoot(Location), RemoveBackslashUnlessRoot(ExpandConstant('{app}'))) = 0);
end;
