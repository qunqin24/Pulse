; Pulse for Windows, per user and without administrator rights. Compiled by windows/package.ps1 with
; Inno Setup 7, which is the first to ship both Chinese translations. See Docs/windows-packaging.md.

#ifndef Version
  #error Pass /DVersion=x.y.z
#endif
#ifndef Numbers
  #error Pass /DNumbers=x.y.z, the version without a preview's suffix
#endif
#ifndef Source
  #error Pass /DSource=folder
#endif
; The mutex of windows/Pulse/Program.cs.
#define Mutex "Local\Pulse.Windows"
#define RunKey "Software\Microsoft\Windows\CurrentVersion\Run"
#define ApprovedKey "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run"
#define LinkKey "Software\Classes\pulse"

[Setup]
AppId={{6F1B3C1E-9D4A-4B8E-A7C2-51D0E2F8B964}
AppName=Pulse
AppVersion={#Version}
AppVerName=Pulse {#Version}
AppPublisher=Pulse
AppPublisherURL=https://github.com/qunqin24/Pulse
VersionInfoVersion={#Numbers}
DefaultDirName={localappdata}\Programs\Pulse
; One place only: updating removes folders inside it.
DisableDirPage=yes
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
SetupIconFile=..\Pulse\Pulse.ico
UninstallDisplayIcon={app}\Pulse.exe
UninstallDisplayName=Pulse
Compression=lzma2/max
SolidCompression=yes
; Light or dark, as Windows is.
WizardStyle=modern dynamic
; Made by Scripts/windows-installer-art.sh, one for each scale of the screen.
WizardImageFile=art\side-*.png
WizardSmallImageFile=art\icon-*.png
; Pulse is introduced first. The page that only repeats the choices is left out for it.
DisableWelcomePage=no
DisableReadyPage=yes
ShowLanguageDialog=auto
; Otherwise an update would tick "start at sign-in" again after it was switched off in Pulse.
UsePreviousTasks=no
RestartApplications=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
Name: "chinesesimplified"; MessagesFile: "compiler:Languages\ChineseSimplified.isl"
Name: "chinesetraditional"; MessagesFile: "compiler:Languages\ChineseTraditional.isl"
Name: "japanese"; MessagesFile: "compiler:Languages\Japanese.isl"
Name: "korean"; MessagesFile: "compiler:Languages\Korean.isl"
Name: "russian"; MessagesFile: "compiler:Languages\Russian.isl"

[CustomMessages]
english.StartAtSignIn=Start Pulse when I sign in to Windows
english.DataExplanation=Your settings, saved keys and history stay on this computer unless you tick the box below.
english.DeleteData=Also delete my Pulse data
english.Continue=Continue
chinesesimplified.StartAtSignIn=登录 Windows 时启动 Pulse
chinesesimplified.DataExplanation=设置、已保存的密钥和历史记录会保留在这台电脑上，除非勾选下面的选项。
chinesesimplified.DeleteData=同时删除 Pulse 的数据
chinesesimplified.Continue=继续
chinesetraditional.StartAtSignIn=登入 Windows 時啟動 Pulse
chinesetraditional.DataExplanation=設定、已儲存的金鑰和歷史紀錄會保留在這部電腦上，除非勾選下面的選項。
chinesetraditional.DeleteData=同時刪除 Pulse 的資料
chinesetraditional.Continue=繼續
japanese.StartAtSignIn=Windows へのサインイン時に Pulse を起動する
japanese.DataExplanation=下のチェックボックスをオンにしない限り、設定、保存したキー、履歴はこのコンピューターに残ります。
japanese.DeleteData=Pulse のデータも削除する
japanese.Continue=続行
korean.StartAtSignIn=Windows에 로그인할 때 Pulse 시작
korean.DataExplanation=아래 확인란을 선택하지 않으면 설정, 저장한 키, 기록은 이 컴퓨터에 남습니다.
korean.DeleteData=Pulse 데이터도 삭제
korean.Continue=계속
russian.StartAtSignIn=Запускать Pulse при входе в Windows
russian.DataExplanation=Настройки, сохранённые ключи и история останутся на этом компьютере, если не установить флажок ниже.
russian.DeleteData=Удалить также данные Pulse
russian.Continue=Продолжить

[Tasks]
; Not offered when Pulse already starts at sign-in.
Name: "startup"; Description: "{cm:StartAtSignIn}"; Flags: unchecked; Check: not StartsAtSignIn

[InstallDelete]
; What an older version may have left that this one no longer has. Only these, and only over a Pulse.
Type: filesandordirs; Name: "{app}\Settings"; Check: OverPulse
Type: filesandordirs; Name: "{app}\dotnet"; Check: OverPulse
Type: files; Name: "{app}\*.dll"; Check: OverPulse
Type: files; Name: "{app}\*.json"; Check: OverPulse

[Files]
Source: "{#Source}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{autoprograms}\Pulse"; Filename: "{app}\Pulse.exe"

[Registry]
; The same value as windows/PulseSettings/Login.cs writes, and it too forgets Task Manager's "off".
Root: HKCU; Subkey: "{#RunKey}"; ValueType: string; ValueName: "Pulse"; ValueData: """{app}\Pulse.exe"""; Tasks: startup
Root: HKCU; Subkey: "{#ApprovedKey}"; ValueType: none; ValueName: "Pulse"; Flags: deletevalue; Tasks: startup
; pulse:// links, for this user. `--link` makes Pulse read the rest as a link and nothing else.
Root: HKCU; Subkey: "{#LinkKey}"; ValueType: string; ValueData: "URL:Pulse"
Root: HKCU; Subkey: "{#LinkKey}"; ValueType: string; ValueName: "URL Protocol"; ValueData: ""
Root: HKCU; Subkey: "{#LinkKey}\DefaultIcon"; ValueType: string; ValueData: """{app}\Pulse.exe"",0"
Root: HKCU; Subkey: "{#LinkKey}\shell\open\command"; ValueType: string; ValueData: """{app}\Pulse.exe"" --link ""%1"""

[Run]
Filename: "{app}\Pulse.exe"; Description: "{cm:LaunchProgram,Pulse}"; Flags: nowait postinstall skipifsilent
; A silent update has no last page, so Pulse is started again here if it was running.
Filename: "{app}\Pulse.exe"; Flags: nowait skipifnotsilent; Check: WasRunning

[UninstallRun]
; Claude Code would go on calling a program that is gone. Only a line that names this copy is changed.
Filename: "{app}\pulse-json.exe"; Parameters: "--disconnect-statusline"; Flags: runhidden; RunOnceId: "StatusLine"

[Code]
var
  FoundPulse, FoundRunning: Boolean;

function StartsAtSignIn: Boolean;
begin
  Result := RegValueExists(HKEY_CURRENT_USER, '{#RunKey}', 'Pulse');
end;

function OverPulse: Boolean;
begin
  Result := FoundPulse;
end;

function WasRunning: Boolean;
begin
  Result := FoundRunning;
end;

{ Ends the Pulse of this folder and no other program, whatever it is called. }
procedure StopPulse;
var
  Folder, Script: String;
  Code: Integer;
begin
  Folder := ExpandConstant('{app}\');
  StringChangeEx(Folder, '''', '''''', True);
  { Windows is asked for the paths: the uninstaller is a 32-bit program, and those cannot see where a
    64-bit one runs from. Pulse is asked to quit first, or its icon would stay beside the clock; what is
    still there after that is ended. The exit code is how many are left. }
  Script := '$p = @(Get-CimInstance Win32_Process | Where-Object { ' +
    '(''Pulse.exe'', ''PulseSettings.exe'') -contains $_.Name -and $_.ExecutablePath -and ' +
    '$_.ExecutablePath.StartsWith(''' + Folder + ''', [StringComparison]::OrdinalIgnoreCase) } | ' +
    'ForEach-Object { Get-Process -Id $_.ProcessId -ErrorAction SilentlyContinue }); ' +
    'if (@($p | Where-Object { $_.Name -eq ''Pulse'' }).Count) { ' +
    'try { [void][Threading.EventWaitHandle]::OpenExisting(''{#Mutex}.Quit'').Set(); ' +
    '$p | Wait-Process -Timeout 8 -ErrorAction SilentlyContinue } catch { } }; ' +
    '$p | Where-Object { -not $_.HasExited } | Stop-Process -Force -ErrorAction SilentlyContinue; ' +
    '$p | Wait-Process -Timeout 15 -ErrorAction SilentlyContinue; ' +
    'exit @($p | Where-Object { -not $_.HasExited }).Count';
  Exec(ExpandConstant('{sys}\WindowsPowerShell\v1.0\powershell.exe'),
    '-NoProfile -NonInteractive -Command "' + Script + '"', '', SW_HIDE, ewWaitUntilTerminated, Code);
  Log(Format('Stopping Pulse ended with %d', [Code]));
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  { Asked once, before anything is deleted. }
  FoundPulse := FileExists(ExpandConstant('{app}\Pulse.exe')) and FileExists(ExpandConstant('{app}\pulse_shell.dll'));
  FoundRunning := CheckForMutexes('{#Mutex}');
  StopPulse;
  Result := '';
end;

{ A box that starts unticked. Closing the window keeps the data too. }
function AskToDeleteData: Boolean;
var
  Form: TSetupForm;
  Explanation: TNewStaticText;
  Box: TNewCheckBox;
  Go: TNewButton;
begin
  Form := CreateCustomForm(420, 150, False, False);
  try
    Form.Caption := 'Pulse';

    Explanation := TNewStaticText.Create(Form);
    Explanation.Parent := Form;
    Explanation.AutoSize := False;
    Explanation.WordWrap := True;
    Explanation.SetBounds(ScaleX(16), ScaleY(16), Form.ClientWidth - ScaleX(32), ScaleY(48));
    Explanation.Caption := CustomMessage('DataExplanation');

    Box := TNewCheckBox.Create(Form);
    Box.Parent := Form;
    Box.SetBounds(ScaleX(16), ScaleY(72), Form.ClientWidth - ScaleX(32), ScaleY(20));
    Box.Caption := CustomMessage('DeleteData');
    Box.Checked := False;

    Go := TNewButton.Create(Form);
    Go.Parent := Form;
    Go.SetBounds(Form.ClientWidth - ScaleX(116), Form.ClientHeight - ScaleY(39), ScaleX(100), ScaleY(23));
    Go.Caption := CustomMessage('Continue');
    Go.ModalResult := mrOk;
    Go.Default := True;

    Result := (Form.ShowModal() = mrOk) and Box.Checked;
  finally
    Form.Free();
  end;
end;

procedure CurUninstallStepChanged(Step: TUninstallStep);
var
  DropData: Boolean;
  Value: String;
begin
  if Step <> usUninstall then
    exit;
  DropData := False;
  if not UninstallSilent then
    DropData := AskToDeleteData;
  StopPulse;
  { Only the entry for this copy: a portable Pulse elsewhere keeps its own. }
  if RegQueryStringValue(HKEY_CURRENT_USER, '{#RunKey}', 'Pulse', Value) and
    (CompareText(Value, '"' + ExpandConstant('{app}\Pulse.exe') + '"') = 0) then
  begin
    RegDeleteValue(HKEY_CURRENT_USER, '{#RunKey}', 'Pulse');
    RegDeleteValue(HKEY_CURRENT_USER, '{#ApprovedKey}', 'Pulse');
  end;
  if RegQueryStringValue(HKEY_CURRENT_USER, '{#LinkKey}\shell\open\command', '', Value) and
    (CompareText(Value, '"' + ExpandConstant('{app}\Pulse.exe') + '" --link "%1"') = 0) then
    RegDeleteKeyIncludingSubkeys(HKEY_CURRENT_USER, '{#LinkKey}');
  if DropData then
    DelTree(ExpandConstant('{localappdata}\Pulse'), True, True, True);
end;
