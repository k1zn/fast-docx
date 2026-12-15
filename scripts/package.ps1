param(
    [Parameter(Mandatory)] [string] $Binary,
    [Parameter(Mandatory)] [ValidatePattern('^[a-z0-9_]+(-[a-z0-9_]+)+$')] [string] $Target,
    [string] $OutputDirectory = 'dist'
)

$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
$binaryPath = (Resolve-Path -LiteralPath $Binary).Path
$outputPath = (New-Item -ItemType Directory -Force -Path $OutputDirectory).FullName
$stage = Join-Path ([IO.Path]::GetTempPath()) ('fast-docx-package-' + [guid]::NewGuid().ToString('N'))
$skill = Join-Path $stage 'fast-docx'
$stem = "fast-docx-$Target"

try {
    $bin = (New-Item -ItemType Directory -Path (Join-Path $skill 'bin') -Force).FullName
    Copy-Item -LiteralPath (Join-Path $repo 'skill/fast-docx/SKILL.md') -Destination $skill
    Copy-Item -LiteralPath (Join-Path $repo 'skill/fast-docx/references') -Destination $skill -Recurse

    if ($Target -match '-windows-') {
        $archive = Join-Path $outputPath "$stem.zip"
        Copy-Item -LiteralPath $binaryPath -Destination (Join-Path $bin 'fast-docx.exe')
        Compress-Archive -LiteralPath $skill -DestinationPath $archive -Force
    } else {
        $archive = Join-Path $outputPath "$stem.tar.gz"
        $executable = Join-Path $bin 'fast-docx'
        Copy-Item -LiteralPath $binaryPath -Destination $executable
        chmod 755 $executable
        if ($LASTEXITCODE -ne 0) { throw 'chmod failed' }
        tar -czf $archive -C $stage fast-docx
        if ($LASTEXITCODE -ne 0) { throw 'tar packaging failed' }
    }
    $hex = (Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash.ToLowerInvariant()
    [IO.File]::WriteAllText("$archive.sha256", "$hex  $([IO.Path]::GetFileName($archive))`n", [Text.Encoding]::ASCII)
    Write-Output $archive
} finally {
    if (Test-Path -LiteralPath $stage) {
        $expectedParent = [IO.Path]::GetFullPath([IO.Path]::GetTempPath()).TrimEnd([IO.Path]::DirectorySeparatorChar)
        $resolvedStage = (Resolve-Path -LiteralPath $stage).Path
        if ((Split-Path -Parent $resolvedStage) -eq $expectedParent -and (Split-Path -Leaf $resolvedStage) -match '^fast-docx-package-[a-f0-9]{32}$') {
            Remove-Item -LiteralPath $resolvedStage -Recurse -Force
        }
    }
}
