# Runs a command and, if it fails, shows why on the page of the build,
# where it can be read without signing in.
$program, $rest = $args
# A single argument would be taken apart into its letters.
$rest = @($rest)
& $program @rest 2>&1 | ForEach-Object { "$_" } | Tee-Object -Variable lines
$code = $LASTEXITCODE
if ($code -ne 0) {
    $at = $lines | Select-String -Pattern '^error|panicked at|FAILED|fatal error|CMake Error' | Select-Object -First 1
    $from = if ($at) { [Math]::Max(0, $at.LineNumber - 1) } else { [Math]::Max(0, $lines.Count - 40) }
    $text = ($lines | Select-Object -Skip $from -First 25) + '...' + ($lines | Select-Object -Last 15)
    $text = ($text | ForEach-Object { if ($_.Length -gt 300) { $_.Substring(0, 300) } else { $_ } }) -join '%0A'
    "::error title=$($args -join ' ')::$text"
}
exit $code
