# One World

A two-player mod for GTA VI on the larp launcher. You and a friend see each
other in the same place: one of you is Jason, the other is Lucia.

Early version. Two PCs have connected and seen each other, but the game crashed
once while doing so and shared cars are barely tried. Make a manual save first.

## What it does

- Shows your friend as the other main character, with their real movement.
- The host decides who plays whom. When the host switches, the guest is moved
  to the other character.
- The guest gets the host's time of day and newest save.
- Straight from PC to PC, encrypted with a key only you two have.
- Shows the car your friend drives, with its colours, wheels, steering and doors,
  and you can ride along in it.
- Shows what your friend wears, also after they change.
- Shows what your friend holds, carries or drops. Either of you can pick up what the
  other one put down.
- When the story keeps a character to itself, your friend gets a body of their own
  until that character is free. Changing plays the game's own effect.

- Same people, traffic and police for both, with clothes, cars, doors, lights, horns and
  radio. The host's game decides about them, except for people close to the guest: those
  run in the guest's game, and the host sees what they do there.
- The same traffic lights, and the same song on the same station.
- Hits, shots, explosions, fire, blood, breaking glass, wrecked cars and flat tyres.
  You can't hurt each other.
- You can ride a train together.
- Weather, slow motion, trains, and things that break or get pushed around.
- Story missions of the host: goals, markers, doors, music, talk with subtitles and
  cutscenes show on the guest's side too. The host's game runs the mission.
- When a mission wants the guest in a car, they are told to get in, and are put in the
  right seat if they stand at it for a few seconds. Weapons a mission hands the partner
  go to the guest.
- Each of you has your own wanted stars. Only what you do together, or right next to each
  other, gives them to both.
- Bank money (BucketMe) is shared: what the guest earns or spends there counts for the
  host too. Cash in the pocket is each character's own.

**Most of it was only checked without the game running.** Tried in the real game, with two
copies on one PC: connecting, seeing each other move, clothes, time of day, and the host's
people and cars. Not tried there: driving together, weapons, stars and missions. Expect
crashes, and try it outside a mission first.

New in 0.17.33. Both players should update; 0.17.32 and 0.17.33 do connect to each other, but each
fix only works on the PC that has it. When both of you are the same character, the guest now
really becomes the other one in their own game, also while the story still has that one locked.
It happens by itself once the guest has stood or walked around for a few seconds, and not in a
car, a cutscene or a mission. When the host changes, the guest changes back. If it fails twice,
the guest stays who they are and only looks like the other one. The guest can switch it off: F4,
"Be the other one when we are the same". It needs the host's save, see "Saves" below. On the
host's screen a guest with a man's body moves again instead of standing stiff, and one crash of
the guest's game with guns is guarded against. None of it has been tried in the game yet.

New in 0.17.32. **Both players have to update: it does not connect to any older version.** The
guest sees the host's explosions at their full size; before, they were tiny. A rocket is fired
once more in the other game, so it should have flame, smoke and sound instead of being a bare
thing in the air. Your friend should not stand there half dressed for a minute any more after
changing clothes, and a look from the street that does not fit your body is taken off again.
When the host plays Lucia while Jason is still locked, the host now sees the guest as Jason, or
as whoever the guest chose in the F4 menu, and not as a second Lucia. On the guest's own screen
they stay Lucia. Nobody is picked from the street for the guest any more. None of it has been
tried in the game yet.

New in 0.17.31. Noclip in the test menu (F4) no longer crashes the game. It did so in 0.17.30 and
before, and most likely also made the game hang minutes later. Both players should update;
0.17.30 and 0.17.31 do connect to each other. The host's log now says when somebody with an old
version tries to join. The fix has not been tried in the game yet.

