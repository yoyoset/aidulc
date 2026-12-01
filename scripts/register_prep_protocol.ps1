# 注册 aidulc-prep:// 自定义协议 (docs/04 §3.3, WP M4-3)
#
# 为什么需要: 管理中枢「备料中心」点"一键启动本机备料台"时会打开
#   aidulc-prep://open?server=<服务器地址>
# Windows 必须先在 HKCU 注册这个协议, 否则浏览器不知道要启动哪个程序。
#
# 默认写当前用户 (HKCU), 不需要管理员权限。程序启动时也会自动刷新一次注册
# (services/prep_protocol.rs::register_scheme); 这个脚本给"安装器/首次部署"
# 用, 或者在程序被移动到新目录后手动修一次。
#
# 用法:
#   .\scripts\register_prep_protocol.ps1                       # 用默认 release 路径
#   .\scripts\register_prep_protocol.ps1 -ExePath 'D:\aidulc\aidulc.exe'
#   .\scripts\register_prep_protocol.ps1 -Unregister
param(
    [string]$ExePath = "",
    [switch]$Unregister
)

$ErrorActionPreference = 'Stop'
$key = 'HKCU:\Software\Classes\aidulc-prep'

if ($Unregister) {
    if (Test-Path $key) { Remove-Item -Path $key -Recurse -Force }
    Write-Output "已移除协议注册: $key"
    exit 0
}

if (-not $ExePath) {
    $ExePath = Join-Path (Split-Path -Parent $PSScriptRoot) 'src-tauri\target\release\aidulc.exe'
}
if (-not (Test-Path $ExePath)) {
    Write-Error "找不到 exe: $ExePath (先跑 scripts\build_prep 或 cargo build --release, 或用 -ExePath 指定)"
    exit 1
}
$ExePath = (Resolve-Path $ExePath).Path

New-Item -Path $key -Force | Out-Null
Set-ItemProperty -Path $key -Name '(default)' -Value 'URL:aidulc Prep'
New-ItemProperty -Path $key -Name 'URL Protocol' -Value '' -PropertyType String -Force | Out-Null
New-Item -Path "$key\shell\open\command" -Force | Out-Null
# 第二个参数 %1 是完整 URI; 程序只从中读 server (明文 Ingest Key 永不进 URL)
Set-ItemProperty -Path "$key\shell\open\command" -Name '(default)' -Value ('"{0}" "%1"' -f $ExePath)

Write-Output "已注册 aidulc-prep:// -> $ExePath"
Write-Output "验证: reg query HKCU\Software\Classes\aidulc-prep /s"
