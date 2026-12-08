; The setup program for Windows (ADR 0070): a wizard that installs Woop for
; the current user, with no administrator, and an uninstaller in the list of
; installed programs. Built by packaging/windows-setup.ps1:
;
;   pwsh packaging/windows-setup.ps1 -Version 0.2.0 -Program target/release/woop.exe -Out dist
;
; Saved as UTF-8 with a byte order mark, which Inno Setup needs to read the
; Spanish text.

#ifndef Version
  #error Pass the version: /DVersion=0.2.0
#endif
#ifndef Program
  #error Pass the program: /DProgram=path\to\woop.exe
#endif
#ifndef OutputDir
  #error Pass where the setup goes: /DOutputDir=dist
#endif

; Inno Setup 6.3 at least: older setups load libraries from their own folder,
; where a download could have left one, and know no x64compatible. The
; compiler's file says no version; the preprocessor does.
#if Ver < EncodeVer(6, 3, 0) || Ver >= EncodeVer(7, 0, 0)
  #error Inno Setup 6.3 or a later 6 is needed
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
; installation script registers it. Removed on uninstall only if still Woop's
; (see CurUninstallStepChanged).
Root: HKCU; Subkey: "Software\Classes\AppUserModelId\Woop.Terminal"; ValueType: string; ValueName: "DisplayName"; ValueData: "Woop"
Root: HKCU; Subkey: "Software\Classes\AppUserModelId\Woop.Terminal"; ValueType: string; ValueName: "IconUri"; ValueData: "{app}\woop.ico"
; The entry of the installation script, when it installed into this folder,
; so that the list of installed programs shows Woop once.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Uninstall\Woop"; ValueType: none; Flags: deletekey; Check: ScriptInstalledHere

[Run]
Filename: "{app}\woop.exe"; Description: "{cm:LaunchProgram,Woop}"; WorkingDir: "{%USERPROFILE}"; Flags: nowait postinstall skipifsilent

[CustomMessages]
english.ForeignFolder=%1 holds files that are not of Woop, such as %2. Choose an empty folder or the folder of Woop.
spanish.ForeignFolder=%1 contiene archivos que no son de Woop, como %2. Elija una carpeta vacía o la carpeta de Woop.

[Code]
const
  ScriptEntry = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\Woop';
  Identity = 'Software\Classes\AppUserModelId\Woop.Terminal';

// Whether two folders are the same, whatever their case and last backslash.
function SameFolder(A, B: String): Boolean;
begin
  Result := CompareText(RemoveBackslashUnlessRoot(A), RemoveBackslashUnlessRoot(B)) = 0;
end;

// Whether the installation script installed Woop into the chosen folder.
function ScriptInstalledHere(): Boolean;
var
  Location: String;
begin
  Result := RegQueryStringValue(HKCU, ScriptEntry, 'InstallLocation', Location)
    and SameFolder(Location, ExpandConstant('{app}'));
end;

// Whether a file is one that Woop, its setup or its script puts in the folder.
function IsOwn(Name: String): Boolean;
var
  Extension: String;
begin
  Name := Lowercase(Name);
  Extension := ExtractFileExt(Name);
  Result := (Name = 'woop.exe') or (Name = 'woop.ico') or (Name = 'license.txt')
    or (Name = 'inter-license.txt') or (Name = 'jetbrainsmono-license.txt') or (Name = 'uninstall.ps1')
    or ((Copy(Name, 1, 5) = 'unins') and ((Extension = '.exe') or (Extension = '.dat') or (Extension = '.msg')));
end;

// The first file in the folder that is not Woop's, or '' if there is none.
// Never over a folder that holds something else: its files would be
// overwritten, and removed with Woop.
function ForeignFile(Folder: String): String;
var
  Found: TFindRec;
  More: Boolean;
begin
  Result := '';
  if FindFirst(AddBackslash(Folder) + '*', Found) then
  begin
    try
      More := True;
      while More and (Result = '') do
      begin
        if (Found.Name <> '.') and (Found.Name <> '..') and not IsOwn(Found.Name) then
          Result := Found.Name;
        More := FindNext(Found);
      end;
    finally
      FindClose(Found);
    end;
  end;
end;

function NextButtonClick(CurPageID: Integer): Boolean;
var
  Foreign: String;
begin
  Result := True;
  if CurPageID = wpSelectDir then
  begin
    Foreign := ForeignFile(WizardDirValue());
    if Foreign <> '' then
    begin
      MsgBox(FmtMessage(CustomMessage('ForeignFolder'), [WizardDirValue(), Foreign]), mbError, MB_OK);
      Result := False;
    end;
  end;
end;

// Again before installing, for installations without the wizard.
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Foreign: String;
begin
  Result := '';
  Foreign := ForeignFile(ExpandConstant('{app}'));
  if Foreign <> '' then
    Result := FmtMessage(CustomMessage('ForeignFolder'), [ExpandConstant('{app}'), Foreign]);
end;

// The identity of notifications goes with Woop, unless another installation
// has taken it since.
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Icon: String;
begin
  if (CurUninstallStep = usPostUninstall)
    and RegQueryStringValue(HKCU, Identity, 'IconUri', Icon)
    and (CompareText(Icon, ExpandConstant('{app}\woop.ico')) = 0) then
    RegDeleteKeyIncludingSubkeys(HKCU, Identity);
end;