New in 0.17.30. **Both players have to update: it does not connect to any older version.** The
game no longer crashes when somebody nearby fires a gun with a silencer; that could happen to
either player. Cars on the street are there for the guest much earlier: up to 300 m around both
players instead of 120, farther ahead when driving fast, and up to 84 instead of 60. The host
sees more of the people and cars that only the guest's game has, also empty cars that a menu or
a script puts down there. If the game hangs, the log now says where. None of it has been tried by
two players yet.

New in 0.17.29. The guest's game no longer crashes when a script of the host's game plays a sound
nearby, like an alarm. It did so every time, often seconds after the two met. The guest needs this
version, the host should update too. 0.17.28 and 0.17.29 do connect to each other. The fix has not
been tried by two players yet.

New in 0.17.28. **Both players have to update: 0.17.26 and 0.17.27 do not work.** They turn
themselves off about a minute after the game starts. larp changes a few of the game's
instructions while it loads the game, and the mod took that for an unknown version of the game.
0.17.28 knows the change. On the host's PC it has been seen to start and stay on. Everything new
in 0.17.26 and 0.17.27 is in it and still has to be tried by two players.

New in 0.17.27. **Both players have to update: it does not connect to any older version.** None
of it has been tried in the real game yet. Make a manual save first.

- One street for both: while the two are together, the guest's game no longer makes people and
  cars of its own to fill the street. Shops, missions and scripts still make theirs.
- The guest sees up to 60 people and 60 cars of the host's, instead of 40 each.
- People from the host's game stay where the host has them. They made small moves of their own
  on the guest's screen before.
- The pause menu and the map no longer stop the world while the two are together. Whoever has
  one open stands still, or their car rolls to a stop, and nothing hurts them. The game still
  stops while it loads, in a cutscene, while falling or on a parachute, for whoever flies a plane
  or helicopter, and in photo mode.
- Shots are meant to hit a body where it is seen, also when it crouches or leans out. The log
  line `hit shapes:` says whether the game goes along.

New in 0.17.26. **Both players have to update: it does not connect to any older version.** None
of it has been tried in the real game yet. Make a manual save first.

- The guest can pick up crates and loot a mission puts into the world. The host's character then
  gets the host's one, so that the mission counts it.
- Reloading and the click of an empty gun are heard by both.
- Taser, gas, fire extinguisher, petrol and sticky charges show in both games. A charge on a car
  stays on that car.
- Police and others who aim at the guest are seen aiming at them in the guest's game.
- Guns and ammo of dead people can be picked up by the guest too.
- The engines of the nearest street cars sound the same in both games, and their windows are
  equally far down. A window that was rolled down no longer counts as broken.
- The guest's game plays the host's cutscenes itself, in step with the host's. The first seconds
  show the host's camera while the scene loads, and so does every scene the guest's game can't
  play. If the game crashes in a scene, it is not played there again. An empty file
  `one-world-camera-only.txt` in the `mods` folder of the guest turns it off.
- A thing the guest's game could not make at first, because it was still loading, is tried again.
- A short hang of one game no longer makes the other one show everything late.
- Cars can have up to 512 parts from a shop, instead of 128.

Not there yet: an arrest of the guest, weapons on cars, and steps of a mission where only the
host can press the button.

New in 0.17.24. The game no longer crashes when your friend takes a car off the street. 0.17.23
did that, so both players should update. The two versions do connect to each other. The fix has
not been tried by two players yet.

New in 0.17.23. **Both players have to update: it does not connect to any older version.** It
holds everything since 0.17.20. None of it has been tried in the real game yet. Make a manual
save first, and don't let your friend drive a car you paid upgrades for until you have seen that
it keeps them on another one.

Cars:

- Getting into a car shows on the other screen, with the door. Taking one from its driver no
  longer jumps.
- A car is locked, or needs its wires, in both games or in neither. Driving each other's car is
  no theft.
- You hear the engine of your friend's car as they drive it, also as a passenger.
- Engine damage counted five times too much in the other game. Brake lights stay on, and lights
  outside are not taken for the one inside.
- New paint and parts from a shop show on the other screen. Car alarms wail in both games.

Guns:

