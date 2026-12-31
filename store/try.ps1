# Installs the package on a Windows that's thrown away afterwards, as GitHub's are, and looks at what happens. Never on a real PC:
# it trusts a made-up signer.
param([Parameter(Mandatory)] [string] $Out, [Parameter(Mandatory)] [string] $Tester)
$ErrorActionPreference = 'Stop'
if (-not $env:CI) { throw 'Only for a machine that is thrown away' }
$who = Get-Content "$PSScriptRoot\identity.json" -Raw | ConvertFrom-Json
$seen = New-Item "$Out\seen" -ItemType Directory -Force
$wrong = @()
function Check($what, $good) { Write-Host "$(if ($good) { 'ok   ' } else { 'WRONG' }) $what"; if (-not $good) { $script:wrong += $what } }

$signed = & "$PSScriptRoot\sign.ps1" -Out $Out

$program = $who.Name
# For steps.ps1 to change: what the page with "Start with Windows" is called, and whether the app keeps something that stays once it's gone.
$general = 'General'
$keeps = $false
. "$PSScriptRoot\steps.ps1"

Add-Type -AssemblyName System.Drawing, System.Windows.Forms, UIAutomationClient, UIAutomationTypes
function Photo($name) {
    $all = [Windows.Forms.SystemInformation]::VirtualScreen
    $picture = [Drawing.Bitmap]::new($all.Width, $all.Height)
    [Drawing.Graphics]::FromImage($picture).CopyFromScreen($all.Location, [Drawing.Point]::Empty, $all.Size)
    $picture.Save("$($seen.FullName)\$name.png")
}
function Parts {
    $id = (Get-Process $program -ErrorAction Ignore).Id
    if (-not $id) { return }
    $mine = [Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::ProcessIdProperty, $id)
    [Windows.Automation.AutomationElement]::RootElement.FindAll('Descendants', $mine)
}
function Press($name) {
    for ($i = 0; $i -lt 20; $i++) {
        $part = Parts | Where-Object { $_.Current.Name -eq $name } | Select-Object -First 1
        if ($part) {
            $how = $null
            if ($part.TryGetCurrentPattern([Windows.Automation.InvokePattern]::Pattern, [ref]$how)) { $how.Invoke() }
            elseif ($part.TryGetCurrentPattern([Windows.Automation.TogglePattern]::Pattern, [ref]$how)) { $how.Toggle() }
            elseif ($part.TryGetCurrentPattern([Windows.Automation.SelectionItemPattern]::Pattern, [ref]$how)) { $how.Select() }
            else { break }
            Start-Sleep -Milliseconds 1200
            return $true
        }
        Start-Sleep -Milliseconds 300
    }
    Write-Host "    nothing to press called $name. There is: $((Parts | ForEach-Object { $_.Current.Name }) -join ', ')"
    $false
}

function Begin($wait) { Start-Process "shell:AppsFolder\$($app.PackageFamilyName)!$program"; Start-Sleep $wait }
function End { Start-Sleep 2; Get-Process $program -ErrorAction Ignore | Stop-Process -Force; Start-Sleep 1 }
function Install { Add-AppxPackage $signed; $script:app = Get-AppxPackage $who.Identity }
# As a right-click on the icon does.
Add-Type -Namespace Made -Name Up -MemberDefinition '[DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowW(string kind, string title); [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr window, uint message, IntPtr w, IntPtr l);'
function Menu { [Made.Up]::PostMessageW([Made.Up]::FindWindowW("${program}Tray", [NullString]::Value), 0x8001, [IntPtr]::Zero, [IntPtr]0x205) | Out-Null; Start-Sleep 1 }
function Letters($words) { [Windows.Forms.SendKeys]::SendWait($words); Start-Sleep 1 }
function Files($folder) { Get-ChildItem $folder -Recurse -File -ErrorAction Ignore | ForEach-Object { Write-Host "    $($_.FullName)  $($_.Length)" } }
function Away {
    Remove-AppxPackage $app.PackageFullName
    Start-Sleep 3
    Check 'goes when it is removed' (-not (Get-Process $program -ErrorAction Ignore) -and -not (Get-AppxPackage $who.Identity))
}

# On a PC that never had the app: Windows keeps its files in a place that belongs to the package.
Install
Check 'installed' ($null -ne $app)
$theirs = "$env:APPDATA\$program"
$own = "$env:LOCALAPPDATA\Packages\$($app.PackageFamilyName)\LocalCache\Roaming\$program"

