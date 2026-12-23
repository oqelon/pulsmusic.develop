# 23.12 значок «Пульса» в ярлыках: рабочий стол, «Пуск», закреплённые на панели задач. Меняются только ярлыки на эту
# программу. PULSE_EXE — программа, PULSE_ICO — файл значка (для обычного значка — сама программа), PULSE_DIRS — папки (для проверки)
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.Encoding]::UTF8
$exe = $env:PULSE_EXE; $ico = $env:PULSE_ICO
$sh = New-Object -ComObject Shell.Application
$ws = New-Object -ComObject WScript.Shell
if ($env:PULSE_DIRS) { $dirs = $env:PULSE_DIRS -split '\|' }
else {
  $dirs = @('Desktop','CommonDesktopDirectory','Programs','CommonPrograms' | ForEach-Object { [Environment]::GetFolderPath($_) })
  $dirs += Join-Path $env:APPDATA 'Microsoft\Internet Explorer\Quick Launch'
}
$n = 0; $bad = 0
foreach ($d in $dirs) {
  if (-not $d -or -not (Test-Path -LiteralPath $d)) { continue }
  foreach ($f in @(Get-ChildItem -LiteralPath $d -Filter *.lnk -Recurse -Force -ErrorAction SilentlyContinue)) {
    try {
      # Shell.Application понимает русские имена при любом языке Windows; WScript.Shell — запасной
      $k = $null; try { $k = $sh.NameSpace($f.DirectoryName).ParseName($f.Name).GetLink } catch {}
      if ($k) {
        if ($k.Path -ine $exe) { continue }
        $k.SetIconLocation($ico, 0); $k.Save()
      } else {
        $k = $ws.CreateShortcut($f.FullName)
        if ($k.TargetPath -ine $exe) { continue }
        $k.IconLocation = "$ico,0"; $k.Save()
      }
      $n++
    } catch { $bad++ }
  }
}
if (-not $env:PULSE_DIRS) { try { Start-Process -FilePath "$env:SystemRoot\System32\ie4uinit.exe" -ArgumentList '-show' -WindowStyle Hidden } catch {} }
Write-Output "OK|$n|$bad"