- Silenced shots are silent for both. Shots flash at the gun. Attachments and the light on a gun
  show on the other screen.

Missions and cutscenes:

- The guest gets the camera of the host's cutscenes. The scene itself runs in the guest's game
  since 0.17.26.
- Crates, barriers and other things a mission puts into the world are there for the guest. The
  guest can pick them up since 0.17.26.
- Alarms and machines that the host's scripts let sound, such as in a bank, sound for the guest.

People and the world:

- Phones, cups and bags in people's hands, and the parachute of your friend.
- Fire on the ground burns in both games.
- Rain, wind, waves, wet ground and the date are the host's.
- Next to your friend's name it says when they are paused, in the map, taking a photo or loading.
- Your friend's own marker shows on your map.

Network:

- Less is sent and it arrives sooner. A lost message holds up only itself, and cars are shown
  where they are now. If that looks wrong, an empty file `one-world-late-cars.txt` in the `mods`
  folder of that PC turns it off.
- What is sent is read back first: one wrong number no longer costs the whole message.
- The counting of the game's functions is off. An empty file `one-world-code-log.txt` turns it
  on; `one-world-no-code-log.txt` means nothing any more.

New in 0.17.20. Both players have to update: it does not connect to 0.17.18 or older. None of it
has been tried in the real game yet:

- One clerk in a shop for both of you. The guest's own clerk now does what the host's does,
  so the guest can still buy things and open the shop, in there together or alone.
- A robbery that one of you begins counts in the other game too, also when the guest is the
  first to aim at the clerk, or when one of you waits outside.
- Swinging doors move smoothly on the other screen and end up as far open as they are for the
  one who pushed them.
- Shots are numbered, answered and sent again when they get lost, and shown once.
- One game at a time runs a pedestrian who fights or flees, and they move more smoothly in the
  other one.
- Only a real mission counts as one. Missions that were only offered on the map did too.
- The logs say how long things wait, how long they are on the way, and what was refused and why.
- Not solved yet: during a mission of the host, the guest can't buy from a clerk whose shop
  can't be robbed, such as a clothes shop. Whether both can empty the till is not known.

New in 0.17.18. Both players should update. This diagnostic build still needs a two-PC play session.

- Search both logs for `sense ` to compare what the same pedestrian sees and hears
  from each player. Check `ai_here=true` on the PC controlling that pedestrian.
  The logs also track ownership changes, player actions and shot delivery.
  This helps investigate missed reactions. It does not fix NPC perception.
- Since 0.17.13, passenger entry and exit, vehicle doors and fires, and the way
  scripted characters appear on the guest's PC have also changed.
- [Two-player test guide](download/Perception-guide.txt)

New in 0.17.13. Both players should update. These changes still need a two-PC play session.

- The guest requests the cutscene camera while the game accepts new cameras. Item and
  carry setup waits until the scene ends and the game can register the items.
- A failed carry or pickup call is stopped after its first fault. Under memory pressure,
  new background people, cars and objects may appear more slowly.
- Tap or hold the entry button to ride with a friend. F8 still requests a passenger seat.
  Use Take friend's car in the F4 menu for an intentional takeover.
- When the guest takes an NPC's car, the host gives the game time to play the entry
  animation. If the game repeatedly refuses or stalls, the host can still correct the
  position after the guest is seated.
- Some crashes involving the game's frame allocator remain under investigation.

New in 0.17.10. None of it has been tried in the game yet:

- Only a real mission of the host counts as one. Events in the street and in shops did too, which
  kept wanted stars from being shared.
- Together in a shop the guest sees the host's clerk, in a mission or not.

New in 0.17.9. Both of you should update: with 0.17.8 the host's game can freeze when the guest
empties a safe. None of it has been tried in the game yet:

- The host's game no longer freezes when the guest empties a safe.
- A locked door that one of you breaks open is open for the other one too.
- Clerks show that they are scared when the guest aims at them.
- The guest's own clerks no longer come back for a moment in the middle of a robbery.
- A car of the other game that pushes you no longer throws you across the map.