# The part that talks to Windows about starting along, inside the package.
$said = "$($seen.FullName)\along.txt"
$old = "$env:LOCALAPPDATA\Left by another\old.txt", "$env:TEMP\Left by another\old.txt"
$old | ForEach-Object { New-Item $_ -Force -Value 'old' | Out-Null }
Invoke-CommandInDesktopPackage -PackageFamilyName $app.PackageFamilyName -AppId $program -Command (Resolve-Path $Tester).Path -Args "`"$said`" $program `"$($app.InstallLocation)\$program.exe`""
for ($i = 0; $i -lt 40 -and -not (Test-Path $said); $i++) { Start-Sleep -Milliseconds 500 }
Start-Sleep 1
Get-Content $said
$text = Get-Content $said -Raw
Check 'knows that it came from the Store' ($text -match 'from the Store: true')
Check 'shows its folder where others find it' ((Test-Path "$own\store.txt") -and $text.Contains("others find it: $own"))
Check 'was off at first' ($text -match 'at first: false')
Check 'can be switched on' ($text -match 'switched true: Ok\(\(\)\), and now true')
Check 'and off again' ($text -match 'switched false: Ok\(\(\)\), and now false')
$real = Get-Item 'HKCU:\Software\Made up' -ErrorAction Ignore
Check 'writes in the real registry' ($real -and $real.GetValue('A number') -eq -294967296 -and $real.GetValue('Some "words" 100%') -eq "K$([char]0xE4)the & Co" -and "$($real.GetValue('Bytes'))" -eq '3 0 255')
Check 'and takes out of it' ($real -and 'Goes again' -notin $real.GetValueNames() -and $text -match 'forgot: Some\(true\), and again None')
Check 'can make a folder that stays' (Test-Path "$env:APPDATA\Made up & 100% kept\here.txt")
Check 'can start another copy of itself' ($text -match 'another copy: Ok')
Check 'and remove what others left' (-not ($old | Where-Object { Test-Path $_ }))
if ($keeps) { Remove-Item $own -Recurse }

Begin 6
$running = Get-Process $program -ErrorAction Ignore
Check 'runs' ($null -ne $running)
if ($running) { Check 'from its package' ($running.Path -like '*WindowsApps*') }
Photo '1 first start'
$words = Parts | ForEach-Object { $_.Current.Name }
Check 'does not ask about new versions' ('Just tell me' -notin $words)
First
End
Files $own
Files $theirs
if ($keeps) { Check 'keeps its files where they stay' ((Test-Path "$theirs\*") -and -not (Test-Path "$own\*")) }
else { Check 'nothing outside its own place' (-not (Test-Path $theirs)) }
Away
if ($keeps) { Check 'and they are still there' (Test-Path "$theirs\*") }
else { Check 'and leaves nothing of its own' (-not (Test-Path $own)) }

# On one that has the copy from GitHub, with its settings and its switch for new versions on. That folder is used by both then.
New-Item $theirs -ItemType Directory -Force | Out-Null
Set-Content "$theirs\updates.json" '{"on": true, "looked": 0, "text": null, "not_now": null}' -NoNewline
Before
Install
Begin 6
Photo '2 popup'
OpenSettings
Check 'general page' (Press $general)
Check 'start with Windows can be pressed' (Press 'Start with Windows')
Photo '4 general'
Check 'about page' (Press 'About')
Photo '5 about'
$words = Parts | ForEach-Object { $_.Current.Name }
Check 'no switch for new versions' ($words -and 'Tell me about new versions' -notin $words)
Check 'nothing in the registry for starting along' ($null -eq (Get-ItemProperty HKCU:\Software\Microsoft\Windows\CurrentVersion\Run -ErrorAction Ignore).$program)
Change
End
Begin 4
Check 'runs again' ($null -ne (Get-Process $program -ErrorAction Ignore))
After
Photo '7 again'
Files $theirs
Files $own
Check 'their switch for new versions is as it was' ((Get-Content "$theirs\updates.json" -Raw) -match '"on": true')
Away
Check 'the files from before are still there' (Test-Path "$theirs\updates.json")
if ($wrong) { throw "Wrong: $($wrong -join '; ')" }
