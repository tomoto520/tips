# Shared Windows build-tool discovery for Tips (PowerShell 5.1 and 7+).
#
# Dot-source this file; it only defines functions and has no side effects.
#
# Discovery never hard-codes machine-specific absolute paths:
#   Visual Studio / Build Tools:
#     TIPS_VS_PATH -> vswhere.exe -> registry
#     (VS7 / Setup\Instances / Uninstall) -> env hints -> PATH (cl.exe) ->
#     custom <Apps>\VSBuildTools / BuildTools / VisualStudio roots
#   Windows SDK rc.exe:
#     TIPS_RC_PATH -> env RC (if it is a real file and not our own launcher) ->
#     TIPS_WIN_SDK_ROOT -> custom <Apps>\WinSDK / WindowsKits\10 roots ->
#     SDK root derived from INCLUDE -> env WindowsSdkDir ->
#     registry KitsRoot10 -> KitsRoot81 -> KitsRoot -> CurrentInstallFolder ->
#     PATH (where.exe rc.exe; <SDK>\bin\<version>\<arch>\rc.exe newest first,
#     x64 preferred, x86 only as fallback)
#
# When a Visual Studio instance with vcvars64.bat is found, the x64 environment
# is imported into the current process without discarding the INCLUDE entries
# the caller already had. INCLUDE is then completed from the MSVC + SDK roots.
# That matters because embed-resource 3.0.12 skips its own
# include_windows_10_kits()/cc INCLUDE discovery whenever RC_<TARGET> or RC is
# set: the launcher has to provide a complete INCLUDE itself.

$script:TipsScriptDir = $PSScriptRoot
$script:TipsRejectedRcCandidates = @()

