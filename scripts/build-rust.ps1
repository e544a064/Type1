# Builds the Rust core for Android and drops the .so files in app/src/main/jniLibs.
#
# Prerequisites:
#   rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android
#   cargo install cargo-ndk
#   ANDROID_NDK_HOME pointing at an installed NDK
param(
	[ValidateSet("all", "arm64-v8a", "armeabi-v7a", "x86_64")]
	[string]$Abi = "all"
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot

$targets = @("arm64-v8a", "armeabi-v7a", "x86_64")
if ($Abi -ne "all") { $targets = @($Abi) }

$out = Join-Path $root "app/src/main/jniLibs"

# The Android crate embeds DEFLATE streams, while host builds read the TSVs
# directly. Gradle's compressDictionaries task does this for normal builds; keep
# the two implementations in sync (same names, same concatenation).
$data = Join-Path $root "core/data"
$generated = Join-Path $data "generated"
New-Item -ItemType Directory -Force -Path $generated | Out-Null

function Compress-Dictionary {
	param([string]$Name, [string[]]$Inputs)
	$source = New-Object System.IO.MemoryStream
	try {
		foreach ($input in $Inputs) {
			$bytes = [System.IO.File]::ReadAllBytes((Join-Path $data $input))
			$end = $bytes.Length
			while ($end -gt 0 -and $bytes[$end - 1] -eq 10) { $end-- }
			$source.Write($bytes, 0, $end)
			$source.WriteByte(10)
		}
		$target = [System.IO.File]::Create((Join-Path $generated $Name))
		try {
			$deflate = New-Object System.IO.Compression.DeflateStream -ArgumentList `
				$target, ([System.IO.Compression.CompressionMode]::Compress)
			try {
				$payload = $source.ToArray()
				$deflate.Write($payload, 0, $payload.Length)
			} finally {
				$deflate.Dispose()
			}
		} finally {
			$target.Dispose()
		}
	} finally {
		$source.Dispose()
	}
}

Compress-Dictionary "fr.deflate" @("fr.tsv")
Compress-Dictionary "en.deflate" @("en.tsv")
Compress-Dictionary "es.deflate" @("es.tsv")
Compress-Dictionary "it.deflate" @("it.tsv")
Compress-Dictionary "ko.deflate" @("ko.tsv", "ko_conj.tsv")

Push-Location (Join-Path $root "core")
try {
	$cargoArgs = @("ndk")
	foreach ($target in $targets) { $cargoArgs += @("-t", $target) }
	$cargoArgs += @("-o", $out, "build", "--release")
	& cargo @cargoArgs
	if ($LASTEXITCODE -ne 0) { throw "cargo ndk failed with exit code $LASTEXITCODE" }
	Write-Host "Rust core built into $out"
} finally {
	Pop-Location
}
