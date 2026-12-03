#Requires -Version 7.0
# Lists relative Markdown links, heading anchors and reference labels that do not resolve.
# Usage: pwsh scripts/check-links.ps1   (from any directory)
# Prints one line per broken link and exits 1; prints nothing and exits 0 when all resolve.

$root = Split-Path -Parent $PSScriptRoot

function Get-Slug([string]$heading) {
    # GitHub-style anchor: lower case, drop punctuation, spaces to hyphens.
    (($heading.Trim().ToLower() -replace '[^\p{L}\p{N} _-]', '') -replace ' ', '-')
}

$slugCache = @{}
function Get-Slugs([string]$file) {
    if (-not $slugCache.ContainsKey($file)) {
        $inFence = $false
        $seen = @{}
        $slugCache[$file] = foreach ($line in Get-Content -Encoding UTF8 $file) {
            if ($line -match '^\s*(```|~~~)') { $inFence = -not $inFence; continue }
            if (-not $inFence -and $line -match '^#{1,6}\s+(.*)$') {
                $slug = Get-Slug $Matches[1]
                # GitHub suffixes repeated headings with -1, -2, ...
                if ($seen.ContainsKey($slug)) { $seen[$slug]++; "$slug-$($seen[$slug])" }
                else { $seen[$slug] = 0; $slug }
            }
        }
    }
    $slugCache[$file]
}

function Get-Label([string]$label) { ($label.Trim() -replace '\s+', ' ').ToLowerInvariant() }

$problems = @(Get-ChildItem -Path $root -Recurse -Filter *.md |
    Where-Object { $_.FullName -notmatch '[\/]\.git[\/]' } |
    ForEach-Object {
        $file = $_
        $relative = [IO.Path]::GetRelativePath($root, $file.FullName)
        $text = Get-Content -Raw -Encoding UTF8 $file.FullName
        $text = [regex]::Replace($text, '(?ms)^\s*(```|~~~).*?^\s*\1', '')
        # Code spans may wrap onto the next line but not past a blank line.
        $text = [regex]::Replace($text, '(?<!`)(`+)(?!`)(?:[^`\n]|\n(?![ \t\r]*\n))+?(?<!`)\1(?!`)', '')
        $pattern = '\]\(([^)\s]+)\)|^\[[^\]]+\]:\s*(\S+)'
        foreach ($m in [regex]::Matches($text, $pattern, 'Multiline')) {
            $target = if ($m.Groups[1].Success) { $m.Groups[1].Value } else { $m.Groups[2].Value }
            if ($target -match '^[a-z][a-z0-9+.-]*:') { continue }
            $path, $anchor = $target -split '#', 2
            $path = [uri]::UnescapeDataString($path)
            $full = if ($path) { Join-Path $file.DirectoryName $path } else { $file.FullName }
            if (-not (Test-Path $full)) { "${relative}: missing file $target"; continue }
            if ($anchor -and $full -like '*.md' -and
                [uri]::UnescapeDataString($anchor) -cnotin (Get-Slugs (Resolve-Path $full).Path)) {
                "${relative}: missing anchor $target"
            }
        }
        $defined = foreach ($d in [regex]::Matches($text, '^ {0,3}\[([^\]]+)\]:', 'Multiline')) {
            Get-Label $d.Groups[1].Value
        }
        foreach ($u in [regex]::Matches($text, '\[([^\]]+)\]\[([^\]]*)\]')) {
            $label = if ($u.Groups[2].Value) { $u.Groups[2].Value } else { $u.Groups[1].Value }
            if ((Get-Label $label) -notin $defined) { "${relative}: undefined reference [$label]" }
        }
    })
$problems
if ($problems) { exit 1 }
