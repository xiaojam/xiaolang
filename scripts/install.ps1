$ErrorActionPreference = "Stop"
$InstallDir = "$env:USERPROFILE\.xiao\bin"
New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
$Url = "https://github.com/xiaojam/xiaolang/releases/latest/download/xiao-windows-amd64.exe"
$Dest = "$InstallDir\xiao.exe"

Write-Host "Downloading Xiaolang from $Url..."
Invoke-WebRequest -Uri $Url -OutFile $Dest

$UserPath = [Environment]::GetEnvironmentVariable("Path", "User")
if ($UserPath -notlike "*$InstallDir*") {
    [Environment]::SetEnvironmentVariable("Path", "$UserPath;$InstallDir", "User")
}
Write-Host "Installed to $Dest. Restart your terminal and run 'xiao version'."