New in 0.17.8:

- In a shop where you both are during a mission, the guest only sees the host's clerks and
  customers. Before, the guest's game had its own in the same place, and those caught the aim
  and the bullets.
- When the guest aims at somebody in a shop, the people around get scared or run at once.
- The camera of a cutscene should show for the guest. If it does not, the log says why.
- Close views, and cameras that stand still for long, are no longer sent as cutscenes.
- The name above your friend's head is gone. "My name" in **F4** is still the name at your
  health bar.

New in 0.17.7:

- Clerks put up their hands when the guest aims at them, also in a mission, and people who
  gave up stay scared.
- What one of you takes out of a case, a till or a safe is gone for the other one too, also
  in a mission. Only the one who takes it gets it. F4, Shared tills and loot, has to be on.
- Two crashes and a freeze in the guest's game are fixed.
- No more "Player left your session" while your friend only pauses.

New in 0.17.6 (0.17.4 and 0.17.5 were never published). None of it has been tried in the
real game yet:

- The guest takes cars from people in the street with the game's own animations.
- As a passenger the controls are the game's own. Groans and screams are heard in both games.
- A lift truck keeps its lift where it was left, and a tow hook holds the same car for both.
- When you meet or part, the people and cars around the guest are no longer deleted.
- Somebody the guest holds is not taken away because the host looks or aims at them.
- Bodies that were searched are searched for both, in missions too.
- Robberies outside missions: the host's clerk puts their hands up when the guest robs theirs,
  a smashed display case is smashed for both, and up to eight tills of a shop are shared. What
  lies in a case or a safe can still be taken by both.
- Things on tables can be taken by the guest. Not finished.
- Less work for the mod indoors.
- The logs say why a cutscene's camera does or does not show for the guest, how long each part
  of the mod takes, and what happens in grabs and robberies.

New in 0.17.3:

- Your friend's car near you is a real one now: it drives with the speed, spin and weight of the
  real car, and a crash pushes both cars, in both games.
- Towing works both ways, also with somebody sitting in the towed car, and so do trailers.
- Riding along at high speed no longer stutters.
- Light poles and signs break off in both games.
- Punches and cars make the other player react. You still can't hurt each other.
- Dents on your friend's car, and the radio station of a car you share, follow.
- Things that fall from somebody who dies are there for both.
- The logs say much more: where both of you are, every difference between the two games, and
  which functions of the game ran and how often. The guest's log goes to the host while you
  play, as before; **F4** switches that off.

If the game closes at the start with this version, put an empty file
`one-world-no-code-log.txt` into the `mods` folder: it turns the counting of functions off. An
empty file `one-world-placed-cars.txt` brings back the old way your friend's car is shown.

It connects to 0.17.0 and later, but both of you need 0.17.10 for the new things. Not
tried in the real game yet.

New in 0.17.2:

- Pick your own name: **F4**, "My name". Your friend sees it at your health bar.
- A car from the other game pushes you away instead of going through you. It doesn't hurt yet.
- The guest can take cars from the street with a normal press of **E** or **Y**: the driver is
  pulled out in both games.
- The log says why a car can't be dented, and small things that move by themselves no longer
  fill it.

It connects to 0.17.0 and 0.17.1, but both of you should update. Not tried in the real game yet.

New in 0.17.1:

- The game could stand still for good and close when the mod moved somebody whose pose the
  game never finished. The mod waits a tenth of a second at most now.
- Signs that don't come off their base at the first try are tried again for 20 seconds.
- Your friend's clothes are no longer put on anew every second when one piece comes and goes.
- The guest can switch on or off that their log goes to the host: **F4**, "Send my log to the
  host, to find bugs". A message at the start says when it is off.

It connects to 0.17.0, but both of you should update. Not tried in the real game yet.

New in 0.17.0:

