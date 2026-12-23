; harness-view: the per-user Windows installer (ADR 0010 point 3). The structure follows ccsk's
; installer\ccsk.iss (MIT, same owner). Compiled by CI only:
;
;   py -3.13 scripts/check_installer.py --compile --stage DIR --version X.Y.Z --out DIR
;
; It lays down the files of the release archive except the portable marker, in a folder the user can write, so the
; self-update (ADR 0004) replaces them in place whether the folder came from here or from the zip.
; scripts/check_installer.py reads this file on every push and runs the result in CI.

; EncodeVer, x64compatible and UTF-8 without a BOM need 6.3; a new major version is looked at first.
#if Ver < EncodeVer(6,3,0)
  #error Inno Setup 6.3 or newer is required
#endif
#if Ver >= EncodeVer(7,0,0)
  #error This script was written for Inno Setup 6; check it against version 7 first
#endif
#ifndef AppVersion
  #error Pass /DAppVersion=X.Y.Z
#endif
#ifndef Stage
  #error Pass /DStage=the folder with the files of the release archive
#endif

[Setup]
; Never change AppId: upgrades and the uninstaller find the installed copy by it.
AppId={{9C41E5E9-1055-4781-8A85-0F11CA5D89F6}
AppName=Harness View
AppVersion={#AppVersion}
AppVerName=Harness View {#AppVersion}
AppPublisher=nguyenhx2
AppPublisherURL=https://github.com/nguyenhx2/agent-harness-bootstrap
VersionInfoVersion={#AppVersion}
VersionInfoProductName=Harness View
VersionInfoDescription=Harness View Setup
; Per user, no administrator rights and no way to ask for them: the updater writes in {app}.
PrivilegesRequired=lowest
DefaultDirName={localappdata}\Programs\harness-view
DisableDirPage=yes
DisableProgramGroupPage=yes
; {app} may be on PATH after the optional task below.
ChangesEnvironment=yes
SetupIconFile=..\..\assets\icon.ico
UninstallDisplayIcon={app}\harness-view-app.exe
UninstallDisplayName=Harness View
OutputBaseFilename=harness-view-windows-x64-setup
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
; A running copy is closed before its files are replaced, and not started again by Setup.
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "ja"; MessagesFile: "compiler:Languages\Japanese.isl"

[CustomMessages]
en.AddToPath=Add Harness View to PATH, so the command line works in every new terminal
ja.AddToPath=Harness View を PATH に追加する (新しいターミナルでコマンドを使えます)
en.NewerInstalled=Harness View %1 is installed, which is newer than this installer (%2). Nothing was changed. To go back to an older version, uninstall Harness View first; your settings are kept.
ja.NewerInstalled=このインストーラー (%2) より新しい Harness View %1 がインストールされています。何も変更していません。古いバージョンに戻すには、先に Harness View をアンインストールしてください。設定は残ります。
en.PortableHere=The folder %1 holds a portable copy of Harness View. Nothing was changed. Move that folder somewhere else, then run this installer again.
ja.PortableHere=フォルダー %1 には Harness View のポータブル版があります。何も変更していません。そのフォルダーを別の場所に移してから、もう一度インストーラーを実行してください。
en.CloseFirst=Harness View is running. Close it, then choose Retry.
ja.CloseFirst=Harness View が実行中です。終了してから「再試行」を選んでください。

[Tasks]
Name: "addtopath"; Description: "{cm:AddToPath}"; Flags: unchecked

[InstallDelete]
; What a self-update kept in {app} belongs to the version it replaced. An install starts clean, so
; the app does not offer to go back to a version older than the one this installer replaced. With
; .hv-swap left behind, the app would undo an update that this install has just replaced.
Type: files; Name: "{app}\.hv-swap"
Type: files; Name: "{app}\.hv-update.lock"
Type: filesandordirs; Name: "{app}\.hv-previous"
Type: filesandordirs; Name: "{app}\.hv-stage-*"
Type: files; Name: "{app}\.*.hv-old"
Type: files; Name: "{app}\.*.hv-new"
; 2.0.0 named its shortcut after the command. Without this an upgrade would leave two of them.
Type: files; Name: "{userprograms}\harness-view.lnk"

[Files]
; ignoreversion: the downgrade check below decides, for all the files together.
Source: "{#Stage}\harness-view.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Stage}\harness-view-app.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Stage}\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Stage}\SCHEMA.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Stage}\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Stage}\THIRD-PARTY.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Stage}\VERSION"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\Harness View"; Filename: "{app}\harness-view-app.exe"; WorkingDir: "{app}"

[Run]
Filename: "{app}\harness-view-app.exe"; Description: "{cm:LaunchProgram,Harness View}"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
; Only what the self-update made in {app}. The user's data folder is another folder and is never
; named in this file; anything else found in {app} is the user's and stays.
Type: files; Name: "{app}\.hv-swap"
Type: files; Name: "{app}\.hv-update.lock"
Type: filesandordirs; Name: "{app}\.hv-previous"
Type: filesandordirs; Name: "{app}\.hv-stage-*"
Type: files; Name: "{app}\.*.hv-old"
Type: files; Name: "{app}\.*.hv-new"

[Code]
const
  EnvKey = 'Environment';
  OpenReadWrite = $0002;

// The version of the copy in {app}, as the archive's VERSION file says it: the self-update
// replaces that file too. The version Windows lists is not read: the app only tries to keep it right
// (hv-core, update/listed.rs), and Setup writes it again.
function InstalledVersion: String;
var
  S: AnsiString;
begin
  Result := '';
  if LoadStringFromFile(ExpandConstant('{app}\VERSION'), S) then
    Result := Trim(String(S));
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Have, Mine: Int64;
begin
  Result := '';
  if FileExists(ExpandConstant('{app}\harness-view.portable')) then
    Result := FmtMessage(CustomMessage('PortableHere'), [ExpandConstant('{app}')])
  else if StrToVersion(InstalledVersion, Have) and StrToVersion('{#AppVersion}', Mine) then
    if ComparePackedVersion(Have, Mine) > 0 then
      Result := FmtMessage(CustomMessage('NewerInstalled'), [InstalledVersion, '{#AppVersion}']);
end;

// The user's PATH, or False when it cannot be read as text: then it is left alone.
function ReadPath(var Path: String): Boolean;
begin
  Path := '';
  Result := RegQueryStringValue(HKCU, EnvKey, 'Path', Path) or not RegValueExists(HKCU, EnvKey, 'Path');
end;

// Where Dir starts in Path as a whole entry, 0 when it is not there.
function EntryAt(Path, Dir: String): Integer;
begin
  Result := Pos(';' + Lowercase(Dir) + ';', ';' + Lowercase(Path) + ';');
end;

procedure CurStepChanged(CurStep: TSetupStep);
var
  Path, Dir: String;
begin
  if (CurStep <> ssPostInstall) or not WizardIsTaskSelected('addtopath') then
    Exit;
  Dir := ExpandConstant('{app}');
  if not ReadPath(Path) or (EntryAt(Path, Dir) > 0) then
    Exit;
  // Windows often ends the value with a separator; keep it, so uninstalling gives back the same text.
  if Path = '' then
    Path := Dir
  else if Path[Length(Path)] = ';' then
    Path := Path + Dir + ';'
  else
    Path := Path + ';' + Dir;
  RegWriteExpandStringValue(HKCU, EnvKey, 'Path', Path);
end;

// A program that runs cannot be opened for writing.
function IsRunning(Name: String): Boolean;
var
  F: TFileStream;
begin
  Result := False;
  if not FileExists(ExpandConstant('{app}\') + Name) then
    Exit;
  try
    F := TFileStream.Create(ExpandConstant('{app}\') + Name, OpenReadWrite);
    F.Free;
  except
    Result := True;
  end;
end;

// A copy that was updated while it ran still runs from the name the update moved it to.
function AnyRunning: Boolean;
begin
  Result := IsRunning('harness-view-app.exe') or IsRunning('harness-view.exe') or
    IsRunning('.harness-view-app.exe.hv-old') or IsRunning('.harness-view.exe.hv-old') or
    IsRunning('.harness-view-app.exe.hv-new') or IsRunning('.harness-view.exe.hv-new');
end;

function InitializeUninstall: Boolean;
begin
  Result := True;
  while Result and AnyRunning do
    Result := SuppressibleMsgBox(CustomMessage('CloseFirst'), mbError, MB_RETRYCANCEL, IDCANCEL) = IDRETRY;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Path, Dir: String;
  At: Integer;
begin
  if CurUninstallStep <> usPostUninstall then
    Exit;
  Dir := ExpandConstant('{app}');
  if not ReadPath(Path) then
    Exit;
  At := EntryAt(Path, Dir);
  if At = 0 then
    Exit;
  // The entry with the separator after it, or before it when it is the last one.
  if (At > 1) and (At + Length(Dir) > Length(Path)) then
    At := At - 1;
  Delete(Path, At, Length(Dir) + 1);
  if Path = '' then
    RegDeleteValue(HKCU, EnvKey, 'Path')
  else
    RegWriteExpandStringValue(HKCU, EnvKey, 'Path', Path);
end;
