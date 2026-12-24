[Setup]
AppName=Xiaolang
AppVersion=1.0.1
AppPublisher=Xiaolang
AppPublisherURL=https://github.com/xiaojam/xiaolang
DefaultDirName={localappdata}\Programs\Xiaolang
DefaultGroupName=Xiaolang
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
