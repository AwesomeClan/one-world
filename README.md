# One World

A two-player mod for GTA VI on the larp launcher. You and a friend see each
other in the same place: one of you is Jason, the other is Lucia.

Early version. It has not been tried between two PCs yet.

## What it does

- Shows your friend as the other main character, with their real movement.
- The host decides who plays whom. When the host switches, the guest is moved
  to the other character.
- The guest gets the host's time of day and newest save.
- Straight from PC to PC, encrypted with a key only you two have.

Not in it yet: cars, people, traffic, police, weather, doors, damage, missions.

## Install

1. Put [`one-world.dll`](download/one-world.dll), [`install.ps1`](download/install.ps1) and [`Install.cmd`](download/Install.cmd) in one folder.
2. Put your `one-world-link.txt` there too, or leave it in Downloads. The host
   makes it and sends the guest theirs privately: **never post it, the key is in
   it.** See `one-world-link.example.txt`.
3. Close larp and start `Install.cmd`.
4. The host starts larp first, then the guest. Both load the save.

It turns itself on when both are in the game and takes the guest to the host.
**F6** turns it on or off, **F7** takes you to your friend.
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
