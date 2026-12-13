# Install OBS-Studio-Rust on Windows (64-bit Windows 10 or newer).
#
#   irm https://obs-rust.com/install.ps1 | iex
#   & ([scriptblock]::Create((irm https://obs-rust.com/install.ps1))) -Beta
#   & ([scriptblock]::Create((irm https://obs-rust.com/install.ps1))) -DryRun
#
# Environment overrides (handy with bare `irm ... | iex`):
#   $env:OBS_RUST_CHANNEL = 'beta'
#   $env:OBS_RUST_VERSION = '1.0.0'
#   $env:OBS_RUST_PORTABLE = '1'
#   $env:OBS_RUST_SILENT = '1'
#   $env:OBS_RUST_INSTALL_DIR = 'C:\Tools\OBS-Studio-Rust'
#   $env:OBS_RUST_DRY_RUN = '1'
#
# Every download is verified against SHA256SUMS via Get-FileHash before running
# msiexec or extracting files. Pure 7-bit ASCII for Windows PowerShell 5.1 safety.
# Wrapped in `& { ... } @args` using `return` (never `exit`) so `irm | iex` never
# closes the caller's PowerShell window.

& {
    param(
        [switch]$Beta,
        [string]$Version = '',
        [switch]$Portable,
        [switch]$Silent,
        [string]$InstallDir = '',
        [switch]$DryRun,
        [Alias('h')][switch]$Help
    )

    Set-StrictMode -Version 2.0
    $ErrorActionPreference = 'Stop'
    $ProgressPreference = 'SilentlyContinue'
    if (Get-Variable -Name PSNativeCommandUseErrorActionPreference -ErrorAction SilentlyContinue) {
        $PSNativeCommandUseErrorActionPreference = $false
    }

    function Write-Usage {
        Write-Host 'usage: install.ps1 [-Beta] [-Version <ver>] [-Portable] [-Silent] [-InstallDir <path>] [-DryRun] [-Help]'
        Write-Host ''
        Write-Host '  irm https://obs-rust.com/install.ps1 | iex'
        Write-Host '  & ([scriptblock]::Create((irm https://obs-rust.com/install.ps1))) -Beta'
        Write-Host '  & ([scriptblock]::Create((irm https://obs-rust.com/install.ps1))) -DryRun'
        Write-Host ''
        Write-Host 'Options:'
        Write-Host '  -Beta               install the newest obs-studio-rust-v* beta prerelease'
        Write-Host '  -Version <ver>      install a pinned version/tag (e.g. 1.0.0)'
        Write-Host '  -Portable           install the portable .zip build even when an .msi is available'
        Write-Host '  -Silent             run msiexec quietly (/qn /norestart; requires elevation)'
        Write-Host '  -InstallDir <path>  custom installation directory'
        Write-Host '  -DryRun             print resolved release, URLs, and destination; change nothing'
        Write-Host '  -Help               show this help'
    }

    if ($Help) {
        Write-Usage
        $global:LASTEXITCODE = 0
        return
    }

    # Merge env overrides for bare `irm ... | iex` usage.
    $channel = if ($Beta -or ($env:OBS_RUST_CHANNEL -eq 'beta')) { 'beta' } else { 'stable' }
    if (-not $Version -and $env:OBS_RUST_VERSION) { $Version = $env:OBS_RUST_VERSION }
    if (-not $Portable -and ($env:OBS_RUST_PORTABLE -in @('1', 'true', 'yes'))) { $Portable = $true }
    if (-not $Silent -and ($env:OBS_RUST_SILENT -in @('1', 'true', 'yes'))) { $Silent = $true }
    if (-not $InstallDir -and $env:OBS_RUST_INSTALL_DIR) { $InstallDir = $env:OBS_RUST_INSTALL_DIR }
    if (-not $DryRun -and ($env:OBS_RUST_DRY_RUN -in @('1', 'true', 'yes'))) { $DryRun = $true }

    if ([Environment]::OSVersion.Platform -ne [PlatformID]::Win32NT) {
        Write-Error 'Non-Windows platform detected. On macOS or Linux run: curl -fsSL https://obs-rust.com/install.sh | sh'
        $global:LASTEXITCODE = 1
        return
    }
    if ([Environment]::OSVersion.Version.Major -lt 10) {
        Write-Error 'OBS-Studio-Rust requires 64-bit Windows 10 or newer.'
        $global:LASTEXITCODE = 1
        return
    }

    # WOW64-safe OS architecture detection (works even from 32-bit PowerShell).
    $arch = $null
    try {
        $osArch = [System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture.ToString()
        if ($osArch -eq 'X64') { $arch = 'x64' }
        elseif ($osArch -eq 'Arm64') { $arch = 'arm64' }
    } catch {
        # Fallback for older .NET Framework 4.6 on early Windows 10 builds.
    }
    if (-not $arch) {
        $envArch = if ($env:PROCESSOR_ARCHITEW6432) { $env:PROCESSOR_ARCHITEW6432 } else { $env:PROCESSOR_ARCHITECTURE }
        if ($envArch -eq 'AMD64') { $arch = 'x64' }
        elseif ($envArch -eq 'ARM64') { $arch = 'arm64' }
    }
    if (-not $arch) {
        Write-Error 'Unsupported Windows CPU architecture (64-bit x64 or arm64 required).'
        $global:LASTEXITCODE = 1
        return
    }

    $repo = 'obs-rust/obs-studio'
    $testBase = $env:OBS_RUST_TEST_BASE_URL
    if ($testBase -and ($testBase -notmatch '^http://(127\.0\.0\.1|localhost):\d+')) {
        Write-Error 'OBS_RUST_TEST_BASE_URL must be a loopback http://127.0.0.1:<port> URL.'
        $global:LASTEXITCODE = 1
        return
    }

    $priorTls = [Net.ServicePointManager]::SecurityProtocol
    $tmpDir = $null
    try {
        [Net.ServicePointManager]::SecurityProtocol = $priorTls -bor [Net.SecurityProtocolType]::Tls12

        $curlExe = Get-Command 'curl.exe' -ErrorAction SilentlyContinue

        function Invoke-DownloadFile {
            param([string]$Url, [string]$OutFile)
            if ($curlExe) {
                $argsList = if ($testBase) {
                    @('-fsSL', '-o', $OutFile, $Url)
                } else {
                    @('--proto', '=https', '--tlsv1.2', '-fsSL', '-o', $OutFile, $Url)
                }
                & $curlExe.Source @argsList
                if ($LASTEXITCODE -ne 0) {
                    throw "Download failed ($LASTEXITCODE): $Url"
                }
            } else {
                Invoke-WebRequest -UseBasicParsing -Uri $Url -OutFile $OutFile
            }
        }

        function Resolve-Tag {
            if ($Version) {
                $clean = $Version -replace '^obs-studio-rust-', '' -replace '^v', ''
                if (-not $clean -or ($clean -notmatch '^[A-Za-z0-9._-]+$')) {
                    throw "Invalid version '$Version' (allowed characters: A-Za-z0-9._-)"
                }
                return "obs-studio-rust-v$clean"
            }
            if ($channel -eq 'beta') {
                $rels = Invoke-RestMethod -Uri "https://api.github.com/repos/$repo/releases?per_page=25" -Headers @{ 'User-Agent' = 'obs-rust-installer' }
                foreach ($r in $rels) {
                    if ($r.prerelease -and ($r.tag_name -like 'obs-studio-rust-v*')) {
                        return [string]$r.tag_name
                    }
                }
                throw 'Could not find an obs-studio-rust-v* beta prerelease.'
            }
            $req = [Net.HttpWebRequest]::Create("https://github.com/$repo/releases/latest")
            $req.Method = 'HEAD'
            $req.AllowAutoRedirect = $true
            $req.UserAgent = 'obs-rust-installer'
            $resp = $req.GetResponse()
            try {
                $finalUri = $resp.ResponseUri.AbsoluteUri
            } finally {
                $resp.Close()
            }
            $t = ($finalUri -split '/')[-1]
            if ($t -notlike 'obs-studio-rust-v*') {
                throw "Unexpected latest release tag '$t' from $finalUri"
            }
            return $t
        }

        $tag = Resolve-Tag
        $ver = $tag.Substring('obs-studio-rust-v'.Length)
        $baseUrl = if ($testBase) { "$testBase/$tag" } else { "https://github.com/$repo/releases/download/$tag" }
        $sumsUrl = "$baseUrl/SHA256SUMS"

        $tmpRoot = if ($env:LOCALAPPDATA) { $env:LOCALAPPDATA } else { [IO.Path]::GetTempPath() }
        $tmpDir = Join-Path $tmpRoot ("obs-rust-install-" + [Guid]::NewGuid().ToString('N'))
        New-Item -ItemType Directory -Path $tmpDir -Force | Out-Null

        $sumsFile = Join-Path $tmpDir 'SHA256SUMS'
        Invoke-DownloadFile -Url $sumsUrl -OutFile $sumsFile

        $sumsMap = @{}
        foreach ($line in (Get-Content -LiteralPath $sumsFile)) {
            if ($line -match '^\s*([0-9a-fA-F]{64})\s+[*]?\.?/?(\S+)\s*$') {
                $sumsMap[$Matches[2]] = $Matches[1].ToLowerInvariant()
            }
        }

        $msiAsset = "OBS-Studio-Rust-$ver-windows-$arch.msi"
        $zipAsset = "OBS-Studio-Rust-$ver-windows-$arch.zip"
        $kind = 'msi'
        $asset = $msiAsset

        if ($Portable) {
            $kind = 'zip'
            $asset = $zipAsset
        } elseif (-not $sumsMap.ContainsKey($msiAsset)) {
            if ($sumsMap.ContainsKey($zipAsset)) {
                $kind = 'zip'
                $asset = $zipAsset
                Write-Host "Note: $tag ships a portable ZIP (MSI installer is available via -Beta)."
            } else {
                throw "Neither $msiAsset nor $zipAsset found in SHA256SUMS for $tag."
            }
        }

        if (-not $sumsMap.ContainsKey($asset)) {
            throw "No SHA-256 entry for $asset in SHA256SUMS."
        }
        $expectedSha = $sumsMap[$asset]
        $assetUrl = "$baseUrl/$asset"
        $defaultPortableDir = Join-Path $tmpRoot 'OBS-Studio-Rust'
        $destDesc = if ($kind -eq 'msi') {
            if ($InstallDir) { "MSI installer (INSTALL_ROOT=$InstallDir)" } else { 'MSI installer (default folder)' }
        } else {
            if ($InstallDir) { $InstallDir } else { $defaultPortableDir }
        }

        if ($DryRun) {
            Write-Host 'OBS-Studio-Rust installer (dry-run)'
            Write-Host "  Platform:    windows ($arch)"
            Write-Host "  Release:     $tag ($channel)"
            Write-Host "  Package:     $asset ($kind)"
            Write-Host "  Download:    $assetUrl"
            Write-Host "  Checksums:   $sumsUrl"
            Write-Host "  Expected:    $expectedSha"
            Write-Host "  Destination: $destDesc"
            $global:LASTEXITCODE = 0
            return
        }

        $pkgPath = Join-Path $tmpDir $asset
        Write-Host "Downloading $asset..."
        Invoke-DownloadFile -Url $assetUrl -OutFile $pkgPath

        $actualSha = (Get-FileHash -Algorithm SHA256 -LiteralPath $pkgPath).Hash.ToLowerInvariant()
        if ($actualSha -ne $expectedSha) {
            throw "SHA-256 checksum mismatch for $asset (expected $expectedSha, got $actualSha)"
        }
        Write-Host "Verified SHA-256: $actualSha"

        if ($kind -eq 'msi') {
            $logPath = Join-Path $tmpDir 'msiexec.log'
            $msiArgs = @('/i', "`"$pkgPath`"", '/l*v', "`"$logPath`"")
            if ($Silent) {
                $isAdmin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
                if (-not $isAdmin) {
                    throw '-Silent per-machine MSI install requires an elevated (Administrator) PowerShell prompt.'
                }
                $msiArgs += @('/qn', '/norestart')
            }
            if ($InstallDir) {
                $msiArgs += "INSTALL_ROOT=`"$InstallDir`""
            }
            Write-Host 'Launching Windows MSI installer...'
            $p = Start-Process -FilePath 'msiexec.exe' -ArgumentList $msiArgs -Wait -PassThru
            if ($p.ExitCode -notin @(0, 3010)) {
                throw "msiexec exited with code $($p.ExitCode)."
            }
            Write-Host ''
            Write-Host "Installed OBS-Studio-Rust ($tag)."
            Write-Host 'Installs beside upstream OBS; settings live in %APPDATA%\obs-studio-rust'
        } else {
            $targetDir = if ($InstallDir) { $InstallDir } else { $defaultPortableDir }
            $stageDir = Join-Path $tmpDir 'unpacked'
            Expand-Archive -LiteralPath $pkgPath -DestinationPath $stageDir -Force
            $exeCheck = Join-Path $stageDir 'bin\64bit\obs64.exe'
            if (-not (Test-Path -LiteralPath $exeCheck)) {
                # Handle archives with a single top-level directory wrapper.
                $children = @(Get-ChildItem -LiteralPath $stageDir -Directory)
                if ($children.Count -eq 1 -and (Test-Path -LiteralPath (Join-Path $children[0].FullName 'bin\64bit\obs64.exe'))) {
                    $stageDir = $children[0].FullName
                } else {
                    throw 'Unpacked archive does not contain bin\64bit\obs64.exe.'
                }
            }
            if (Test-Path -LiteralPath $targetDir) {
                Remove-Item -LiteralPath $targetDir -Recurse -Force
            }
            New-Item -ItemType Directory -Path (Split-Path -Parent $targetDir) -Force | Out-Null
            Move-Item -LiteralPath $stageDir -Destination $targetDir

            $obsExe = Join-Path $targetDir 'bin\64bit\obs64.exe'
            try {
                $programsDir = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs'
                if (Test-Path -LiteralPath $programsDir) {
                    $wsh = New-Object -ComObject WScript.Shell
                    $lnk = $wsh.CreateShortcut((Join-Path $programsDir 'OBS-Studio-Rust.lnk'))
                    $lnk.TargetPath = $obsExe
                    $lnk.WorkingDirectory = Split-Path -Parent $obsExe
                    $lnk.Description = 'OBS-Studio-Rust'
                    $lnk.Save()
                }
            } catch {
                Write-Host "Note: could not create Start Menu shortcut ($($_.Exception.Message))."
            }

            Write-Host ''
            Write-Host "Installed OBS-Studio-Rust ($tag) to $targetDir"
            Write-Host "Launch: $obsExe"
            Write-Host 'Installs beside upstream OBS; settings live in %APPDATA%\obs-studio-rust'
        }

        $global:LASTEXITCODE = 0
    } catch {
        Write-Error $_.Exception.Message
        $global:LASTEXITCODE = 1
    } finally {
        [Net.ServicePointManager]::SecurityProtocol = $priorTls
        if ($tmpDir -and (Test-Path -LiteralPath $tmpDir)) {
            for ($attempt = 0; $attempt -lt 3; $attempt++) {
                try {
                    Remove-Item -LiteralPath $tmpDir -Recurse -Force -ErrorAction Stop
                    break
                } catch {
                    Start-Sleep -Milliseconds 300
                }
            }
        }
    }
} @args
