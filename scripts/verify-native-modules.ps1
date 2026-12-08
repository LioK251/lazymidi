param(
    [string]$Executable = 'target/debug/lazymidi.exe',
    [switch]$Converter,
    [string]$Midi,
    [ValidateSet('cpu', 'cuda', 'mps')]
    [string[]]$Engine
)
$ErrorActionPreference = 'Stop'
$projectRoot = Split-Path $PSScriptRoot -Parent
if (-not [IO.Path]::IsPathRooted($Executable)) {
    $Executable = Join-Path $projectRoot $Executable
}
$checkArgs = @((Join-Path $PSScriptRoot 'verify-native-modules.py'), $Executable)
if ($Midi) { $checkArgs += @('--midi', $Midi) }
foreach ($device in $Engine) { $checkArgs += @('--engine', $device) }
# Converter is always exercised. Keep -Converter for existing callers.
& python -I -B @checkArgs
exit $LASTEXITCODE
