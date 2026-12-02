# Fails when the exe would need a runtime that is not part of Windows itself
# (the Visual C++ redistributable or a MinGW runtime), which would break "one file, just run it".
param([Parameter(Mandatory = $true)][string]$Exe)

$bytes = [System.IO.File]::ReadAllBytes((Resolve-Path $Exe))
$text = [System.Text.Encoding]::ASCII.GetString($bytes)
$forbidden = 'VCRUNTIME\d+(_\d+)?\.dll', 'MSVCP\d+\.dll', 'api-ms-win-crt-[a-z0-9-]+\.dll', 'libgcc_s_[a-z0-9-]+\.dll', 'libwinpthread-\d+\.dll', 'libstdc\+\+-\d+\.dll'

$found = @()
foreach ($pattern in $forbidden) {
    $found += [regex]::Matches($text, $pattern, 'IgnoreCase') | ForEach-Object { $_.Value }
}
$found = $found | Sort-Object -Unique

$sizeMb = [math]::Round($bytes.Length / 1MB, 2)
if ($found) {
    Write-Error "$Exe ($sizeMb MB) depends on non-system runtimes: $($found -join ', ')"
    exit 1
}
Write-Host "$Exe ($sizeMb MB) depends only on Windows system DLLs"
