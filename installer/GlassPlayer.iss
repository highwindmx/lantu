#define Version "1.0.0"
#define Payload "..\target\installer-1.0.0\"
[Setup]
AppId={{4B6D1C2A-CAD3-438D-AB9B-91CBDBE66718}
AppName=GlassPlayer
AppPublisherURL=https://github.com/Evelynn226/GlassPlayer
AppUpdatesURL=https://github.com/Evelynn226/GlassPlayer/releases
AppVersion={#Version}
AppVerName=GlassPlayer {#Version}
VersionInfoVersion={#Version}.0
VersionInfoDescription=GlassPlayer 本地视频播放器
DefaultDirName={userpf}\GlassPlayer
UsePreviousAppDir=yes
DisableDirPage=no
DisableProgramGroupPage=yes
DisableWelcomePage=no
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.19041
SetupIconFile=..\assets\app.ico
UninstallDisplayIcon={app}\GlassPlayer.exe
OutputDir=..\dist
OutputBaseFilename=GlassPlayer-{#Version}-Setup-x64
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
CloseApplications=yes
RestartApplications=no
AllowNetworkDrive=no
AllowUNCPath=no

[Languages]
Name: "zhcn"; MessagesFile: "ChineseSimplified.isl"

[Messages]
WelcomeLabel1=欢迎安装 GlassPlayer
WelcomeLabel2=此向导将为当前账户安装 GlassPlayer {#Version}。%n%n下一步可以选择安装路径。NVIDIA 插帧组件为可选下载，安装时无需联网。%n%n升级前请关闭播放器。选用原目录可覆盖 0.4.x、清理旧界面组件，保留设置、播放列表、历史和已下载的插帧组件。
SelectDirDesc=选择 GlassPlayer 的安装位置
SelectDirBrowseLabel=覆盖升级请保留原安装目录。另选位置不会清理原目录，已下载的插帧组件也不会随之移动。

[Tasks]
Name: "desktopicon"; Description: "创建桌面快捷方式"; GroupDescription: "快捷方式"; Flags: unchecked

[Files]
Source: "{#Payload}GlassPlayer.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}GlassThumb.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}GlassVFG.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}libmpv-2.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}libvapoursynth.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}libvapoursynthfilters.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}README.md"; DestDir: "{app}"; Flags: ignoreversion skipifsourcedoesntexist
Source: "{#Payload}README.en.md"; DestDir: "{app}"; Flags: ignoreversion skipifsourcedoesntexist
Source: "{#Payload}THIRD-PARTY.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Payload}assets\GlassPlayer.jpg"; DestDir: "{app}\assets"; Flags: ignoreversion
Source: "{#Payload}assets\app.png"; DestDir: "{app}\assets"; Flags: ignoreversion
Source: "{#Payload}docs\images\*.webp"; DestDir: "{app}\docs\images"; Flags: ignoreversion
Source: "{#Payload}licenses\mpv-Copyright.txt"; DestDir: "{app}\licenses"; Flags: ignoreversion
Source: "{#Payload}licenses\mpv-GPL.txt"; DestDir: "{app}\licenses"; Flags: ignoreversion
Source: "{#Payload}licenses\NVIDIA-VFG.txt"; DestDir: "{app}\licenses"; Flags: ignoreversion
Source: "{#Payload}licenses\rf-glass-MIT.txt"; DestDir: "{app}\licenses"; Flags: ignoreversion
Source: "{#Payload}licenses\rf-gpui-Apache.txt"; DestDir: "{app}\licenses"; Flags: ignoreversion
Source: "{#Payload}licenses\VapourSynth-LGPL.txt"; DestDir: "{app}\licenses"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\GlassPlayer"; Filename: "{app}\GlassPlayer.exe"; WorkingDir: "{app}"
Name: "{userdesktop}\GlassPlayer"; Filename: "{app}\GlassPlayer.exe"; WorkingDir: "{app}"; Tasks: desktopicon

[Run]
Filename: "{app}\GlassPlayer.exe"; Parameters: "--migrate-legacy"; Flags: runhidden waituntilterminated; Check: LegacyUpgrade
Filename: "{app}\GlassPlayer.exe"; Parameters: "--register-player"; Flags: runhidden waituntilterminated
Filename: "{app}\GlassPlayer.exe"; Description: "启动 GlassPlayer"; Flags: nowait postinstall skipifsilent

[UninstallRun]
Filename: "{app}\GlassPlayer.exe"; Parameters: "--uninstall-components"; Flags: runhidden waituntilterminated skipifdoesntexist; RunOnceId: "GlassPlayerComponents"


[Code]
var
  Legacy: Boolean;

function LegacyUpgrade: Boolean;
begin
  Result := Legacy;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  AppExe, Version, Profile, Config, Backup: String;
begin
  Result := '';
  AppExe := ExpandConstant('{app}\GlassPlayer.exe');
  Legacy := GetVersionNumbersString(AppExe, Version) and
            (Pos('0.4.', Version) = 1) and
            FileExists(ExpandConstant('{app}\libmpv-2.dll'));
  Profile := ExpandConstant('{localappdata}\GlassPlayer\');
  Config := Profile + 'settings.json';
  Backup := Profile + 'settings.before-1.0.0.json';
  if FileExists(Config) and not FileExists(Backup) then
    if not CopyFile(Config, Backup, True) then
      Result := '无法备份播放器配置文件，请确认当前用户可写入 ' + Profile;
end;
