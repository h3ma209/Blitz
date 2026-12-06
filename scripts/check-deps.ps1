# Blitz dependency checker & installer for Windows.
# Usage:
#   powershell -File scripts/check-deps.ps1 [-Mode build|runtime] [-Install] [-Yes] [-Quiet]

param(
    [ValidateSet("build", "runtime")]
    [string]$Mode = "build",
    [switch]$Install,
    [switch]$Yes,
    [switch]$Quiet
)

$ErrorActionPreference = "Stop"
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12 -bor [Net.ServicePointManager]::SecurityProtocol

$LogFile = Join-Path $env:TEMP "blitz-deps.log"
function Write-DepsLog([string]$Message) {
    $line = "[{0}] {1}" -f (Get-Date -Format "yyyy-MM-dd HH:mm:ss"), $Message
    Add-Content -Path $LogFile -Value $line -ErrorAction SilentlyContinue
}
"" | Set-Content -Path $LogFile -ErrorAction SilentlyContinue

function Test-WebView2 {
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

function Test-VcRuntime {
    return (Test-Path (Join-Path $env:SystemRoot "System32\vcruntime140.dll"))
}

function Test-MsvcLinker {
    if (Get-Command link.exe -ErrorAction SilentlyContinue) { return $true }
    $vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
    if (Test-Path $vswhere) {
        $found = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath 2>$null
        if ($found) { return $true }
    }
    return $false
}

function Test-RustToolchain {
    $cargo = Get-Command cargo -ErrorAction SilentlyContinue
    $rustc = Get-Command rustc -ErrorAction SilentlyContinue
    if (-not $cargo -or -not $rustc) { return $false }
    $verOut = & rustc --version 2>$null
    if ($verOut -match 'rustc (\d+)\.(\d+)') {
        $maj = [int]$Matches[1]; $min = [int]$Matches[2]
        return ($maj -gt 1) -or ($maj -eq 1 -and $min -ge 83)
    }
    return $true
}

function Confirm-Action($Prompt) {
    if ($Yes) { return $true }
    try {
        $ans = Read-Host "$Prompt [y/N]"
        return ($ans -match '^(y|yes)$')
    } catch {
        return $false
    }
}

try {
    if (-not [Environment]::Is64BitOperatingSystem) {
        Write-Host "error: Blitz requires 64-bit Windows (x86_64)." -ForegroundColor Red
        exit 1
    }

    $missing = @()
    $needWebView2 = -not (Test-WebView2)
    $needVcRuntime = -not (Test-VcRuntime)
    $needRust = ($Mode -eq "build") -and (-not (Test-RustToolchain))
    $needMsvc = ($Mode -eq "build") -and (-not (Test-MsvcLinker))

    if ($needWebView2)  { $missing += "Microsoft Edge WebView2 Runtime" }
    if ($needVcRuntime) { $missing += "Visual C++ Redistributable (vcruntime140.dll)" }
    if ($needRust)      { $missing += "Rust Toolchain >= 1.83 (https://rustup.rs)" }
    if ($needMsvc)      { $missing += "Visual Studio C++ Build Tools (MSVC linker)" }

    if ($missing.Count -eq 0) {
        if (-not $Quiet) {
            Write-Host "✓ All Windows $Mode dependencies are installed." -ForegroundColor Green
        }
        exit 0
    }

    Write-DepsLog ("Missing ($Mode): " + ($missing -join ", "))
    Write-Host "Missing Windows $Mode dependencies:" -ForegroundColor Yellow
    foreach ($m in $missing) {
        Write-Host "  - $m" -ForegroundColor Yellow
    }

    if (-not $Install) {
        Write-Host ""
        Write-Host "Run: powershell -File scripts/check-deps.ps1 -Install" -ForegroundColor Cyan
        exit 1
    }

    $hasWinget = [bool](Get-Command winget -ErrorAction SilentlyContinue)

    if ($needWebView2 -and (Confirm-Action "Install Microsoft Edge WebView2 Runtime?")) {
        Write-DepsLog "Installing WebView2 Runtime"
        if ($hasWinget) {
            winget install --id Microsoft.EdgeWebView2Runtime -e --accept-package-agreements --accept-source-agreements
        } else {
            $bootstrapper = Join-Path $env:TEMP "MicrosoftEdgeWebview2Setup.exe"
            Invoke-WebRequest -UseBasicParsing -Uri "https://go.microsoft.com/fwlink/p/?LinkId=2124703" -OutFile $bootstrapper
            Start-Process -FilePath $bootstrapper -ArgumentList "/silent", "/install" -Wait
            Remove-Item $bootstrapper -Force -ErrorAction SilentlyContinue
        }
    }

    if ($needVcRuntime -and (Confirm-Action "Install Visual C++ Redistributable?")) {
        Write-DepsLog "Installing Visual C++ Redistributable"
        if ($hasWinget) {
            winget install --id Microsoft.VCRedist.2015+.x64 -e --accept-package-agreements --accept-source-agreements
        } else {
            $vcredist = Join-Path $env:TEMP "vc_redist.x64.exe"
            Invoke-WebRequest -UseBasicParsing -Uri "https://aka.ms/vs/17/release/vc_redist.x64.exe" -OutFile $vcredist
            Start-Process -FilePath $vcredist -ArgumentList "/install", "/quiet", "/norestart" -Wait
            Remove-Item $vcredist -Force -ErrorAction SilentlyContinue
        }
    }

    if ($needMsvc -and (Confirm-Action "Install Visual Studio C++ Build Tools?")) {
        Write-DepsLog "Installing Visual Studio C++ Build Tools"
        if ($hasWinget) {
            winget install --id Microsoft.VisualStudio.2022.BuildTools -e --accept-package-agreements --accept-source-agreements --override "--wait --passive --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"
        } else {
            Write-Host "Install from: https://visualstudio.microsoft.com/visual-cpp-build-tools/" -ForegroundColor Cyan
        }
    }

    if ($needRust -and (Confirm-Action "Install/update Rust toolchain via rustup?")) {
        Write-DepsLog "Installing/updating Rust toolchain"
        if (Get-Command rustup -ErrorAction SilentlyContinue) {
            rustup update stable
        } elseif ($hasWinget) {
            winget install --id Rustlang.Rustup -e --accept-package-agreements --accept-source-agreements
        } else {
            $rustupInit = Join-Path $env:TEMP "rustup-init.exe"
            Invoke-WebRequest -UseBasicParsing -Uri "https://win.rustup.rs/x86_64" -OutFile $rustupInit
            Start-Process -FilePath $rustupInit -ArgumentList "-y" -Wait
            Remove-Item $rustupInit -Force -ErrorAction SilentlyContinue
        }
    }

    # Re-verify after installation
    $stillMissing = @()
    if (-not (Test-WebView2)) { $stillMissing += "Microsoft Edge WebView2 Runtime" }
    if (-not (Test-VcRuntime)) { $stillMissing += "Visual C++ Redistributable" }
    if ($Mode -eq "build") {
        if (-not (Test-RustToolchain)) { $stillMissing += "Rust Toolchain >= 1.83 (open a new shell if just installed)" }
        if (-not (Test-MsvcLinker)) { $stillMissing += "Visual Studio C++ Build Tools" }
    }
    if ($stillMissing.Count -gt 0) {
        Write-Host "⚠ Remaining items: $($stillMissing -join ', ')" -ForegroundColor Yellow
        exit 1
    }
    Write-Host "✓ All Windows $Mode dependencies are now installed." -ForegroundColor Green
} catch {
    Write-DepsLog "ERROR: $($_.Exception.Message)"
    Write-Host "error: $($_.Exception.Message)" -ForegroundColor Red
    Write-Host "Log saved to: $LogFile" -ForegroundColor Gray
    exit 1
}
