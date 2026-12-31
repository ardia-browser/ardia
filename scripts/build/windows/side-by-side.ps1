param(
  [Parameter(Mandatory = $true)][System.Collections.IDictionary]$ByCpu,
  [int]$TimeoutMinutes = 30
)

$ErrorActionPreference = "Stop"

$scratch = Join-Path ([System.IO.Path]::GetTempPath()) ("ardia-side-by-side-" + [guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Path $scratch -Force | Out-Null
$pwsh = (Get-Process -Id $PID).Path
$clock = [System.Diagnostics.Stopwatch]::StartNew()
$runs = [System.Collections.Generic.List[object]]::new()
try {
  foreach ($cpu in $ByCpu.Keys) {
    $file = Join-Path $scratch "$cpu.ps1"
    Set-Content -LiteralPath $file -Value @(
      '$ErrorActionPreference = "Stop"'
      "`$cpu = '$cpu'"
      "$($ByCpu[$cpu])"
      'if (Test-Path -LiteralPath variable:\LASTEXITCODE) { exit $LASTEXITCODE }'
    )
    $logs = @{ RedirectStandardOutput = Join-Path $scratch "$cpu.out"; RedirectStandardError = Join-Path $scratch "$cpu.err" }
    $process = Start-Process -FilePath $pwsh -ArgumentList "-NoProfile", "-NonInteractive", "-File", "`"$file`"" -WorkingDirectory $PWD.ProviderPath -NoNewWindow -PassThru @logs
    $null = $process.Handle
    $runs.Add([pscustomobject]@{ Cpu = $cpu; Process = $process; Ended = $process.WaitForExitAsync(); Logs = $logs; Result = "" })
  }

  $problem = ""
  $waiting = [System.Collections.Generic.List[object]]::new($runs)
  while ($waiting.Count -and -not $problem) {
    $left = [Math]::Max(0, $TimeoutMinutes * 60000 - $clock.ElapsedMilliseconds)
    $index = [System.Threading.Tasks.Task]::WaitAny([System.Threading.Tasks.Task[]]@($waiting | ForEach-Object { $_.Ended }), [int]$left)
    if ($index -lt 0) {
      $problem = "$(($waiting | ForEach-Object { $_.Cpu }) -join ' and ') did not end within $TimeoutMinutes minutes"
      break
    }
    $run = $waiting[$index]
    $waiting.RemoveAt($index)
    $code = $run.Process.ExitCode
    $run.Result = "ended after $([int]$clock.Elapsed.TotalSeconds)s with exit $code"
    if ($code -ne 0) { $problem = "$($run.Cpu) failed with exit $code" }
  }
  foreach ($run in $waiting) {
    $run.Process.Kill($true)
    $run.Process.WaitForExit()
    $run.Result = "was stopped after $([int]$clock.Elapsed.TotalSeconds)s"
  }

  foreach ($run in $runs) {
    Write-Host "::group::$($run.Cpu) $($run.Result)"
    Get-Content -LiteralPath $run.Logs.RedirectStandardOutput, $run.Logs.RedirectStandardError | Write-Host
    Write-Host "::endgroup::"
  }
  if ($problem) {
    Write-Host "::error::$problem"
    throw "side-by-side: $problem"
  }
} finally {
  foreach ($run in $runs) { if (-not $run.Process.HasExited) { $run.Process.Kill($true) } }
  Remove-Item -LiteralPath $scratch -Recurse -Force -ErrorAction SilentlyContinue
}
