param(
    [switch]$Verify
)

$ErrorActionPreference = "Stop"

$ScriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$SrcDir = Join-Path $ScriptDir "src"
$TestDir = Join-Path $ScriptDir "test"
$ManifestPath = Join-Path $ScriptDir "META-INF\MANIFEST.MF"
$BuildDir = Join-Path $ScriptDir "build"
$ClassesDir = Join-Path $BuildDir "classes"
$TestClassesDir = Join-Path $BuildDir "test-classes"
$DistDir = Join-Path $ScriptDir "dist"
$JarPath = Join-Path $DistDir "umelauncher-agent.jar"

# Resolve JDK tools (prefer installed JDK 25, fall back to JAVA_HOME or PATH)
$PreferredJdkBin = "C:\Program Files\Eclipse Adoptium\jdk-25.0.4.101-hotspot\bin"
if (Test-Path (Join-Path $PreferredJdkBin "javac.exe")) {
    $JdkBin = $PreferredJdkBin
} elseif ($env:JAVA_HOME -and (Test-Path (Join-Path $env:JAVA_HOME "bin\javac.exe"))) {
    $JdkBin = Join-Path $env:JAVA_HOME "bin"
} else {
    $JavacCmd = Get-Command javac -ErrorAction Stop
    $JdkBin = Split-Path -Parent $JavacCmd.Source
}

$Javac = Join-Path $JdkBin "javac.exe"
$Jar = Join-Path $JdkBin "jar.exe"
$Java = Join-Path $JdkBin "java.exe"

Write-Host "[build] Using JDK at: $JdkBin"

# Determine lowest supported --release target (prefer 8 for Java 8..25 compatibility)
$ProbeDir = Join-Path $BuildDir "probe"
if (Test-Path $ProbeDir) { Remove-Item -Recurse -Force $ProbeDir }
New-Item -ItemType Directory -Force -Path $ProbeDir | Out-Null
$ProbeFile = Join-Path $ProbeDir "Probe.java"
Set-Content -Path $ProbeFile -Value "class Probe {}" -Encoding Ascii

$SelectedRelease = $null
$PrevErrPref = $ErrorActionPreference
$ErrorActionPreference = "Continue"
try {
    foreach ($Candidate in @("8", "11", "17", "21")) {
        $null = & $Javac --release $Candidate -Xlint:-options -d $ProbeDir $ProbeFile 2>&1
        if ($LASTEXITCODE -eq 0) {
            $SelectedRelease = $Candidate
            break
        }
    }
} finally {
    $ErrorActionPreference = $PrevErrPref
}
Remove-Item -Recurse -Force $ProbeDir

if (-not $SelectedRelease) {
    throw "Could not determine a supported javac --release target."
}
Write-Host "[build] Target bytecode release: Java $SelectedRelease"

# Clean and prepare directories
if (Test-Path $ClassesDir) { Remove-Item -Recurse -Force $ClassesDir }
New-Item -ItemType Directory -Force -Path $ClassesDir | Out-Null
New-Item -ItemType Directory -Force -Path $DistDir | Out-Null

# Collect and compile agent sources
$SourceFiles = @(Get-ChildItem -Path $SrcDir -Filter "*.java" -Recurse | ForEach-Object { $_.FullName })
if ($SourceFiles.Count -eq 0) {
    throw "No Java source files found under $SrcDir"
}

$ErrorActionPreference = "Continue"
& $Javac --release $SelectedRelease -Xlint:-options -encoding UTF-8 -d $ClassesDir $SourceFiles
$JavacExit = $LASTEXITCODE
$ErrorActionPreference = $PrevErrPref
if ($JavacExit -ne 0) {
    throw "javac failed with exit code $JavacExit"
}

# Package JAR with MANIFEST.MF
if (Test-Path $JarPath) { Remove-Item -Force $JarPath }
& $Jar cfm $JarPath $ManifestPath -C $ClassesDir .
if ($LASTEXITCODE -ne 0) {
    throw "jar packaging failed with exit code $LASTEXITCODE"
}

Write-Host "[build] Built agent JAR: $JarPath"

if ($Verify) {
    Write-Host "[verify] Compiling TestMain.java..."
    if (Test-Path $TestClassesDir) { Remove-Item -Recurse -Force $TestClassesDir }
    New-Item -ItemType Directory -Force -Path $TestClassesDir | Out-Null

    $TestFiles = @(Get-ChildItem -Path $TestDir -Filter "*.java" -Recurse | ForEach-Object { $_.FullName })
    $ErrorActionPreference = "Continue"
    & $Javac --release $SelectedRelease -Xlint:-options -encoding UTF-8 -d $TestClassesDir $TestFiles
    $TestJavacExit = $LASTEXITCODE
    $ErrorActionPreference = $PrevErrPref
    if ($TestJavacExit -ne 0) {
        throw "TestMain compilation failed with exit code $TestJavacExit"
    }

    Write-Host "[verify] Running TestMain with -javaagent..."
    $Output = & $Java "-javaagent:$JarPath=intervalMs=300,softGcThreshold=88,enableSoftGc=true,quiet=false" -cp $TestClassesDir dev.hypercraft.agent.TestMain 1500
    $ExitCode = $LASTEXITCODE
    $Output | ForEach-Object { Write-Host $_ }

    if ($ExitCode -ne 0) {
        throw "TestMain exited with non-zero code $ExitCode"
    }

    $TelemetryLines = @($Output | Where-Object { $_ -is [string] -and $_.StartsWith("[HYPERCRAFT_TELEMETRY] ") })
    if ($TelemetryLines.Count -lt 3) {
        throw "Expected at least 3 telemetry lines, got $($TelemetryLines.Count)"
    }

    foreach ($Line in $TelemetryLines) {
        $JsonText = $Line.Substring("[HYPERCRAFT_TELEMETRY] ".Length)
        $Parsed = $JsonText | ConvertFrom-Json
        if ($null -eq $Parsed.heapUsedMb -or $null -eq $Parsed.liveThreads) {
            throw "Telemetry JSON missing expected fields: $JsonText"
        }
    }

    Write-Host "[verify] Verified $($TelemetryLines.Count) valid JSON telemetry lines (exit code 0)."
}
