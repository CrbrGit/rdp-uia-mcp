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

while ($true) {
  $json = [H]::Receive()
  if ($null -eq $json) { break }
  $q = ConvertFrom-Json $json
  if ($q.op -eq 'shell') {
    try { $r = @{ id = $q.id; ok = (Invoke-Shell $q.args) } } catch { $r = @{ id = $q.id; err = @{ code = 'failed'; msg = "$_" } } }
    [H]::Send((ConvertTo-Json $r -Compress -Depth 5))
  } else { [H]::Send([H]::Handle($json)) }
}
[Environment]::Exit(0)
