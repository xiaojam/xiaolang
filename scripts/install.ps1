$ErrorActionPreference = "Stop"

$InstallDir = "$env:USERPROFILE\.xiao\bin"
$Url = "https://github.com/xiaojam/xiaolang/releases/latest/download/xiao-windows-amd64.exe"
$Dest = "$InstallDir\xiao.exe"

function Show-ProgressBar {
    param([int]$Percent, [string]$Label)
    if ($Percent -lt 0) { $Percent = 0 }
    if ($Percent -gt 100) { $Percent = 100 }
    $width = 24
    $filled = [math]::Floor(($Percent / 100.0) * $width)
    $empty = $width - $filled
    $bar = ("#" * $filled) + ("." * $empty)
    $pctStr = $Percent.ToString().PadLeft(3)
    Write-Host -NoNewline ("`r[{0}] {1}%  {2,-44}" -f $bar, $pctStr, $Label)
}

Write-Host "Installing Xiaolang..."
Show-ProgressBar 5 "Creating install folder..."
New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null

Show-ProgressBar 10 "Connecting to GitHub Releases..."
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
$req = [System.Net.HttpWebRequest]::Create($Url)
$req.UserAgent = "xiaolang-installer"
$resp = $req.GetResponse()
$totalBytes = $resp.ContentLength
$stream = $resp.GetResponseStream()
$outStream = [System.IO.File]::Create($Dest)

try {
    $buffer = New-Object byte[] 65536
    $downloaded = 0L
    while (($read = $stream.Read($buffer, 0, $buffer.Length)) -gt 0) {
        $outStream.Write($buffer, 0, $read)
        $downloaded += $read
        if ($totalBytes -gt 0) {
            $pct = 10 + [math]::Floor(($downloaded / $totalBytes) * 75)
            $mbDone = [math]::Round($downloaded / 1MB, 1)
            $mbTotal = [math]::Round($totalBytes / 1MB, 1)
            Show-ProgressBar $pct "Downloading ($mbDone MB / $mbTotal MB)..."
        } else {
            $mbDone = [math]::Round($downloaded / 1MB, 1)
            Show-ProgressBar 45 "Downloading ($mbDone MB)..."
        }
    }
} finally {
    $outStream.Close()
    $stream.Close()
    $resp.Close()
}

Show-ProgressBar 90 "Updating Windows PATH..."
$UserPath = [Environment]::GetEnvironmentVariable("Path", "User")
if (-not $UserPath) { $UserPath = "" }
$Parts = $UserPath -split ';' | Where-Object { $_ -ne '' }
if ($Parts -notcontains $InstallDir) {
    $NewPath = ($Parts + $InstallDir) -join ';'
    [Environment]::SetEnvironmentVariable("Path", $NewPath, "User")
}

Show-ProgressBar 100 "Done!"
Write-Host ""
Write-Host ""
Write-Host "Installation complete!"
Write-Host "  Location : $Dest"
Write-Host "  PATH     : $InstallDir"
Write-Host ""
Write-Host "Restart your terminal and run: xiao -v"
