; Inno Setup script for the per-user Windows installer, an alternative to installer.nsi.
; Build it with scripts/windows/make-innosetup.sh, which supplies the defines below.
; No binary assets are added here: the icon is the one already used by the game.

#ifndef DistDir
  #define DistDir "dist/windows"
#endif
#ifndef Version
  #define Version "0.0.0"
#endif
#ifndef OutputDir
  #define OutputDir "out"
#endif
#ifndef OutputName
  #define OutputName "ClassicOMSI-setup"
#endif
#ifndef IconFile
  #define IconFile "assets\icons\app\classicomsi.ico"
#endif

[Setup]
AppName=ClassicOMSI
; Kept stable across versions so a new setup updates the same installation.
AppId=ClassicOMSI
AppVersion={#Version}
AppVerName=ClassicOMSI {#Version}
AppPublisher=ClassicOMSI
AppPublisherURL=https://github.com/rafaelkaiz/ClassicOMSI
AppSupportURL=https://github.com/rafaelkaiz/ClassicOMSI/issues
AppUpdatesURL=https://github.com/rafaelkaiz/ClassicOMSI/releases/latest
; The same location as the NSIS installer: a writable folder, no administrator rights.
DefaultDirName={userpf}\ClassicOMSI
DefaultGroupName=ClassicOMSI
DisableProgramGroupPage=yes
UninstallDisplayName=ClassicOMSI
UninstallDisplayIcon={app}\classicomsi.exe
SetupIconFile={#IconFile}
Compression=lzma2/max
SolidCompression=yes
PrivilegesRequired=lowest
OutputDir={#OutputDir}
OutputBaseFilename={#OutputName}
WizardStyle=modern

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; Flags: checkedonce

[Files]
; Everything in the prepared release folder. The updater's state and leftovers stay
; outside the installation log: uninstalling must not remove a player's mods or saves.
Source: "{#DistDir}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs; Excludes: ".classicomsi-files,.classicomsi-previous,\.classicomsi-update\*,*.old-update,*.bad-update,*.lnk"

[Icons]
Name: "{group}\ClassicOMSI"; Filename: "{app}\classicomsi.exe"; IconFilename: "{app}\classicomsi.exe"
Name: "{userdesktop}\ClassicOMSI"; Filename: "{app}\classicomsi.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\classicomsi.exe"; Description: "Launch ClassicOMSI"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
; Files the launcher may have added after the install: the optional NVIDIA DLLs and
; the updater's working files. Player content is deliberately not listed here.
Type: files; Name: "{app}\sl.interposer.dll"
Type: files; Name: "{app}\sl.common.dll"
Type: files; Name: "{app}\sl.dlss.dll"
Type: files; Name: "{app}\nvngx_dlss.dll"
Type: files; Name: "{app}\sl.dlss_g.dll"
Type: files; Name: "{app}\nvngx_dlssg.dll"
Type: files; Name: "{app}\sl.reflex.dll"
Type: files; Name: "{app}\sl.pcl.dll"
Type: files; Name: "{app}\reflex.license.txt"
Type: files; Name: "{app}\nvngx_dlss.license.txt"
Type: files; Name: "{app}\NVIDIA-Streamline-LICENSE.txt"
Type: files; Name: "{app}\NVIDIA-Streamline-NOTICE.txt"
Type: files; Name: "{app}\*.old-update"
Type: files; Name: "{app}\*.bad-update"
Type: files; Name: "{app}\.classicomsi-files"
Type: files; Name: "{app}\.classicomsi-previous"
Type: filesandordirs; Name: "{app}\.classicomsi-update"

[Code]
// Files added by in-app updates are not in Inno's uninstall log. The launcher lists them in
// .classicomsi-files; remove them here just as installer.nsi does. Entries with a path separator
// are skipped, so a bad manifest cannot delete anything outside the game folder.
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Manifest: string;
  Names: TArrayOfString;
  I: Integer;
  Name: string;
begin
  if CurUninstallStep <> usUninstall then
    Exit;
  Manifest := ExpandConstant('{app}\.classicomsi-files');
  if not FileExists(Manifest) then
    Exit;
  if not LoadStringsFromFile(Manifest, Names) then
    Exit;
  for I := 0 to GetArrayLength(Names) - 1 do
  begin
    Name := Trim(Names[I]);
    if (Name <> '') and (Name <> '.') and (Name <> '..') and
       (Pos('\', Name) = 0) and (Pos('/', Name) = 0) then
      DeleteFile(ExpandConstant('{app}\') + Name);
  end;
end;
