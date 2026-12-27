# Checks helper.cs on Windows without RDP: compiles it like helper.ps1 does, then reads and drives a small test window.
$ErrorActionPreference = 'Stop'
$src = Join-Path $PSScriptRoot '..\helper'
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, WindowsBase, System.Web.Extensions, System.Windows.Forms
$refs = 'UIAutomationClient', 'UIAutomationTypes', 'WindowsBase', 'System.Web.Extensions', 'System.Windows.Forms' | ForEach-Object {
  $n = $_; ([AppDomain]::CurrentDomain.GetAssemblies() | Where-Object { $_.GetName().Name -eq $n }).Location }
Add-Type -ReferencedAssemblies $refs -TypeDefinition ([IO.File]::ReadAllText("$src\helper.cs"))
$tokens = $null; $errors = $null
[void][Management.Automation.Language.Parser]::ParseFile((Resolve-Path "$src\helper.ps1"), [ref]$tokens, [ref]$errors)
if ($errors) { throw "helper.ps1: $errors" }

$script:bad = 0
function Check($name, $ok, $detail) { if ($ok) { "PASS $name" } else { $script:bad++; "FAIL $name $detail" } }
function Call($op, $a) { [H]::Handle((@{ id = 1; op = $op; args = $a } | ConvertTo-Json -Compress -Depth 5)) | ConvertFrom-Json }
$form = @'
Add-Type -AssemblyName System.Windows.Forms
$f = New-Object Windows.Forms.Form; $f.Text = 'rdpmcp helper test'; $y = 10
foreach ($d in @(@('TextBox','Name box',''), @('TextBox','Secret box','hunter2'), @('CheckBox','Option',''), @('Button','Press me',''))) {
  $c = New-Object "Windows.Forms.$($d[0])"; $c.Top = $y; $c.Width = 200; $c.AccessibleName = $d[1]
  if ($d[0] -eq 'TextBox') { $c.Text = $d[2]; $c.UseSystemPasswordChar = $d[1] -eq 'Secret box' } else { $c.Text = $d[1] }
  if ($d[0] -eq 'Button') { $c.Add_Click({ $f.Text = 'rdpmcp helper pressed' }) }
  $f.Controls.Add($c); $y += 40
}
[void]$f.ShowDialog()
'@
$enc = [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($form))
$p = Start-Process powershell -PassThru -ArgumentList "-NoProfile -EncodedCommand $enc"
try {
  $w = $null
  for ($i = 0; $i -lt 60 -and -not $w; $i++) { Start-Sleep -Milliseconds 250; $w = (Call win @{ op = 'list' }).ok.list | Where-Object { $_.title -eq 'rdpmcp helper test' } }
  Check 'window listed' $w
  if ($w) {
    function Snap { (Call snap @{ scope = $w.ref; text = $true }).ok.wins[0].n }
    function Node($name, $role) { Snap | Where-Object { $_.n -eq $name -and $_.r -eq $role } | Select-Object -First 1 }
    $all = Snap | ConvertTo-Json -Compress -Depth 5
    Check 'password hidden' ($all -match '\*\*\*' -and $all -notmatch 'hunter2') $all
    $r = Call do @{ do = 'set'; ref = "e$((Node 'Name box' 'edit').id)"; value = 'abc' }
    Check 'set value' ((Node 'Name box' 'edit').v -eq 'abc') ($r | ConvertTo-Json -Compress -Depth 5)
    $r = (Call rect @{ ref = "e$((Node 'Name box' 'edit').id)" }).ok.rect
    Check 'element position' ($r.Count -eq 4 -and $r[2] -ge 190 -and $r[2] -le 420) "$r"
    $before = "$((Node 'Option' 'checkbox').s)"
    $r = Call do @{ do = 'toggle'; ref = "e$((Node 'Option' 'checkbox').id)" }
    Check 'toggle' ("$((Node 'Option' 'checkbox').s)" -ne $before) ($r | ConvertTo-Json -Compress -Depth 5)
    $r = Call do @{ do = 'invoke'; ref = "e$((Node 'Press me' 'button').id)" }; Start-Sleep -Milliseconds 300
    Check 'invoke' ((Call win @{ op = 'list' }).ok.list | Where-Object { $_.title -eq 'rdpmcp helper pressed' }) ($r | ConvertTo-Json -Compress -Depth 5)
  }
  $r = Call do @{ do = 'invoke'; ref = 'e999999' }
  Check 'unknown id refused' ($r.err.code -eq 'stale_ref') ($r | ConvertTo-Json -Compress -Depth 5)
} finally { Stop-Process -Id $p.Id -ErrorAction SilentlyContinue }
"$script:bad failed"; exit $script:bad
