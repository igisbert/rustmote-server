; Rustmote per-user installer (no admin needed).
; Build payload first: cargo build --release
; Compile with: ISCC.exe installer\Rustmote.iss
; Override payload path when target\release\rustmote.exe is locked (running
; instance): ISCC.exe /DBuildExe=C:\path\to\rustmote.exe installer\Rustmote.iss

#define MyAppName "Rustmote"
#define MyAppVersion "0.1.0"
#ifndef BuildExe
  #define BuildExe "..\target\release\rustmote.exe"
#endif

[Setup]
AppId={{3F9C2A7E-8B4D-4E1A-9C2F-5D7B0A6E1F84}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppPublisher=Rustmote
DefaultDirName={localappdata}\Programs\Rustmote
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=output
OutputBaseFilename=RustmoteSetup-{#MyAppVersion}
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes
RestartApplications=no
UninstallDisplayName=Rustmote
UninstallDisplayIcon={app}\rustmote.ico
SetupIconFile=rustmote.ico

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
Name: "spanish"; MessagesFile: "compiler:Languages\Spanish.isl"

[Tasks]
Name: "desktopicon"; Description: "Crear acceso directo en el escritorio"; \
  GroupDescription: "Accesos directos:"; Flags: unchecked

[Files]
Source: "{#BuildExe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "rustmote.ico"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Rustmote"; Filename: "{app}\rustmote.exe"; IconFilename: "{app}\rustmote.ico"
Name: "{autodesktop}\Rustmote"; Filename: "{app}\rustmote.exe"; IconFilename: "{app}\rustmote.ico"; Tasks: desktopicon
; Explorer "Send to" entry: one file per invocation, packs go via the Server page
Name: "{sendto}\Rustmote"; Filename: "{app}\rustmote.exe"; IconFilename: "{app}\rustmote.ico"; Parameters: "--send ""%1"""

[Run]
Filename: "{app}\rustmote.exe"; Description: "Iniciar Rustmote"; \
  Flags: nowait postinstall skipifsilent unchecked

[Code]
var
  DeleteUserData: Boolean;

// {localappdata} is <profile>\AppData\Local; strip that suffix to get the
// profile folder itself, where Rustmote keeps %USERPROFILE%\.rustmote.
function ProfileDir: String;
var
  LocalDir: String;
begin
  LocalDir := ExpandConstant('{localappdata}');
  Result := LocalDir;
  if Copy(LocalDir, Length(LocalDir) - 13, 14) = '\AppData\Local' then
    Delete(Result, Length(Result) - 13, 14);
end;

function InitializeUninstall: Boolean;
begin
  Result := True;
  DeleteUserData := False;
  // Silent uninstalls never delete user data unprompted.
  if not UninstallSilent then
    if MsgBox('¿Borrar también tus datos de Rustmote (configuración, token ' +
       'e iconos propios) guardados en ' + ProfileDir + '\.rustmote?',
       mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES then
      DeleteUserData := True;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usUninstall then
  begin
    // Drop the autostart entry if the user ever enabled it.
    RegDeleteValue(HKEY_CURRENT_USER,
      'Software\Microsoft\Windows\CurrentVersion\Run', 'Rustmote');
    if DeleteUserData then
      DelTree(ProfileDir + '\.rustmote', True, True, True);
  end;
end;
