# Shared Windows build-tool discovery for Tips (PowerShell 5.1 and 7+).
#
# Dot-source this file; it only defines functions and has no side effects.
#
# Discovery never hard-codes machine-specific absolute paths:
#   Visual Studio / Build Tools:
#     TIPS_VS_PATH -> vswhere.exe -> registry
#     (VS7 / Setup\Instances / Uninstall) -> env hints -> PATH (cl.exe)
#   Windows SDK rc.exe:
#     TIPS_RC_PATH -> TIPS_WIN_SDK_ROOT -> env WindowsSdkDir ->
#     registry KitsRoot10 -> KitsRoot81 -> KitsRoot -> CurrentInstallFolder ->
#     PATH (where.exe rc.exe; x64 preferred, x86 only as fallback)
#
# When a Visual Studio instance with vcvars64.bat is found, the x64 environment
# is imported into the current process (INCLUDE/LIB/PATH/WindowsSDKVersion).
# That matters because embed-resource 3.0.12 skips its own
# include_windows_10_kits()/cc INCLUDE discovery whenever RC_<TARGET> or RC is
# set: the launcher has to provide a complete INCLUDE itself.

function Join-TipsWinPath {
    param(
        [string]$Base,
        [string]$Relative
    )
    $result = $Base
    foreach ($segment in ($Relative -split '[\\/]+')) {
        if ($segment -ne '') {
            $result = Join-Path $result $segment
        }
    }
    return $result
}

function Get-TipsEnvVar {
    param([string]$Name)
    try {
        return [Environment]::GetEnvironmentVariable($Name, 'Process')
    } catch {
        return $null
    }
}

function Test-TipsFile {
    param([string]$Path)
    if ([string]::IsNullOrWhiteSpace($Path)) { return $false }
    try { return (Test-Path -LiteralPath $Path -PathType Leaf) } catch { return $false }
}

function Test-TipsDirectory {
    param([string]$Path)
    if ([string]::IsNullOrWhiteSpace($Path)) { return $false }
    try { return (Test-Path -LiteralPath $Path -PathType Container) } catch { return $false }
}

function Get-TipsRegistryValue {
    param(
        [string]$KeyPath,
        [string]$Name
    )
    try {
        $item = Get-ItemProperty -LiteralPath $KeyPath -Name $Name -ErrorAction Stop
        $prop = $item.PSObject.Properties[$Name]
        if ($prop -and $null -ne $prop.Value) { return [string]$prop.Value }
    } catch { }
    return $null
}

function Get-TipsRegistryValues {
    param([string]$KeyPath)
    $out = @{}
    try {
        if (Test-Path -LiteralPath $KeyPath) {
            $item = Get-ItemProperty -LiteralPath $KeyPath -ErrorAction Stop
            foreach ($prop in $item.PSObject.Properties) {
                if ($prop.Name -like 'PS*') { continue }
                if ($null -ne $prop.Value -and $prop.Value -is [string]) {
                    $out[$prop.Name] = $prop.Value
                }
            }
        }
    } catch { }
    return $out
}

function Get-TipsRegistrySubKeys {
    param([string]$KeyPath)
    $keys = @()
    try {
        if (Test-Path -LiteralPath $KeyPath) {
            foreach ($child in @(Get-ChildItem -LiteralPath $KeyPath -ErrorAction Stop)) {
                $keys += $child.PSPath
            }
        }
    } catch { }
    return $keys
}

function Find-TipsVswhere {
    $candidates = @()
    $override = Get-TipsEnvVar 'TIPS_VSWHERE_PATH'
    if ($override) { $candidates += $override }
    $pf86 = Get-TipsEnvVar 'ProgramFiles(x86)'
    if ($pf86) {
        $candidates += (Join-TipsWinPath $pf86 'Microsoft Visual Studio\Installer\vswhere.exe')
    }
    $pf = Get-TipsEnvVar 'ProgramFiles'
    if ($pf) {
        $candidates += (Join-TipsWinPath $pf 'Microsoft Visual Studio\Installer\vswhere.exe')
    }
    foreach ($candidate in $candidates) {
        if (Test-TipsFile $candidate) { return $candidate }
    }
    try {
        $cmd = Get-Command 'vswhere.exe' -ErrorAction SilentlyContinue
        if ($cmd -and $cmd.Source) { return $cmd.Source }
    } catch { }
    return $null
}

function Invoke-TipsVswhere {
    param(
        [string]$VsWhere,
        [string[]]$Arguments
    )
    $lines = @()
    $exitCode = 1
    if ([string]::IsNullOrWhiteSpace($VsWhere)) {
        return @{ ExitCode = $exitCode; Lines = $lines }
    }
    $prev = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try {
        $raw = @(& $VsWhere @Arguments 2>$null)
        $exitCode = $LASTEXITCODE
        if ($null -eq $exitCode) { $exitCode = 0 }
        foreach ($line in $raw) {
            $text = ("$line").Trim()
            if ($text -ne '') { $lines += $text }
        }
    } catch {
        $exitCode = 1
    } finally {
        $ErrorActionPreference = $prev
    }
    return @{ ExitCode = $exitCode; Lines = $lines }
}