- Your friend shows up even when the host's game is short of memory. Before, that could take
  minutes, because the mod ordered nothing while the game was waiting for room.
- One message that can't be read no longer stops everything else the friend does. It is
  left out, and the log says what it was.
- Cars the guest leaves somewhere stay there for both, with their damage: the last six,
  until the host closes the game. One that comes back gets its dents sooner.
- Bags in the boot of a car are shared: what one puts in, the other can take out. Guns in
  the boot, and what is in a bag dropped on the ground, are not. This changes real items,
  so try it with something cheap first.
- People on the street wear the same in both games more often: two whose clothes could not
  be read kept all others from being told.
- Signs the guest knocks over far away have fallen when the host gets there.
- Your friend's health bar no longer lies over your own when the game runs in a window.
- The host's log says whether the guest's log comes in or is switched off.

Both of you need 0.17.0, it doesn't connect to older versions. Not tried in the real game
yet: make a manual save first.

New in 0.16.5:

- Your friend's health is on your screen, under your own bars: their name, a heart and a
  bar as long as their strength makes it. It turns red when they get hit, and stays red
  when little is left. After the name it says if they are tired or hungry. For a name of
  your own choice put it in `one-world-friend-name.txt` in the `mods` folder; without it
  it says PLAYER 1 or PLAYER 2.
- A short press at your friend's car gets you in as a passenger and no longer steals it.
- Signs and the like fall when your friend's car runs them over on your screen.
- **The guest's log goes to the host's PC while you play**, over the same encrypted
  connection, so that what goes wrong can be seen in one place. It says where you are,
  what you drive, wear and do, the people and things around you, how smoothly the game runs
  and where it crashed. Internet addresses, names of Windows users and memory contents are
  left out. The game tells the guest that it is on. To switch it off, put an empty file
  `one-world-no-log.txt` in the guest's `mods` folder.
- Much more in the log, above all about how people in the street react to each of you.

Both of you should have 0.16.5. Not tried in the real game yet.

New in 0.16.1:

- While the story keeps the other main character to itself, the guest is a person from the
  street and not a second Jason or Lucia. **F4** changes who; that choice is kept on the
  guest's PC and comes back every time. When the other character is free, the guest is that
  character again, with their own look. It waits while a mission or a cutscene runs.

Only the guest needs it, it connects to 0.16.0. Not tried in the real game yet.

New in 0.16.0:

- The guest has things of their own, kept on their PC and not in the host's save: looks,
  clothes, cash, place, and guns with their parts and bullets, for Jason and Lucia apart.
  The first time they are what the host's save has. Guns in a car's boot are not kept.
- The guest can look like any person of the game: **F4**, test menu.
- Bodies one of you picks up and carries are carried in both games.
- Nobody is moved to the friend by itself any more. A dot with "friend" under it shows on
  the small and the big map where they are; **F7** and **F5** still take you there.
- Shop clerks no longer vanish and come back several times a second in the guest's game.
  That is the likely cause of a guest's game that hung in a gun store.
- If something the mod asks of the game crashes, that is given up and the game tries to go
  on. The log says `CAUGHT a crash`. Crashes of the game's own threads are not caught.
- Tyres stay on the wheels of a friend's car, a car the game could not make is tried again,
  a thrown knife falls off your friend after a while, and people keep their last known
  clothes when they can't be read.

Both of you need 0.16.0, it doesn't connect to older versions. Not tried in the real game
yet: make a manual save first.

New in 0.15.3:

- Fixed a crash that 0.15.2 brought: the game ended when the mod asked whom somebody near
  the guest is fighting. It hit the host, and could hit the guest too.

It connects to 0.15.2, but both of you should update.

New in 0.15.2:

- The guest's fists: people the guest punches, pushes or slaps are handed to the guest's
  game, so they react and fight back.
- People keep their weapon when they are handed over, and can use it against the guest.
  Police and people in missions still stay with the host's game.
