# Run from the project root in PowerShell:  .\submission\package.ps1
# Builds the clean ZIP without target/, .env or git history.
$name = "ANSARI-MOHAMMAD-ESA-20243120082-RustProject"
$tmp  = Join-Path $env:TEMP $name
if (Test-Path $tmp) { Remove-Item $tmp -Recurse -Force }
New-Item -ItemType Directory $tmp | Out-Null
robocopy . $tmp /E /XD target .git /XF .env *.redb /NFL /NDL /NJH /NJS | Out-Null
Compress-Archive -Path "$tmp\*" -DestinationPath ".\$name.zip" -Force
Write-Host "Created $name.zip"
