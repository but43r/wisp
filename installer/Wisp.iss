#define Version GetStringFileInfo(AppExe, "ProductVersion")
#define Project "https://github.com/but43r/wisp"

[Setup]
AppId={{E9C537C2-3F26-4F36-A766-F915D37DAAC7}
AppName=Wisp
AppVersion={#Version}
AppPublisher=but43r
AppPublisherURL={#Project}
AppSupportURL={#Project}/issues
AppUpdatesURL={#Project}/releases/latest
VersionInfoVersion={#Version}.0
VersionInfoProductName=Wisp
VersionInfoDescription=Wisp Setup
DefaultDirName={localappdata}\Programs\Wisp
DefaultGroupName=Wisp
PrivilegesRequired=lowest
SetupArchitecture=x64
ArchitecturesAllowed=x64compatible
MinVersion=10.0
DisableProgramGroupPage=yes
DisableDirPage=auto
DisableWelcomePage=yes
DisableReadyPage=yes
UninstallDisplayIcon={app}\Wisp.exe
UninstallDisplayName=Wisp
SetupIconFile={#Assets}\Wisp.ico
WizardStyle=modern dark hidebevels
WizardSmallImageFile={#Assets}\Wisp.png
Compression=lzma2
SolidCompression=yes
OutputBaseFilename=Wisp-Setup-{#Version}-x64
CloseApplications=no
RestartApplications=no

[Files]
Source: "{#AppExe}"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\Wisp"; Filename: "{app}\Wisp.exe"; WorkingDir: "{app}"

[Run]
Filename: "{app}\Wisp.exe"; Description: "Launch Wisp"; Flags: nowait postinstall skipifsilent

[Messages]
WizardSelectDir=Install Wisp
SelectDirDesc=Choose where to install Wisp for your Windows account.
FinishedHeadingLabel=Wisp is installed
FinishedLabel=Open Wisp from the Start menu. Press Ctrl+Alt+M or click its tray icon to show the drop area.
FinishedLabelNoIcons=Press Ctrl+Alt+M or click the tray icon to show the drop area.

[Code]
const
  RunKey = 'Software\Microsoft\Windows\CurrentVersion\Run';
  RunName = 'Wisp Office';
  QuitHint = 'Right-click the Wisp tray icon and choose Quit Wisp. Then try again.';

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Result := '';
  if FindWindowByClassName('Wisp.Docx.Local.1') <> 0 then
    Result := QuitHint;
end;

function InitializeUninstall(): Boolean;
begin
  Result := FindWindowByClassName('Wisp.Docx.Local.1') = 0;
  if not Result and not UninstallSilent then
    MsgBox(QuitHint, mbInformation, MB_OK);
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Command: String;
begin
  if CurUninstallStep = usPostUninstall then
    if RegQueryStringValue(HKCU, RunKey, RunName, Command) then
      if CompareText(Command, ExpandConstant('"{app}\Wisp.exe" --startup')) = 0 then
        RegDeleteValue(HKCU, RunKey, RunName);
end;
