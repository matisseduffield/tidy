# What only this app has, for try.ps1. $theirs is the folder of the copy from GitHub, and $own the one that belongs to the package.
$general = 'Settings'
$run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion'

function First { }

function Before {
    Set-Content "$theirs\settings.json" '{"rest_days": 5}' -NoNewline
    if (-not (Test-Path "$run\Run")) { New-Item "$run\Run" | Out-Null }
    New-ItemProperty "$run\Run" -Name 'Made up' -Value "$env:SystemRoot\System32\charmap.exe" -Force | Out-Null
}

# Windows gives a Store app a registry of its own to write in, so this has to end up in the real one.
function OpenSettings {
    Check 'opens the startup page' (Press 'Startup')
    Start-Sleep 2
    $name = (Parts | Where-Object { $_.Current.Name -like '*Character Map*' -or $_.Current.Name -like 'charmap*' -or $_.Current.Name -eq 'Made up' } | Select-Object -First 1).Current.Name
    Check 'finds a program that starts with Windows' ($name -and (Press $name))
    Photo '3 startup'
    Check 'and turns it off' (Press 'Turn off')
    $state = (Get-ItemProperty "$run\Explorer\StartupApproved\Run" -ErrorAction Ignore).'Made up'
    Check 'where Windows sees it' ($state -and $state[0] -eq 3)
}

function Change { }

function After { Check 'a setting from before is kept' ((Get-Content "$theirs\settings.json" -Raw) -match '"rest_days": ?5') }
