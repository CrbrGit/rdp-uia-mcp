# Temporary session helper for rdp-uia-mcp. Runs from the RDP shared folder, installs nothing,
# and exits when the RDP channel closes. Uses only PowerShell 5.1, .NET Framework and UI Automation.
param([string]$Dir = '\\tsclient\rdpmcp', [string]$Nonce = '')
$ErrorActionPreference = 'Stop'
try {
  Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, WindowsBase, System.Web.Extensions, System.Windows.Forms
  $refs = 'UIAutomationClient', 'UIAutomationTypes', 'WindowsBase', 'System.Web.Extensions', 'System.Windows.Forms' | ForEach-Object {
    $n = $_; ([AppDomain]::CurrentDomain.GetAssemblies() | Where-Object { $_.GetName().Name -eq $n }).Location }
  Add-Type -ReferencedAssemblies $refs -TypeDefinition ([IO.File]::ReadAllText("$Dir\helper.cs"))
  [H]::Open('RdpMcp::v1')
  [H]::Send((@{ hello = @{ proto = 1; pid = $PID; build = [Environment]::OSVersion.Version.Build; nonce = $Nonce } } | ConvertTo-Json -Compress))
} catch {
  try { [IO.File]::WriteAllText("$Dir\error.txt", "$_") } catch { }
  exit 1
}

# One runspace, so the working directory and variables persist between shell calls.
# STA like a normal PowerShell window; the clipboard commands need it.
$rs = [RunspaceFactory]::CreateRunspace(); $rs.ApartmentState = 'STA'; $rs.ThreadOptions = 'ReuseThread'; $rs.Open()
function Invoke-Shell($a) {
  $ps = [PowerShell]::Create(); $ps.Runspace = $rs
  try {
    [void]$ps.AddScript('$global:LASTEXITCODE = 0'); [void]$ps.Invoke(); $ps.Commands.Clear()
    [void]$ps.AddScript([string]$a.command).AddCommand('Out-String').AddParameter('Width', 200)
    $out = New-Object 'System.Management.Automation.PSDataCollection[psobject]'
    $in = New-Object 'System.Management.Automation.PSDataCollection[psobject]'; $in.Complete()
    $h = $ps.BeginInvoke($in, $out)
    $done = $h.AsyncWaitHandle.WaitOne([int]$a.timeout_ms)
    $err = @()
    if ($done) { try { [void]$ps.EndInvoke($h) } catch { $err += "$($_.Exception.InnerException.Message)" } } else { $ps.Stop() }
    $err += @($ps.Streams.Error | ForEach-Object { "$_" })
    return @{ timeout = -not $done; exit = [int]$rs.SessionStateProxy.GetVariable('LASTEXITCODE'); out = (-join @($out | ForEach-Object { "$_" })); err = ($err -join "`n") }
  } finally { $ps.Dispose() }
}

