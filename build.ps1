# Builds muelle-glide.exe and glide_hook.dll into .\bin.
#   -Test          also builds the test programs
#   -Out <folder>  puts them in another folder, relative to this one
#   -Rustc <path>  uses this rustc.exe instead of the one on PATH
param([string]$Rustc = 'rustc', [string]$Out = 'bin', [switch]$Test)
$ErrorActionPreference = 'Continue'

if (-not (Get-Command $Rustc -ErrorAction SilentlyContinue)) {
    Write-Output "Rust was not found ('$Rustc'). See 'Build' in README.md."
    exit 1
}
if (-not ((& $Rustc -vV) -match '^host: x86_64-pc-windows-gnu$')) {
    Write-Output "This needs the x86_64-pc-windows-gnu toolchain. See 'Build' in README.md."
    exit 1
}

$bin = Join-Path $PSScriptRoot $Out
New-Item -ItemType Directory -Force $bin | Out-Null
$release = '--edition', '2024', '-D', 'warnings', '-C', 'opt-level=s', '-C', 'lto=fat', '-C', 'codegen-units=1', '-C', 'panic=abort', '-C', 'strip=symbols'
$jobs = @(
    @{ out = 'glide_hook.dll'; src = 'src\hook.rs'; args = $release },
    @{ out = 'muelle-glide.exe'; src = 'src\glide.rs'; args = $release }
)
if ($Test) {
    $jobs += @{ out = 'glide-target.exe'; src = 'test\target.rs'; args = '--edition', '2024', '-O' }
    $jobs += @{ out = 'glide-unit-tests.exe'; src = 'src\glide.rs'; args = '--edition', '2024', '--test' }
}

# The parts do not depend on each other: all at once.
foreach ($job in $jobs) {
    $job.log = Join-Path $bin "$($job.out).log"
    # Remapped, or the program would hold the path of this folder, user name included.
    $all = $job.args + @("--remap-path-prefix=`"$PSScriptRoot\=`"", '-o', "`"$(Join-Path $bin $job.out)`"", "`"$(Join-Path $PSScriptRoot $job.src)`"")
    $job.run = Start-Process $Rustc -ArgumentList $all -NoNewWindow -PassThru -RedirectStandardError $job.log
    $null = $job.run.Handle # or ExitCode stays empty
}
$failed = $false
foreach ($job in $jobs) {
    $job.run.WaitForExit()
    if ($job.run.ExitCode -ne 0) { $failed = $true; Write-Output "FAILED $($job.out)"; Get-Content $job.log }
    else { Remove-Item $job.log; Write-Output ("built {0}  {1:N0} KB" -f $job.out, ((Get-Item (Join-Path $bin $job.out)).Length / 1KB)) }
}
exit [int]$failed
