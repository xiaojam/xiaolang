[Setup]
AppId={{8F4E2C1A-9B3D-4E7A-A1C2-3D4E5F6A7B8C}
AppName=Xiaolang
AppVersion=1.0.3
AppPublisher=Xiaolang
AppPublisherURL=https://github.com/xiaojam/xiaolang
DefaultDirName={localappdata}\Programs\Xiaolang
DefaultGroupName=Xiaolang
UsePreviousAppDir=yes
UsePreviousGroup=yes
DisableDirPage=auto
DisableProgramGroupPage=auto
CloseApplications=yes
PrivilegesRequired=lowest
OutputDir=..\dist
OutputBaseFilename=xiao-windows-amd64-setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
ChangesEnvironment=yes
ChangesAssociations=yes

[Files]
Source: "..\dist\xiao-windows-amd64.exe"; DestDir: "{app}"; DestName: "xiao.exe"; Flags: ignoreversion

[Icons]
Name: "{group}\Xiaolang Playground"; Filename: "{app}\xiao.exe"
Name: "{group}\Uninstall Xiaolang"; Filename: "{uninstallexe}"

[Registry]
; Register .jam file association for current user
Root: HKCU; Subkey: "Software\Classes\.jam"; ValueType: string; ValueName: ""; ValueData: "XiaolangFile"; Flags: uninsdeletevalue
Root: HKCU; Subkey: "Software\Classes\XiaolangFile"; ValueType: string; ValueName: ""; ValueData: "Xiaolang Source File"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\XiaolangFile\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\xiao.exe"" run ""%1"""

[Code]
const
  EnvKey = 'Environment';
  UninstallRegKey = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{8F4E2C1A-9B3D-4E7A-A1C2-3D4E5F6A7B8C}_is1';

var
  MaintPage: TInputOptionWizardPage;
  IsExistingInstall: Boolean;
  SkipExitConfirm: Boolean;

procedure InitializeWizard();
begin
  IsExistingInstall := RegKeyExists(HKCU, UninstallRegKey);
  if IsExistingInstall then
  begin
    MaintPage := CreateInputOptionPage(
      wpWelcome,
      'Xiaolang is already installed',
      'Choose how you want to modify your Xiaolang installation.',
      'Select an action below and click Next:',
      True,
      False
    );
    MaintPage.Add('Update / Repair Xiaolang (update xiao.exe and repair PATH)');
    MaintPage.Add('Uninstall Xiaolang from this computer');
    MaintPage.SelectedValueIndex := 0;
  end;
end;

function NextButtonClick(CurPageID: Integer): Boolean;
var
  UninstallExe: string;
  ResultCode: Integer;
begin
  Result := True;
  if IsExistingInstall and (MaintPage <> nil) and (CurPageID = MaintPage.ID) then
  begin
    if MaintPage.SelectedValueIndex = 1 then
    begin
      if RegQueryStringValue(HKCU, UninstallRegKey, 'UninstallString', UninstallExe) then
      begin
        UninstallExe := RemoveQuotes(UninstallExe);
        Exec(UninstallExe, '', '', SW_SHOW, ewNoWait, ResultCode);
      end;
      SkipExitConfirm := True;
      WizardForm.Close;
      Result := False;
    end;
  end;
end;

procedure CancelButtonClick(CurPageID: Integer; var Cancel, Confirm: Boolean);
begin
  if SkipExitConfirm then
    Confirm := False;
end;

procedure CurStepChanged(CurStep: TSetupStep);
var
  Paths, AppDir: string;
begin
  if CurStep = ssPostInstall then
  begin
    AppDir := ExpandConstant('{app}');
    if not RegQueryStringValue(HKCU, EnvKey, 'Path', Paths) then
      Paths := '';
    if Pos(';' + Uppercase(AppDir) + ';', ';' + Uppercase(Paths) + ';') = 0 then
    begin
      if (Length(Paths) > 0) and (Paths[Length(Paths)] <> ';') then
        Paths := Paths + ';';
      Paths := Paths + AppDir;
      RegWriteStringValue(HKCU, EnvKey, 'Path', Paths);
    end;
  end;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Paths, AppDir, UpperPaths, UpperDir: string;
  P: Integer;
begin
  if CurUninstallStep = usPostUninstall then
  begin
    if RegQueryStringValue(HKCU, EnvKey, 'Path', Paths) then
    begin
      AppDir := ExpandConstant('{app}');
      UpperPaths := ';' + Uppercase(Paths) + ';';
      UpperDir := ';' + Uppercase(AppDir) + ';';
      P := Pos(UpperDir, UpperPaths);
      if P > 0 then
      begin
        Delete(Paths, P, Length(AppDir) + 1);
        if (Length(Paths) > 0) and (Paths[1] = ';') then
          Delete(Paths, 1, 1);
        if (Length(Paths) > 0) and (Paths[Length(Paths)] = ';') then
          Delete(Paths, Length(Paths), 1);
        RegWriteStringValue(HKCU, EnvKey, 'Path', Paths);
      end;
    end;
  end;
end;
