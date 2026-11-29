; Downtone — Inno Setup 6 Windows Installer Script
; Build via: installer\windows\build-installer.ps1
; Or directly:
;   ISCC.exe /DAppVersion=0.1.0 installer\windows\downtone.iss
; Optional bundled yt-dlp + ffmpeg:
;   ISCC.exe /DAppVersion=0.1.0 /DBundleTools=1 installer\windows\downtone.iss

#ifndef AppVersion
  #define AppVersion "0.1.0"
#endif

#ifndef SourceBinary
  #define SourceBinary "..\..\target\release\downtone.exe"
#endif

#ifndef OutputDir
  #define OutputDir "..\..\dist"
#endif

#define AppName "Downtone"
#define AppPublisher "Downtone"
#define AppExeName "downtone.exe"

[Setup]
AppId={{7D8E9B32-4C6F-4A9E-9F53-8B2E71A3C601}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher={#AppPublisher}
DefaultDirName={autopf}\{#AppName}
DefaultGroupName={#AppName}
AllowNoIcons=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog commandline
OutputDir={#OutputDir}
#ifdef BundleTools
OutputBaseFilename=Downtone-Setup-{#AppVersion}-x64-full
#else
OutputBaseFilename=Downtone-Setup-{#AppVersion}-x64
#endif
SetupIconFile=..\..\assets\icons\downtone.ico
UninstallDisplayIcon={app}\{#AppExeName}
UninstallDisplayName={#AppName}
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
DisableProgramGroupPage=yes
ChangesEnvironment=yes
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
Name: "hungarian"; MessagesFile: "compiler:Languages\Hungarian.isl"

[CustomMessages]
english.AddToPath=Add Downtone to PATH (launch from terminal)
hungarian.AddToPath=Downtone hozzáadása a PATH-hoz (indítás terminálból)
english.RemoveUserData=Do you also want to remove Downtone settings and download history?
hungarian.RemoveUserData=El szeretnéd távolítani a Downtone beállításait és letöltési előzményeit is?

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"
Name: "addtopath"; Description: "{cm:AddToPath}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#SourceBinary}"; DestDir: "{app}"; Flags: ignoreversion
#ifdef BundleTools
Source: "staging\bin\*"; DestDir: "{app}\bin"; Flags: ignoreversion recursesubdirs createallsubdirs skipifsourcedoesntexist
#endif

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#AppExeName}"; IconFilename: "{app}\{#AppExeName}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExeName}"; IconFilename: "{app}\{#AppExeName}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#AppExeName}"; Description: "{cm:LaunchProgram,{#StringChange(AppName, '&', '&&')}}"; Flags: nowait postinstall skipifsilent

[Code]
const
  EnvKeyUser = 'Environment';
  EnvKeyMachine = 'SYSTEM\CurrentControlSet\Control\Session Manager\Environment';

function GetEnvRootKey: Integer;
begin
  if IsAdminInstallMode then
    Result := HKEY_LOCAL_MACHINE
  else
    Result := HKEY_CURRENT_USER;
end;

function GetEnvSubKey: String;
begin
  if IsAdminInstallMode then
    Result := EnvKeyMachine
  else
    Result := EnvKeyUser;
end;

procedure AddDirToPath(Dir: String);
var
  Paths: String;
begin
  if not RegQueryStringValue(GetEnvRootKey, GetEnvSubKey, 'Path', Paths) then
    Paths := '';

  if Pos(';' + Uppercase(Dir) + ';', ';' + Uppercase(Paths) + ';') > 0 then
    Exit;

  if (Paths <> '') and (Paths[Length(Paths)] <> ';') then
    Paths := Paths + ';';
  Paths := Paths + Dir;

  RegWriteExpandStringValue(GetEnvRootKey, GetEnvSubKey, 'Path', Paths);
end;

procedure RemoveDirFromPath(Dir: String);
var
  Paths, UpperPaths, UpperDir: String;
  P: Integer;
begin
  if not RegQueryStringValue(GetEnvRootKey, GetEnvSubKey, 'Path', Paths) then
    Exit;

  UpperPaths := ';' + Uppercase(Paths) + ';';
  UpperDir := ';' + Uppercase(Dir) + ';';
  P := Pos(UpperDir, UpperPaths);
  if P = 0 then
    Exit;

  Delete(Paths, P, Length(Dir) + 1);
  if (Paths <> '') and (Paths[Length(Paths)] = ';') then
    Delete(Paths, Length(Paths), 1);
  if (Paths <> '') and (Paths[1] = ';') then
    Delete(Paths, 1, 1);

  RegWriteExpandStringValue(GetEnvRootKey, GetEnvSubKey, 'Path', Paths);
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if (CurStep = ssPostInstall) and WizardIsTaskSelected('addtopath') then
    AddDirToPath(ExpandConstant('{app}'));
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  ConfigDir, DataDir: String;
begin
  if CurUninstallStep = usPostUninstall then
  begin
    RemoveDirFromPath(ExpandConstant('{app}'));

    if not UninstallSilent then
    begin
      ConfigDir := ExpandConstant('{userappdata}\downtone');
      DataDir := ExpandConstant('{localappdata}\downtone');
      if (DirExists(ConfigDir) or DirExists(DataDir)) and
         (MsgBox(CustomMessage('RemoveUserData'), mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES) then
      begin
        if DirExists(ConfigDir) then
          DelTree(ConfigDir, True, True, True);
        if DirExists(DataDir) then
          DelTree(DataDir, True, True, True);
      end;
    end;
  end;
end;
