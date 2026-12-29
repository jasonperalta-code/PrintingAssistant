#Requires -Version 5.1
<#
.SYNOPSIS
    PowerShell Installer for P1S Printing Assistant (Windows 10 / 11 x86_64).

.DESCRIPTION
    Downloads and installs the prebuilt `printing-assistant.exe` companion for Bambu Studio
    and OrcaSlicer from GitHub Releases (or builds from source with `-FromSource`), configures
    your user-specified Destination Folder (never `%APPDATA%`), and optionally exports the
    native OrcaSlicer plugin, adds the executable to your User PATH, and creates a Desktop shortcut.

.EXAMPLE
    # Interactive one-line install in PowerShell:
    irm https://raw.githubusercontent.com/jasonperalta-code/PrintingAssistant/main/scripts/install.ps1 | iex

.EXAMPLE
    # Parameterized install into user-specified folders:
    .\install.ps1 -InstallDir "D:\Tools\PrintingAssistant" -DestinationDir "D:\3DPrinting\P1S_Workspace" -AddToPath -CreateShortcut -ExportOrcaPlugin
#>

[CmdletBinding()]
param(
    [Parameter(HelpMessage = "Folder where printing-assistant.exe will be installed (never defaults to AppData).")]
    [string]$InstallDir = "",

    [Parameter(HelpMessage = "User-specified Destination Folder for presets, brand specs, calibration plates, plugins, and camera stills.")]
    [string]$DestinationDir = "",

    [Parameter(HelpMessage = "Specific release tag to install (e.g. 'v0.1.0'). Defaults to 'latest'.")]
    [string]$Version = "latest",

    [Parameter(HelpMessage = "GitHub repository in owner/repo format.")]
    [string]$Repo = "jasonperalta-code/PrintingAssistant",

    [Parameter(HelpMessage = "Optional GitHub token (needed only when installing from a private repository without gh or Git Credential Manager).")]
    [string]$GitHubToken = "",

    [Parameter(HelpMessage = "Add InstallDir to the current user's PATH environment variable.")]
    [switch]$AddToPath,

    [Parameter(HelpMessage = "Create a 'P1S Printing Assistant' shortcut on the Windows Desktop.")]
    [switch]$CreateShortcut,

    [Parameter(HelpMessage = "Export the native OrcaSlicer tab & dock-panel plugin into DestinationDir.")]
    [switch]$ExportOrcaPlugin,

    [Parameter(HelpMessage = "Build from Rust source via Cargo instead of downloading the prebuilt GitHub Release zip.")]
    [switch]$FromSource,

    [Parameter(HelpMessage = "Launch the P1S Printing Assistant GUI immediately after installation.")]
    [switch]$Launch,

    [Parameter(HelpMessage = "Skip all interactive prompts and use defaults for any omitted paths.")]
    [switch]$NonInteractive
)

$ErrorActionPreference = "Stop"

