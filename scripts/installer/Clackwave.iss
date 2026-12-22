; Clackwave 1.2.1 installer (Inno Setup 7.1.1+).
; Build with scripts\build-installer.ps1 (runs ISCC.exe on this file).
; Paths are relative to this file (scripts\installer\).

#define MyAppName "Clackwave"
#define MyAppVersion "1.2.1"
#define MyAppPublisher "Clackwave"
#define MyAppExeName "Clackwave.exe"
#define MyAppId "{{B7A1D3E5-2C4F-4E6A-8B9D-0F1E2D3C4B5A}"

[Setup]
AppId={#MyAppId}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppVerName={#MyAppName} {#MyAppVersion}
AppPublisher={#MyAppPublisher}
AppCopyright=MIT License. Keyboard sounds from Mechvibes (CC BY 4.0) - see CREDITS.md.
VersionInfoVersion=1.2.1.0
VersionInfoProductVersion=1.2.1
VersionInfoTextVersion=1.2.1
VersionInfoProductName={#MyAppName}
VersionInfoDescription={#MyAppName} Setup
VersionInfoCompany={#MyAppPublisher}
VersionInfoCopyright=Keyboard sounds: Hai Nguyen (Mechvibes), CC BY 4.0.
DefaultDirName={code:GetDefaultDir}
DefaultGroupName={#MyAppName}
DisableProgramGroupPage=yes
AllowNoIcons=yes
PrivilegesRequired=admin
PrivilegesRequiredOverridesAllowed=dialog commandline
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
WizardStyle=modern dynamic
OutputDir=..\..\dist
OutputBaseFilename=Clackwave-{#MyAppVersion}-Setup-x64
SetupIconFile=..\..\assets\icons\app.ico
UninstallDisplayIcon={app}\{#MyAppExeName}
UninstallDisplayName={#MyAppName} {#MyAppVersion}
UninstallDisplaySize=25000
Compression=lzma2/max
SolidCompression=yes
CloseApplications=no
RestartApplications=no
InfoBeforeFile=..\..\docs\INSTALL_NOTES.txt
SetupLogging=yes
ShowTasksTreeLines=yes

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: checkedonce

[Files]
Source: "..\..\dist\{#MyAppExeName}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\docs\README.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\CREDITS.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion
Source: "..\..\licenses\CC-BY-4.0.txt"; DestDir: "{app}\licenses"; Flags: ignoreversion
Source: "..\..\licenses\MIT.txt"; DestDir: "{app}\licenses"; Flags: ignoreversion
Source: "..\..\licenses\THIRD-PARTY-NOTICES.txt"; DestDir: "{app}\licenses"; Flags: ignoreversion
Source: "..\..\licenses\Apache-2.0.txt"; DestDir: "{app}\licenses"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; Comment: "Mechanical keyboard sounds"
Name: "{autoprograms}\Uninstall {#MyAppName}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; Tasks: desktopicon; Comment: "Mechanical keyboard sounds"

[Run]
Filename: "{app}\{#MyAppExeName}"; Description: "{cm:LaunchProgram,{#MyAppName}}"; Flags: nowait postinstall skipifsilent runasoriginaluser
Filename: "{app}\Clackwave.exe"; Description: "Launch Clackwave"; Flags: nowait runasoriginaluser; Check: UpdateLaunchRequested

[Code]
// Clackwave uses FindWindow/PostMessage only to politely ask a running copy to quit (the same
// command its tray menu's Quit item sends) before files are replaced or removed.
function FindWindowW(lpClassName: String; lpWindowName: Integer): HWND;
  external 'FindWindowW@user32.dll stdcall';
function PostMessageW(hWnd: HWND; Msg: Cardinal; wParam, lParam: Integer): Boolean;
  external 'PostMessageW@user32.dll stdcall';

const
  CLACKWAVE_CLASS = 'ClackwaveMainWindow';
  WM_APP_TRAY_CMD = $800E;
  CMD_TRAY_QUIT = 103;

function GetDefaultDir(Param: string): string;
begin
  if DirExists('D:\') then
  begin
    if IsAdminInstallMode then
      Result := 'D:\Program Files\Clackwave'
    else
      Result := 'D:\Clackwave'
  end
  else
  begin
    if IsAdminInstallMode then
      Result := ExpandConstant('{autopf}\Clackwave')
    else
      Result := ExpandConstant('{localappdata}\Programs\Clackwave')
  end;
end;

function CloseRunningClackwave(): Boolean;
var
  h: HWND;
  i: Integer;
begin
  Result := True;
  h := FindWindowW(CLACKWAVE_CLASS, 0);
  while h <> 0 do
  begin
    PostMessageW(h, WM_APP_TRAY_CMD, CMD_TRAY_QUIT, 0);
    for i := 1 to 60 do
    begin
      Sleep(100);
      if FindWindowW(CLACKWAVE_CLASS, 0) = 0 then
        Break;
    end;
    if FindWindowW(CLACKWAVE_CLASS, 0) <> 0 then
    begin
      Result := False;
      Exit;
    end;
    h := FindWindowW(CLACKWAVE_CLASS, 0);
  end;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Result := '';
  if not CloseRunningClackwave() then
    Result := 'Clackwave is still running. Right-click its icon in the system tray, choose Quit, and then click Next again to continue.';
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usUninstall then
  begin
    CloseRunningClackwave();
    // Remove the optional "Start with Windows" entry for the current user.
    RegDeleteValue(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Run', 'Clackwave');
  end;
end;

// Silent update relaunch: the updater starts the setup with /LAUNCH=1 so Clackwave is started
// again (as the original user) once the new version has been installed.
function UpdateLaunchRequested: Boolean;
begin
  Result := CompareText(ExpandConstant('{param:LAUNCH|0}'), '1') = 0;
end;
