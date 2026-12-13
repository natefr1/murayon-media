; MURAYON Media installer (Inno Setup 6)
; Installs per user by default (no administrator rights needed); "Install for all users" is offered.

#ifndef AppVersion
  #define AppVersion "0.1.1"
#endif
#define AppName "MURAYON Media"
#define AppExe "murayon-media.exe"
#define AppId "{{6E1C3A55-8D4B-4F3B-9E61-4B7D2C9A1F10}"

[Setup]
AppId={#AppId}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher=MURAYON
AppCopyright=© MURAYON
DefaultDirName={autopf}\{#AppName}
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
OutputDir=output
OutputBaseFilename=MURAYON-Media-Setup-{#AppVersion}
SetupIconFile=..\assets\brand\app.ico
UninstallDisplayIcon={app}\{#AppExe}
UninstallDisplayName={#AppName}
WizardStyle=modern
WizardImageFile=..\assets\brand\wizard_large.bmp
WizardSmallImageFile=..\assets\brand\wizard_small.bmp
Compression=lzma2/max
SolidCompression=yes
CloseApplications=yes
RestartApplications=no
ChangesAssociations=yes
LicenseFile=..\LICENSE

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; GroupDescription: "Shortcuts:"; Flags: unchecked
Name: "contextmenu"; Description: "Add Convert, Compress, Extract audio and Inspect to the Explorer right-click menu"; GroupDescription: "Windows integration:"; Flags: unchecked
Name: "openwith"; Description: "Show MURAYON Media in ""Open with"" for media files (doesn't change your default apps)"; GroupDescription: "Windows integration:"; Flags: unchecked

[Files]
Source: "..\dist\{#AppExe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\dist\bin\*"; DestDir: "{app}\bin"; Flags: ignoreversion recursesubdirs
Source: "..\dist\licenses\*"; DestDir: "{app}\licenses"; Flags: ignoreversion recursesubdirs
Source: "..\THIRD_PARTY_NOTICES.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#AppExe}"; AppUserModelID: "MURAYON.Media"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; Tasks: desktopicon; AppUserModelID: "MURAYON.Media"

[Registry]
; "Open with" ProgID (never takes over existing defaults)
Root: HKA; Subkey: "Software\Classes\MURAYON.Media.File"; ValueType: string; ValueData: "Media file"; Flags: uninsdeletekey; Tasks: openwith
Root: HKA; Subkey: "Software\Classes\MURAYON.Media.File\DefaultIcon"; ValueType: string; ValueData: """{app}\{#AppExe}"",0"; Tasks: openwith
Root: HKA; Subkey: "Software\Classes\MURAYON.Media.File\shell\open\command"; ValueType: string; ValueData: """{app}\{#AppExe}"" ""%1"""; Tasks: openwith
#define OpenWith(Ext) 'Root: HKA; Subkey: "Software\Classes\.' + Ext + '\OpenWithProgids"; ValueType: none; ValueName: "MURAYON.Media.File"; Flags: uninsdeletevalue; Tasks: openwith'
#define VerbA(Ext, Key, Text) 'Root: HKA; Subkey: "Software\Classes\SystemFileAssociations\.' + Ext + '\shell\' + Key + '"; ValueType: string; ValueData: "' + Text + '"; Flags: uninsdeletekey; Tasks: contextmenu'
#define VerbB(Ext, Key) 'Root: HKA; Subkey: "Software\Classes\SystemFileAssociations\.' + Ext + '\shell\' + Key + '"; ValueType: string; ValueName: "Icon"; ValueData: """{app}\' + AppExe + '"",0"; Tasks: contextmenu'
#define VerbC(Ext, Key, Flag) 'Root: HKA; Subkey: "Software\Classes\SystemFileAssociations\.' + Ext + '\shell\' + Key + '\command"; ValueType: string; ValueData: """{app}\' + AppExe + '"" ' + Flag + ' ""%1"""; Tasks: contextmenu'
#sub EmitExt
  #emit OpenWith(Exts[I])
  #emit VerbA(Exts[I], "MURAYON.Convert", "Convert with MURAYON Media")
  #emit VerbB(Exts[I], "MURAYON.Convert")
  #emit VerbC(Exts[I], "MURAYON.Convert", "--convert")
  #emit VerbA(Exts[I], "MURAYON.Compress", "Compress with MURAYON Media")
  #emit VerbB(Exts[I], "MURAYON.Compress")
  #emit VerbC(Exts[I], "MURAYON.Compress", "--compress")
  #emit VerbA(Exts[I], "MURAYON.ExtractAudio", "Extract audio with MURAYON Media")
  #emit VerbB(Exts[I], "MURAYON.ExtractAudio")
  #emit VerbC(Exts[I], "MURAYON.ExtractAudio", "--extract-audio")
  #emit VerbA(Exts[I], "MURAYON.Inspect", "Inspect media information")
  #emit VerbB(Exts[I], "MURAYON.Inspect")
  #emit VerbC(Exts[I], "MURAYON.Inspect", "--inspect")
#endsub
#dim Exts[30]
#define Exts[0] "mp4"
#define Exts[1] "mov"
#define Exts[2] "mkv"
#define Exts[3] "avi"
#define Exts[4] "webm"
#define Exts[5] "wmv"
#define Exts[6] "flv"
#define Exts[7] "mpeg"
#define Exts[8] "mpg"
#define Exts[9] "m4v"
#define Exts[10] "ts"
#define Exts[11] "mts"
#define Exts[12] "m2ts"
#define Exts[13] "3gp"
#define Exts[14] "mxf"
#define Exts[15] "ogv"
#define Exts[16] "mp3"
#define Exts[17] "wav"
#define Exts[18] "flac"
#define Exts[19] "aac"
#define Exts[20] "m4a"
#define Exts[21] "ogg"
#define Exts[22] "opus"
#define Exts[23] "wma"
#define Exts[24] "aiff"
#define Exts[25] "jpg"
#define Exts[26] "png"
#define Exts[27] "webp"
#define Exts[28] "heic"
#define Exts[29] "gif"
#define I
#for {I = 0; I < 30; I++} EmitExt

[Run]
Filename: "{app}\{#AppExe}"; Description: "Open MURAYON Media"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
Type: filesandordirs; Name: "{localappdata}\MURAYON\MURAYON Media\data\cache"
Type: filesandordirs; Name: "{localappdata}\MURAYON\MURAYON Media\data\work"
