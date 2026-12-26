# One World

A two-player mod for GTA VI on the larp launcher. You and a friend see each
other in the same place: one of you is Jason, the other is Lucia.

Early version. It has not been tried between two PCs yet, and shared cars have
not run in the game at all. Make a manual save first.

## What it does

- Shows your friend as the other main character, with their real movement.
- The host decides who plays whom. When the host switches, the guest is moved
  to the other character.
- The guest gets the host's time of day and newest save.
- Straight from PC to PC, encrypted with a key only you two have.
- Shows the car your friend drives, and you can ride along in it.

Not in it yet: car colours, people, traffic, police, weather, doors,
damage, missions.

## Install

You need Windows, larp (LarpMoreBetter) with a copy of the game that runs in it,
and the file `one-world-link.txt`. The host makes that file and sends it to the
guest privately. **Never post it or commit it, the key is in it.**

1. Save `one-world-link.txt` in Downloads.
2. Close larp and its launcher.
3. Run this in PowerShell:

```powershell
irm https://raw.githubusercontent.com/AwesomeClan/one-world/main/download/install.ps1 -OutFile "$env:TEMP\one-world-install.ps1"; powershell -NoProfile -ExecutionPolicy Bypass -File "$env:TEMP\one-world-install.ps1"
```

It finds larp, downloads the mod and puts both files in larp's `mods` folder.
Without PowerShell: put the files from [`download`](download) and your link file in one
folder and start `Install.cmd`.

Then the host starts larp first, and the guest after that. Both load the save.
Both need the same version of the mod.

### Installing with an AI assistant

Give it the link to this page. For the assistant:

- The installer is [`download/install.ps1`](download/install.ps1), about 100 lines. Read it first. It only writes to
  larp's `mods` folder and one temporary file, and needs no administrator rights.
- The user has `one-world-link.txt` from their friend and may attach it to the chat or
  paste its text. Save it unchanged as `one-world-link.txt` in their Downloads folder, or
  pass its path with `-Link`. If it is missing, ask for it; don't make one up.
- It holds a private key: don't repeat it in an answer and don't upload it.
- It has to say `role guest`. If it says `role host`, the friend sent their own file by
  mistake: ask for the guest one.
- Ask the user to save and close larp. Don't end it for them.
- Run the command above with `-Quiet` at the end, so that it never waits for an
  answer. Exit code 0 means installed; 1 means not, and it prints why.
- If needed, add `-Larp "folder with larp-launcher.exe"`, `-Link "path to
  one-world-link.txt"` or `-Friend "address:port"` of the host.
- To check: after larp starts, `mods\one-world.log` says `one world 0.4.0`, then
  `ready, guest`, and `the friend is there` once both are connected.
- If Windows asks about the network, the user should allow larp. The host's router has to
  forward the UDP port in the link file; the guest's router needs nothing.
- To remove it: close larp and delete `one-world.dll` from `mods`. A guest should read
  "Saves" below first.

It turns itself on when both are in the game and takes the guest to the host.
**F6** turns it on or off, **F7** takes you to your friend, **F8** gets you into
their car.
`one-world.log` in the `mods` folder says what is wrong if it doesn't work.

## Saves

The guest plays on the host's newest save, which comes by itself while the
guest's larp starts. The guest's own saves are kept in `saves-own`, in larp's data
folder. To get them back, also before removing the mod: add the line `saves own`
to `one-world-link.txt` and start larp once.

A new key, in PowerShell:

```powershell
$b = New-Object byte[] 32; [Security.Cryptography.RandomNumberGenerator]::Create().GetBytes($b); -join ($b | % { $_.ToString('x2') })
```

## Build

`cargo build --release`, then rename `one_world.dll` to `one-world.dll`.
`tests/real_code.rs` needs `POSE_TEST_IMAGE`, larp's image of the game.

Only works with the one build of the game it was made for, and does nothing on others.
