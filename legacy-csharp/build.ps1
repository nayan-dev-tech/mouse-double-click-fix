# Builds the standalone legacy C# MouseDebouncer.exe using Windows' built-in csc.exe
$ErrorActionPreference = "Stop"
$csc = Get-ChildItem "$env:WINDIR\Microsoft.NET\Framework64\v4*\csc.exe" -ErrorAction SilentlyContinue |
       Sort-Object FullName -Descending |
       Select-Object -First 1 -ExpandProperty FullName

if (-not $csc) {
    throw ".NET Framework 4.x csc.exe was not found on this machine."
}

$src = Join-Path $PSScriptRoot "MouseDebouncer.cs"
$out = Join-Path $PSScriptRoot "MouseDebouncer.exe"

& $csc /nologo /target:winexe /optimize+ /platform:x64 `
    /r:System.dll,System.Drawing.dll,System.Windows.Forms.dll `
    /out:$out $src

if ($LASTEXITCODE -ne 0) {
    throw "Compilation failed with exit code $LASTEXITCODE"
}

Write-Host "Built: $out"