- Clothes of your friend and of people on the street move with the body you see. Before,
  hems could be torn and a jacket could stay upright while its owner lay on the ground.
- Clothes that would not go on somebody are tried again after a while.

Both of you need 0.15.2, it doesn't connect to older versions. Not tried in the real game
yet: make a manual save first.

New in 0.15.0:

- Fixed a crash of the guest's game that came from how people were moved every frame.
- People on the street slide less: they are updated more often.
- The guest's shots do as much harm as the host's. Before, people took far too many.
- People who run from the guest are run by the guest's game, so they keep running.
- Blood: a hit bleeds in both games, on the same part of the body.
- Clothes of people and of your friend are no longer taken from the hidden body the mod
  moves around. Clothes of people on the guest's side hang a bit stiff.

Both of you need 0.15.0, it doesn't connect to older versions. It was made after a first
session on two PCs with 0.14.0, but none of it has been tried in the real game yet.
Greeting and dismissing people as the guest may still not work.

New in 0.14.0:

- The guest can start shops, activities, arcade games, stunt jumps and hold-ups in their
  own game. Random events belong to whoever starts them; close to the host they still
  start in the host's game.
- Shop clerks don't stand there twice. A till or a body one of you emptied is empty for
  both, and weapons of dead people lie there for both.
- Your friend's body counts as a real second player for the game: people notice both of
  you, and your friend can have police stars of their own in the host's game. This pauses
  during missions, scenes and character changes.
- Five new switches in the **F4** menu, one for each of these. If the game crashes, try
  turning off "Friend counts as a real player" first.

It doesn't connect to older versions, and the second player can crash the game. Copy your save files somewhere safe
first: what a save made meanwhile looks like is not known. The same goes for an arrest of
your friend's body.

New in 0.13.0:

- People on the street are shared out between both games. Whoever is close to the guest, or
  whom the guest looks at or aims at, runs in the guest's game for as long as that lasts. So
  they notice the guest, talk, get scared, fight back and can be robbed, and the host sees
  it. They go back when things calm down, or when the host turns to them.
- The guest's shots and punches count. Before, the mod missed them and only falls, cars and
  the like got through.
- A gun one of you drops can be picked up by the other, with its bullets and parts.
- Gangs and others treat the friend like the host's own player.

Police, animals, people with a gun in their hand, shop clerks and everybody in a mission
stay with the host's game, and in 0.13.0 the guest could not rob shops alone. Not tried in the real game yet: make a manual save first.

New in 0.12.0:

This version was only checked offline.

- Use the game's usual controls to focus on a pedestrian. The guest's game
  can run that person's response locally while the host receives the focus
  and speech events. Try greetings and hold-ups in free roam. Native prompts,
  voice playback and robbery payouts still need testing on two PCs.
- Guest hits can reach the host's damage handler. Players get priority over
  older traffic updates when taking a vehicle. Holding E or controller Y
  during entry assists with an occupied street car.
- A trailer already hitched by the guest reports its position to the host.
  This does not force a hitch or spawn a missing trailer.
- Both PCs simulate knocked-down poles locally. They may land differently.
  The other PC's final position is a fallback if the prop fails to fall.
- Clothing that stretches too far follows the local body instead. Switching
  characters also clears stale outfit data.

New in 0.11.2:

- The game no longer crashes when a sign or something like it is knocked over while the
  game is already removing it.
- Shirts and other clothes stay on people who lie or lean. The game left out some of their
  bones, so shirts stood upright next to the body.

It connects to 0.11.1, but the clothes are only right when both of you have 0.11.2. Not
tried in the real game yet.

New in 0.11.1:

- Dents: a car is made like your friend's once, then only new dents are put on it. 0.11.0
  did it again several times a second for as long as the car was there.
- A guard against the crash after a tyre was shot or a car lost parts.
- With many things around, the mod told of damage to cars that had none.
- The mod uses fewer of the game's object handles.
- Your friend's shirt, scarf and hair move the way they do in their game, matched piece by
  piece. Before, a shirt's back and the ends of a scarf stayed upright when they leaned.