function Get-TipsNormalizedPath {
    param([string]$Path)
    if ($null -eq $Path) { return '' }
    $p = ([string]$Path).Trim().Trim('"')
    if ($p -eq '') { return '' }
    try { $p = [IO.Path]::GetFullPath($p) } catch { }
    $p = $p.Replace('\', '/').TrimEnd('/')
    return $p.ToLowerInvariant()
}

function Test-TipsIsOwnLauncherPath {
    param([string]$Path)
    if ([string]::IsNullOrWhiteSpace($Path)) { return $false }
    $clean = Get-TipsNormalizedPath $Path
    if ($clean -eq '') { return $false }
    $known = @()
    $active = Get-TipsEnvVar 'TIPS_RC_LAUNCHER_ACTIVE'
    if ($active) { $known += $active }
    $scriptDir = $script:TipsScriptDir
    if (-not $scriptDir) { $scriptDir = $PSScriptRoot }
    if ($scriptDir) {
        $known += (Join-TipsWinPath $scriptDir 'win-rc-launcher.cmd')
        $known += (Join-TipsWinPath $scriptDir 'win-rc.ps1')
    }
    foreach ($item in @($known)) {
        if ((Get-TipsNormalizedPath $item) -eq $clean) { return $true }
    }
    $leaf = ''
    try { $leaf = [IO.Path]::GetFileName($clean) } catch { }
    if ($leaf -ieq 'win-rc-launcher.cmd' -or $leaf -ieq 'win-rc.ps1') { return $true }
    return $false
}

function Get-TipsRcVersionText {
    param([string]$Path)
    if (-not (Test-TipsFile $Path)) { return '' }
    try {
        $info = [System.Diagnostics.FileVersionInfo]::GetVersionInfo($Path)
        if ($info) {
            $value = ''
            if ($info.FileVersion) { $value = ([string]$info.FileVersion).Trim() }
            if (-not $value -and $info.ProductVersion) { $value = ([string]$info.ProductVersion).Trim() }
            if ($value) { return $value }
        }
    } catch { }
    return '(unknown)'
}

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

function Get-TipsAppsRoots {
    $roots = @()
    $seen = @{}
    $override = Get-TipsEnvVar 'TIPS_APPS_ROOT'
    if (-not [string]::IsNullOrWhiteSpace($override)) {
        foreach ($part in ($override -split ';')) {
            $trim = $part.Trim().Trim('"').TrimEnd('\', '/')
            if ($trim -eq '') { continue }
            $key = $trim.ToLowerInvariant()
            if (-not $seen.ContainsKey($key)) {
                $seen[$key] = $true
                $roots += $trim
            }
        }
        return @($roots)
    }
    $candidates = @('A:\Apps')
    try {
        if ([Environment]::OSVersion.Platform -eq [PlatformID]::Win32NT) {
            foreach ($drive in [System.IO.DriveInfo]::GetDrives()) {
                try {
                    if ($drive.IsReady) {
                        $candidates += (Join-Path $drive.RootDirectory.FullName 'Apps')
                    }
                } catch { }
            }
        }
    } catch { }
    foreach ($candidate in $candidates) {
        $trim = ([string]$candidate).Trim().Trim('"').TrimEnd('\', '/')
        if ($trim -eq '') { continue }
        if (-not (Test-TipsDirectory $trim)) { continue }
        $key = $trim.ToLowerInvariant()
        if (-not $seen.ContainsKey($key)) {
            $seen[$key] = $true
            $roots += $trim
        }
    }
    return @($roots)
}

function Get-TipsCustomSdkRoots {
    $roots = @()
    $seen = @{}
    foreach ($apps in @(Get-TipsAppsRoots)) {
        $candidates = @()
        foreach ($name in @('WinSDK', 'WinSDK\10', 'WindowsKits\10', 'WindowsKits', 'Windows Kits\10', 'Windows Kits', 'WindowsSDK\10', 'WindowsSDK', 'Windows SDK\10', 'Windows SDK')) {
            $candidates += (Join-TipsWinPath $apps $name)
        }
        try {
            if (Test-TipsDirectory $apps) {
                foreach ($child in @(Get-ChildItem -LiteralPath $apps -Directory -ErrorAction SilentlyContinue)) {
                    if ($child.Name -match '^(?i)(winsdk|windowskits|windows sdk|windowssdk|windows kits)') {
                        $candidates += $child.FullName
                        $candidates += (Join-TipsWinPath $child.FullName '10')
                    }
                }
            }
        } catch { }
        foreach ($candidate in $candidates) {
            $trim = ([string]$candidate).Trim().Trim('"').TrimEnd('\', '/')
            if ($trim -eq '') { continue }
            if (-not (Test-TipsDirectory $trim)) { continue }
            $key = $trim.ToLowerInvariant()
            if (-not $seen.ContainsKey($key)) {
                $seen[$key] = $true
                $roots += $trim
            }
        }
    }
    return @($roots)
}

function Get-TipsCustomVsRoots {
    $roots = @()
    $seen = @{}
    foreach ($apps in @(Get-TipsAppsRoots)) {
        $candidates = @()
        foreach ($name in @('VSBuildTools', 'BuildTools', 'VisualStudio', 'VisualStudio2022', 'Microsoft Visual Studio')) {
            $candidates += (Join-TipsWinPath $apps $name)
        }
        try {
            if (Test-TipsDirectory $apps) {
                foreach ($child in @(Get-ChildItem -LiteralPath $apps -Directory -ErrorAction SilentlyContinue)) {
                    if ($child.Name -match '^(?i)(vsbuildtools|buildtools|visualstudio|vs[0-9])') {
                        $candidates += $child.FullName
                    }
                }
            }
        } catch { }
        foreach ($candidate in $candidates) {
            $trim = ([string]$candidate).Trim().Trim('"').TrimEnd('\', '/')
            if ($trim -eq '') { continue }
            if (-not (Test-TipsDirectory $trim)) { continue }
            $key = $trim.ToLowerInvariant()
            if (-not $seen.ContainsKey($key)) {
                $seen[$key] = $true
                $roots += $trim
            }
        }
    }
    return @($roots)
}

function Get-TipsSdkRootsFromInclude {
    param([string]$Include)
    $found = @()
    $seen = @{}
    if ([string]::IsNullOrWhiteSpace($Include)) { return @() }
    foreach ($entry in ($Include -split ';')) {
        $clean = $entry.Trim().Trim('"').TrimEnd('\', '/')
        if ($clean -eq '') { continue }
        if ($clean -match '^(.*?)[\\/]Include[\\/]([^\\/]+)[\\/](?:um|ucrt|shared|winrt|cppwinrt)$') {
            $root = $Matches[1]
            $version = $Matches[2]
            $key = $root.TrimEnd('\', '/').ToLowerInvariant()
            if (-not $seen.ContainsKey($key)) {
                $seen[$key] = $true
                $found += [pscustomobject]@{ Root = $root; Version = $version }
            }
        }
    }
    return @($found)
}

function Get-TipsPathMsvcIncludeDirs {
    $dirs = @()
    $seen = @{}
    $pathValue = Get-TipsEnvVar 'PATH'
    if ([string]::IsNullOrWhiteSpace($pathValue)) { return @() }
    foreach ($entry in ($pathValue -split ';')) {
        $clean = $entry.Trim().Trim('"').TrimEnd('\', '/')
        if ($clean -eq '') { continue }
        $rootCandidates = @()
        if ($clean -match '^(.*?)[\\/]bin[\\/](?:Hostx64[\\/]x64|x64)$') {
            $rootCandidates += $Matches[1]
        } elseif ($clean -match '(?i)[\\/]MSVC(?:[\\/]|$)') {
            $rootCandidates += $clean
        }
        foreach ($root in $rootCandidates) {
            foreach ($relative in @('include', 'atlmfc\include')) {
                $dir = Join-TipsWinPath $root $relative
                if (-not (Test-TipsDirectory $dir)) { continue }
                $key = $dir.TrimEnd('\', '/').ToLowerInvariant()
                if (-not $seen.ContainsKey($key)) {
                    $seen[$key] = $true
                    $dirs += $dir
                }
            }
        }
    }
    return @($dirs)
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

    # 5. Custom installation roots under <Apps> (e.g. A:\Apps\VSBuildTools)
    #    that are not registered with vswhere or the registry.
    foreach ($customVs in @(Get-TipsCustomVsRoots)) {
        Add-TipsVsCandidate -Items $items -Seen $seen -Path $customVs -Source 'custom:Apps'
    }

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

function Add-TipsRejectedRcCandidate {
    param(
        [string]$Path,
        [string]$Source,
        [string]$Reason
    )
    $script:TipsRejectedRcCandidates += [pscustomobject]@{
        Path = $Path
        Source = $Source
        Reason = $Reason
    }
}

function Get-TipsLastRejectedRcCandidates {
    return @($script:TipsRejectedRcCandidates)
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
    $clean = $RcPath.Trim().Trim('"')
    if ($clean -eq '') { return }
    $key = $clean.TrimEnd('\', '/').ToLowerInvariant()
    if ($Seen.ContainsKey($key)) { return }
    if (Test-TipsIsOwnLauncherPath $clean) {
        $Seen[$key] = $true
        Add-TipsRejectedRcCandidate -Path $clean -Source $Source -Reason 'points to the launcher/script itself (recursion prevented)'
        return
    }
    try {
        if (-not (Test-Path -LiteralPath $clean)) {
            $Seen[$key] = $true
            Add-TipsRejectedRcCandidate -Path $clean -Source $Source -Reason 'file does not exist'
            return
        }
    } catch {
        $Seen[$key] = $true
        Add-TipsRejectedRcCandidate -Path $clean -Source $Source -Reason ('path cannot be checked: ' + $_.Exception.Message)
        return
    }
    if (-not (Test-TipsFile $clean)) {
        $Seen[$key] = $true
        Add-TipsRejectedRcCandidate -Path $clean -Source $Source -Reason 'not a file'
        return
    }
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
    } elseif (-not $root -and $clean -match '^(.*?)[\\/]bin[\\/](?:x64|x86|arm64)[\\/]rc\.exe$') {
        $root = $Matches[1]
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

    # Windows 10/11 SDK layout: <root>\bin\<version>\<arch>\rc.exe,
    # newest version first (requirement: version descending).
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

    # Older SDK layout: <root>\bin\x64\rc.exe
    foreach ($arch in @('x64', 'x86')) {
        $direct = Join-TipsWinPath $root ('bin\' + $arch + '\rc.exe')
        if (Test-TipsFile $direct) {
            Add-TipsRcCandidate -Items $Items -Seen $Seen -RcPath $direct -Source $Source -SdkRoot $root -SdkVersion ''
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
    $script:TipsRejectedRcCandidates = @()

    # Explicit overrides first.
    Add-TipsRcCandidate -Items $items -Seen $seen -RcPath (Get-TipsEnvVar 'TIPS_RC_PATH') -Source 'TIPS_RC_PATH'

    # The user's own RC variable comes next (Windows installs often export a
    # custom SDK rc.exe there). It is validated and never allowed to call back
    # into our own launcher/script.
    Add-TipsRcCandidate -Items $items -Seen $seen -RcPath (Get-TipsEnvVar 'RC') -Source 'env:RC'

    $sdkOverride = Get-TipsEnvVar 'TIPS_WIN_SDK_ROOT'
    if ($sdkOverride) {
        Add-TipsSdkRootCandidates -Items $items -Seen $seen -SdkRoot $sdkOverride -Source 'TIPS_WIN_SDK_ROOT'
    }

    # Custom <Apps> roots (A:\Apps\WinSDK, A:\Apps\WindowsKits\10, ...).
    foreach ($customSdk in @(Get-TipsCustomSdkRoots)) {
        Add-TipsSdkRootCandidates -Items $items -Seen $seen -SdkRoot $customSdk -Source 'custom:Apps'
    }

    # SDK root inferred from the current INCLUDE entries
    # (...\Include\<version>\{um,ucrt,shared,winrt,cppwinrt}).
    foreach ($includeSdk in @(Get-TipsSdkRootsFromInclude -Include (Get-TipsEnvVar 'INCLUDE'))) {
        Add-TipsSdkRootCandidates -Items $items -Seen $seen -SdkRoot $includeSdk.Root -Source 'INCLUDE'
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
            Add-TipsRcCandidate -Items $items -Seen $seen -RcPath $rc -Source 'registry:CurrentInstallFolder' -SdkRoot $root -SdkVersion ''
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
        Add-TipsRcCandidate -Items $items -Seen $seen -RcPath $candidate -Source 'PATH' -SdkRoot ([string]$root) -SdkVersion ([string]$version)
    }

    return @($items)
}

function Get-TipsRcCandidateScore {
    param(
        $Candidate,
        [string]$PreferredSdkVersion
    )
    $score = 0
    if ($Candidate.Source -eq 'TIPS_RC_PATH') { $score += 1000 }
    elseif ($Candidate.Source -eq 'env:RC') { $score += 950 }
    elseif ($Candidate.Source -eq 'TIPS_WIN_SDK_ROOT') { $score += 900 }
    elseif ($Candidate.Source -like 'custom:Apps*') { $score += 800 }
    elseif ($Candidate.Source -eq 'INCLUDE') { $score += 700 }
    elseif ($Candidate.Source -eq 'env:WindowsSdkDir') { $score += 600 }
    elseif ($Candidate.Source -like '*KitsRoot10*') { $score += 500 }
    elseif ($Candidate.Source -like '*KitsRoot81*') { $score += 420 }
    elseif ($Candidate.Source -like '*KitsRoot*') { $score += 380 }
    elseif ($Candidate.Source -like '*CurrentInstallFolder*') { $score += 300 }
    elseif ($Candidate.Source -eq 'PATH') { $score += 150 }
    else { $score += 100 }
    if ($Candidate.Arch -eq 'x64') { $score += 40 }
    elseif ($Candidate.Arch -eq 'x86') { $score += 10 }
    if ([string]$Candidate.Path -match 'Windows Kits|Windows SDK|Microsoft SDKs|WinSDK') { $score += 20 }
    $preferred = ''
    if ($PreferredSdkVersion) { $preferred = $PreferredSdkVersion.Trim().Trim('"').TrimEnd('\', '/') }
    if ($preferred -ne '' -and [string]$Candidate.SdkVersion -ne '' -and ([string]$Candidate.SdkVersion -eq $preferred)) {
        $score += 60
    }
    return $score
}

function Get-TipsOrderedRcCandidates {
    param(
        $Candidates,
        [string]$PreferredSdkVersion
    )
    $hostArch = Get-TipsEnvVar 'PROCESSOR_ARCHITECTURE'
    $entries = @()
    $index = 0
    foreach ($candidate in @($Candidates)) {
        if ($null -eq $candidate) { continue }
        if ($candidate.Arch -eq 'arm64' -and $hostArch -ne 'ARM64') { continue }
        $score = Get-TipsRcCandidateScore -Candidate $candidate -PreferredSdkVersion $PreferredSdkVersion
        $entries += [pscustomobject]@{
            Candidate = $candidate
            Score = $score
            Index = $index
        }
        $index++
    }
    if ($entries.Count -eq 0) { return @() }
    $sorted = @($entries | Sort-Object -Property @{ Expression = { $_.Score }; Descending = $true }, @{ Expression = { $value = [version]'0.0.0.0'; try { $text = [string]$_.Candidate.SdkVersion; if ($text -ne '') { $value = [version]$text } } catch { }; $value }; Descending = $true }, @{ Expression = { $_.Index }; Descending = $false })
    $result = @()
    foreach ($entry in $sorted) { $result += $entry.Candidate }
    return @($result)
}

function Select-TipsRcCandidate {
    param(
        $Candidates,
        [string]$PreferredSdkVersion
    )
    $ordered = @(Get-TipsOrderedRcCandidates -Candidates $Candidates -PreferredSdkVersion $PreferredSdkVersion)
    if ($ordered.Count -eq 0) { return $null }
    return $ordered[0]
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

function Merge-TipsPathList {
    param(
        [string]$Primary,
        [string]$Secondary
    )
    $parts = @()
    $seen = @{}
    foreach ($source in @($Primary, $Secondary)) {
        if ([string]::IsNullOrWhiteSpace($source)) { continue }
        foreach ($entry in ($source -split ';')) {
            $trimmed = $entry.Trim().Trim('"')
            if ($trimmed -eq '') { continue }
            $key = $trimmed.TrimEnd('\', '/').ToLowerInvariant()
            if (-not $seen.ContainsKey($key)) {
                $seen[$key] = $true
                $parts += $trimmed
            }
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
    $beforeInclude = [string](Get-TipsEnvVar 'INCLUDE')
    $beforePath = [string](Get-TipsEnvVar 'PATH')
    $imported = 0
    foreach ($line in $raw) {
        $text = "$line"
        if ($text -match '^([A-Za-z_][A-Za-z0-9_()]*)=(.*)$') {
            $name = $Matches[1]
            $value = $Matches[2]
            if ($name -ieq 'INCLUDE') {
                # Keep entries the caller already had (custom SDK/MSVC INCLUDE)
                # instead of letting vcvars64.bat replace them outright.
                $mergedValue = Merge-TipsIncludeDirs -Existing ($beforeInclude + ';' + $value) -ExtraDirs @()
                [Environment]::SetEnvironmentVariable('INCLUDE', $mergedValue, 'Process')
            } elseif ($name -ieq 'PATH') {
                $mergedValue = Merge-TipsPathList -Primary $value -Secondary $beforePath
                [Environment]::SetEnvironmentVariable('PATH', $mergedValue, 'Process')
            } else {
                [Environment]::SetEnvironmentVariable($name, $value, 'Process')
            }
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
    $originalInclude = [string](Get-TipsEnvVar 'INCLUDE')
    $envRcRaw = Get-TipsEnvVar 'RC'
    $envRcPath = ''
    $envRcExists = $false
    $envRcIsSelf = $false
    if (-not [string]::IsNullOrWhiteSpace($envRcRaw)) {
        $envRcPath = ([string]$envRcRaw).Trim().Trim('"')
        $envRcIsSelf = Test-TipsIsOwnLauncherPath $envRcPath
        if (-not $envRcIsSelf) { $envRcExists = Test-TipsFile $envRcPath }
    }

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

    $sdkOverride = Get-TipsEnvVar 'TIPS_WIN_SDK_ROOT'
    if ($sdkOverride -and -not (Test-TipsDirectory $sdkOverride)) {
        $warnings += ('TIPS_WIN_SDK_ROOT 指向的目录不存在: ' + $sdkOverride)
    }

    $rcCandidates = @(Find-TipsWindowsSdkCandidates)
    $rejectedCandidates = @(Get-TipsLastRejectedRcCandidates)
    $preferredSdkVersion = Get-TipsEnvVar 'WindowsSDKVersion'
    $rcSelected = Select-TipsRcCandidate -Candidates $rcCandidates -PreferredSdkVersion $preferredSdkVersion
    if ($envRcPath -ne '') {
        if ($envRcIsSelf) {
            $warnings += ('环境变量 RC 指向启动器脚本自身，已忽略以防递归: ' + $envRcPath)
        } elseif (-not $envRcExists) {
            $warnings += ('环境变量 RC 指向的文件不存在: ' + $envRcPath)
        }
    }
    if (-not $rcSelected) {
        $warnings += '未找到可用的 rc.exe（已检查 TIPS_RC_PATH、$env:RC、TIPS_WIN_SDK_ROOT、自定义 <Apps> SDK 根、INCLUDE 推导、WindowsSdkDir、KitsRoot10/KitsRoot81/KitsRoot、CurrentInstallFolder 与 PATH）。'
    } elseif ($rcSelected.Arch -eq 'x86') {
        $warnings += ('未找到 x64 rc.exe，回退到 x86 版本: ' + $rcSelected.Path)
    }

    $sdkIncludeDirs = @()
    if ($rcSelected) { $sdkIncludeDirs = @($rcSelected.IncludeDirs) }
    $vsRoot = ''
    if ($vsSelected) { $vsRoot = $vsSelected.Path }
    $msvcIncludeDirs = @(Get-TipsMsvcIncludeDirs -VsRoot $vsRoot -VcInstallDir (Get-TipsEnvVar 'VCToolsInstallDir'))
    $customMsvcIncludeDirs = @(Get-TipsPathMsvcIncludeDirs)
    $allMsvcIncludeDirs = @()
    $allMsvcIncludeDirs += $msvcIncludeDirs
    $allMsvcIncludeDirs += $customMsvcIncludeDirs

    $extraIncludeDirs = @()
    $extraIncludeDirs += $allMsvcIncludeDirs
    $extraIncludeDirs += $sdkIncludeDirs
    $existingInclude = [string](Get-TipsEnvVar 'INCLUDE')
    $combinedExisting = Merge-TipsPathList -Primary $originalInclude -Secondary $existingInclude
    $mergedInclude = Merge-TipsIncludeDirs -Existing $combinedExisting -ExtraDirs $extraIncludeDirs

    if (-not $NoEnvImport) {
        if ([string]$mergedInclude -ne [string](Get-TipsEnvVar 'INCLUDE')) {
            [Environment]::SetEnvironmentVariable('INCLUDE', $mergedInclude, 'Process')
        }
        if ($rcSelected) {
            $rcDir = Split-Path -Parent $rcSelected.Path
            $currentPath = [string](Get-TipsEnvVar 'PATH')
            $hasRcDir = $false
            foreach ($entry in @($currentPath -split ';')) {
                $entryClean = $entry.Trim().Trim('"').TrimEnd('\', '/').ToLowerInvariant()
                if ($entryClean -ne '' -and $entryClean -eq $rcDir.TrimEnd('\', '/').ToLowerInvariant()) {
                    $hasRcDir = $true
                    break
                }
            }
            if (-not $hasRcDir) {
                if ($currentPath -ne '') {
                    [Environment]::SetEnvironmentVariable('PATH', ($rcDir + ';' + $currentPath), 'Process')
                } else {
                    [Environment]::SetEnvironmentVariable('PATH', $rcDir, 'Process')
                }
            }
        }
    }

    $includeNow = [string](Get-TipsEnvVar 'INCLUDE')
    if ($includeNow -eq '') { $includeNow = $mergedInclude }
    $rcPath = ''
    $rcSource = ''
    $rcArch = ''
    $rcVersion = ''
    $sdkRoot = ''
    $sdkVersion = ''
    if ($rcSelected) {
        $rcPath = [string]$rcSelected.Path
        $rcSource = [string]$rcSelected.Source
        $rcArch = [string]$rcSelected.Arch
        $rcVersion = Get-TipsRcVersionText $rcPath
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
        RejectedCandidates = $rejectedCandidates
        Rc = $rcSelected
        RcPath = $rcPath
        RcSource = $rcSource
        RcArch = $rcArch
        RcVersion = $rcVersion
        SdkRoot = $sdkRoot
        SdkVersion = $sdkVersion
        IncludeDirs = $sdkIncludeDirs
        MsvcIncludeDirs = $allMsvcIncludeDirs
        OriginalInclude = $originalInclude
        EnvRcPath = $envRcPath
        EnvRcExists = $envRcExists
        EnvRcIsSelf = $envRcIsSelf
        Include = $includeNow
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
        [string]$ArgumentLine = '',
        [string]$Include = '',
        [switch]$SetInclude,
        [hashtable]$Environment = @{}
    )
    if ($ArgumentLine -eq '') {
        $ArgumentLine = Join-TipsArguments -Arguments $Arguments
    }
    $result = [pscustomobject]@{
        FileName = $FileName
        ArgumentLine = $ArgumentLine
        WorkingDirectory = $WorkingDirectory
        Include = $Include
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
        if ($SetInclude) {
            $psi.EnvironmentVariables['INCLUDE'] = [string]$Include
        }
        if ($Environment) {
            foreach ($key in @($Environment.Keys)) {
                $psi.EnvironmentVariables[[string]$key] = [string]$Environment[$key]
            }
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
        [string]$WorkingDirectory = '',
        [string]$Include = '',
        [hashtable]$Environment = @{}
    )
    return Invoke-TipsProcessCapture -FileName $RcPath -Arguments $Arguments -WorkingDirectory $WorkingDirectory -Include $Include -SetInclude -Environment $Environment
}

function Invoke-TipsRcCompile {
    param(
        $Toolchain,
        [string[]]$Arguments,
        [string]$WorkingDirectory = ''
    )
    if (-not $WorkingDirectory) {
        try { $WorkingDirectory = (Get-Location).Path } catch { $WorkingDirectory = '' }
    }
    $attempts = New-Object System.Collections.ArrayList
    if ($null -eq $Toolchain) {
        return [pscustomobject]@{
            Success = $false
            Attempts = @()
            SelectedAttempt = $null
            RcPath = ''
            RcSource = ''
            RcArch = ''
            RcVersion = ''
            SdkRoot = ''
            SdkVersion = ''
            Include = ''
            ExitCode = 1
            Error = 'toolchain unavailable'
        }
    }

    $ordered = @(Get-TipsOrderedRcCandidates -Candidates @($Toolchain.RcCandidates) -PreferredSdkVersion (Get-TipsEnvVar 'WindowsSDKVersion'))
    $baseInclude = [string]$Toolchain.Include
    $msvcDirs = @()
    if ($Toolchain.PSObject.Properties['MsvcIncludeDirs']) { $msvcDirs = @($Toolchain.MsvcIncludeDirs) }

    $depth = 0
    $depthRaw = Get-TipsEnvVar 'TIPS_RC_LAUNCHER_DEPTH'
    if ($depthRaw) {
        try { $depth = [int]$depthRaw } catch { $depth = 0 }
    }
    $childEnv = @{}
    $childEnv['TIPS_RC_LAUNCHER_DEPTH'] = [string]($depth + 1)
    $active = Get-TipsEnvVar 'TIPS_RC_LAUNCHER_ACTIVE'
    if (-not $active) {
        $scriptDir = $script:TipsScriptDir
        if (-not $scriptDir) { $scriptDir = $PSScriptRoot }
        if ($scriptDir) { $active = Join-TipsWinPath $scriptDir 'win-rc-launcher.cmd' }
    }
    if ($active) { $childEnv['TIPS_RC_LAUNCHER_ACTIVE'] = $active }

    foreach ($candidate in $ordered) {
        $extraDirs = @()
        $extraDirs += $msvcDirs
        $extraDirs += @($candidate.IncludeDirs)
        $includeFor = Merge-TipsIncludeDirs -Existing $baseInclude -ExtraDirs $extraDirs
        $rcVersion = Get-TipsRcVersionText $candidate.Path
        $run = Invoke-TipsRcExe -RcPath $candidate.Path -Arguments $Arguments -WorkingDirectory $WorkingDirectory -Include $includeFor -Environment $childEnv
        $ok = ((-not $run.Error) -and ($run.ExitCode -eq 0))
        $attempt = [pscustomobject]@{
            Path = [string]$candidate.Path
            Source = [string]$candidate.Source
            Arch = [string]$candidate.Arch
            SdkRoot = [string]$candidate.SdkRoot
            SdkVersion = [string]$candidate.SdkVersion
            RcVersion = $rcVersion
            CommandLine = ('"' + [string]$candidate.Path + '" ' + $run.ArgumentLine)
            ArgumentLine = $run.ArgumentLine
            Include = $includeFor
            WorkingDirectory = $WorkingDirectory
            ExitCode = $run.ExitCode
            StdOut = [string]$run.StdOut
            StdErr = [string]$run.StdErr
            Error = [string]$run.Error
            Success = $ok
        }
        $null = $attempts.Add($attempt)
        if ($ok) {
            return [pscustomobject]@{
                Success = $true
                Attempts = @($attempts)
                SelectedAttempt = $attempt
                RcPath = [string]$candidate.Path
                RcSource = [string]$candidate.Source
                RcArch = [string]$candidate.Arch
                RcVersion = $rcVersion
                SdkRoot = [string]$candidate.SdkRoot
                SdkVersion = [string]$candidate.SdkVersion
                Include = $includeFor
                ExitCode = 0
                Error = ''
            }
        }
    }

    $exitCode = 1
    foreach ($attempt in @($attempts)) {
        if ((-not $attempt.Error) -and $attempt.ExitCode -gt 0) {
            $exitCode = [int]$attempt.ExitCode
            break
        }
    }
    return [pscustomobject]@{
        Success = $false
        Attempts = @($attempts)
        SelectedAttempt = $null
        RcPath = ''
        RcSource = ''
        RcArch = ''
        RcVersion = ''
        SdkRoot = ''
        SdkVersion = ''
        Include = $baseInclude
        ExitCode = $exitCode
        Error = 'all rc.exe candidates failed'
    }
}

function Get-TipsDefaultLogPath {
    $override = Get-TipsEnvVar 'TIPS_RC_LOG_FILE'
    if (-not [string]::IsNullOrWhiteSpace($override)) {
        return ($override.Trim().Trim('"'))
    }
    $scriptDir = $script:TipsScriptDir
    if (-not $scriptDir) { $scriptDir = $PSScriptRoot }
    if ($scriptDir) {
        $repoRoot = Split-Path -Parent $scriptDir
        if ($repoRoot) {
            return (Join-TipsWinPath $repoRoot 'target\win-rc-last.log')
        }
    }
    try {
        return (Join-Path ([IO.Path]::GetTempPath()) 'tips-win-rc-last.log')
    } catch {
        return 'tips-win-rc-last.log'
    }
}

function Write-TipsLogText {
    param(
        [string]$Path,
        [string]$Text,
        [switch]$Append
    )
    if ([string]::IsNullOrWhiteSpace($Path)) { return $false }
    try {
        $dir = Split-Path -Parent $Path
        if ($dir -and -not (Test-Path -LiteralPath $dir)) {
            New-Item -ItemType Directory -Path $dir -Force -ErrorAction SilentlyContinue | Out-Null
        }
        $encoding = New-Object System.Text.UTF8Encoding($false)
        if ($Append) {
            [System.IO.File]::AppendAllText($Path, $Text, $encoding)
        } else {
            [System.IO.File]::WriteAllText($Path, $Text, $encoding)
        }
        return $true
    } catch {
        return $false
    }
}

function Split-TipsTextLines {
    param([string]$Text)
    if ([string]::IsNullOrEmpty($Text)) { return @() }
    $normalized = $Text.Replace("`r`n", "`n").Replace("`r", "`n")
    $parts = @($normalized -split "`n")
    if ($parts.Count -gt 0 -and $parts[$parts.Count - 1] -eq '') {
        if ($parts.Count -eq 1) { return @() }
        $parts = @($parts[0..($parts.Count - 2)])
    }
    return @($parts)
}

function Write-TipsRcDiagnosticLines {
    param(
        [string[]]$Lines,
        [string]$LogPath = ''
    )
    if (-not $LogPath) { $LogPath = Get-TipsDefaultLogPath }
    $all = @($Lines)
    foreach ($line in $all) {
        try { [Console]::Error.WriteLine($line) } catch { }
        try { [Console]::Out.WriteLine($line) } catch { }
    }
    $text = ($all -join "`r`n")
    if ($text -ne '') { $text += "`r`n" }
    $null = Write-TipsLogText -Path $LogPath -Text $text
    return $LogPath
}

function New-TipsRcFailureLines {
    param(
        $Toolchain,
        $Attempts = @(),
        [string[]]$Arguments = @(),
        [string]$WorkingDirectory = '',
        [string]$LogPath = '',
        [string]$Reason = 'rc.exe failed',
        [string]$ExceptionText = ''
    )
    $prefix = 'TIPS-RC-ERROR: '
    $lines = @()
    $lines += ($prefix + $Reason)
    if (-not $WorkingDirectory) {
        try { $WorkingDirectory = (Get-Location).Path } catch { $WorkingDirectory = '' }
    }
    $lines += ($prefix + 'working directory: ' + $WorkingDirectory)
    $lines += ($prefix + 'arguments: ' + (Join-TipsArguments -Arguments $Arguments))
    $envRcRaw = Get-TipsEnvVar 'RC'
    if ([string]::IsNullOrWhiteSpace($envRcRaw)) { $envRcRaw = '(未设置)' }
    $lines += ($prefix + 'env:RC = ' + $envRcRaw)

    if ($Toolchain) {
        $envRcPath = [string]$Toolchain.EnvRcPath
        if ($envRcPath -eq '') { $envRcPath = '(未设置)' }
        $lines += ($prefix + 'env:RC path = ' + $envRcPath + '  exists=' + [string]$Toolchain.EnvRcExists + '  self=' + [string]$Toolchain.EnvRcIsSelf)
        $selPath = [string]$Toolchain.RcPath
        if ($selPath -eq '') { $selPath = '(none)' }
        $lines += ($prefix + 'selected rc.exe: ' + $selPath)
        if ($Toolchain.RcPath) {
            $lines += ($prefix + '  source=' + [string]$Toolchain.RcSource + ' arch=' + [string]$Toolchain.RcArch + ' sdk=' + [string]$Toolchain.SdkRoot + ' sdkVersion=' + [string]$Toolchain.SdkVersion + ' rcVersion=' + [string]$Toolchain.RcVersion)
        }
        $includeText = [string]$Toolchain.Include
        if ($includeText -eq '') { $includeText = '(空)' }
        $lines += ($prefix + 'INCLUDE: ' + $includeText)
        $rejected = @($Toolchain.RejectedCandidates)
        if ($rejected.Count -eq 0) {
            $lines += ($prefix + 'rejected candidates: (无)')
        } else {
            $lines += ($prefix + 'rejected candidates: ' + $rejected.Count)
            foreach ($item in $rejected) {
                $lines += ($prefix + '  - ' + [string]$item.Path + ' [来源: ' + [string]$item.Source + '] ' + [string]$item.Reason)
            }
        }
        $candidates = @($Toolchain.RcCandidates)
        $lines += ($prefix + 'candidate count: ' + $candidates.Count)
        foreach ($warning in @($Toolchain.Warnings)) {
            if ($warning) { $lines += ($prefix + 'WARN: ' + [string]$warning) }
        }
    } else {
        $includeEnv = [string](Get-TipsEnvVar 'INCLUDE')
        if ($includeEnv -eq '') { $includeEnv = '(空)' }
        $lines += ($prefix + 'INCLUDE: ' + $includeEnv)
    }

    if ($ExceptionText) {
        $exceptionLines = @(Split-TipsTextLines $ExceptionText)
        if ($exceptionLines.Count -eq 0) {
            $lines += ($prefix + 'exception: ' + $ExceptionText)
        } else {
            $lines += ($prefix + 'exception:')
            foreach ($exceptionLine in $exceptionLines) {
                $lines += ($prefix + '  ' + $exceptionLine)
            }
        }
    }

    $attemptList = @($Attempts)
    if ($attemptList.Count -eq 0) {
        $lines += ($prefix + 'attempts: 0 (没有可执行的 rc.exe 候选)')
    } else {
        $lines += ($prefix + 'attempts: ' + $attemptList.Count)
        $index = 0
        foreach ($attempt in $attemptList) {
            $index++
            $lines += ($prefix + ('  [' + $index + '] ' + [string]$attempt.Path))
            $lines += ($prefix + '      source=' + [string]$attempt.Source + ' arch=' + [string]$attempt.Arch + ' rcVersion=' + [string]$attempt.RcVersion + ' success=' + [string]$attempt.Success + ' exitCode=' + [string]$attempt.ExitCode)
            $lines += ($prefix + '      command: ' + [string]$attempt.CommandLine)
            $attemptInclude = [string]$attempt.Include
            if ($attemptInclude -eq '') { $attemptInclude = '(空)' }
            $lines += ($prefix + '      INCLUDE: ' + $attemptInclude)
            if ($attempt.Error) {
                $lines += ($prefix + '      spawn error: ' + [string]$attempt.Error)
            }
            $stdoutLines = @(Split-TipsTextLines ([string]$attempt.StdOut))
            if ($stdoutLines.Count -eq 0) {
                $lines += ($prefix + '      stdout: (空)')
            } else {
                $lines += ($prefix + '      stdout:')
                foreach ($outLine in $stdoutLines) {
                    $lines += ($prefix + '        ' + $outLine)
                }
            }
            $stderrLines = @(Split-TipsTextLines ([string]$attempt.StdErr))
            if ($stderrLines.Count -eq 0) {
                $lines += ($prefix + '      stderr: (空)')
            } else {
                $lines += ($prefix + '      stderr:')
                foreach ($errLine in $stderrLines) {
                    $lines += ($prefix + '        ' + $errLine)
                }
            }
        }
    }

    if (-not $LogPath) { $LogPath = Get-TipsDefaultLogPath }
    $lines += ($prefix + 'log file: ' + $LogPath)
    foreach ($guidance in @(Get-TipsWindowsGuidanceLines)) {
        $lines += ($prefix + $guidance)
    }
    return @($lines)
}

function Get-TipsWindowsGuidanceLines {
    $lines = @()
    $lines += '原因：gpui 0.3.0 默认启用 windows-manifest，其 build.rs 通过 embed-resource 3.0.12 调用 rc.exe'
    $lines += '      编译 resources/windows/gpui.rc。需要可用的 x64 MSVC 环境与 Windows SDK 的 rc.exe。'
    $lines += '      仓库已通过 .cargo/config.toml 自动使用 scripts\win-rc-launcher.cmd（普通 cargo run 即可）。'
    $lines += '      启动器优先使用环境变量 RC 指向的真实 rc.exe，其次探测 TIPS_WIN_SDK_ROOT、'
    $lines += '      <Apps>\WinSDK / <Apps>\WindowsKits\10（例如 A:\Apps）、INCLUDE、WindowsSdkDir、注册表与 PATH。'
    $lines += ''
    $lines += '修复步骤（任选其一，复制到 PowerShell 执行）：'
    $lines += '  [A] 先运行诊断并回传完整输出（会打印 $env:RC 的 Test-Path、rc 版本、选中的 rc.exe、INCLUDE、完整命令、stdout/stderr/exit code 与日志）：'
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
    $lines += '      $env:TIPS_RC_PATH = "A:\Apps\WinSDK\bin\10.0.26100.0\x64\rc.exe"  # 也可直接使用已有的 $env:RC'
    $lines += '      $env:TIPS_VS_PATH = "A:\Apps\VSBuildTools"     # 你的 VS Build Tools 根目录'
    $lines += '      $env:TIPS_WIN_SDK_ROOT = "A:\Apps\WinSDK"      # 可选，SDK 根目录'
    $lines += '      powershell -NoProfile -ExecutionPolicy Bypass -File scripts\windows-doctor.ps1'
    $lines += '  [D] 从开始菜单打开 "x64 Native Tools Command Prompt for VS 2022"，进入仓库目录执行 where.exe rc.exe 后运行 cargo run。'
    return $lines
}
