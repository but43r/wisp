param([string]$Compiler = 'ISCC.exe')

$ErrorActionPreference = 'Stop'
Push-Location (Split-Path $PSScriptRoot -Parent)
try {
    $compilerPath = (Get-Command $Compiler -CommandType Application).Source
    $events = cargo build --release --locked --message-format=json-render-diagnostics |
        ForEach-Object { $_ | ConvertFrom-Json }
    if ($LASTEXITCODE) { throw 'Cargo build failed' }

    $exe = ($events | Where-Object {
        $_.reason -eq 'compiler-artifact' -and $_.target.name -eq 'Wisp' -and $_.executable
    }).executable
    $assets = ($events | Where-Object {
        $_.reason -eq 'build-script-executed' -and
        (Test-Path -LiteralPath (Join-Path $_.out_dir 'Wisp.ico'))
    }).out_dir
    if (!$assets -or !$exe) { throw 'Missing Wisp build artifacts' }

    $dist = (New-Item -ItemType Directory -Path 'dist' -Force).FullName
    Copy-Item -LiteralPath $exe -Destination $dist -Force
    & $compilerPath '/Qp' "/DAppExe=$exe" "/DAssets=$assets" "/O$dist" "$PSScriptRoot\Wisp.iss"
    if ($LASTEXITCODE) { throw 'Installer build failed' }
} finally {
    Pop-Location
}
