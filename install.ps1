# Blitz instant installer for Windows
$ErrorActionPreference = 'Stop'
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12 -bor [Net.ServicePointManager]::SecurityProtocol

$repo = "h3ma209/Blitz"
$version = "latest"
$autoYes = $false
foreach ($a in $args) {
    if ($a -eq "-Yes" -or $a -eq "--yes" -or $a -eq "-y") {
        $autoYes = $true
    } elseif ($a -notmatch '^-') {
        $version = $a
    }
}

if ($version -ne "latest" -and -not $version.StartsWith("v")) {
    $version = "v$version"
}

$logFile = Join-Path $env:TEMP "blitz-install.log"
function Write-InstallLog([string]$Message) {
    $line = "[{0}] {1}" -f (Get-Date -Format "yyyy-MM-dd HH:mm:ss"), $Message
    Add-Content -Path $logFile -Value $line -ErrorAction SilentlyContinue
}
"" | Set-Content -Path $logFile -ErrorAction SilentlyContinue

function Test-WebView2Installed {
    $regPaths = @(
        "HKLM:\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}",
        "HKLM:\SOFTWARE\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}",
        "HKCU:\Software\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"
    )
    foreach ($p in $regPaths) {
        if (Test-Path $p) {
            $pv = (Get-ItemProperty $p -ErrorAction SilentlyContinue).pv
            if ($pv -and $pv -ne "0.0.0.0") { return $true }
        }
    }
    return $false
}

function Confirm-InstallPrompt([string]$Prompt) {
    if ($autoYes) { return $true }
    try {
        $reply = Read-Host "$Prompt [y/N]"
        return ($reply -match '^(y|yes)$')
    } catch {
        return $false
    }
}