function Get-TipsVcVars64Path {
    param([string]$VsRoot)
    if ([string]::IsNullOrWhiteSpace($VsRoot)) { return $null }
    $root = $VsRoot.Trim().Trim('"').TrimEnd('\', '/')
    if ($root -eq '') { return $null }
    return (Join-TipsWinPath $root 'VC\Auxiliary\Build\vcvars64.bat')
}

function Add-TipsVsCandidate {
    param(
        $Items,
        $Seen,
        [string]$Path,
        [string]$Source
    )
    if ([string]::IsNullOrWhiteSpace($Path)) { return }
    $clean = $Path.Trim().Trim('"').TrimEnd('\', '/')
    if ($clean -eq '') { return }
    $key = $clean.ToLowerInvariant()
    if ($Seen.ContainsKey($key)) { return }
    $Seen[$key] = $true
    $vcvars = Get-TipsVcVars64Path $clean
    $null = $Items.Add([pscustomobject]@{
        Path = $clean
        Source = $Source
        VcVars64 = $vcvars
        HasVcVars64 = (Test-TipsFile $vcvars)
    })
}

function Find-TipsVisualStudio {
    $items = New-Object System.Collections.ArrayList
    $seen = @{}

    # 0. Explicit override (useful for unregistered/custom installs).
    Add-TipsVsCandidate -Items $items -Seen $seen -Path (Get-TipsEnvVar 'TIPS_VS_PATH') -Source 'TIPS_VS_PATH'

    # 1. vswhere.exe (preferred; works for custom installation paths such as
    #    A:\Apps\VSBuildTools because the installer still registers instances).
    $vswhere = Find-TipsVswhere
    if ($vswhere) {
        $queries = @(
            @('-all', '-products', '*', '-requires', 'Microsoft.VisualStudio.Component.VC.Tools.x86.x64', '-property', 'installationPath'),
            @('-all', '-products', '*', '-property', 'installationPath')
        )
        foreach ($query in $queries) {
            $result = Invoke-TipsVswhere -VsWhere $vswhere -Arguments $query
            foreach ($line in @($result.Lines)) {
                Add-TipsVsCandidate -Items $items -Seen $seen -Path $line -Source 'vswhere'
            }
        }
    }

    # 2. Registry fallbacks.
    $vs7Keys = @(
        'HKLM:\SOFTWARE\Microsoft\VisualStudio\SxS\VS7',
        'HKLM:\SOFTWARE\WOW6432Node\Microsoft\VisualStudio\SxS\VS7'
    )
    foreach ($key in $vs7Keys) {
        $values = Get-TipsRegistryValues -KeyPath $key
        if ($values) {
            foreach ($name in @($values.Keys)) {
                Add-TipsVsCandidate -Items $items -Seen $seen -Path ([string]$values[$name]) -Source 'registry:VS7'
            }
        }
    }

    $instanceBases = @(
        'HKLM:\SOFTWARE\Microsoft\VisualStudio\Setup\Instances',
        'HKLM:\SOFTWARE\WOW6432Node\Microsoft\VisualStudio\Setup\Instances'
    )
    foreach ($base in $instanceBases) {
        foreach ($sub in @(Get-TipsRegistrySubKeys -KeyPath $base)) {
            $values = Get-TipsRegistryValues -KeyPath $sub
            if (-not $values) { continue }
            foreach ($name in @($values.Keys)) {
                $candidate = [string]$values[$name]
                if ($candidate -match '^[A-Za-z]:[\\/]' -or $candidate -match '^[\\/]{2}') {
                    Add-TipsVsCandidate -Items $items -Seen $seen -Path $candidate -Source 'registry:Setup'
                }
            }
        }
    }

    $uninstallBases = @(
        'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall',
        'HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall',
        'HKCU:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall'
    )
    foreach ($base in $uninstallBases) {
        foreach ($sub in @(Get-TipsRegistrySubKeys -KeyPath $base)) {
            $displayName = Get-TipsRegistryValue -KeyPath $sub -Name 'DisplayName'
            if (-not $displayName -or ($displayName -notmatch 'Visual Studio|Build Tools')) { continue }
            $location = Get-TipsRegistryValue -KeyPath $sub -Name 'InstallLocation'
            if ($location) {
                Add-TipsVsCandidate -Items $items -Seen $seen -Path $location -Source 'registry:Uninstall'
            }
        }
    }

    # 3. Environment hints (e.g. already inside a developer prompt).
    $vsInstall = Get-TipsEnvVar 'VSINSTALLDIR'
    if ($vsInstall) {
        Add-TipsVsCandidate -Items $items -Seen $seen -Path $vsInstall -Source 'env:VSINSTALLDIR'
    }
    $vcInstall = Get-TipsEnvVar 'VCINSTALLDIR'
    if ($vcInstall) {
        $root = $vcInstall.Trim().Trim('"').TrimEnd('\', '/')
        if ($root -match '^(.*?)[\\/]VC$') { $root = $Matches[1] }
        Add-TipsVsCandidate -Items $items -Seen $seen -Path $root -Source 'env:VCINSTALLDIR'
    }
    $vcTools = Get-TipsEnvVar 'VCToolsInstallDir'
    if ($vcTools) {
        $root = $vcTools.Trim().Trim('"')
        if ($root -match '^(.*?)[\\/]VC[\\/]Tools[\\/]MSVC[\\/]') { $root = $Matches[1] }
        Add-TipsVsCandidate -Items $items -Seen $seen -Path $root -Source 'env:VCToolsInstallDir'
    }

    # 4. PATH fallback via cl.exe.
    try {
        $clCmd = Get-Command 'cl.exe' -ErrorAction SilentlyContinue
        if ($clCmd -and $clCmd.Source) {
            if ($clCmd.Source -match '^(.*?)[\\/]VC[\\/]Tools[\\/]MSVC[\\/][^\\/]+[\\/]bin[\\/]') {
                Add-TipsVsCandidate -Items $items -Seen $seen -Path $Matches[1] -Source 'PATH:cl.exe'
            }
        }
    } catch { }

    return @($items)
}

function Get-TipsSortedVersionDirs {
    param([string]$BinRoot)
    $dirs = @()
    try {
        if (Test-TipsDirectory $BinRoot) {
            $dirs = @(Get-ChildItem -LiteralPath $BinRoot -Directory -ErrorAction SilentlyContinue)
        }
    } catch {
        $dirs = @()
    }
    if ($dirs.Count -eq 0) { return @() }
    $key = {
        try { return [version]$_.Name } catch { return [version]'0.0.0.0' }
    }
    return @($dirs | Sort-Object -Property @{ Expression = $key; Descending = $true })
}

function Get-TipsSdkIncludeDirs {
    param(
        [string]$SdkRoot,
        [string]$SdkVersion
    )
    $dirs = @()
    if ([string]::IsNullOrWhiteSpace($SdkRoot)) { return $dirs }
    $root = $SdkRoot.Trim().Trim('"').TrimEnd('\', '/')
    if ($SdkVersion) {
        $version = $SdkVersion.Trim().Trim('"').TrimEnd('\', '/')
        $versionDir = Join-TipsWinPath (Join-TipsWinPath $root 'Include') $version
        if (Test-TipsDirectory $versionDir) {
            foreach ($name in @('ucrt', 'shared', 'um', 'winrt', 'cppwinrt')) {
                $candidate = Join-Path $versionDir $name
                if (Test-TipsDirectory $candidate) { $dirs += $candidate }
            }
            try {
                foreach ($child in @(Get-ChildItem -LiteralPath $versionDir -Directory -ErrorAction SilentlyContinue)) {
                    if ($dirs -notcontains $child.FullName) { $dirs += $child.FullName }
                }
            } catch { }
        }
    }
    if ($dirs.Count -eq 0) {
        foreach ($relative in @('Include\ucrt', 'Include\shared', 'Include\um', 'Include\winrt', 'Include')) {
            $candidate = Join-TipsWinPath $root $relative
            if (Test-TipsDirectory $candidate) { $dirs += $candidate }
        }
    }
    return $dirs
}

function Add-TipsRcCandidate {
    param(
        $Items,
        $Seen,
        [string]$RcPath,
        [string]$Source,
        [string]$SdkRoot = '',
        [string]$SdkVersion = ''
    )
    if ([string]::IsNullOrWhiteSpace($RcPath)) { return }
    $clean = $RcPath.Trim().Trim('"').TrimEnd('\', '/')
    if ($clean -eq '') { return }
    $key = $clean.ToLowerInvariant()
    if ($Seen.ContainsKey($key)) { return }
    if (-not (Test-TipsFile $clean)) { return }
    $Seen[$key] = $true

    $arch = 'unknown'
    if ($clean -match '[\\/](x64|x86|arm64)[\\/]rc\.exe$') { $arch = $Matches[1].ToLowerInvariant() }

    $root = $SdkRoot
    $version = $SdkVersion
    if (-not $root -and $clean -match '^(.*?)[\\/]bin[\\/][^\\/]+[\\/](?:x64|x86|arm64)[\\/]rc\.exe$') {
        $root = $Matches[1]
        if (-not $version -and $clean -match '^.*?[\\/]bin[\\/]([^\\/]+)[\\/](?:x64|x86|arm64)[\\/]rc\.exe$') {
            $version = $Matches[1]
        }
    }
    $rootClean = ''
    if ($root) { $rootClean = $root.Trim().Trim('"').TrimEnd('\', '/') }
    $versionClean = ''
    if ($version) { $versionClean = $version.Trim().Trim('"').TrimEnd('\', '/') }

    $includeDirs = @()
    if ($rootClean) {
        $includeDirs = @(Get-TipsSdkIncludeDirs -SdkRoot $rootClean -SdkVersion $versionClean)
    }

    $null = $Items.Add([pscustomobject]@{
        Path = $clean
        Source = $Source
        Arch = $arch
        SdkRoot = $rootClean
        SdkVersion = $versionClean
        IncludeDirs = $includeDirs
    })
}

function Add-TipsSdkRootCandidates {
    param(
        $Items,
        $Seen,
        [string]$SdkRoot,
        [string]$Source
    )
    if ([string]::IsNullOrWhiteSpace($SdkRoot)) { return }
    $root = $SdkRoot.Trim().Trim('"').TrimEnd('\', '/')
    if (-not (Test-TipsDirectory $root)) { return }

    # Older SDK layout: <root>\bin\x64\rc.exe
    foreach ($arch in @('x64', 'x86')) {
        $direct = Join-TipsWinPath $root ('bin\' + $arch + '\rc.exe')
        if (Test-TipsFile $direct) {
            Add-TipsRcCandidate -Items $Items -Seen $Seen -RcPath $direct -Source $Source -SdkRoot $root -SdkVersion ''
        }
    }

    # Windows 10/11 SDK layout: <root>\bin\<version>\<arch>\rc.exe
    $binRoot = Join-TipsWinPath $root 'bin'
    foreach ($dir in @(Get-TipsSortedVersionDirs -BinRoot $binRoot)) {
        $version = $dir.Name
        foreach ($arch in @('x64', 'x86')) {
            $rc = Join-TipsWinPath $dir.FullName ($arch + '\rc.exe')
            if (Test-TipsFile $rc) {
                Add-TipsRcCandidate -Items $Items -Seen $Seen -RcPath $rc -Source $Source -SdkRoot $root -SdkVersion $version
            }
        }
    }
}

function Get-TipsWhereExe {
    $override = Get-TipsEnvVar 'TIPS_WHERE_EXE'
    if ($override) { return $override }
    $systemRoot = Get-TipsEnvVar 'SystemRoot'
    if ($systemRoot) {
        $candidate = Join-TipsWinPath $systemRoot 'System32\where.exe'
        if (Test-TipsFile $candidate) { return $candidate }
    }
    try {
        $cmd = Get-Command 'where.exe' -ErrorAction SilentlyContinue
        if ($cmd -and $cmd.Source) { return $cmd.Source }
    } catch { }
    return 'where.exe'
}

function Find-TipsWindowsSdkCandidates {
    $items = New-Object System.Collections.ArrayList
    $seen = @{}

    # Explicit overrides first.
    Add-TipsRcCandidate -Items $items -Seen $seen -RcPath (Get-TipsEnvVar 'TIPS_RC_PATH') -Source 'TIPS_RC_PATH'
    $sdkOverride = Get-TipsEnvVar 'TIPS_WIN_SDK_ROOT'
    if ($sdkOverride) {
        Add-TipsSdkRootCandidates -Items $items -Seen $seen -SdkRoot $sdkOverride -Source 'TIPS_WIN_SDK_ROOT'
    }
    $sdkEnv = Get-TipsEnvVar 'WindowsSdkDir'
    if ($sdkEnv) {
        Add-TipsSdkRootCandidates -Items $items -Seen $seen -SdkRoot $sdkEnv -Source 'env:WindowsSdkDir'
    }

    # Registry Installed Roots (Windows 10/11 SDK and legacy 8.1/7 SDK).
    $rootKeys = @(
        'HKLM:\SOFTWARE\Microsoft\Windows Kits\Installed Roots',
        'HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows Kits\Installed Roots'
    )
    foreach ($key in $rootKeys) {
        foreach ($rootName in @('KitsRoot10', 'KitsRoot81', 'KitsRoot')) {
            $rootValue = Get-TipsRegistryValue -KeyPath $key -Name $rootName
            if ($rootValue) {
                Add-TipsSdkRootCandidates -Items $items -Seen $seen -SdkRoot $rootValue -Source ('registry:' + $rootName)
            }
        }
    }

    # Legacy CurrentInstallFolder.
    $currentSdk = Get-TipsRegistryValue -KeyPath 'HKLM:\SOFTWARE\Microsoft\Microsoft SDKs\Windows' -Name 'CurrentInstallFolder'
    if ($currentSdk) {
        $root = $currentSdk.Trim().Trim('"').TrimEnd('\', '/')
        foreach ($relative in @('Bin\x64\rc.exe', 'Bin\x86\rc.exe', 'Bin\rc.exe')) {
            $rc = Join-TipsWinPath $root $relative
            if (Test-TipsFile $rc) {
                Add-TipsRcCandidate -Items $items -Seen $seen -RcPath $rc -Source 'registry:CurrentInstallFolder' -SdkRoot $root -SdkVersion ''
            }
        }
    }

    # PATH fallback (also picks up SDK paths added by an imported vcvars64.bat).
    $whereExe = Get-TipsWhereExe
    $prev = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try {
        $whereRaw = @(& $whereExe rc.exe 2>$null)
    } catch {
        $whereRaw = @()
    } finally {
        $ErrorActionPreference = $prev
    }
    foreach ($line in $whereRaw) {
        $candidate = ("$line").Trim().Trim('"')
        if ($candidate -eq '' -or $candidate -match '^INFO:') { continue }
        if (-not (Test-TipsFile $candidate)) { continue }
        $root = $null
        $version = $null
        if ($candidate -match '^(.*?)[\\/]bin[\\/]([^\\/]+)[\\/](?:x64|x86|arm64)[\\/]rc\.exe$') {
            $root = $Matches[1]
            $version = $Matches[2]
        } elseif ($candidate -match '^(.*?)[\\/]bin[\\/](?:x64|x86)[\\/]rc\.exe$') {
            $root = $Matches[1]
        } elseif ($candidate -match '^(.*?)[\\/]Bin[\\/](?:x64|x86)?[\\/]?rc\.exe$') {
            $root = $Matches[1]
        }
        Add-TipsRcCandidate -Items $items -Seen $seen -RcPath $candidate -Source 'PATH' -SdkRoot $root -SdkVersion $version
    }

    return @($items)
}

function Select-TipsRcCandidate {
    param(
        $Candidates,
        [string]$PreferredSdkVersion
    )
    $list = @($Candidates)
    if ($list.Count -eq 0) { return $null }
    $preferred = ''
    if ($PreferredSdkVersion) { $preferred = $PreferredSdkVersion.Trim().Trim('"').TrimEnd('\', '/') }
    $hostArch = Get-TipsEnvVar 'PROCESSOR_ARCHITECTURE'
    $best = $null
    $bestScore = -1
    foreach ($candidate in $list) {
        if ($null -eq $candidate) { continue }
        if ($candidate.Arch -eq 'arm64' -and $hostArch -ne 'ARM64') { continue }
        $score = 0
        if ($candidate.Source -eq 'TIPS_RC_PATH') { $score += 1000 }
        elseif ($candidate.Source -eq 'TIPS_WIN_SDK_ROOT') { $score += 900 }
        elseif ($candidate.Source -eq 'env:WindowsSdkDir') { $score += 250 }
        elseif ($candidate.Source -like '*KitsRoot10*') { $score += 300 }
        elseif ($candidate.Source -like '*KitsRoot81*') { $score += 220 }
        elseif ($candidate.Source -like '*KitsRoot*') { $score += 180 }
        elseif ($candidate.Source -like '*CurrentInstallFolder*') { $score += 150 }
        elseif ($candidate.Source -eq 'PATH') { $score += 50 }
        if ($candidate.Arch -eq 'x64') { $score += 40 }
        elseif ($candidate.Arch -eq 'x86') { $score += 10 }
        if ($candidate.Path -match 'Windows Kits|Windows SDK|Microsoft SDKs') { $score += 20 }
        if ($preferred -ne '' -and $candidate.SdkVersion -ne '' -and ($candidate.SdkVersion.TrimEnd('\', '/') -eq $preferred)) {
            $score += 100
        }
        if ($score -gt $bestScore) {
            $bestScore = $score
            $best = $candidate
        }
    }
    return $best
}

function Get-TipsMsvcIncludeDirs {
    param(
        [string]$VsRoot,
        [string]$VcInstallDir
    )
    $dirs = @()
    if (-not [string]::IsNullOrWhiteSpace($VsRoot)) {
        $msvcRoot = Join-TipsWinPath $VsRoot 'VC\Tools\MSVC'
        if (Test-TipsDirectory $msvcRoot) {
            try {
                $versionDirs = @(Get-ChildItem -LiteralPath $msvcRoot -Directory -ErrorAction SilentlyContinue)
                $versions = @($versionDirs | Sort-Object -Property @{ Expression = { try { [version]$_.Name } catch { [version]'0.0' } }; Descending = $true })
                foreach ($versionDir in $versions) {
                    $include = Join-Path $versionDir.FullName 'include'
                    if (Test-TipsDirectory $include) {
                        $dirs += $include
                        $atlmfc = Join-Path $versionDir.FullName 'atlmfc\include'
                        if (Test-TipsDirectory $atlmfc) { $dirs += $atlmfc }
                        break
                    }
                }
            } catch { }
        }
    }
    if (-not [string]::IsNullOrWhiteSpace($VcInstallDir)) {
        $vcRoot = $VcInstallDir.Trim().Trim('"').TrimEnd('\', '/')
        $include = Join-TipsWinPath $vcRoot 'include'
        if ((Test-TipsDirectory $include) -and ($dirs -notcontains $include)) { $dirs += $include }
        $atlmfc = Join-TipsWinPath $vcRoot 'atlmfc\include'
        if ((Test-TipsDirectory $atlmfc) -and ($dirs -notcontains $atlmfc)) { $dirs += $atlmfc }
    }
    return $dirs
}

function Merge-TipsIncludeDirs {
    param(
        [string]$Existing,
        [string[]]$ExtraDirs
    )
    $parts = @()
    $seen = @{}
    if ($Existing) {
        foreach ($entry in ($Existing -split ';')) {
            $trimmed = $entry.Trim().Trim('"')
            if ($trimmed -eq '') { continue }
            $key = $trimmed.TrimEnd('\', '/').ToLowerInvariant()
            if (-not $seen.ContainsKey($key)) {
                $seen[$key] = $true
                $parts += $trimmed
            }
        }
    }
    foreach ($dir in @($ExtraDirs)) {
        if ([string]::IsNullOrWhiteSpace($dir)) { continue }
        if (-not (Test-TipsDirectory $dir)) { continue }
        $trimmed = $dir.Trim().Trim('"')
        $key = $trimmed.TrimEnd('\', '/').ToLowerInvariant()
        if (-not $seen.ContainsKey($key)) {
            $seen[$key] = $true
            $parts += $trimmed
        }
    }
    return ($parts -join ';')
}

function Get-TipsCmdExe {
    $override = Get-TipsEnvVar 'TIPS_CMD_EXE'
    if ($override) { return $override }
    $systemRoot = Get-TipsEnvVar 'SystemRoot'
    if ($systemRoot) {
        $candidate = Join-TipsWinPath $systemRoot 'System32\cmd.exe'
        if (Test-TipsFile $candidate) { return $candidate }
    }
    try {
        $cmd = Get-Command 'cmd.exe' -ErrorAction SilentlyContinue
        if ($cmd -and $cmd.Source) { return $cmd.Source }
    } catch { }
    return 'cmd.exe'
}

function Import-TipsVcVars64 {
    param([string]$VcVarsPath)
    $result = [pscustomobject]@{
        Ok = $false
        VcVarsPath = $VcVarsPath
        ExitCode = $null
        Imported = 0
        Reason = ''
    }
    if (-not (Test-TipsFile $VcVarsPath)) {
        $result.Reason = "vcvars64.bat not found: $VcVarsPath"
        return $result
    }
    $cmdExe = Get-TipsCmdExe
    $cmdLine = 'call "' + $VcVarsPath + '" >nul 2>nul && set'
    $prev = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try {
        $raw = @(& $cmdExe /d /s /c $cmdLine 2>$null)
        $code = $LASTEXITCODE
    } catch {
        $raw = @()
        $code = 1
        $result.Reason = "failed to run cmd.exe: $($_.Exception.Message)"
    } finally {
        $ErrorActionPreference = $prev
    }
    if ($null -eq $code) { $code = 0 }
    $result.ExitCode = $code
    if ($code -ne 0 -and -not $result.Reason) {
        $result.Reason = "vcvars64.bat exited with code $code"
    }
    $imported = 0
    foreach ($line in $raw) {
        $text = "$line"
        if ($text -match '^([A-Za-z_][A-Za-z0-9_()]*)=(.*)$') {
            $name = $Matches[1]
            $value = $Matches[2]
            [Environment]::SetEnvironmentVariable($name, $value, 'Process')
            $imported++
        }
    }
    $result.Imported = $imported
    if ($code -eq 0 -and $imported -eq 0) {
        $result.Reason = 'vcvars64.bat produced no environment variables'
    } elseif ($code -eq 0) {
        $result.Ok = $true
    }
    return $result
}

function Resolve-TipsWindowsToolchain {
    param([switch]$NoEnvImport)
    $warnings = @()
    $vswhere = Find-TipsVswhere
    $vsCandidates = @(Find-TipsVisualStudio)
    $vsSelected = $null
    foreach ($candidate in $vsCandidates) {
        if ($candidate.HasVcVars64) {
            $vsSelected = $candidate
            break
        }
    }
    if (-not $vsSelected -and $vsCandidates.Count -gt 0) {
        $paths = @($vsCandidates | ForEach-Object { $_.Path })
        $warnings += ('找到候选 Visual Studio 目录，但都没有 VC\Auxiliary\Build\vcvars64.bat: ' + ($paths -join '; '))
    }

    $vcResult = $null
    $vcVarsPath = ''
    if ($vsSelected) {
        $vcVarsPath = $vsSelected.VcVars64
        if (-not $NoEnvImport) {
            $vcResult = Import-TipsVcVars64 -VcVarsPath $vcVarsPath
            if (-not $vcResult.Ok) {
                $warnings += ('vcvars64.bat 导入失败: ' + $vcResult.Reason)
            }
        }
    }

    $rcCandidates = @(Find-TipsWindowsSdkCandidates)
    $preferredSdkVersion = Get-TipsEnvVar 'WindowsSDKVersion'
    $rcSelected = Select-TipsRcCandidate -Candidates $rcCandidates -PreferredSdkVersion $preferredSdkVersion
    if (-not $rcSelected) {
        $warnings += '未找到可用的 rc.exe（检查 KitsRoot10/KitsRoot81/KitsRoot 注册表、VC 环境与 PATH）。'
    } elseif ($rcSelected.Arch -eq 'x86') {
        $warnings += ('未找到 x64 rc.exe，回退到 x86 版本: ' + $rcSelected.Path)
    }

    $sdkIncludeDirs = @()
    if ($rcSelected) { $sdkIncludeDirs = @($rcSelected.IncludeDirs) }
    $vsRoot = ''
    if ($vsSelected) { $vsRoot = $vsSelected.Path }
    $msvcIncludeDirs = @(Get-TipsMsvcIncludeDirs -VsRoot $vsRoot -VcInstallDir (Get-TipsEnvVar 'VCToolsInstallDir'))
    $extraIncludeDirs = @()
    $extraIncludeDirs += $msvcIncludeDirs
    $extraIncludeDirs += $sdkIncludeDirs
    $existingInclude = Get-TipsEnvVar 'INCLUDE'
    $mergedInclude = Merge-TipsIncludeDirs -Existing $existingInclude -ExtraDirs $extraIncludeDirs

    if (-not $NoEnvImport) {
        if ([string]$mergedInclude -ne [string]$existingInclude) {
            [Environment]::SetEnvironmentVariable('INCLUDE', $mergedInclude, 'Process')
        }
        if ($rcSelected) {
            $rcDir = Split-Path -Parent $rcSelected.Path
            $currentPath = Get-TipsEnvVar 'PATH'
            if (-not $currentPath) { $currentPath = '' }
            $hasRcDir = $false
            foreach ($entry in @($currentPath -split ';')) {
                $entryClean = $entry.Trim().Trim('"').TrimEnd('\', '/').ToLowerInvariant()
                if ($entryClean -ne '' -and $entryClean -eq $rcDir.TrimEnd('\', '/').ToLowerInvariant()) {
                    $hasRcDir = $true
                    break
                }
            }
            if (-not $hasRcDir) {
                [Environment]::SetEnvironmentVariable('PATH', ($rcDir + ';' + $currentPath), 'Process')
            }
        }
    }

    $includeNow = Get-TipsEnvVar 'INCLUDE'
    if (-not $includeNow) { $includeNow = $mergedInclude }
    $rcPath = ''
    $rcSource = ''
    $rcArch = ''
    $sdkRoot = ''
    $sdkVersion = ''
    if ($rcSelected) {
        $rcPath = [string]$rcSelected.Path
        $rcSource = [string]$rcSelected.Source
        $rcArch = [string]$rcSelected.Arch
        $sdkRoot = [string]$rcSelected.SdkRoot
        $sdkVersion = [string]$rcSelected.SdkVersion
    }

    return [pscustomobject]@{
        VsWhere = $vswhere
        VsCandidates = $vsCandidates
        Vs = $vsSelected
        VsPath = $vsRoot
        VcVarsPath = $vcVarsPath
        VcVarsResult = $vcResult
        RcCandidates = $rcCandidates
        Rc = $rcSelected
        RcPath = $rcPath
        RcSource = $rcSource
        RcArch = $rcArch
        SdkRoot = $sdkRoot
        SdkVersion = $sdkVersion
        IncludeDirs = $sdkIncludeDirs
        Include = [string]$includeNow
        Warnings = $warnings
    }
}

function ConvertTo-TipsWindowsArgument {
    param([string]$Value)
    if ($null -eq $Value) { return '""' }
    if ($Value.Length -eq 0) { return '""' }
    if ($Value -notmatch '[\s"]') { return $Value }
    # Windows CommandLineToArgvW quoting: double backslashes before quotes and
    # double trailing backslashes so the closing quote is not escaped.
    $escaped = [regex]::Replace($Value, '(\\*)"', '$1$1\"')
    $escaped = [regex]::Replace($escaped, '(\\+)$', '$1$1')
    return '"' + $escaped + '"'
}

function Join-TipsArguments {
    param([string[]]$Arguments)
    $parts = @()
    foreach ($argument in @($Arguments)) {
        $parts += (ConvertTo-TipsWindowsArgument ([string]$argument))
    }
    return ($parts -join ' ')
}

function Invoke-TipsProcessCapture {
    param(
        [string]$FileName,
        [string[]]$Arguments = @(),
        [string]$WorkingDirectory = '',
        [string]$ArgumentLine = ''
    )
    if ($ArgumentLine -eq '') {
        $ArgumentLine = Join-TipsArguments -Arguments $Arguments
    }
    $result = [pscustomobject]@{
        FileName = $FileName
        ArgumentLine = $ArgumentLine
        WorkingDirectory = $WorkingDirectory
        ExitCode = -1
        StdOut = ''
        StdErr = ''
        Error = ''
    }
    try {
        $psi = New-Object System.Diagnostics.ProcessStartInfo
        $psi.FileName = $FileName
        $psi.Arguments = $ArgumentLine
        $psi.UseShellExecute = $false
        $psi.RedirectStandardOutput = $true
        $psi.RedirectStandardError = $true
        $psi.CreateNoWindow = $true
        if (-not [string]::IsNullOrWhiteSpace($WorkingDirectory)) {
            $psi.WorkingDirectory = $WorkingDirectory
        }
        $proc = [System.Diagnostics.Process]::Start($psi)
        $outTask = $proc.StandardOutput.ReadToEndAsync()
        $errTask = $proc.StandardError.ReadToEndAsync()
        $proc.WaitForExit()
        $result.ExitCode = $proc.ExitCode
        $result.StdOut = [string]$outTask.Result
        $result.StdErr = [string]$errTask.Result
    } catch {
        $result.ExitCode = -1
        $result.Error = $_.Exception.Message
    }
    return $result
}

function Invoke-TipsRcExe {
    param(
        [string]$RcPath,
        [string[]]$Arguments,
        [string]$WorkingDirectory = ''
    )
    return Invoke-TipsProcessCapture -FileName $RcPath -Arguments $Arguments -WorkingDirectory $WorkingDirectory
}

function Get-TipsWindowsGuidanceLines {
    $lines = @()
    $lines += '原因：gpui 0.3.0 默认启用 windows-manifest，其 build.rs 通过 embed-resource 3.0.12 调用 rc.exe'
    $lines += '      编译 resources/windows/gpui.rc。需要可用的 x64 MSVC 环境与 Windows SDK 的 rc.exe。'
    $lines += '      仓库已通过 .cargo/config.toml 自动使用 scripts\win-rc-launcher.cmd（普通 cargo run 即可）。'
    $lines += ''
    $lines += '修复步骤（任选其一，复制到 PowerShell 执行）：'
    $lines += '  [A] 先运行诊断并回传完整输出（会打印选中的 rc.exe、INCLUDE、完整命令与 stderr）：'
    $lines += '      just doctor-windows'
    $lines += '      powershell -NoProfile -ExecutionPolicy Bypass -File scripts\windows-doctor.ps1'
    $lines += '  [B] 安装/修复 Visual Studio 2022 Build Tools 组件（一次修复后可直接 cargo run）：'
    $lines += '      winget install Microsoft.VisualStudio.2022.BuildTools --override "--wait --passive --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"'
    $lines += '      或在 Visual Studio Installer -> Build Tools 2022 -> 修改 中勾选：'
    $lines += '        - 使用 C++ 的桌面开发 (Desktop development with C++)'
    $lines += '        - MSVC v143 - VS 2022 C++ x64/x86 生成工具 (Microsoft.VisualStudio.Component.VC.Tools.x86.x64)'
    $lines += '        - Windows 10/11 SDK + Windows SDK for Desktop C++ x64/x86（提供 x64\rc.exe）'
    $lines += '      安装后重新打开终端，再执行 cargo run。'
    $lines += '  [C] 自定义安装路径未被自动发现时，可显式指定后再运行诊断：'
    $lines += '      $env:TIPS_VS_PATH = "A:\Apps\VSBuildTools"     # 你的 VS Build Tools 根目录'
    $lines += '      $env:TIPS_WIN_SDK_ROOT = "A:\Apps\WindowsKits\10" # 可选，SDK 根目录'
    $lines += '      powershell -NoProfile -ExecutionPolicy Bypass -File scripts\windows-doctor.ps1'
    $lines += '  [D] 从开始菜单打开 "x64 Native Tools Command Prompt for VS 2022"，进入仓库目录执行 where.exe rc.exe 后运行 cargo run。'
    return $lines
}
