param([ValidateSet('visible','minimized')][string]$Mode='visible')
$ErrorActionPreference = 'Stop'
$taskRoot = (Resolve-Path (Join-Path $PSScriptRoot '../..')).Path
$taskSession = Get-Content (Join-Path $taskRoot 'target/phase8d/control-panel-session.json') | ConvertFrom-Json
if (-not $taskSession.namespace.StartsWith('desktop-test-8d-')) { throw 'Isolated test scope required' }
$taskRuntimePid = (node (Join-Path $taskRoot 'tools/phase8d/verify.mjs') observe | ConvertFrom-Json).pid
if (-not $taskRuntimePid) { throw 'Isolated runtime identity unavailable' }
$taskProcesses = @(Get-CimInstance Win32_Process | Select-Object ProcessId,ParentProcessId)
$taskIds = [System.Collections.Generic.HashSet[int]]::new()
$null = $taskIds.Add([int]$taskSession.launcherPid)
do {
    $taskAdded = $false
    foreach ($taskProcess in $taskProcesses) {
        if ($taskProcess.ProcessId -ne $taskRuntimePid -and $taskIds.Contains([int]$taskProcess.ParentProcessId) -and $taskIds.Add([int]$taskProcess.ProcessId)) { $taskAdded = $true }
    }
} while ($taskAdded)
function Get-TaskSample {
    $taskLive = @(Get-Process -Id @($taskIds) -ErrorAction SilentlyContinue)
    [pscustomobject]@{
        cpu = ($taskLive | Measure-Object CPU -Sum).Sum
        working = ($taskLive | Measure-Object WorkingSet64 -Sum).Sum
        private = ($taskLive | Measure-Object PrivateMemorySize64 -Sum).Sum
        count = $taskLive.Count
    }
}
$taskBefore = Get-TaskSample
$taskWatch = [System.Diagnostics.Stopwatch]::StartNew()
Start-Sleep -Seconds 15
$taskAfter = Get-TaskSample
$taskElapsed = $taskWatch.Elapsed.TotalSeconds
$taskResult = [ordered]@{
    mode = $Mode
    elapsedSeconds = [math]::Round($taskElapsed,2)
    processCount = $taskAfter.count
    cpuSeconds = [math]::Round($taskAfter.cpu-$taskBefore.cpu,4)
    oneLogicalCorePercent = [math]::Round(100*($taskAfter.cpu-$taskBefore.cpu)/$taskElapsed,3)
    summedWorkingSetMiB = [math]::Round($taskAfter.working/1MB,1)
    summedPrivateBytesMiB = [math]::Round($taskAfter.private/1MB,1)
    processIds = @($taskIds)
    scope = 'Isolated launcher, Control Panel and WebView tree; excludes scientific runtime and its children; working-set sum includes shared pages'
}
$taskJson = $taskResult | ConvertTo-Json -Depth 4
$taskJson | Set-Content -LiteralPath (Join-Path $taskRoot "target/phase8d/panel-resources-$Mode.json")
$taskJson
