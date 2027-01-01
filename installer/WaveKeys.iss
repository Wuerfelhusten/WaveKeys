; Copyright (c) Modding Forge
;
; WaveKeys installer. Installs per user without administrator rights, so the
; built-in updater can run it silently:
;   WaveKeys-<version>-setup.exe /VERYSILENT /SUPPRESSMSGBOXES /NORESTART
; A silent run starts WaveKeys again when it is done.
;
; Built by scripts\Installer.ps1, which passes:
;   /DAppVersion=2.0.0-rc.1   version shown to users
;   /DFileVersion=2.0.0.0     numeric version for the file properties
;   /DBinary=<path>           release build of wavekeys.exe
;   /DIcon=<path>             application icon
;   /DRuntime=<path>          vcruntime140.dll from Visual Studio
;   /O<dir>                   output directory

#ifndef AppVersion
  #error AppVersion is not defined; build with scripts\Installer.ps1
#endif

[Setup]
AppId={{05062FD9-0975-4C7A-B4A8-E6F6FA8477CE}
AppName=WaveKeys
AppVersion={#AppVersion}
AppVerName=WaveKeys {#AppVersion}
AppPublisher=Modding Forge
AppPublisherURL=https://github.com/Wuerfelhusten/WaveKeys
AppSupportURL=https://github.com/Wuerfelhusten/WaveKeys/issues
AppUpdatesURL=https://github.com/Wuerfelhusten/WaveKeys/releases
VersionInfoVersion={#FileVersion}
VersionInfoProductTextVersion={#AppVersion}
DefaultDirName={localappdata}\Programs\WaveKeys
DisableDirPage=auto
DisableProgramGroupPage=yes
DisableWelcomePage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
OutputBaseFilename=WaveKeys-{#AppVersion}-setup
SetupIconFile={#Icon}
UninstallDisplayIcon={app}\WaveKeys.exe
UninstallDisplayName=WaveKeys
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
; WaveKeys runs in the tray; close it for the update instead of asking for a reboot.
CloseApplications=force
RestartApplications=no

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "de"; MessagesFile: "compiler:Languages\German.isl"

[Files]
Source: "{#Binary}"; DestDir: "{app}"; DestName: "WaveKeys.exe"; Flags: ignoreversion
; Not part of Windows. Next to the program it needs no administrator rights, unlike the
; Visual C++ Redistributable.
Source: "{#Runtime}"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\WaveKeys"; Filename: "{app}\WaveKeys.exe"

[Run]
; Interactive setup: offer to start WaveKeys on the last page.
Filename: "{app}\WaveKeys.exe"; Description: "{cm:LaunchProgram,WaveKeys}"; Flags: nowait postinstall skipifsilent
; Update from within WaveKeys: start the new version right away.
Filename: "{app}\WaveKeys.exe"; Parameters: "--after-update"; Flags: nowait; Check: WizardSilent

[UninstallRun]
; A running program cannot be deleted.
Filename: "{app}\WaveKeys.exe"; Parameters: "quit"; Flags: runhidden waituntilterminated; RunOnceId: "Quit"
Filename: "{app}\WaveKeys.exe"; Parameters: "autostart disable"; Flags: runhidden waituntilterminated; RunOnceId: "DisableAutostart"
