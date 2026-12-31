param($what, $names)
$ErrorActionPreference = 'Continue'
$tool = (Get-ChildItem "$env:ProgramData\Microsoft\Windows Defender\Platform\*\MpCmdRun.exe" -ErrorAction SilentlyContinue | Sort-Object LastWriteTime | Select-Object -Last 1).FullName
if (-not $tool) { $tool = "$env:ProgramFiles\Windows Defender\MpCmdRun.exe" }
# Runs it for so long at most.
function ask($long, $words) {
  $p = Start-Process $tool $words -PassThru -NoNewWindow -RedirectStandardOutput said.txt
  if (-not $p.WaitForExit($long * 1000)) { $p.Kill(); "still at it after $long s" } else { "exit $($p.ExitCode)" }
  Get-Content said.txt | Where-Object { $_.Trim() } | Select-Object -Last 8
}
function found { Get-MpThreat | Format-List ThreatName, Resources; Get-MpThreatDetection | Format-List InitialDetectionTime, ActionSuccess, Resources, DetectionSourceTypeID }
switch ($what) {
  'ready' {
    'C:\', 'D:\' | ForEach-Object { Remove-MpPreference -ExclusionPath $_ }
    Set-MpPreference -DisableRealtimeMonitoring $false; Set-MpPreference -MAPSReporting Advanced; Set-MpPreference -SubmitSamplesConsent SendSafeSamples
    Set-MpPreference -DisableBlockAtFirstSeen $false; Set-MpPreference -DisableIOAVProtection $false; Set-MpPreference -DisableBehaviorMonitoring $false; Set-MpPreference -PUAProtection Enabled; Set-MpPreference -CloudBlockLevel High
    $tool; ask 150 '-SignatureUpdate -MMPC'; ask 40 '-ValidateMapsConnection'
    Get-MpPreference | Format-List MAPSReporting, SubmitSamplesConsent, DisableRealtimeMonitoring, DisableBlockAtFirstSeen, CloudBlockLevel, ExclusionPath
    Get-MpComputerStatus | Format-List AMRunningMode, AMEngineVersion, AntivirusSignatureVersion, AntivirusSignatureLastUpdated, RealTimeProtectionEnabled, BehaviorMonitorEnabled
    # What every scanner has to find, or the rest says nothing.
    $known = 'X5O!P%@AP[4\PZX54(P^)7CC)7}$' + 'EICAR-STANDARD-ANTIVIRUS-' + 'TEST-FILE!$H+H*'
    mkdir known | Out-Null; [IO.File]::WriteAllText("$PWD\known\known.com", $known); Start-Sleep 5
    "known file: there $(Test-Path known\known.com)"; ask 40 "-Scan -ScanType 3 -File `"$PWD\known\known.com`" -DisableRemediation"
  }
  'get' {
    mkdir got | Out-Null
    foreach ($one in $names.Split(' ')) {
      $app, $tag = $one.Split('/'); $name = $app.Substring(0, 1).ToUpper() + $app.Substring(1)
      $from = if ($tag) { "download/$tag" } else { 'latest/download' }
      $url = "https://github.com/matisseduffield/$app/releases/$from/$name.exe"
      $to = if ($tag) { "$name-$tag.exe" } else { "$name.exe" }
      curl.exe -sSL -o "got\$to" $url
      Set-Content "got\$to" -Stream Zone.Identifier -Value "[ZoneTransfer]`r`nZoneId=3`r`nHostUrl=$url"
    }
  }
  'scan' {
    foreach ($f in Get-ChildItem got\*.exe) { "--- $($f.Name) $((Get-FileHash $f).Hash)"; ask 50 "-Scan -ScanType 3 -File `"$($f.FullName)`" -DisableRemediation" }
    found
  }
  'start' {
    foreach ($f in Get-ChildItem got\*.exe) {
      # Not by way of the shell: that asks first whether a file from the internet may run, and nobody's there to answer.
      $how = New-Object Diagnostics.ProcessStartInfo $f.FullName; $how.UseShellExecute = $false; $how.WorkingDirectory = "$PWD\got"
      try { $p = [Diagnostics.Process]::Start($how) } catch { "$($f.Name) NOT STARTED: $_"; continue }
      Start-Sleep 20; "$($f.Name): there $(Test-Path $f.FullName), ended $($p.HasExited) $($p.ExitCode)"
      if (-not $p.HasExited) { $p.Kill() }
    }
    Start-Sleep 20; found; Get-ChildItem got | Format-Table Name, Length
  }
}
exit 0