try {
    if (-not [Environment]::Is64BitOperatingSystem) {
        throw "Blitz requires 64-bit Windows (x86_64)."
    }

    Write-Host "⚡ Fetching Blitz ($version)..." -ForegroundColor Cyan
    Write-InstallLog "Installing Blitz ($version)"

    if ($version -eq "latest") {
        $zipUrl = "https://github.com/$repo/releases/latest/download/blitz-windows-x86_64.zip"
    } else {
        $zipUrl = "https://github.com/$repo/releases/download/$version/blitz-windows-x86_64.zip"
    }

    $installDir = Join-Path $env:LOCALAPPDATA "Blitz"
    $zipPath = Join-Path $env:TEMP "blitz-windows-x86_64.zip"

    $running = Get-Process -Name "blitz" -ErrorAction SilentlyContinue
    if ($running) {
        Write-Host "⚠ Blitz is currently running; closing it before updating..." -ForegroundColor Yellow
        $running | Stop-Process -Force -ErrorAction SilentlyContinue
        Start-Sleep -Milliseconds 400
    }

    Write-Host "Downloading $zipUrl..." -ForegroundColor Gray
    Write-InstallLog "Downloading $zipUrl"
    Invoke-WebRequest -UseBasicParsing -Uri $zipUrl -OutFile $zipPath

    if (-not (Test-Path $installDir)) {
        New-Item -ItemType Directory -Path $installDir -Force | Out-Null
    }

    Write-Host "Extracting to $installDir..." -ForegroundColor Gray
    Expand-Archive -Path $zipPath -DestinationPath $installDir -Force
    Remove-Item -Path $zipPath -Force -ErrorAction SilentlyContinue

    # Automatically unblock from Windows SmartScreen quarantine
    Write-Host "Bypassing Windows SmartScreen Mark-of-the-Web quarantine..." -ForegroundColor Gray
    try {
        Unblock-File -Path (Join-Path $installDir "blitz.exe") -ErrorAction SilentlyContinue
    } catch {
        # Non-fatal
    }

    # Add to user PATH cleanly if not present
    $userPath = [Environment]::GetEnvironmentVariable("Path", "User")
    $pathParts = @()
    if ($userPath) {
        $pathParts = $userPath -split ';' | Where-Object { $_ -ne '' }
    }
    if ($pathParts -notcontains $installDir) {
        $newPath = ($pathParts + $installDir) -join ';'
        [Environment]::SetEnvironmentVariable("Path", $newPath, "User")
        $env:Path = "$env:Path;$installDir"
        Write-Host "Added $installDir to User PATH." -ForegroundColor Gray
    }

    # Create Start Menu shortcut
    try {
        $startMenuDir = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs"
        if (-not (Test-Path $startMenuDir)) {
            New-Item -ItemType Directory -Path $startMenuDir -Force | Out-Null
        }
        $shortcutPath = Join-Path $startMenuDir "Blitz.lnk"
        $wscript = New-Object -ComObject WScript.Shell
        $shortcut = $wscript.CreateShortcut($shortcutPath)
        $shortcut.TargetPath = Join-Path $installDir "blitz.exe"
        $shortcut.WorkingDirectory = $installDir
        $shortcut.Description = "Blitz API Client"
        $shortcut.Save()
    } catch {
        Write-InstallLog "Shortcut creation skipped: $($_.Exception.Message)"
    }

    Write-Host ""
    Write-Host "✓ Blitz successfully installed to $installDir\blitz.exe!" -ForegroundColor Green
    Write-Host "  Windows SmartScreen quarantine unblocked: Unblock-File" -ForegroundColor Gray
    Write-Host "  Launch from Start Menu or type: blitz" -ForegroundColor Gray

    if (-not (Test-WebView2Installed)) {
        Write-Host ""
        Write-Host "⚠ Microsoft Edge WebView2 Runtime was not detected (required by Blitz UI)." -ForegroundColor Yellow
        if (Confirm-InstallPrompt "Install Microsoft Edge WebView2 Runtime now?") {
            Write-InstallLog "Installing WebView2 Runtime"
            if (Get-Command winget -ErrorAction SilentlyContinue) {
                Write-Host "Installing WebView2 Runtime via winget..." -ForegroundColor Cyan
                winget install --id Microsoft.EdgeWebView2Runtime -e --accept-package-agreements --accept-source-agreements
            } else {
                Write-Host "Downloading official Microsoft Edge WebView2 Bootstrapper..." -ForegroundColor Cyan
                $wv2Setup = Join-Path $env:TEMP "MicrosoftEdgeWebview2Setup.exe"
                Invoke-WebRequest -UseBasicParsing -Uri "https://go.microsoft.com/fwlink/p/?LinkId=2124703" -OutFile $wv2Setup
                Start-Process -FilePath $wv2Setup -ArgumentList "/silent", "/install" -Wait
                Remove-Item $wv2Setup -Force -ErrorAction SilentlyContinue
            }
        } else {
            Write-Host "  Install manually: winget install Microsoft.EdgeWebView2Runtime" -ForegroundColor Yellow
            Write-Host "  Or download: https://developer.microsoft.com/en-us/microsoft-edge/webview2/" -ForegroundColor Yellow
        }
    }

    if (-not (Test-Path (Join-Path $env:SystemRoot "System32\vcruntime140.dll"))) {
        Write-Host ""
        Write-Host "⚠ Visual C++ Redistributable (vcruntime140.dll) not found." -ForegroundColor Yellow
        if (Confirm-InstallPrompt "Install Visual C++ Redistributable now?") {
            Write-InstallLog "Installing Visual C++ Redistributable"
            if (Get-Command winget -ErrorAction SilentlyContinue) {
                winget install --id Microsoft.VCRedist.2015+.x64 -e --accept-package-agreements --accept-source-agreements
            } else {
                $vcredist = Join-Path $env:TEMP "vc_redist.x64.exe"
                Invoke-WebRequest -UseBasicParsing -Uri "https://aka.ms/vs/17/release/vc_redist.x64.exe" -OutFile $vcredist
                Start-Process -FilePath $vcredist -ArgumentList "/install", "/quiet", "/norestart" -Wait
                Remove-Item $vcredist -Force -ErrorAction SilentlyContinue
            }
        } else {
            Write-Host "  Install with: winget install Microsoft.VCRedist.2015+.x64" -ForegroundColor Yellow
        }
    }
} catch {
    Write-InstallLog "ERROR: $($_.Exception.Message)"
    Write-Host ""
    Write-Host "error: Blitz installation failed: $($_.Exception.Message)" -ForegroundColor Red
    Write-Host "Log saved to: $logFile" -ForegroundColor Gray
    exit 1
}
