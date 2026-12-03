# Build and start the test SSH server on 127.0.0.1:2222 and copy its test keys to
# target/test-sshd. Usage: powershell -File testing/sshd/run.ps1 [stop]
param([string]$Action = "start")
$ErrorActionPreference = "Stop"
$root = Resolve-Path (Join-Path $PSScriptRoot "..\..")
$name = "sshrr-test-sshd"
docker rm -f $name 2>$null | Out-Null
if ($Action -eq "stop") { exit 0 }
docker build -q -t $name (Join-Path $root "testing\sshd") | Out-Null
docker run -d --name $name --hostname lab-server -p 127.0.0.1:2222:22 $name | Out-Null
$keys = Join-Path $root "target\test-sshd"
if (Test-Path $keys) { Remove-Item -Recurse -Force $keys }
New-Item -ItemType Directory -Force (Join-Path $root "target") | Out-Null
docker cp "${name}:/keys" $keys
Write-Output "test sshd on 127.0.0.1:2222, keys in target\test-sshd"
Write-Output '$env:SSHRR_TEST_SSHD="127.0.0.1:2222"; $env:SSHRR_TEST_KEYS="target/test-sshd"; cargo test --workspace'
