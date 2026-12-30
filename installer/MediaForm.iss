; MediaForm installer (PLAN M7.2): per user, no administrator rights, silent-capable for the updater. It closes a
; running MediaForm and starts it again afterwards, and registers the file types by calling the program, which
; also removes them on uninstall. The AppId never changes once a build has been released (PLAN §4.4, DEC-020).
; /DDrill (scripts\update-drill.ps1 only) makes the update drill's installers: an AppId of their own, no shortcuts and
; no file-type steps, so installing and uninstalling them never touches an installed MediaForm (DEC-067).
#define AppName "MediaForm"
#define ExeName "MediaForm.exe"
#ifndef AppVersion
#define AppVersion "0.0.0.0"
#endif
#ifndef SourceDir
#define SourceDir "..\dist\win-x64"
#endif
#ifndef OutputDir
#define OutputDir "..\dist"
#endif

[Setup]
#ifdef Drill
AppId={{5928F6A1-AF9F-4AEA-A384-9332ADB9C898}
UninstallDisplayName={#AppName} (update drill)
#else
AppId={{7C526CFF-4677-4054-BDC4-4DCDFF987AC8}
UninstallDisplayName={#AppName}
#endif
AppName={#AppName}
AppVersion={#AppVersion}
AppPublisher=MediaForm
AppPublisherURL=https://github.com/rockenrooster/MediaForm
DefaultDirName={localappdata}\Programs\{#AppName}
DisableDirPage=yes
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
OutputDir={#OutputDir}
OutputBaseFilename=MediaForm-Setup
SetupIconFile=..\assets\MediaForm.ico
UninstallDisplayIcon={app}\{#ExeName}
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
CloseApplications=yes
CloseApplicationsFilter={#ExeName}
RestartApplications=yes
VersionInfoVersion={#AppVersion}
VersionInfoCompany=MediaForm
VersionInfoDescription={#AppName} Setup
VersionInfoProductName={#AppName}
VersionInfoProductVersion={#AppVersion}

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; GroupDescription: "Additional shortcuts:"; Flags: unchecked
Name: "filetypes"; Description: "Offer MediaForm for video and audio files (you choose the default in Windows Settings)"; GroupDescription: "File types:"

[Files]
Source: "{#SourceDir}\{#ExeName}"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\libmpv-2.dll"; DestDir: "{app}"; Flags: ignoreversion
; The JPEG XL decoder (DEC-070).
Source: "{#SourceDir}\mf_jxl.dll"; DestDir: "{app}"; Flags: ignoreversion
; Explorer's thumbnails (DEC-072). Windows' host process may still hold the one that is replaced.
Source: "{#SourceDir}\mf_thumbs.dll"; DestDir: "{app}"; Flags: ignoreversion; BeforeInstall: SetThumbnailsAside
Source: "{#SourceDir}\build-info.json"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\LICENSE.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\THIRD-PARTY-NOTICES.md"; DestDir: "{app}"; Flags: ignoreversion
; The engine's licence and its per-library notices (MediaForm's own engine build, DEC-050).
Source: "{#SourceDir}\LICENSE.LGPL-2.1.txt"; DestDir: "{app}"; Flags: ignoreversion skipifsourcedoesntexist
Source: "{#SourceDir}\THIRD-PARTY-ENGINE.txt"; DestDir: "{app}"; Flags: ignoreversion skipifsourcedoesntexist
; The shader cache a fresh install starts with (DEC-035).
Source: "{#SourceDir}\shader-cache\*"; DestDir: "{app}\shader-cache"; Flags: ignoreversion skipifsourcedoesntexist

#ifndef Drill
[Icons]
; The shortcut carries the app user model id so the media overlay and taskbar show MediaForm's name and icon.
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#ExeName}"; AppUserModelID: "MediaForm.App"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#ExeName}"; AppUserModelID: "MediaForm.App"; Tasks: desktopicon
#endif

[Run]
#ifndef Drill
Filename: "{app}\{#ExeName}"; Parameters: "--register"; Flags: runhidden waituntilterminated; Tasks: filetypes; StatusMsg: "Registering file types..."
#endif
Filename: "{app}\{#ExeName}"; Description: "Start {#AppName}"; Flags: nowait postinstall skipifsilent
; After a silent install (the updater) MediaForm starts again and continues where playback was. /NOLAUNCH (for
; deployment tools and the installer test) leaves it closed.
Filename: "{app}\{#ExeName}"; Flags: nowait skipifnotsilent; Check: LaunchAfterSilentInstall

[Code]
{ A library that is loaded cannot be deleted or replaced, but it can be moved: out of the way, to the folder for temporary
  files, from where the next setup or uninstall deletes it. }
procedure SetThumbnailsAside;
var
  Old: String;
begin
  DelTree(ExpandConstant('{%TEMP}\MediaForm-thumbs-*.tmp'), False, True, False);
  Old := ExpandConstant('{app}\mf_thumbs.dll');
  if FileExists(Old) and not DeleteFile(Old) then
    RenameFile(Old, ExpandConstant('{%TEMP}\MediaForm-thumbs-') + GetDateTimeString('yyyymmddhhnnss', #0, #0) + '.tmp');
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usUninstall then
    SetThumbnailsAside;
end;

function LaunchAfterSilentInstall: Boolean;
var
  I: Integer;
begin
  Result := True;
  for I := 1 to ParamCount do
    if CompareText(ParamStr(I), '/NOLAUNCH') = 0 then
      Result := False;
end;

#ifndef Drill
[UninstallRun]
Filename: "{app}\{#ExeName}"; Parameters: "--unregister"; Flags: runhidden waituntilterminated; RunOnceId: "UnregisterFileTypes"
#endif