0.11.1 does not connect to 0.11.0 or older, so both of you have to update. Not tried in the
real game yet.

New in 0.11.0:

- Getting into your friend's car and pulling them out play the game's own animation.
- Bumpers, doors, bonnets and wheels that come off a car are off in both games.
- Tyre smoke and skid marks of your friend's car.
- Signs, lamps, fences, bins and other things that can be knocked over or broken fall in
  both games.
- Paint on guns, and guns carried on the hip or back.
- Each character's cash is kept in the host's save, so the guest's is not lost when they
  join again. It stays each player's own.

0.11.0 doesn't connect to 0.10.1 or older.

New in 0.10.1:

- The dents of a friend's car were put on without waiting for the game's physics, which
  could crash the game. Works together with 0.10.0, but both should update.

New in 0.10.0:

- Your friend's car: a short press of **E** (**Y** on an Xbox controller) at any door gets
  you in as a passenger, holding it takes the car from them.
- After a death the game could end itself in the loading screen. It gets more time now.

New in 0.9.0:

- A chat: **T** opens it, **Enter** sends, **Esc** closes. The game gets no input while it is
  open.
- Dents in cars, also those that were there before you connected.
- Hair and loose clothes move as on the other PC.
- Fixed: the host's mod turned itself off after a while. 0.8.0 has it, so update.
- Your friend no longer jumps into another pose when a game hangs for a moment.
- A notice when your friend joins or leaves, a test menu on **F4** with noclip in it, and
  getting into your friend's car with the game's own key.

The car keys, the loading fix, dents and hair have not been tried in the real game yet.

Known: news, adverts and DJ talk on the radio can differ.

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

To update, close larp and run the same command again; the link file stays.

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
- To check: after larp starts, `mods\one-world.log` says `one world 0.17.33`, then
  `ready, guest`, and `the friend is there` once both are connected.
- If Windows asks about the network, the user should allow larp. The host's router has to
  forward the UDP port in the link file; the guest's router needs nothing.
- To remove it: close larp and delete `one-world.dll` from `mods`. A guest should read
  "Saves" below first. `one-world-me.txt` there holds the guest's own things.

It turns itself on when both are in the game. A guest who played before is put back where
they were the last time.
**F6** turns it on or off, **F7** takes you to your friend, **F8** requests a passenger
seat. A tap or hold of the normal entry button also rides along. To take the wheel
from a friend, use **Take friend's car** in the F4 menu. **F5** is for the host only and brings the friend over.
**F4** opens the test menu, **T** the chat. While the chat is open, and only then, the mod
reads the keyboard with a Windows hook to keep the keys from the game.
`one-world.log` in the `mods` folder says what is wrong if it doesn't work. After a
crash, a line with `TROUBLE` in it says where: the log of the start
before is kept as `one-world-before.log`.

## Saves

The guest plays on the host's newest save, which comes by itself while the
guest's larp starts. The guest's own saves are kept in `saves-own`, in larp's data
folder. To get them back, also before removing the mod: add the line `saves own`
to `one-world-link.txt` and start larp once.

If the guest was made the other character while the story had that one locked, the copy of the
host's save goes back to how it was before that the next time the guest starts larp. The guest's
own saves and the host's are not touched by it.

A new key, in PowerShell:

```powershell
$b = New-Object byte[] 32; [Security.Cryptography.RandomNumberGenerator]::Create().GetBytes($b); -join ($b | % { $_.ToString('x2') })
```

## Build

`cargo build --release`, then rename `one_world.dll` to `one-world.dll`.
`src/hook_places.rs` here is a short stand-in: a DLL you build yourself counts next to nothing
of what the game runs, everything else is the same.
`tests/real_code.rs` needs `POSE_TEST_IMAGE`, larp's image of the game.

Only works with the one build of the game it was made for, and does nothing on others.
