# One World

A two-player mod for GTA VI on the larp launcher. You and a friend see each
other in the same place: one of you is Jason, the other is Lucia.

Early version. It has not been tried between two PCs yet.

## What it does

- Shows your friend as the other main character, with their real movement.
- The host decides who plays whom. When the host switches, the guest is moved
  to the other character.
- The guest gets the host's time of day.
- Straight from PC to PC, encrypted with a key only you two have.

Not in it yet: cars, people, traffic, police, weather, doors, damage, missions.

## Install

1. Close larp.
2. Put [`one-world.dll`](download/one-world.dll) into larp's `mods` folder.
3. Put `one-world-link.txt` next to it. The host makes it and sends the guest
   theirs privately: **never post it, the key is in it.** See
   `one-world-link.example.txt`.
4. Write the other PC's internet address after `friend`.
5. Start larp and load a copy of a save where you can switch characters freely.

**F6** turns it on or off, on both PCs. **F7** takes you to your friend.
`one-world.log` in the `mods` folder says what is wrong if it doesn't work.

A new key, in PowerShell:

```powershell
$b = New-Object byte[] 32; [Security.Cryptography.RandomNumberGenerator]::Create().GetBytes($b); -join ($b | % { $_.ToString('x2') })
```

## Build

`cargo build --release`, then rename `one_world.dll` to `one-world.dll`.
`tests/real_code.rs` needs `POSE_TEST_IMAGE`, larp's image of the game.

Only works with the one build of the game it was made for, and does nothing on others.
