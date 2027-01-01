# Port checklist: BRTHRHD Client (Qt) → Brthrhd --Reincarnated-- (OneClient base)

Source: `KealXD/fork-of-freesm-onecleint-idk-what-i-did` at `25b4a4413` (alpha1.12.6.0, build 68), i.e. everything in
`git diff dedc3969b..25b4a4413`. A box is ticked only when the feature works here and was checked. What the features do is in
[FEATURES.md](FEATURES.md).

## Accounts
- [ ] Ely.by sign-in (password + 2FA), refresh, skins, authlib-injector at launch — the party server needs it. Everything is
      there and tested against a stand-in; nobody has signed in with a real account yet
- [ ] Microsoft accounts: OneClient's own code, and the wardrobe was tried with a stand-in for Mojang's servers; not yet with a
      real account
- [x] Offline accounts

## Party server (`brthrhd-party`, same server as the old client)
- [x] Sign-in by challenge / join / verify, for Ely.by and Microsoft
- [x] Friends: add by name, accept, decline, remove; online state
- [x] Friend messages: history, unread, read, desktop notification
- [x] Parties: invite, accept, decline, kick, leader, invite policy, leave, disband, chat
- [x] Launch together (`PartyLaunch`): ask / automatic / notify (two real games: a fresh install downloads its bundle and ends
      up on the leader's server)
- [x] Join a friend's server; share my server setting
- [x] Share a LAN world: relay, direct LAN, who may join
- [ ] UPnP: ported with its tests, but there was no router here to try it on
- [x] Presence from the game log
- [x] Own server address, test button, connect automatically
- [x] Launcher stays open while in a party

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
service, which knows nothing of this server, and the other way round; its terms of use (version 2, section 8b) don't let other
launchers use it without written permission. In game they do meet: the bundles come with Poly+, unchanged, and with it
OneClient's own friends, chat, parties and hosted worlds (Shift+K, Microsoft account). That route is OneClient's own, and couldn't
be tried here for want of a Microsoft account.

## Cosmetics
- [x] brthrhd-cosmetics mod put into Fabric instances at launch, with its config
- [x] Cosmetics page: cyberware layout, figure, places, try-on, traits, afterimages, neural page with keys
- [x] Own capes: editor, import, upload, edit, delete
- [x] In-game changes come back to the launcher; running games refresh
- [x] Game ticket for quickhacks; quickhack settings (key, seconds, HUD, sound, opt-out). The key is J, not H: the bundles' Hotwire has H
- [x] "Last game" status

## Mods at launch
- [x] V Config + libraries, misfit mods swapped or turned off, OneConfig replaced
- [x] Emotecraft + starter wheel
- [x] Optimise (performance set) and Extras (mod set) with the dependency planner

## Extras / premium
- [x] Badges on/off, star or V, ring of stars, activation code
- [x] Name colours: solid, gradient, rainbow, moving, presets, live preview

## Lobby
- [x] Party stage: characters, name tags, crown, ragdoll pick-up/throw, cosmetics worn, camera
- [x] Five painted sceneries + blocky landscape, image, latest screenshot, solid colour, darken, blur
- [x] Play asks which instance; or launches the selected one; own button text
- [x] Quick Play servers: favourites and recent
- [x] Lobby options (what is shown); the theme presets are themes now, and importing and exporting is OneClient's

## Look and start-up
- [x] Client look: standard / Tungsten / Platinum (logo, colours, window icon)
- [x] No loading screens: the old start-up and launch sequences were left out on purpose

## Game performance
- [x] Tuned Java flags (auto / ZGC / G1), pre-touch, game priority, GameMode
- [x] Graphics check (software rendering, laptop GPU)

## Client
- [x] Own update feed, version scheme, desktop notifications
- [x] "Alternate Version" settings tab: use the old BRTHRHD Client
- [x] No OneClient/Polyfrost names, logos or art; no reports to their servers; GPL notices kept
