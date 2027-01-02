; OpenUTAU++ v0.4.0.0 Inno Setup Script (Inno Setup 6 / 7)
#define MyAppName "OpenUTAU++"
#define MyAppShortName "OU++"
#define MyAppVersion "0.4.0.0"
#define MyAppPublisher "OpenUTAU++ Contributors"
#define MyAppURL "https://github.com/aish22811-art/OpenUTAU-Plus-Plus"
#define MyAppExeName "OpenUTAU++.exe"
#define PublishDir "..\bin\win-x64"
#define VCRedistFile "VC_redist.x64.exe"

[Setup]
AppId={{8E5F4E6C-7C9B-4B4C-A7E9-2B4C9D6E0400}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppVerName={#MyAppName} {#MyAppVersion}
AppPublisher={#MyAppPublisher}
AppPublisherURL={#MyAppURL}
AppSupportURL={#MyAppURL}/issues
AppUpdatesURL={#MyAppURL}/releases
DefaultDirName={autopf}\{#MyAppName}
DefaultGroupName={#MyAppName}
DisableProgramGroupPage=yes
; Ask "Install for me only" vs "Install for all users" first.
; Per-user skips the directory picker and installs straight to %LOCALAPPDATA%\Programs\OpenUTAU++.
; All-users requests admin privileges and shows the location picker.
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=dist
OutputBaseFilename=OUPP_winx64_0400
SetupIconFile=..\OpenUtau\Assets\openutau-plus.ico
UninstallDisplayIcon={app}\{#MyAppExeName}
LicenseFile=EULA.txt
InfoBeforeFile=WhatOUPPCanDo.txt
ChangesAssociations=yes
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes
RestartApplications=no

[Messages]
WelcomeLabel1=Welcome to OUPP Installer
WelcomeLabel2=This will install OpenUTAU++ v{#MyAppVersion} on your computer.%n%nIt is recommended that you close all other applications before continuing.
FinishedHeadingLabel=OUPP Installation Complete
FinishedLabelNoIcons=Setup has finished installing OpenUTAU++ on your computer.
FinishedLabel=Setup has finished installing OpenUTAU++ on your computer. You may launch the application now or click Finish to close the installer.

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "startmenuicon"; Description: "Create a &Start Menu shortcut"; GroupDescription: "Shortcuts:"
Name: "desktopicon"; Description: "Create a &Desktop shortcut"; GroupDescription: "Shortcuts:"
Name: "assoc_oup"; Description: ".oup  (OpenUTAU++ Project) - skipped if already owned by another app"; GroupDescription: "File Associations:"
Name: "assoc_ustx"; Description: ".ustx (OpenUtau Sequence) - skipped if already owned by another app"; GroupDescription: "File Associations:"; Flags: unchecked
Name: "assoc_loid"; Description: ".loid (Freeloid Project) - skipped if already owned by another app"; GroupDescription: "File Associations:"; Flags: unchecked
Name: "assoc_svp"; Description: ".svp  (Synthesizer V Project) - skipped if already owned by another app"; GroupDescription: "File Associations:"; Flags: unchecked
Name: "assoc_vpr"; Description: ".vpr  (VOCALOID Project) - skipped if already owned by another app"; GroupDescription: "File Associations:"; Flags: unchecked
Name: "assoc_vsqx"; Description: ".vsqx (VOCALOID3/4 Project) - skipped if already owned by another app"; GroupDescription: "File Associations:"; Flags: unchecked

[Files]
Source: "{#PublishDir}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "HowToSetupVoicebanks.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#VCRedistFile}"; DestDir: "{tmp}"; Flags: deleteafterinstall

[Icons]
Name: "{autoprograms}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; Tasks: startmenuicon
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; Tasks: desktopicon

[Registry]
; ProgID definitions (removed cleanly on uninstall)
Root: HKA; Subkey: "Software\Classes\OpenUTAUPlusPlus.Project"; ValueType: string; ValueName: ""; ValueData: "OpenUTAU++ Project File"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\OpenUTAUPlusPlus.Project\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\{#MyAppExeName},0"
Root: HKA; Subkey: "Software\Classes\OpenUTAUPlusPlus.Project\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#MyAppExeName}"" ""%1"""

; File extension associations (only written when NOT already owned by another program)
Root: HKA; Subkey: "Software\Classes\.oup"; ValueType: string; ValueName: ""; ValueData: "OpenUTAUPlusPlus.Project"; Flags: uninsdeletevalue; Tasks: assoc_oup; Check: ShouldAssociate('.oup')
Root: HKA; Subkey: "Software\Classes\.ustx"; ValueType: string; ValueName: ""; ValueData: "OpenUTAUPlusPlus.Project"; Flags: uninsdeletevalue; Tasks: assoc_ustx; Check: ShouldAssociate('.ustx')
Root: HKA; Subkey: "Software\Classes\.loid"; ValueType: string; ValueName: ""; ValueData: "OpenUTAUPlusPlus.Project"; Flags: uninsdeletevalue; Tasks: assoc_loid; Check: ShouldAssociate('.loid')
Root: HKA; Subkey: "Software\Classes\.svp"; ValueType: string; ValueName: ""; ValueData: "OpenUTAUPlusPlus.Project"; Flags: uninsdeletevalue; Tasks: assoc_svp; Check: ShouldAssociate('.svp')
Root: HKA; Subkey: "Software\Classes\.vpr"; ValueType: string; ValueName: ""; ValueData: "OpenUTAUPlusPlus.Project"; Flags: uninsdeletevalue; Tasks: assoc_vpr; Check: ShouldAssociate('.vpr')
Root: HKA; Subkey: "Software\Classes\.vsqx"; ValueType: string; ValueName: ""; ValueData: "OpenUTAUPlusPlus.Project"; Flags: uninsdeletevalue; Tasks: assoc_vsqx; Check: ShouldAssociate('.vsqx')

[Run]
Filename: "{tmp}\{#VCRedistFile}"; Parameters: "/install /quiet /norestart"; StatusMsg: "Installing Microsoft Visual C++ Redistributable (x64)..."; Flags: waituntilterminated; Check: NeedsVCRedist
Filename: "{app}\{#MyAppExeName}"; Description: "Run {#MyAppShortName}"; Flags: nowait postinstall skipifsilent

[Code]
var
  VoicebankGuidePage: TOutputMsgMemoWizardPage;

procedure InitializeWizard;
var
  GuideText: AnsiString;
begin
  VoicebankGuidePage := CreateOutputMsgMemoPage(
    wpInfoBefore,
    'How to Set Up Voicebanks',
    'How to make VOCALOID, SynthV1, SynthV2, SVFlat, and DeepVocal voicebanks work',
    'You can also read this guide later in HowToSetupVoicebanks.txt inside the install folder.',
    ''
  );
  ExtractTemporaryFile('HowToSetupVoicebanks.txt');
  if LoadStringFromFile(ExpandConstant('{tmp}\HowToSetupVoicebanks.txt'), GuideText) then
    VoicebankGuidePage.RichEditViewer.Text := String(GuideText);
end;

procedure CurPageChanged(CurPageID: Integer);
var
  I: Integer;
begin
  if CurPageID = wpSelectTasks then
  begin
    for I := 0 to WizardForm.TasksList.Items.Count - 1 do
    begin
      if Pos('.oup', Trim(WizardForm.TasksList.Items[I])) = 1 then
      begin
        WizardForm.TasksList.Checked[I] := True;
        WizardForm.TasksList.ItemEnabled[I] := False;
      end;
    end;
  end;
end;

function IsOwnProgId(const ProgId: string): Boolean;
begin
  Result := (ProgId = '') or
            (CompareText(ProgId, 'OpenUTAUPlusPlus.Project') = 0) or
            (CompareText(ProgId, 'OpenUtauFile') = 0);
end;

function ShouldAssociate(const Ext: string): Boolean;
var
  Existing: string;
begin
  Result := True;
  { Check per-user Explorer UserChoice override first. }
  if RegQueryStringValue(HKCU,
       'Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\' + Ext + '\UserChoice',
       'ProgId', Existing) then
  begin
    if not IsOwnProgId(Existing) then
    begin
      Log('Skipping association for ' + Ext + ': owned by ' + Existing + ' (UserChoice)');
      Result := False;
      Exit;
    end;
  end;
  { Check per-user and machine class registrations. }
  if RegQueryStringValue(HKCU, 'Software\Classes\' + Ext, '', Existing) then
  begin
    if not IsOwnProgId(Existing) then
    begin
      Log('Skipping association for ' + Ext + ': owned by ' + Existing + ' (HKCU)');
      Result := False;
      Exit;
    end;
  end;
  if RegQueryStringValue(HKLM, 'Software\Classes\' + Ext, '', Existing) then
  begin
    if not IsOwnProgId(Existing) then
    begin
      Log('Skipping association for ' + Ext + ': owned by ' + Existing + ' (HKLM)');
      Result := False;
      Exit;
    end;
  end;
end;

function NeedsVCRedist: Boolean;
var
  Installed: Cardinal;
begin
  if RegQueryDWordValue(HKLM, 'SOFTWARE\Microsoft\VisualStudio\14.0\VC\Runtimes\x64', 'Installed', Installed) then
    Result := (Installed <> 1)
  else
    Result := True;
end;

function ShouldSkipPage(PageID: Integer): Boolean;
begin
  { Per-user install ("Install for me only") skips the folder picker and goes straight to LocalAppData. }
  if (PageID = wpSelectDir) and (not IsAdminInstallMode) then
    Result := True
  else
    Result := False;
end;

procedure CurStepChanged(CurStep: TSetupStep);
var
  MarkerPath: string;
begin
  if CurStep = ssPostInstall then
  begin
    MarkerPath := ExpandConstant('{app}\installed.txt');
    SaveStringToFile(MarkerPath, 'yes', False);
  end;
end;
