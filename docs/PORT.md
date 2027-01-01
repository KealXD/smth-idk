# Port checklist: BRTHRHD Client (Qt) → Brthrhd --Reincarnated-- (OneClient base)

Source: `KealXD/fork-of-freesm-onecleint-idk-what-i-did` at `25b4a4413` (alpha1.12.6.0, build 68), i.e. everything in
`git diff dedc3969b..25b4a4413`. A box is ticked only when the feature works here and was checked.

## Accounts
- [ ] Ely.by sign-in (password + 2FA), refresh, skins, authlib-injector at launch — the party server needs it
- [ ] Microsoft and offline accounts keep working

## Party server (`brthrhd-party`, same server as the old client)
- [ ] Sign-in by challenge / join / verify, for Ely.by and Microsoft
- [ ] Friends: add by name, accept, decline, remove; online state
- [ ] Friend messages: history, unread, read, desktop notification
- [ ] Parties: invite, accept, decline, kick, leader, invite policy, leave, disband, chat
- [ ] Launch together (`PartyLaunch`): ask / automatic / notify
- [ ] Join a friend's server; share my server setting
- [ ] Share a LAN world: relay, direct LAN, UPnP, who may join
- [x] Presence from the game log
- [ ] Own server address, test button, connect automatically
- [ ] Launcher stays open while in a party

### Between versions

Checked on screen on 2027-01-01, Reincarnated on one side and BRTHRHD Client alpha1.12.6.0 on the other, against the
party server's own code:

| | old → new | new → old |
|---|---|---|
| Friend request and accepting it | | ✓ |
| Party invite and joining | ✓ | ✓ |
| Cosmetics in the lobby | ✓ | ✓ |
| Party chat | ✓ | ✓ |
| Private message | | ✓ |
| Handing over the lead | ✓ | ✓ |
| Kicking | ✓ | |
| Leaving, disbanding | ✓ | ✓ (leaving) |
| Starting a game together | ✓ | ✓ |
| Joining a world through the relay (3 MB there and back, intact) | ✓ | ✓ |

The old version up to alpha1.12.6.0 doesn't say that its player is in a game, so nobody can join them on a server;
alpha1.12.6.1 does.

People on the original OneClient can't be in these parties. OneClient's friends and parties live on Polyfrost's own
service, which knows nothing of this server, and the other way round.

## Cosmetics
- [ ] brthrhd-cosmetics mod put into Fabric instances at launch, with its config
- [ ] Cosmetics page: cyberware layout, figure, places, try-on, traits, afterimages, neural page with keys
- [ ] Own capes: editor, import, upload, edit, delete
- [ ] In-game changes come back to the launcher; running games refresh
- [ ] Game ticket for quickhacks; quickhack settings (key, seconds, HUD, sound, opt-out)
- [ ] "Last game" status

## Mods at launch
- [ ] V Config + libraries, misfit mods swapped or turned off, OneConfig replaced
- [ ] Emotecraft + starter wheel
- [ ] Optimise (performance set) and Extras (mod set) with the dependency planner

## Extras / premium
- [ ] Badges on/off, star or V, ring of stars, activation code
- [ ] Name colours: solid, gradient, rainbow, moving, presets, live preview

## Lobby
- [ ] Party stage: characters, name tags, crown, ragdoll pick-up/throw, cosmetics worn, camera
- [ ] Five painted sceneries + blocky landscape, image, latest screenshot, solid colour, darken, blur
- [ ] Play asks which instance; or launches the selected one; own button text
- [ ] Quick Play servers: favourites and recent
- [ ] Lobby options (what is shown, theme presets, import/export)

## Look and start-up
- [ ] Client look: standard / Tungsten / Platinum (logo, colours, window icon)

## Game performance
- [ ] Tuned Java flags (auto / ZGC / G1), pre-touch, game priority, GameMode
- [ ] Graphics check (software rendering, laptop GPU)

## Client
- [ ] Own update feed, version scheme, desktop notifications
- [ ] "Alternate Version" settings tab: use the old BRTHRHD Client
- [ ] No OneClient/Polyfrost names, logos or art; no reports to their servers; GPL notices kept
