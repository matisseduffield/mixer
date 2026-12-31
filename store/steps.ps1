# What only this app has, for try.ps1. $theirs is the folder of the copy from GitHub, and $own the one that belongs to the package.
# The machine has no sound card, so the popup has little to show.

function First { }

function Before { Set-Content "$theirs\mixer.json" '{}' -NoNewline }

function OpenSettings {
    Menu
    Photo '3 menu'
    Check 'opens the settings' (Press 'Settings')
}

function Change { }

function After { }