# Ensure TLS 1.2+ on Windows PowerShell 5.1 for GitHub API & release asset downloads
try {
    [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12 -bor [Net.SecurityProtocolType]::Tls13
} catch {
    [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
}

function Resolve-PrivateRepoToken {
    param([string]$ExplicitToken, [bool]$AllowPrompt)

    if (-not [string]::IsNullOrWhiteSpace($ExplicitToken)) { return $ExplicitToken.Trim() }
    if (-not [string]::IsNullOrWhiteSpace($env:GITHUB_TOKEN)) { return $env:GITHUB_TOKEN.Trim() }
    if (-not [string]::IsNullOrWhiteSpace($env:GH_TOKEN)) { return $env:GH_TOKEN.Trim() }

    if (Get-Command gh -ErrorAction SilentlyContinue) {
        try {
            $GhTok = (& gh auth token 2>$null)
            if ($LASTEXITCODE -eq 0 -and (-not [string]::IsNullOrWhiteSpace($GhTok))) {
                return ($GhTok | Select-Object -First 1).Trim()
            }
        } catch {}
    }

    if (Get-Command git -ErrorAction SilentlyContinue) {
        try {
            $CredOut = ("protocol=https`nhost=github.com`n`n" | & git credential fill 2>$null)
            if ($LASTEXITCODE -eq 0 -and $CredOut) {
                $PassLine = $CredOut | Where-Object { $_ -match '^password=' } | Select-Object -First 1
                if ($PassLine) {
                    $Extracted = ($PassLine -replace '^password=', '').Trim()
                    if (-not [string]::IsNullOrWhiteSpace($Extracted)) {
                        return $Extracted
                    }
                }
            }
        } catch {}
    }

    if ($AllowPrompt) {
        Write-Host "Repository '$Repo' is private. Sign in via Git/gh or paste a GitHub Personal Access Token ('repo' read scope)." -ForegroundColor Yellow
        $Sec = Read-Host "GitHub Token (input hidden)" -AsSecureString
        $Bstr = [Runtime.InteropServices.Marshal]::SecureStringToBSTR($Sec)
        try {
            $Plain = [Runtime.InteropServices.Marshal]::PtrToStringAuto($Bstr)
            if (-not [string]::IsNullOrWhiteSpace($Plain)) { return $Plain.Trim() }
        } finally {
            [Runtime.InteropServices.Marshal]::ZeroFreeBSTR($Bstr)
        }
    }

    return ""
}

function Save-GitHubReleaseAsset {
    param(
        [Parameter(Mandatory = $true)]$Asset,
        [Parameter(Mandatory = $true)][string]$OutFile,
        [string]$Token = ""
    )

    if ([string]::IsNullOrWhiteSpace($Token)) {
        Invoke-WebRequest -Uri $Asset.browser_download_url -OutFile $OutFile -UseBasicParsing
        return
    }

    # Private GitHub release assets require hitting the API asset endpoint with Accept: application/octet-stream,
    # catching the 302 presigned redirect, and downloading WITHOUT forwarding the Authorization header
    # (Windows PowerShell 5.1 otherwise forwards Authorization to objects.githubusercontent.com and fails).
    $Req = [System.Net.HttpWebRequest]::Create($Asset.url)
    $Req.Method = "GET"
    $Req.Accept = "application/octet-stream"
    $Req.UserAgent = "PrintingAssistant-PowerShell-Installer"
    $Req.Headers.Add("Authorization", "Bearer $Token")
    $Req.AllowAutoRedirect = $false

    $Resp = $null
    try {
        $Resp = [System.Net.HttpWebResponse]$Req.GetResponse()
    } catch [System.Net.WebException] {
        if ($_.Exception.Response) {
            $Resp = [System.Net.HttpWebResponse]$_.Exception.Response
        } else {
            throw
        }
    }

    $StatusCode = [int]$Resp.StatusCode
    $RedirectUrl = $Resp.Headers["Location"]
    $Resp.Close()

    if ($RedirectUrl -and $StatusCode -ge 300 -and $StatusCode -lt 400) {
        Invoke-WebRequest -Uri $RedirectUrl -OutFile $OutFile -UseBasicParsing
    } else {
        throw "Failed to resolve GitHub release asset stream for '$($Asset.name)' (HTTP $StatusCode)."
    }
}

Write-Host ""
Write-Host "================================================================" -ForegroundColor Cyan
Write-Host "  P1S Printing Assistant - Windows PowerShell Installer" -ForegroundColor Cyan
Write-Host "  Bambu Studio & OrcaSlicer Companion (Zero AppData Footprint)" -ForegroundColor DarkCyan
Write-Host "================================================================" -ForegroundColor Cyan
Write-Host ""

$IsInteractive = [Environment]::UserInteractive -and (-not $NonInteractive)
$DefaultBaseDir = Join-Path $HOME "PrintingAssistant"

# 1. Resolve User-Specified Install Directory (never %APPDATA%)
if ([string]::IsNullOrWhiteSpace($InstallDir)) {
    if ($IsInteractive -and (-not $PSBoundParameters.ContainsKey("InstallDir"))) {
        $PromptInstall = Read-Host "Enter Install Folder for printing-assistant.exe [$DefaultBaseDir]"
        $InstallDir = if ([string]::IsNullOrWhiteSpace($PromptInstall)) { $DefaultBaseDir } else { $PromptInstall.Trim('"').Trim() }
    } else {
        $InstallDir = $DefaultBaseDir
    }
}

$InstallDir = [System.IO.Path]::GetFullPath($InstallDir)

# 2. Resolve User-Specified Destination Directory for outputs/presets/calibration/stills (never %APPDATA%)
$DefaultDestDir = Join-Path $InstallDir "PrintingAssistant_Output"
if ([string]::IsNullOrWhiteSpace($DestinationDir)) {
    if ($IsInteractive -and (-not $PSBoundParameters.ContainsKey("DestinationDir"))) {
        $PromptDest = Read-Host "Enter User Destination Folder for presets, calibration & stills [$DefaultDestDir]"
        $DestinationDir = if ([string]::IsNullOrWhiteSpace($PromptDest)) { $DefaultDestDir } else { $PromptDest.Trim('"').Trim() }
    } else {
        $DestinationDir = $DefaultDestDir
    }
}

$DestinationDir = [System.IO.Path]::GetFullPath($DestinationDir)

# Interactive convenience toggles when invoked via `irm ... | iex` with no flags
if ($IsInteractive -and $PSBoundParameters.Count -eq 0) {
    $PathAns = Read-Host "Add '$InstallDir' to your User PATH so 'printing-assistant' runs anywhere? [Y/n]"
    if ([string]::IsNullOrWhiteSpace($PathAns) -or $PathAns -match '^[Yy]') {
        $AddToPath = $true
    }

    $PluginAns = Read-Host "Export native OrcaSlicer plugin bundle into '$DestinationDir\orca_plugins'? [Y/n]"
    if ([string]::IsNullOrWhiteSpace($PluginAns) -or $PluginAns -match '^[Yy]') {
        $ExportOrcaPlugin = $true
    }

    $ShortcutAns = Read-Host "Create a Desktop shortcut for P1S Printing Assistant? [y/N]"
    if ($ShortcutAns -match '^[Yy]') {
        $CreateShortcut = $true
    }
}

New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
New-Item -ItemType Directory -Force -Path $DestinationDir | Out-Null

$AssetZipName = "PrintingAssistant-Windows-x86_64.zip"
$ChecksumFileName = "SHA256SUMS.txt"
$ExeTarget = Join-Path $InstallDir "printing-assistant.exe"

if (-not $FromSource) {
    $TempStage = Join-Path ([System.IO.Path]::GetTempPath()) ("pa_install_" + [Guid]::NewGuid().ToString("N"))
    New-Item -ItemType Directory -Force -Path $TempStage | Out-Null

    try {
        $ActiveToken = if (-not [string]::IsNullOrWhiteSpace($GitHubToken)) {
            $GitHubToken.Trim()
        } elseif (-not [string]::IsNullOrWhiteSpace($env:GITHUB_TOKEN)) {
            $env:GITHUB_TOKEN.Trim()
        } elseif (-not [string]::IsNullOrWhiteSpace($env:GH_TOKEN)) {
            $env:GH_TOKEN.Trim()
        } else {
            ""
        }

        $Headers = @{
            "User-Agent" = "PrintingAssistant-PowerShell-Installer"
            "Accept"     = "application/vnd.github+json"
        }
        if (-not [string]::IsNullOrWhiteSpace($ActiveToken)) {
            $Headers["Authorization"] = "Bearer $ActiveToken"
        }

        if ($Version -eq "latest") {
            $ApiUrl = "https://api.github.com/repos/$Repo/releases/latest"
            Write-Host "==> Querying latest GitHub Release from $Repo..." -ForegroundColor Green
        } else {
            $NormalizedTag = if ($Version.StartsWith("v")) { $Version } else { "v$Version" }
            $ApiUrl = "https://api.github.com/repos/$Repo/releases/tags/$NormalizedTag"
            Write-Host "==> Querying GitHub Release $NormalizedTag from $Repo..." -ForegroundColor Green
        }

        try {
            $ReleaseInfo = Invoke-RestMethod -Uri $ApiUrl -Headers $Headers -Method Get
        } catch {
            if ([string]::IsNullOrWhiteSpace($ActiveToken)) {
                $ActiveToken = Resolve-PrivateRepoToken -ExplicitToken "" -AllowPrompt $IsInteractive
                if (-not [string]::IsNullOrWhiteSpace($ActiveToken)) {
                    $Headers["Authorization"] = "Bearer $ActiveToken"
                    $ReleaseInfo = Invoke-RestMethod -Uri $ApiUrl -Headers $Headers -Method Get
                } else {
                    throw "Could not access '$ApiUrl' (repository may be private and no GitHub credentials were found via GITHUB_TOKEN, gh CLI, or Git Credential Manager)."
                }
            } else {
                throw
            }
        }

        $ReleaseTag = $ReleaseInfo.tag_name
        $ZipAsset = $ReleaseInfo.assets | Where-Object { $_.name -eq $AssetZipName } | Select-Object -First 1
        $ShaAsset = $ReleaseInfo.assets | Where-Object { $_.name -eq $ChecksumFileName } | Select-Object -First 1

        if (-not $ZipAsset) {
            throw "Release '$ReleaseTag' was found, but '$AssetZipName' is not attached yet. Wait for the release build workflow to finish or pass -FromSource."
        }

        $ZipDownloadPath = Join-Path $TempStage $AssetZipName
        Write-Host "==> Downloading $AssetZipName ($ReleaseTag)..." -ForegroundColor Green
        Save-GitHubReleaseAsset -Asset $ZipAsset -OutFile $ZipDownloadPath -Token $ActiveToken

        if ($ShaAsset) {
            $ShaDownloadPath = Join-Path $TempStage $ChecksumFileName
            Save-GitHubReleaseAsset -Asset $ShaAsset -OutFile $ShaDownloadPath -Token $ActiveToken
            $ExpectedLine = Get-Content $ShaDownloadPath | Where-Object { $_ -match [regex]::Escape($AssetZipName) } | Select-Object -First 1
            if ($ExpectedLine) {
                $ExpectedHash = ($ExpectedLine -split '\s+')[0].Trim().ToUpperInvariant()
                $ActualHash = (Get-FileHash -Path $ZipDownloadPath -Algorithm SHA256).Hash.ToUpperInvariant()
                if ($ExpectedHash -ne $ActualHash) {
                    throw "SHA-256 checksum mismatch for $AssetZipName! Expected $ExpectedHash, got $ActualHash."
                }
                Write-Host "==> Verified SHA-256 checksum ($ActualHash)" -ForegroundColor DarkGreen
            }
        }

        $ExtractDir = Join-Path $TempStage "extracted"
        Expand-Archive -Path $ZipDownloadPath -DestinationPath $ExtractDir -Force

        # Handle either flat zip contents or single top-level folder inside zip
        $FoundExe = Get-ChildItem -Path $ExtractDir -Filter "printing-assistant.exe" -Recurse | Select-Object -First 1
        if (-not $FoundExe) {
            throw "Downloaded archive did not contain printing-assistant.exe."
        }
        $BundleRoot = $FoundExe.Directory.FullName

        Copy-Item -Path (Join-Path $BundleRoot "*") -Destination $InstallDir -Recurse -Force

        # Remove Mark-of-the-Web Zone.Identifier so Windows SmartScreen doesn't block CLI/GUI invocation
        Get-ChildItem -Path $InstallDir -Recurse -File | ForEach-Object {
            Unblock-File -Path $_.FullName -ErrorAction SilentlyContinue
        }

        Write-Host "==> Installed P1S Printing Assistant $ReleaseTag to: $InstallDir" -ForegroundColor Cyan
    } finally {
        Remove-Item -Path $TempStage -Recurse -Force -ErrorAction SilentlyContinue
    }
} else {
    if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
        throw "Rust/Cargo is required for -FromSource. Install rustup from https://rustup.rs or omit -FromSource to install the prebuilt binary."
    }
    if (-not (Get-Command git -ErrorAction SilentlyContinue)) {
        throw "Git is required for -FromSource."
    }

    $TempSrc = Join-Path ([System.IO.Path]::GetTempPath()) ("pa_src_" + [Guid]::NewGuid().ToString("N"))
    try {
        Write-Host "==> Cloning https://github.com/$Repo.git..." -ForegroundColor Green
        git clone --depth 1 "https://github.com/$Repo.git" $TempSrc
        Push-Location $TempSrc
        try {
            Write-Host "==> Building stripped release executable via Cargo..." -ForegroundColor Green
            cargo build --release -p printing-assistant
            Copy-Item ".\target\release\printing-assistant.exe" -Destination $ExeTarget -Force
            Copy-Item ".\orca_plugin\p1s_printing_assistant.py" -Destination (Join-Path $InstallDir "p1s_printing_assistant.py") -Force
            Copy-Item ".\README.md" -Destination (Join-Path $InstallDir "README.md") -Force
        } finally {
            Pop-Location
        }
    } finally {
        Remove-Item -Path $TempSrc -Recurse -Force -ErrorAction SilentlyContinue
    }
}

if (-not (Test-Path $ExeTarget)) {
    throw "Installation failed: $ExeTarget was not found."
}

# 3. Persist the User-Specified Destination Folder (Zero AppData)
Write-Host "==> Configuring User Destination Folder: $DestinationDir" -ForegroundColor Green
& $ExeTarget set-destination "$DestinationDir"

# 4. Optionally export the native OrcaSlicer plugin bundle
if ($ExportOrcaPlugin) {
    Write-Host "==> Exporting native OrcaSlicer Tab & Dock Panel extension..." -ForegroundColor Green
    & $ExeTarget --dest-dir "$DestinationDir" install-orca-plugin
    $PluginBundleDir = Join-Path $DestinationDir "orca_plugins\p1s_printing_assistant"
    if (Test-Path $PluginBundleDir) {
        Copy-Item -Path $ExeTarget -Destination (Join-Path $PluginBundleDir "printing-assistant.exe") -Force
        Write-Host "==> OrcaSlicer plugin exported to: $PluginBundleDir" -ForegroundColor Cyan
    }
}

# 5. Optionally add InstallDir to User PATH (idempotent)
if ($AddToPath) {
    $CurrentUserPath = [Environment]::GetEnvironmentVariable("Path", "User")
    $PathEntries = if ([string]::IsNullOrWhiteSpace($CurrentUserPath)) { @() } else { $CurrentUserPath -split ';' | Where-Object { -not [string]::IsNullOrWhiteSpace($_) } }
    $AlreadyOnPath = $PathEntries | Where-Object { $_.TrimEnd('\') -ieq $InstallDir.TrimEnd('\') }

    if (-not $AlreadyOnPath) {
        $NewUserPath = (($PathEntries + $InstallDir) -join ';')
        [Environment]::SetEnvironmentVariable("Path", $NewUserPath, "User")
        if (($env:Path -split ';') -notcontains $InstallDir) {
            $env:Path = "$env:Path;$InstallDir"
        }
        Write-Host "==> Added '$InstallDir' to User PATH." -ForegroundColor Green
    } else {
        Write-Host "==> '$InstallDir' is already in User PATH." -ForegroundColor DarkGreen
    }
}

# 6. Optionally create a Windows Desktop Shortcut (.lnk)
if ($CreateShortcut) {
    $DesktopDir = [Environment]::GetFolderPath("Desktop")
    if (-not [string]::IsNullOrWhiteSpace($DesktopDir) -and (Test-Path $DesktopDir)) {
        $ShortcutPath = Join-Path $DesktopDir "P1S Printing Assistant.lnk"
        $WshShell = New-Object -ComObject WScript.Shell
        $Shortcut = $WshShell.CreateShortcut($ShortcutPath)
        $Shortcut.TargetPath = $ExeTarget
        $Shortcut.WorkingDirectory = $InstallDir
        $Shortcut.Description = "Bambu Lab P1S + AMS + Creality Dryer Companion for Bambu Studio & OrcaSlicer"
        $Shortcut.Save()
        Write-Host "==> Created Desktop shortcut: $ShortcutPath" -ForegroundColor Green
    }
}

$SizeMB = [math]::Round((Get-Item $ExeTarget).Length / 1MB, 2)
Write-Host ""
Write-Host "Installation Complete!" -ForegroundColor Green
Write-Host "  Executable        : $ExeTarget ($SizeMB MB)" -ForegroundColor White
Write-Host "  Destination Folder: $DestinationDir (Zero AppData used)" -ForegroundColor White
Write-Host "  Launch GUI        : & `"$ExeTarget`"" -ForegroundColor White
Write-Host "  CLI Help          : & `"$ExeTarget`" --help" -ForegroundColor White
Write-Host "  G-Code Guard Hook : `"$ExeTarget`" post-process" -ForegroundColor White
Write-Host ""

if ($Launch) {
    Write-Host "==> Launching P1S Printing Assistant GUI..." -ForegroundColor Cyan
    Start-Process -FilePath $ExeTarget -WorkingDirectory $InstallDir
}
