; Shile's installer (Phase 7 task 6), made with Inno Setup 6 by package.ps1, which passes:
;   Program  the shile.exe to install        Version  its version
;   OutDir   where the installer goes        Trial    (optional) a separate "Shile Trial"
;   Licences the text file of licences (licences.ps1), which goes beside the program
;
; For the current user only: no administrator rights, nothing outside their own folders and
; registry (S6). It never replaces or removes a Shile that's open. Uninstalling first has Shile take
; back what it put into Windows (crates/app/src/uninstall.rs), then asks whether its data goes too.

#ifdef Trial
  #define Name "Shile Trial"
  #define Id "{{6B0E3D0B-52C5-4B7E-9E0B-5A6D2F8C7A11}"
#else
  #define Name "Shile"
  ; Never changes: it's how a newer installer finds the Shile to update.
  #define Id "{{C2A1F1D4-8E0F-4C39-9D53-7F1B6E42A90E}"
#endif

[Setup]
AppId={#Id}
AppName={#Name}
AppVersion={#Version}
AppVerName={#Name} {#Version}
VersionInfoVersion={#Version}
DefaultDirName={autopf}\{#Name}
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
DisableProgramGroupPage=yes
; The folder is asked once, not when updating.
DisableDirPage=auto
DisableWelcomePage=yes
DisableReadyPage=yes
; Shile may be copying files: the user closes it, never the installer (see PrepareToInstall).
CloseApplications=no
WizardStyle=modern dynamic
SetupIconFile=..\crates\app\assets\shile.ico
; Shile's logo in the shape of the last page's side.
WizardImageFile=side.png
WizardImageFileDynamicDark=side.png
WizardSmallImageFile=..\docs\shile-logo\shile-logo-128.png
WizardSmallImageFileDynamicDark=..\docs\shile-logo\shile-logo-128.png
UninstallDisplayIcon={app}\shile.exe
UninstallDisplayName={#Name}
OutputDir={#OutDir}
OutputBaseFilename={#Name} {#Version} Setup
Compression=lzma2/max
SolidCompression=yes

[Messages]
WizardSelectTasks=Shortcuts
SelectTasksDesc=Shile is always in the Start menu.
SelectTasksLabel2=Where else would you like a shortcut?
FinishedHeadingLabel=[name] is installed
FinishedLabel=You'll find it in the Start menu. To remove it, go to Windows' Settings, then Apps.
FinishedLabelNoIcons=To remove it, go to Windows' Settings, then Apps.
ClickFinish=

[Tasks]
Name: desktop; Description: "Put a shortcut on the desktop"; Flags: unchecked

[Files]
Source: "{#Program}"; DestDir: "{app}"; DestName: "shile.exe"; Flags: ignoreversion
Source: "{#Licences}"; DestDir: "{app}"; DestName: "Licences.txt"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{#Name}"; Filename: "{app}\shile.exe"
Name: "{autodesktop}\{#Name}"; Filename: "{app}\shile.exe"; Tasks: desktop

[Run]
Filename: "{app}\shile.exe"; Description: "Open {#Name}"; Flags: postinstall nowait skipifsilent
Filename: "{app}\shile.exe"; Flags: nowait; Check: IsUpdate

[Code]
// The name a running Shile holds: the same as running_name in crates/core/src/launch.rs.
function RunningName(Program_: String): String;
begin
  Result := Lowercase(Program_);
  StringChangeEx(Result, '\', '/', True);
  // CheckForMutexes takes a list, parted by commas.
  StringChangeEx(Result, ',', ';', True);
  Result := 'ShileRunning-' + Result;
end;

function IsOpen: Boolean;
begin
  Result := CheckForMutexes(RunningName(ExpandConstant('{app}\shile.exe')));
end;

// It may be running with no window (Settings, Start-up): only its icon can quit it then.
function StillOpen: String;
begin
  Result := '{#Name} is open. Close it (let it finish any copying first), then try again.' + #13#10#13#10
    + 'No window to close? Right-click its icon in the system tray and choose Quit {#Name}.';
end;

// Started by Shile itself (crates/platform/src/update_file.rs), which is closing.
function IsUpdate: Boolean;
begin
  Result := ExpandConstant('{param:shileupdate|no}') = 'yes';
end;

// The last page before installing (there's no "Ready to install" page).
procedure CurPageChanged(Page: Integer);
begin
  if Page = wpSelectTasks then
    WizardForm.NextButton.Caption := SetupMessage(msgButtonInstall);
end;

// Text returned here is shown, and nothing is installed.
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Tries: Integer;
begin
  Result := '';
  // Up to 30 seconds for the Shile that started this to save and close.
  Tries := 0;
  while IsUpdate and IsOpen and (Tries < 150) do
  begin
    Sleep(200);
    Tries := Tries + 1;
  end;
  if DirExists(ExpandConstant('{app}\Shile data')) then
    Result := 'This folder holds a portable Shile, with its own settings. Go back and choose another folder.'
  else
    while (Result = '') and IsOpen do
      if SuppressibleMsgBox(StillOpen,
        mbInformation, MB_RETRYCANCEL, IDCANCEL) <> IDRETRY then
        Result := '{#Name} is still open, so nothing was changed.';
end;

// Has Shile put Windows back. Stops the uninstalling if that didn't work, unless the user insists:
// otherwise folders could be left opening with a program that's gone.
procedure TakeBack;
var
  Code: Integer;
  Done: Boolean;
begin
  Done := Exec(ExpandConstant('{app}\shile.exe'), '--before-uninstall', '', SW_HIDE, ewWaitUntilTerminated, Code)
    and (Code = 0);
  if not Done then
    if SuppressibleMsgBox('{#Name} couldn''t put back what opens folders in Windows. If "Open folders with Shile" is on, '
      + 'turn it off in Shile''s settings first, or folders may not open afterwards.' + #13#10#13#10
      + 'Uninstall anyway?', mbError, MB_YESNO or MB_DEFBUTTON2, IDNO) <> IDYES then
      Abort;
end;

procedure DeleteMatching(Folder, Pattern: String);
begin
  DelTree(Folder + '\' + Pattern, False, True, False);
end;

// Only files Shile makes: anything else in its folder stays, and so does the folder then.
procedure RemoveData(Folder: String);
begin
  DeleteMatching(Folder, '*.json');
  DeleteMatching(Folder, '*.json.tmp');
  DeleteMatching(Folder, 'shile.log');
  DeleteMatching(Folder, 'shile.old.log');
  DeleteMatching(Folder + '\index', '*.index');
  DeleteMatching(Folder + '\index', '*.index.tmp');
  DeleteMatching(Folder + '\index', '*.changes');
  DeleteMatching(Folder + '\index', '*.changes.tmp');
  RemoveDir(Folder + '\index');
  // A newer Shile's installer.
  DeleteMatching(Folder + '\update', 'Shile Setup.exe');
  RemoveDir(Folder + '\update');
  // Copies of packed files that were opened.
  DelTree(Folder + '\unpacked', True, True, True);
  RemoveDir(Folder);
end;

procedure CurUninstallStepChanged(Step: TUninstallStep);
var
  Data: String;
begin
  if Step = usUninstall then
  begin
    while IsOpen do
      if SuppressibleMsgBox(StillOpen,
        mbInformation, MB_RETRYCANCEL, IDCANCEL) <> IDRETRY then
        Abort;
    TakeBack;
  end
  else if Step = usPostUninstall then
  begin
    // The same place Shile itself looks (crates/core/src/data_folder.rs).
    Data := GetEnv('APPDATA');
    if (Data <> '') and DirExists(Data + '\Shile') then
      if SuppressibleMsgBox('Also delete Shile''s settings, favorites, tags and saved tabs?' + #13#10#13#10
        + 'Choose No to keep them for the next time you install Shile. Your own files aren''t touched either way.',
        mbConfirmation, MB_YESNO or MB_DEFBUTTON2, IDNO) = IDYES then
        RemoveData(Data + '\Shile');
  end;
end;
