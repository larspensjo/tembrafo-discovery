# Lists relative Markdown links and heading anchors that do not resolve.
# Usage: pwsh scripts/check-links.ps1   (from any directory)
# Prints one line per broken link; prints nothing when all links resolve.

$root = Split-Path -Parent $PSScriptRoot

function Get-Slug([string]$heading) {
    # GitHub-style anchor: lower case, drop punctuation, spaces to hyphens.
    (($heading.Trim().ToLower() -replace '[^\p{L}\p{N} _-]', '') -replace ' ', '-')
}

$slugCache = @{}
function Get-Slugs([string]$file) {
    if (-not $slugCache.ContainsKey($file)) {
        $inFence = $false
        $slugCache[$file] = foreach ($line in Get-Content -Encoding UTF8 $file) {
            if ($line -match '^\s*(```|~~~)') { $inFence = -not $inFence; continue }
            if (-not $inFence -and $line -match '^#{1,6}\s+(.*)$') { Get-Slug $Matches[1] }
        }
    }
    $slugCache[$file]
}

Get-ChildItem -Path $root -Recurse -Filter *.md |
    Where-Object { $_.FullName -notmatch '[\/]\.git[\/]' } |
    ForEach-Object {
        $file = $_
        $relative = [IO.Path]::GetRelativePath($root, $file.FullName)
        $text = Get-Content -Raw -Encoding UTF8 $file.FullName
        $text = [regex]::Replace($text, '(?ms)^\s*(```|~~~).*?^\s*\1', '')
        $pattern = '\]\(([^)\s]+)\)|^\[[^\]]+\]:\s*(\S+)'
        foreach ($m in [regex]::Matches($text, $pattern, 'Multiline')) {
            $target = if ($m.Groups[1].Success) { $m.Groups[1].Value } else { $m.Groups[2].Value }
            if ($target -match '^[a-z][a-z0-9+.-]*:') { continue }
            $path, $anchor = $target -split '#', 2
            $path = [uri]::UnescapeDataString($path)
            $full = if ($path) { Join-Path $file.DirectoryName $path } else { $file.FullName }
            if (-not (Test-Path $full)) { "${relative}: missing file $target"; continue }
            if ($anchor -and $full -like '*.md' -and $anchor -notin (Get-Slugs (Resolve-Path $full).Path)) {
                "${relative}: missing anchor $target"
            }
        }
    }
