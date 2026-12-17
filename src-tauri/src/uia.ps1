$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
$act = $env:LOCAL_ORBIT_UIA_ACTION
$app = $env:LOCAL_ORBIT_UIA_APP
# Named window inspection needs no native input helpers.
if ($act -ne 'list' -or -not $app) {
Add-Type @"
using System; using System.Runtime.InteropServices;
public class JW {
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int c);
  [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern void keybd_event(byte b, byte s, int f, int e);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(int f, int x, int y, int d, int e);
}
"@
}
$name = $env:LOCAL_ORBIT_UIA_NAME
$AE   = [System.Windows.Automation.AutomationElement]
$TS   = [System.Windows.Automation.TreeScope]
$True_ = [System.Windows.Automation.Condition]::TrueCondition

if ($act -eq 'spotify_play') {
[void][Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager, Windows.Media.Control, ContentType=WindowsRuntime]
Add-Type -AssemblyName System.Runtime.WindowsRuntime
$asTaskGeneric = ([System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object { $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1' })[0]
}
function Await($op, $type) { $t = $asTaskGeneric.MakeGenericMethod($type).Invoke($null, @($op)); $t.Wait(-1) | Out-Null; $t.Result }
function Get-Media {
  try {
    $mgr = Await ([Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager]::RequestAsync()) ([Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager])
    foreach ($ses in $mgr.GetSessions()) {
      if ($ses.SourceAppUserModelId -like '*Spotify*') {
        $pr = Await ($ses.TryGetMediaPropertiesAsync()) ([Windows.Media.Control.GlobalSystemMediaTransportControlsSessionMediaProperties])
        $st = $ses.GetPlaybackInfo().PlaybackStatus
        return @{ title = $pr.Title; artist = $pr.Artist; playing = ($st.ToString() -eq 'Playing') }
      }
    }
  } catch { }
  return $null
}
function Get-Win($a) {
  if ($a) {
    $pr = Get-Process | Where-Object { $_.MainWindowHandle -ne 0 -and ($_.ProcessName.IndexOf($a, [StringComparison]::OrdinalIgnoreCase) -ge 0 -or $_.MainWindowTitle.IndexOf($a, [StringComparison]::OrdinalIgnoreCase) -ge 0) } | Select-Object -First 1
    if ($pr) { return $AE::FromHandle($pr.MainWindowHandle) }
    return $null
  }
  return $AE::FromHandle([JW]::GetForegroundWindow())
}
function Focus-Win($w) {
  $h = [IntPtr]$w.Current.NativeWindowHandle
  if ([JW]::IsIconic($h)) { [JW]::ShowWindow($h, 9) | Out-Null }
  [JW]::keybd_event(0x87, 0, 0, 0)
  [JW]::SetForegroundWindow($h) | Out-Null
  [JW]::keybd_event(0x87, 0, 2, 0)
  Start-Sleep -Milliseconds 150
}
function Find-Named($w, $n) {
  if ([string]::IsNullOrWhiteSpace($n)) { return $null }
  $exact = [System.Windows.Automation.PropertyCondition]::new($AE::NameProperty, $n, [System.Windows.Automation.PropertyConditionFlags]::IgnoreCase)
  $matches = $w.FindAll($TS::Descendants, $exact)
  foreach ($e in $matches) {
    if ($e.Current.IsEnabled -and -not $e.Current.IsOffscreen) { return $e }
  }
  # A hidden or disabled exact match must not redirect a click to another control.
  if ($matches.Count) { throw 'Matching control is disabled or offscreen.' }
  $candidate = $null
  foreach ($e in $w.FindAll($TS::Descendants, $True_)) {
    if ($e.Current.Name.IndexOf($n, [StringComparison]::OrdinalIgnoreCase) -ge 0 -and $e.Current.IsEnabled -and -not $e.Current.IsOffscreen) {
      if ($candidate) { throw 'Several controls match. Use the full control name.' }
      $candidate = $e
    }
  }
  return $candidate
}
function Press($e) {
  $pat = $null
  if ($e.TryGetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern, [ref]$pat)) { $pat.Invoke(); return 'invoke' }
  if ($e.TryGetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern, [ref]$pat)) { $pat.Select(); return 'select' }
  if ($e.TryGetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern, [ref]$pat)) { $pat.Toggle(); return 'toggle' }
  $r = $e.Current.BoundingRectangle
  if ($r.IsEmpty -or $r.Width -le 0 -or $r.Height -le 0) { throw 'Control has no clickable bounds.' }
  $point = [System.Windows.Point]::new([int]($r.X + $r.Width / 2), [int]($r.Y + $r.Height / 2))
  $hit = $AE::FromPoint($point)
  if (-not $hit -or -not $AE::Equals($hit, $e)) { throw 'Control is covered or moved. Inspect the window again.' }
  if (-not [JW]::SetCursorPos($point.X, $point.Y)) { throw 'Could not move the pointer.' }
  [JW]::mouse_event(2, 0, 0, 0, 0); [JW]::mouse_event(4, 0, 0, 0, 0)
  return 'mouse'
}

