$ErrorActionPreference = "Continue"
$exe = "C:\opencode-rust\target\debug\rsut.exe"
$proc = Start-Process -FilePath $exe -PassThru -RedirectStandardError "$env:TEMP\rsut-gui-err.txt" -RedirectStandardOutput "$env:TEMP\rsut-gui-out.txt"
Start-Sleep -Seconds 6
if ($proc.HasExited) {
  "GUI exited early with code " + $proc.ExitCode
} else {
  "GUI is running (pid " + $proc.Id + ")"
  $proc.Kill()
  "killed"
}
"--- stderr ---"
Get-Content "$env:TEMP\rsut-gui-err.txt" -ErrorAction SilentlyContinue | Select-Object -First 20
"--- cli still works ---"
& $exe help | Select-Object -First 4