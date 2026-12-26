# Ratchet & Clank 3 PC port: makes the game's own files from YOUR OWN disc image (European disc, SCES-52456). Windows PowerShell 5.1, no admin rights.
# The launcher calls this hidden. By hand: Setup.cmd, or
#   powershell -ExecutionPolicy Bypass -File setup.ps1 -Iso "D:\my discs\Ratchet 3.iso"
# Nothing is installed on the PC and nothing outside this folder is changed. Stopped or failed? Run it again, it goes on where it was.
[CmdletBinding()]
param([string]$Iso = '', [switch]$Console, [switch]$SkipHash, [switch]$NoShortcut, [switch]$Regenerate, [string]$Maps = '',
    [switch]$ApplyUpdate, [string]$NewVersion = '', [switch]$FinishOnly, [switch]$SkipUnblock, [switch]$Pack, [string]$TestUpdateBase = '')
$Game = 'rac3'
$ErrorActionPreference = 'Stop'
$root = $PSScriptRoot
$utf8 = New-Object Text.UTF8Encoding($false)
[Console]::OutputEncoding = $utf8
function Say([string]$t) { [Console]::Out.WriteLine($t); [Console]::Out.Flush() }
function Stop-Setup([string]$id, [string]$t) { Say "@fail $id $t"; exit 1 }
function Write-File([string]$path, [string]$t) {
    [IO.Directory]::CreateDirectory((Split-Path -Parent $path)) | Out-Null
    $b = $utf8.GetBytes($t); $f = New-Object IO.FileStream("$path.new", 'Create', 'Write', 'None', 4096, 'WriteThrough')
    try { $f.Write($b, 0, $b.Length); $f.Flush($true) } finally { $f.Dispose() }
    # in one step, so that a power cut leaves the old or the new text; .NET Framework alone can only delete first and then move
    if (-not ('Rac3.Step' -as [type])) { try { Add-Type -Namespace Rac3 -Name Step -MemberDefinition '[DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)] public static extern bool MoveFileEx(string from, string to, int how);' } catch { } }
    if ('Rac3.Step' -as [type]) { if (-not [Rac3.Step]::MoveFileEx("$path.new", $path, 9)) { throw "Windows cannot change this file: $path" } }
    elseif ([IO.File]::Exists($path)) { [IO.File]::Replace("$path.new", $path, [NullString]::Value) } else { [IO.File]::Move("$path.new", $path) }
}
try {
    if (-not [Environment]::Is64BitOperatingSystem) { Stop-Setup 'check' 'This game needs a 64-bit Windows.' }
    $gen = Join-Path $root 'generated'; $cfg = Join-Path $gen 'play.cfg'; $data = Join-Path $root 'data'
    # one setup at a time in this folder (the lock goes away with the process)
    [IO.Directory]::CreateDirectory($gen) | Out-Null
    try { $lock = [IO.File]::Open((Join-Path $gen 'setup.lock'), 'OpenOrCreate', 'ReadWrite', 'None') } catch { Stop-Setup 'check' 'The installation is already running in this folder.' }
    if (-not [IO.File]::Exists($cfg) -and [IO.File]::Exists("$cfg.new") -and [IO.File]::ReadAllText("$cfg.new") -match '(?m)^\s*iso\s*=\s*\S') { [IO.File]::Move("$cfg.new", $cfg) }      # a version up to 0.5.0 was cut off while it wrote it
    $line = $null
    if (Test-Path -LiteralPath $cfg) { $line = [IO.File]::ReadAllLines($cfg) | Where-Object { $_ -match '^\s*iso\s*=' } | Select-Object -First 1 }
    if (-not $Iso -and $line) { $Iso = ($line -split '=', 2)[1].Trim() }
    if (-not $Iso) { Stop-Setup 'check' 'Please choose your disc image first.' }
    if (-not [IO.Path]::IsPathRooted($Iso)) { $Iso = Join-Path $root $Iso }
    $up = Join-Path $root 'tools\update.ps1'
    if ([IO.File]::Exists((Join-Path $gen 'u\swap.txt'))) { & $up -Root $root -Recover; if ($LASTEXITCODE -ne 0) { exit 1 }; $again = $true } else { $again = $false }
    if ($ApplyUpdate -and -not $FinishOnly) { & $up -Root $root -Iso $Iso -NewVersion $NewVersion -TestUpdateBase $TestUpdateBase -Regenerate:$Regenerate; if ($LASTEXITCODE -ne 0) { exit 1 } }
    if ($ApplyUpdate -or $again) {      # the files on the disk are the new version's now: its own setup.ps1 does the rest
        $lock.Dispose()
        $a2 = @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $root 'setup.ps1'), '-Console', '-Iso', $Iso, '-SkipHash', '-NoShortcut'); if ($Pack) { $a2 += '-Pack' }
        $ErrorActionPreference = 'Continue'; & (Join-Path $env:SystemRoot 'System32\WindowsPowerShell\v1.0\powershell.exe') @a2 | ForEach-Object { Say $_ }; exit $LASTEXITCODE
    }
    foreach ($f in 'VERSION', 'rac3-play.exe', 'tools\install.py', 'tools\levels.exe', 'tools\python\python.exe', 'tools\compiler.tar.xz') {
        if (-not (Test-Path -LiteralPath (Join-Path $root $f))) { Stop-Setup 'check' "The download is not complete ($f is missing). Please install again." }
    }
    $version = [IO.File]::ReadAllText((Join-Path $root 'VERSION')).Trim()
    $built = Join-Path $gen 'built_version.txt'
    if (Test-Path -LiteralPath $built) { [IO.File]::Delete($built) }      # it says "installed" and comes back when everything is there, before the files are made smaller
    if (-not $Maps) { $m = Join-Path $root 'tools\maps.txt'; if (Test-Path -LiteralPath $m) { $Maps = [IO.File]::ReadAllText($m).Trim() } }

    $script:ready = $false
    function Set-Ready {
        if ($script:ready) { return }
        $keep = @(); if (Test-Path -LiteralPath $cfg) { $keep = @([IO.File]::ReadAllLines($cfg) | Where-Object { $_.Trim() -and $_ -notmatch '^\s*iso\s*=' }) }
        $more = Join-Path $root 'tools\play_extra.txt'      # start settings of this package, only for a new installation
        if ((Test-Path -LiteralPath $more) -and -not $keep.Count) { $keep = @([IO.File]::ReadAllLines($more) | Where-Object { $_.Trim() }) }
        Write-File $cfg ((@("iso=$Iso") + $keep) -join "`r`n")
        Write-File (Join-Path $gen 'ready_play.txt') $version
        Say '@ready play'; $script:ready = $true
    }
    # everything is there and the game counts as installed; what comes after it (making the files smaller) can no longer make the installation fail
    $script:done = $false
    function Set-Built {
        if ($script:done) { return }
        if (-not $script:ready) { Stop-Setup 'game' 'The installation ended too early. Please start it again.' }
        Say '@step finish 50 1/2 -'
        Write-File $built $version
        $script:done = $true
        Say '@done finish'
    }
    $py = Join-Path $root 'tools\python\python.exe'
    $list = @('-I', '-X', 'utf8', '-B', '-u', (Join-Path $root 'tools\install.py'), $root, $Iso)
    if ($SkipHash) { $list += '--skip-hash' }; if ($Regenerate) { $list += '--regenerate' }; if ($Maps) { $list += @('--maps', $Maps) }
    if ($Pack) { $list += '--pack' }      # the files get their smaller form (NAME.rz): only by hand, or when the launcher that started this knows it (RAC_LAUNCHER_KNOWS_RZ=1)
    $ErrorActionPreference = 'Continue'
    & $py @list | ForEach-Object {
        if ($_ -eq '@@ready') { Set-Ready } elseif ($_ -eq '@@built') { Set-Built } else { Say $_ }
    }
    $rc = $LASTEXITCODE; $ErrorActionPreference = 'Stop'
    if ($rc -ne 0 -and -not $script:done) { exit 1 }
    if ($rc -ne 0) { Say "the packing ended with $rc, the rest is packed later" }
    if (-not $script:done) { Stop-Setup 'game' 'The installation ended too early. Please start it again.' }      # it ended without a fault and never said that everything is there
    exit 0
} catch {
    if ($script:done) { try { Say "the packing ended early, the rest is packed later: $($_.Exception.Message)" } catch { }; exit 0 }
    Say "$($_.Exception.Message) $($_.ScriptStackTrace)"
    Say '@fail game The installation stopped unexpectedly. Starting it again goes on from here.'
    exit 1
}