try {
  switch ($act) {
    'focus' {
      $w = Get-Win $app
      if (-not $w) { 'NOTFOUND window: ' + $app; break }
      Focus-Win $w; 'OK focused ' + $w.Current.Name
    }
    'click' {
      $w = Get-Win $app
      if (-not $w) { 'NOTFOUND window: ' + $app; break }
      if ($app) { Focus-Win $w }
      $e = Find-Named $w $name
      if (-not $e) { 'NOTFOUND element: ' + $name + '. Try list_elements, or capture_screen as a last resort.'; break }
      $label = $e.Current.Name
      $how = Press $e
      'OK clicked ' + $label + ' via ' + $how
    }
    'list' {
      $w = Get-Win $app
      if (-not $w) { 'NOTFOUND window: ' + $app; break }
      $types = 'Button','Hyperlink','TabItem','MenuItem','Edit','CheckBox','RadioButton','ComboBox','Pane'
      # Filter in UI Automation before crossing the process boundary.
      $filters = foreach ($type in $types) {
        [System.Windows.Automation.PropertyCondition]::new($AE::ControlTypeProperty, [System.Windows.Automation.ControlType]::$type)
      }
      $condition = [System.Windows.Automation.OrCondition]::new([System.Windows.Automation.Condition[]]$filters)
      $out = @()
      foreach ($e in $w.FindAll($TS::Descendants, $condition)) {
        $ty = $e.Current.ControlType.ProgrammaticName -replace 'ControlType\.', ''
        # Legacy Windows Forms buttons sometimes expose only a generic Pane.
        if ($ty -eq 'Pane') {
          if ($e.Current.ClassName -notmatch '^WindowsForms[0-9.]+\.BUTTON\.') { continue }
          $ty = 'Button'
        }
        if ($e.Current.Name -and -not $e.Current.IsOffscreen) {
          $out += ('{0}: {1}' -f $ty, $e.Current.Name)
          if ($out.Count -ge 40) { break }
        }
      }
      if ($out.Count -eq 0) { 'No named controls exposed. Use capture_screen.' } else { $out -join "`n" }
    }
    'spotify_play' {
      $words = @(($name -split '\s+') | Where-Object { $_.Length -gt 2 })
      function Test-Match($m) {
        if (-not $m -or $words.Count -eq 0) { return $false }
        $txt = $m.title + ' ' + $m.artist
        foreach ($x in $words) { if ($txt -notmatch ('(?i)\b' + [regex]::Escape($x) + '\b')) { return $false } }
        return $true
      }
      $m0 = Get-Media
      if ($m0 -and $m0.playing -and (Test-Match $m0)) { 'OK already playing: ' + $m0.title + ' - ' + $m0.artist; break }

      $btnType = New-Object System.Windows.Automation.PropertyCondition($AE::ControlTypeProperty, [System.Windows.Automation.ControlType]::Button)
      $grpType = New-Object System.Windows.Automation.PropertyCondition($AE::ControlTypeProperty, [System.Windows.Automation.ControlType]::Group)
      $orCond  = New-Object System.Windows.Automation.OrCondition((New-Object System.Windows.Automation.PropertyCondition($AE::NameProperty, 'Play')), (New-Object System.Windows.Automation.PropertyCondition($AE::NameProperty, 'Pause')))
      $playCond = New-Object System.Windows.Automation.AndCondition($btnType, $orCond)
      $barCond  = New-Object System.Windows.Automation.PropertyCondition($AE::NameProperty, 'Now playing bar')
      $viewCond = New-Object System.Windows.Automation.AndCondition((New-Object System.Windows.Automation.PropertyCondition($AE::NameProperty, 'Now playing view')), $grpType)

      $pressed = $false; $cardState = 'none'
      for ($i = 0; $i -lt 4 -and $cardState -eq 'none'; $i++) {
        $w = Get-Win 'Spotify'
        if ($w) {
          $barTop = 1e9; $panelLeft = 1e9
          $bar = $w.FindFirst($TS::Descendants, $barCond)
          if ($bar) { $barTop = $bar.Current.BoundingRectangle.Top }
          $view = $w.FindFirst($TS::Descendants, $viewCond)
          if ($view) { $panelLeft = $view.Current.BoundingRectangle.Left }
          $card = @()
          foreach ($b in $w.FindAll($TS::Descendants, $playCond)) {
            $r = $b.Current.BoundingRectangle
            if ($r.Top -ge $barTop -or $r.Top -lt ($w.Current.BoundingRectangle.Top + 100) -or $r.Left -ge $panelLeft) { continue }
            $card += $b
          }
          if ($card.Count -gt 0) {
            $top = $card | Sort-Object { $_.Current.BoundingRectangle.Top } | Select-Object -First 1
            if ($top.Current.Name -eq 'Play') { Press $top | Out-Null; $pressed = $true; $cardState = 'pressed' } else { $mq = Get-Media; if ($mq -and $mq.playing -and (Test-Match $mq)) { $cardState = 'pausebtn' } }
          }
        }
        if ($cardState -eq 'none') { Start-Sleep -Seconds 2 }
      }

      $final = ''
      for ($k = 0; $k -lt 9; $k++) {
        $m = Get-Media
        if ($m -and $m.playing -and (Test-Match $m)) { $final = 'OK playing: ' + $m.title + ' - ' + $m.artist; break }
        Start-Sleep -Milliseconds 700
      }
      if (-not $final) {
        if ($null -eq $barTop) { $barTop = 1e9 }
        if ($null -eq $panelLeft) { $panelLeft = 1e9 }
        $wnd = Get-Win 'Spotify'
        if ($wnd) {
          $dataType = New-Object System.Windows.Automation.PropertyCondition($AE::ControlTypeProperty, [System.Windows.Automation.ControlType]::DataItem)
          $rowCond = New-Object System.Windows.Automation.OrCondition($btnType, $dataType)
          $songs = @{}
          $plays = @()
          foreach ($e in $wnd.FindAll($TS::Descendants, $rowCond)) {
            $en = $e.Current.Name
            $rr = $e.Current.BoundingRectangle
            if ($rr.Top -ge $barTop -or $rr.Top -lt 180 -or $rr.Left -ge $panelLeft) { continue }
            if ($en -match '^Song More options for (.+?) (Add to|Remove from) ') { $songs[$matches[1]] = $true }
            elseif ($en -match '^Play (.+)$' -and $e.Current.ControlType -eq [System.Windows.Automation.ControlType]::Button) { $plays += ,@($matches[1], $e) }
          }
          $junk = '(?i)\b(nightcore|clean|unreleased|slowed|remix|cartunez|instrumental|karaoke|cover|reverb)\b'
          $scored = @()
          foreach ($pl in $plays) {
            $tt = $pl[0]
            if (-not $songs.ContainsKey($tt)) { continue }
            if ($tt -match $junk -and $name -notmatch $junk) { continue }
            $sc = 0
            foreach ($x in $words) { if ($tt -match ('(?i)\b' + [regex]::Escape($x) + '\b')) { $sc++ } }
            if ($sc -gt 0) { $scored += ,@($sc, $tt, $pl[1]) }
          }
          $order = @($scored | Sort-Object @{Expression={$_[0]};Descending=$true}, @{Expression={$_[2].Current.BoundingRectangle.Top};Descending=$false})
          $tried = @{}
          $names = @()
          foreach ($c in $order) {
            if ($tried.ContainsKey($c[1])) { continue }
            if ($names.Count -ge 3) { break }
            $tried[$c[1]] = $true
            $names += $c[1]
            Press $c[2] | Out-Null
            for ($k = 0; $k -lt 6; $k++) {
              Start-Sleep -Milliseconds 700
              $m = Get-Media
              if ($m -and $m.playing -and (Test-Match $m)) { $final = 'OK playing: ' + $m.title + ' - ' + $m.artist; break }
            }
            if ($final) { break }
          }
          if (-not $final -and $names.Count -gt 0) { $cardState = $cardState + '; tried rows: ' + ($names -join ' | ') }
        }
      }
      if (-not $final) {
        $m = Get-Media
        if ($m) { $final = 'CHECK now playing: ' + $m.title + ' - ' + $m.artist + '; playing=' + $m.playing + '; button=' + $cardState } else { $final = 'CHECK could not read Spotify playback; button=' + $cardState }
      }
      $final
    }
    default { 'ERR unknown action ' + $act }
  }
} catch { 'ERR ' + $_.Exception.Message }