# Reads pixels with the OCR built into Windows, for areas without readable text. The image stays in memory.
function Read-Pixels($area) {
  Add-Type -AssemblyName System.Drawing, System.Windows.Forms, System.Runtime.WindowsRuntime
  [void][Windows.Media.Ocr.OcrEngine, Windows.Foundation, ContentType=WindowsRuntime]
  [void][Windows.Graphics.Imaging.BitmapDecoder, Windows.Foundation, ContentType=WindowsRuntime]
  [void][Windows.Graphics.Imaging.SoftwareBitmap, Windows.Foundation, ContentType=WindowsRuntime]
  $asTask = [WindowsRuntimeSystemExtensions].GetMethods() | Where-Object { $_.Name -eq 'AsTask' -and $_.IsGenericMethod -and
    $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1' } | Select-Object -First 1
  function Wait-For($op, $type) {
    $t = $asTask.MakeGenericMethod($type).Invoke($null, @($op)); if (-not $t.Wait(8000)) { throw 'OCR took too long' }; $t.Result }
  $engine = [Windows.Media.Ocr.OcrEngine]::TryCreateFromUserProfileLanguages()
  if (-not $engine) { return @{ lang = ''; lines = @() } }
  $r = [Drawing.Rectangle]::Intersect([Windows.Forms.SystemInformation]::VirtualScreen, (New-Object Drawing.Rectangle $area))
  if ($r.Width -lt 1 -or $r.Height -lt 1) { throw 'that area is not on screen' }
  # Small interface text is read better at twice its size. Tiny images are refused, so they get a border.
  $scale = if ([Math]::Max($r.Width, $r.Height) * 2 -le [Windows.Media.Ocr.OcrEngine]::MaxImageDimension) { 2 } else { 1 }
  $shot = New-Object Drawing.Bitmap $r.Width, $r.Height; $big = $null; $ms = New-Object IO.MemoryStream
  try {
    $g = [Drawing.Graphics]::FromImage($shot); try { $g.CopyFromScreen($r.Location, [Drawing.Point]::Empty, $r.Size) } finally { $g.Dispose() }
    $big = New-Object Drawing.Bitmap ([Math]::Max(80, $r.Width * $scale)), ([Math]::Max(80, $r.Height * $scale))
    $g = [Drawing.Graphics]::FromImage($big)
    try { $g.Clear($shot.GetPixel(0, 0)); $g.InterpolationMode = 'HighQualityBicubic'; $g.DrawImage($shot, 0, 0, $r.Width * $scale, $r.Height * $scale) } finally { $g.Dispose() }
    $big.Save($ms, [Drawing.Imaging.ImageFormat]::Bmp); $ms.Position = 0
    $dec = Wait-For ([Windows.Graphics.Imaging.BitmapDecoder]::CreateAsync([IO.WindowsRuntimeStreamExtensions]::AsRandomAccessStream($ms))) ([Windows.Graphics.Imaging.BitmapDecoder])
    $bmp = Wait-For ($dec.GetSoftwareBitmapAsync()) ([Windows.Graphics.Imaging.SoftwareBitmap])
    $res = Wait-For ($engine.RecognizeAsync($bmp)) ([Windows.Media.Ocr.OcrResult])
    $lines = foreach ($l in $res.Lines) {
      $x1 = $y1 = [double]::MaxValue; $x2 = $y2 = 0
      foreach ($w in $l.Words) { $b = $w.BoundingRect; $x1 = [Math]::Min($x1, $b.X); $y1 = [Math]::Min($y1, $b.Y); $x2 = [Math]::Max($x2, $b.X + $b.Width); $y2 = [Math]::Max($y2, $b.Y + $b.Height) }
      @{ at = @([int]($r.X + ($x1 + $x2) / 2 / $scale), [int]($r.Y + ($y1 + $y2) / 2 / $scale)); t = "$($l.Text)" }
    }
    return @{ lang = $engine.RecognizerLanguage.LanguageTag; lines = @($lines) }
  } finally { $ms.Dispose(); $shot.Dispose(); if ($big) { $big.Dispose() } }
}

# Copies one file to or from the shared folder. The hash is of what was read, so the server can check what arrived.
function Copy-One($a) {
  $path = [Environment]::ExpandEnvironmentVariables([string]$a.path); $share = "$Dir\file"
  if (-not [IO.Path]::IsPathRooted($path)) { throw 'path must be a full Windows path' }
  if ($a.put) {
    if ([IO.Directory]::Exists($path)) { $path = Join-Path $path $a.name }
    if ([IO.File]::Exists($path) -and -not $a.replace) { return @{ exists = $path } }
    $from = $share; $to = "$path.rdpmcp-part"
  } else {
    if (-not [IO.File]::Exists($path)) { throw 'no such file (folders cannot be copied; zip them first)' }
    $from = $path; $to = $share
  }
  $end = [DateTime]::UtcNow.AddMilliseconds($a.timeout_ms); $sha = [Security.Cryptography.SHA256]::Create(); $size = 0L; $done = $false
  $in = New-Object IO.FileStream $from, 'Open', 'Read', 'ReadWrite'
  try {
    $out = New-Object IO.FileStream $to, 'Create', 'Write'
    try {
      $b = New-Object byte[] 1048576
      while (($n = $in.Read($b, 0, $b.Length)) -gt 0) {
        $out.Write($b, 0, $n); [void]$sha.TransformBlock($b, 0, $n, $null, 0); $size += $n
        if ([DateTime]::UtcNow -gt $end) { throw 'the copy took too long' }
      }
      [void]$sha.TransformFinalBlock($b, 0, 0)
    } finally { $out.Dispose() }
    if ($a.put) { if ([IO.File]::Exists($path)) { [IO.File]::Replace($to, $path, [NullString]::Value) } else { [IO.File]::Move($to, $path) } }
    $done = $true
  } finally { $in.Dispose(); if ($a.put -and -not $done) { [IO.File]::Delete($to) } }
  return @{ path = $path; size = $size; sha256 = ([BitConverter]::ToString($sha.Hash) -replace '-').ToLower() }
}

while ($true) {
  $json = [H]::Receive()
  if ($null -eq $json) { break }
  $q = ConvertFrom-Json $json
  if ($q.op -eq 'shell') {
    try { $r = @{ id = $q.id; ok = (Invoke-Shell $q.args) } } catch { $r = @{ id = $q.id; err = @{ code = 'failed'; msg = "$_" } } }
    [H]::Send((ConvertTo-Json $r -Compress -Depth 5))
  } elseif ($q.op -eq 'ocr') {
    try { $r = @{ id = $q.id; ok = (Read-Pixels @($q.args.rect)) } } catch { $r = @{ id = $q.id; err = @{ code = 'failed'; msg = "$_" } } }
    [H]::Send((ConvertTo-Json $r -Compress -Depth 6))
  } elseif ($q.op -eq 'copy') {
    try { $r = @{ id = $q.id; ok = (Copy-One $q.args) } } catch { $e = $_.Exception; if ($e.InnerException) { $e = $e.InnerException }
      $r = @{ id = $q.id; err = @{ code = $(if ($e -is [UnauthorizedAccessException]) { 'access_denied' } else { 'failed' }); msg = $e.Message } } }
    [H]::Send((ConvertTo-Json $r -Compress))
  } else { [H]::Send([H]::Handle($json)) }
}
[Environment]::Exit(0)
