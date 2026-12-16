#ifndef AppVersion
  #define AppVersion "0.6.0"
#endif

[Setup]
AppId={{8D6D4D2E-4A9F-4C6B-9E3A-1D5B7F8C2A10}
AppName=ForwardClash
AppVersion={#AppVersion}
AppPublisher=ForwardClash
AppPublisherURL=https://github.com/park-bit/ForwardClash
AppSupportURL=https://github.com/park-bit/ForwardClash/issues
DefaultDirName={autopf}\ForwardClash
DefaultGroupName=ForwardClash
DisableDirPage=no
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ChangesEnvironment=yes
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
OutputDir={#OutDir}
OutputBaseFilename=ForwardClash-Setup-x64
SetupIconFile=..\assets\brand\icon.ico
UninstallDisplayIcon={app}\ForwardClash.ico

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "addtopath"; Description: "Add ForwardClash, adb, and scrcpy to PATH"; GroupDescription: "Additional tasks:"
Name: "sendto"; Description: "Add Send to -> ForwardClash Phone in File Explorer"; GroupDescription: "Additional tasks:"
Name: "startup"; Description: "Run ForwardClash on Windows startup"; GroupDescription: "Additional tasks:"
Name: "desktopicon"; Description: "Create a desktop shortcut"; GroupDescription: "Additional tasks:"; Flags: unchecked

[Files]
Source: "{#StageDir}\ForwardClash.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\tools\*"; DestDir: "{app}\tools"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "..\assets\brand\icon.ico"; DestDir: "{app}"; DestName: "ForwardClash.ico"; Flags: ignoreversion

[InstallDelete]
Type: files; Name: "{app}\ForwardClash.exe.bak-*"

[Icons]
Name: "{group}\ForwardClash"; Filename: "{app}\ForwardClash.exe"; IconFilename: "{app}\ForwardClash.ico"
Name: "{usersendto}\ForwardClash Phone"; Filename: "{app}\ForwardClash.exe"; Parameters: "send"; Tasks: sendto; IconFilename: "{app}\ForwardClash.ico"
Name: "{autodesktop}\ForwardClash"; Filename: "{app}\ForwardClash.exe"; Tasks: desktopicon; IconFilename: "{app}\ForwardClash.ico"

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "ForwardClash"; ValueData: """{app}\ForwardClash.exe"" --minimized"; Flags: uninsdeletevalue; Tasks: startup

[Run]
Filename: "{app}\ForwardClash.exe"; Description: "Launch ForwardClash"; Flags: nowait postinstall skipifsilent

[Code]
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  ResultCode: Integer;
begin
  Exec('taskkill.exe', '/F /T /IM ForwardClash.exe', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  Exec('taskkill.exe', '/F /T /IM adb.exe', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  Exec('taskkill.exe', '/F /T /IM scrcpy.exe', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  Sleep(300);
  Result := '';
end;

procedure EnvPathKey(var RootKey: Integer; var SubKey: String);
begin
  if IsAdminInstallMode then begin
    RootKey := HKEY_LOCAL_MACHINE;
    SubKey := 'SYSTEM\CurrentControlSet\Control\Session Manager\Environment';
  end else begin
    RootKey := HKEY_CURRENT_USER;
    SubKey := 'Environment';
  end;
end;

function PathContains(const Paths, Dir: String): Boolean;
begin
  Result := Pos(';' + Lowercase(Dir) + ';', ';' + Lowercase(Paths) + ';') > 0;
end;

procedure EnsureDirOnPath(const Dir: String);
var
  RootKey: Integer;
  SubKey, Paths: String;
begin
  EnvPathKey(RootKey, SubKey);
  if not RegQueryStringValue(RootKey, SubKey, 'Path', Paths) then
    Paths := '';
  if PathContains(Paths, Dir) then
    exit;
  if (Paths <> '') and (Paths[Length(Paths)] <> ';') then
    Paths := Paths + ';';
  Paths := Paths + Dir;
  RegWriteExpandStringValue(RootKey, SubKey, 'Path', Paths);
end;

procedure RemoveDirFromPath(const Dir: String);
var
  RootKey: Integer;
  SubKey, Paths, Target, Updated, Segment: String;
  P: Integer;
begin
  EnvPathKey(RootKey, SubKey);
  if not RegQueryStringValue(RootKey, SubKey, 'Path', Paths) then
    exit;
  Target := Lowercase(Dir);
  Updated := '';
  while Paths <> '' do begin
    P := Pos(';', Paths);
    if P > 0 then begin
      Segment := Copy(Paths, 1, P - 1);
      Delete(Paths, 1, P);
    end else begin
      Segment := Paths;
      Paths := '';
    end;
    if (Segment <> '') and (Lowercase(Segment) <> Target) then begin
      if Updated <> '' then
        Updated := Updated + ';';
      Updated := Updated + Segment;
    end;
  end;
  RegWriteExpandStringValue(RootKey, SubKey, 'Path', Updated);
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if (CurStep = ssPostInstall) and WizardIsTaskSelected('addtopath') then begin
    EnsureDirOnPath(ExpandConstant('{app}'));
    EnsureDirOnPath(ExpandConstant('{app}\tools'));
  end;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usPostUninstall then begin
    RemoveDirFromPath(ExpandConstant('{app}'));
    RemoveDirFromPath(ExpandConstant('{app}\tools'));
  end;
end;
