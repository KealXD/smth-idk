# What Brthrhd --Reincarnated-- adds to OneClient

## The lobby

Home is a lobby, before the game is even running:

- **Your character in 3D**, in your account's skin and with your cosmetics on. Drag the empty stage to turn it.
- **Play** asks what to play, with search, groups and your servers. You can pick a server to join right away, and, if you
  lead a party, bring your party along. *Settings → Look & Lobby → Ask which instance to play* switches the question off.
- **Quick Play**: your favourite servers and the ones you played on last, one click away.
- **Selected instance** with version, loader and play time, and *Change*, *Edit*, *Folder* and *Optimise* beside it.

*Settings → Look & Lobby* changes what is shown and where, what the play button says, and what is behind it all: blocky hills
in your accent colour, one of five painted scenes (sunset, night, cherry grove, Nether, the End), the instance's art, its latest
screenshot, any picture, or one colour, each (except the art) with adjustable fading and blur. What's written on the background
turns light or dark so that it can be read.

**Looks**: Standard, Tungsten and Platinum change the colours, the emblem, the name and the lobby. They are themes too, next to
Midnight, Daylight, Ely, Nether, Ocean, Glass and Minimal under *Settings → Appearance*, where themes can be made, imported and
exported.

There are no loading screens: the launcher opens on the lobby, and a game starts without any show in front of it.

## Party & friends

These features talk to a small **party server** — included in [`party-server/`](../party-server/README.md).
It is the same server the BRTHRHD Client uses, so there is nothing to set up and both versions meet there. To use your
own, deploy `party-server/` to Cloudflare Workers (the free plan is enough, see its README) and put the address into
*Settings → Party & Friends*.

Your identity is checked with Ely.by itself (the same "join server" handshake the game uses), or with what Mojang has
signed for your Microsoft account (the certificate the game signs chat with), so the
party server never sees your password or tokens, and nobody can pretend to be you.

What you can do together:

- **Your party on stage**: in the lobby you stand in front and everyone in your party stands around you, with
  name tags (the leader wears a crown). People who join walk in and wave; people who leave walk off. Heads follow
  your mouse. Click someone to make them hop and wave, right-click them to make them go limp and fall over (they
  get back up after a moment), or drag them to pick them up: they kick and swing, and when you let go (or throw
  them) they land and walk back to their spot. Drag the empty stage to turn the camera.
  Turn it off with *Settings → Look & Lobby → My party*.

- **Friends**: add by username, accept requests (also right from the pop-up), see who's online and what
  they're doing (in the launcher, in the menus, singleplayer, on a server, hosting a world).
- **Parties**: up to 8 players. Invite friends from *Invite players*; invites expire after 10 minutes. The leader
  can kick, hand over leadership and make invites leader-only; if the leader leaves, the longest-standing member
  takes over. Everyone sees joins, leaves and status changes live, and there is a party chat.
- **Launch together**: when the leader presses Play with *Bring my party along*, every member gets
  "Steve is launching *Pack (1.21.1 Fabric)* on *play.example.net*" and can join with their matching
  instance in one click (or automatically — see *When the party leader starts a game*).
- **Join a friend**: friends who are on a server show a **Join** button that launches your matching
  instance straight into that server (they can hide their server from friends; party members always see it).
- **Share your world without port forwarding**: use *Open to LAN* in game and party members (and, if you allow it,
  friends) see **Join world**. They connect directly when they can (same network, or UPnP) and through the party
  server's relay otherwise. Everyone needs the same Minecraft version/mods — and accounts from the same
  service (e.g. all Ely.by), because your game checks who joins.

### People on other launchers

- **BRTHRHD Client** (the old version): the same friends, parties, chats and worlds. Tried both ways, see
  [PORT.md](PORT.md#between-versions).
- **OneClient**: its friends and parties live on Polyfrost's own service, which other launchers may not use without
  Polyfrost's permission, so they can't be in these parties. In game you do meet them: the Poly+ mod that comes with the
  bundles has OneClient's own friends, chat, parties and world sharing (Shift+K, with a Microsoft account).

## Cosmetics & Extras

The **Cosmetics** tab picks what you wear in game: a cape, a hat (top hat, crown, halo, witch and wizard
hats, beanie, cowboy hat, viking helmet, flower crown, propeller cap, cat or bunny ears, horns, party hat,
headphones, cyber optics), a back item (angel, phoenix, raven, pixel, demon, dragon, fairy, butterfly or mech
wings, a backpack, the Sandevistan) and cyberware for the arms (Mantis Blades, Cyberarms) and legs (Reinforced Tendons, Cyberlegs), plus a Jaw Plate for the head.
Two full suits, **Trauma Team** and **MaxTac**, cover the head, chest and back, arms and legs. All the art is original to BRTHRHD.

The tab is laid out like the cyberware screen in Cyberpunk 2077: your own character (your skin) stands in the
middle and the seven places something can go (head, neural, arms, legs, back, afterimages, cape) sit around it, each wired
to its part of the body. Afterimages is only there while you wear the Sandevistan, which leaves them. Clicking a place turns the camera to it and opens what fits there; pointing at an item
tries it on, clicking it equips it. Drag the character to turn it, scroll over it to zoom, right-click or Escape
goes back, and the arrow keys, Tab and Enter work too. Statuses (your sign-in, the selected instance, the last
game) are the lights at the bottom right; point at one for the details. Everything on it is drawn by
`packages/oneclient_app/src/brthrhd/cosmetics/`, with the character from `packages/brthrhd/src/figure/`.

- When a **Fabric or Quilt instance on Minecraft 1.21.11 or 26.1–26.4** starts, the launcher puts the
  BRTHRHD Cosmetics mod (`brthrhd-cosmetics.jar`) in its mods folder and writes
  `config/brthrhd-cosmetics.json`. Turning off "Wear cosmetics in game" removes the mod again on the
  next launch, and renaming it to `.disabled` in the mod list keeps it off for that instance.
- Changes reach a running game within a couple of seconds, with no restart needed.
- Your picks are sent to the party server, so other players with the mod see them too. That needs a
  verified Microsoft or Ely.by sign-in, because in game players are known by their account UUID. The
  mod looks players up with `GET /v1/cosmetics?uuids=…` (public, at most 64 per request).
- The mod is client-only and needs neither Fabric API nor anything on the server.
- Wings are jointed (shoulder, forearm, hand or fingers) and flap to one steady beat, a quick downstroke
  and a slower recovery, with the outer joints trailing behind. Some cosmetics are high-definition (more
  texture pixels than the model's UV layout); others keep the game's blocky look. The models come from
  `mods/brthrhd-cosmetics/designs.py` (jointed parts, packed UVs) and `paint.py` (textures); parts can
  name a `parent` part and an `anim` (`flap`, `sway`, `spin`...), and a wearable's `res` is its texture detail.
- **Client badges**: players on the client have a small black and white badge in front of their name, over their head
  and in the player list: the star, or the V (with or without its ring of stars) for accounts with premium. *Settings →
  Extras* has the switch that shows or hides them, your own badge, and the field for the activation code. Premium names
  can also have a colour, a gradient or the rainbow, still or moving (`name_colours.rs` in the launcher and `NameColours` in the mod, which
  come to the same colours letter by letter; `NameTags` puts them on). A name that the server gives a colour, as in team
  games, keeps that one. Your badge and colours are
  kept with your account on the party server (`/v1/badge`), which only gives it to others while you're in a game, with a
  verified sign-in. In game it is a letter of a font of the mod's own (`Badges`), so it behaves like the rest of the name:
  behind walls, sneaking, at any GUI scale. `badges.py` draws each size for itself. Turning off "Wear cosmetics in game"
  takes the mod, and so the badges, out too.
- **Quickhacks**: the Netrunner Implant goes in the **Neural** place, which nobody sees on you. Its key (J unless you
  change it; H in the old version) blacks out the screens of all players within 20 blocks in your world, for 1, 2, 3, 5, 8 or 10 seconds;
  the screen is just black for that time, with nothing on it, no fades and no sound. The implant then recharges for 15 seconds.
  "Others can quickhack you" is on until you turn it off, whether or not you wear the implant. The mod sends hacks
  through the party server (`/v1/game/ws`), signed in with a ticket the launcher keeps in `cosmetics/game-ticket`, so
  both players need the mod and a verified sign-in. A readout next to your crosshair says who went dark and when you
  can go again; with "Quickhack HUD" off, the key just does it and shows nothing. "Quickhack sound"
  is a quiet ding only you hear when yours hits. Key, seconds and the switches are on the Neural page in the launcher
  and in V Config.
- **Cyberware**: arm and leg pieces sit on that limb (`"attach": "right_arm"` and so on) and swing with it.
  Mantis Blades fold along the forearm and snap out when you swing (and in the lobby when picked up, thrown or
  spinning); Reinforced Tendons' struts pump with your stride. Parts marked `"glow"` are drawn at full brightness.
  The Sandevistan (`"afterimage": true`) leaves a trail of colour-shifting afterimages behind a moving
  character in the lobby, and now and then spins its wearer round in a blur. In game it is hidden under a
  chestplate (any chest armour), and sprinting with it on
  leaves glowing, colour-shifting afterimages behind you (seen by you in third person and by other players);
  "Leave afterimages when sprinting" under **Afterimages** on the Cosmetics tab turns that off (`"sprint_smear"` in the
  mod's config). Below it, **Style** picks Classic (a short trail) or Surge (a longer, denser, brighter trail
  whose afterimages hang and swell as they fade; `"smear_style"`), and "Only when sprinting fast (Speed II)"
  limits afterimages to fast sprints (`"smear_fast_only"`: Speed II for you, a matching speed when others
  watch you). Both are the wearer's choice: they are sent with your picks (`"smear"`, `"smear_fast"`), so other
  players see your trail as you set it; turning afterimages off only hides them on your own screen.
- **In game (V Config)**: with V Config installed, its Mods list has a **BRTHRHD Cosmetics** page (Right
  Shift, or the V button in the pause menu): the same cyberware screen as the launcher's, full screen, with
  your real in-game player model in the middle. It is a `WardrobePage` (V Config's `config` module; drawn by
  `screens/wardrobe` in its `internal` module), which the mod fills in with `CosmeticsWardrobe` and
  `FigurePreview`; an older V Config or plain OneConfig shows the same choices as a list. A change there applies at once; the mod hands
  it to the launcher in `config/brthrhd-cosmetics-ingame.json`, which saves it as your launcher settings,
  sends your picks to the server (so others see them) and updates the Cosmetics tab. Changes made in the
  launcher show on the page too. Your drawn and imported capes are there too, as "Your cape 1", "Your
  cape 2" and so on (the launcher lists them in `"custom_capes"`).
- **Draw a cape**: the "Draw a cape" tile under **Cape** opens a pixel editor for the cape's outside and inside
  (pencil, fill, colour picker, undo) with a live preview, or imports a picture. A full cape texture
  (twice as wide as tall, 64–512 px wide) is used as it is; any other picture becomes the outside. Drawn
  capes are kept in `<data>/cosmetics/capes/c_<hash>.png`; pick one to get its Edit and Delete buttons. While
  you wear one, the launcher uploads it with `PUT /v1/cosmetics/capes` (raw PNG, at most 16 KB, 2:1,
  10 per player) and everyone fetches it from `GET /v1/cosmetics/capes/<id>.png`. With an
  elytra on, the cape's outside becomes the wings: the elytra part of the texture only has the pixels vanilla's elytra
  has, and the mod (`CapeElytra`) gives older capes, whose elytra part was painted all over, the same shape.
- The lobby stage shows what you and your party members wear.
- In game the mod stays quiet in chat; it writes
  `config/brthrhd-cosmetics-status.json`. The Cosmetics tab shows it as the "Last game" light, including any
  error, so it's clear whether the mod ran and drew your cosmetics.

**Emotes** come with the launcher: Emotecraft (`mods/emotes`, unchanged from its makers) goes into every Fabric or Quilt
instance on a supported version when it starts, after V Config, whose Fabric API it uses too. Press B in game for the emote
wheel, which starts out with eight of its emotes on it. An Emotecraft you put in yourself is used instead, turning it off in the mod list keeps it off, and it is left out
(the log says why) when something it needs is missing or too old.

**Extras…** (on the Cosmetics tab) adds open-source mods to the selected instance from Modrinth, matched
to its version and loader: Emotecraft (emote wheel) and Polyfrost's GPL mods (Chatting, VanillaHUD,
EvergreenHUD, PolyNametag, PolySprint and CrashPatch, plus optional PolyWeather, PolyTime, PolyBlur,
OverflowParticles and Redaction). Their settings open from V Config in game (Right Shift). Mods you
already have are left alone. A mod's newest version can need a newer OneConfig than the V Config that comes with the
launcher (only its `fabric.mod.json` says so, not Modrinth), and the game wouldn't start with it: then its newest
version that works is added instead, or the mod is left out, and the dialog says why. Its libraries are checked the same
way (Emotecraft 3.6.0 needs Player Animation Library 1.3.0, for example): the newest release that fits every mod is
added, or a beta when no release does, and an installed library that's too old is replaced (the old jar stays as
`.disabled`). Nothing goes into the mods folder until all of it fits. The OneConfig check also runs before each
launch for every mod that uses OneConfig, whichever way it was added: one that doesn't fit is swapped (the old jar stays
as `.disabled`) or turned off, and PolyCompose is updated when a mod needs a newer one. OneClient's own cosmetics and branding are not open source and are not used.

The item pictures, descriptions and traits both screens show are made by `mods/brthrhd-cosmetics/loadout.py`
(`textures/loadout/` and `loadout.json` in the mod, bundled by the launcher too). The font is Rajdhani (SIL Open
Font License, `fonts/`).

The mod's source is in `mods/brthrhd-cosmetics` (`build.sh` repaints the textures from
`wearables.json`, builds both jars and copies them into `dist/`, which the launcher bundles).

## Alternate Version

*Settings → Alternate Version* starts the BRTHRHD Client instead, or gets it first if it isn't there, and can make it what opens
from now on. Both keep their own instances and settings.

## For developers

| Path | What |
| --- | --- |
| `packages/brthrhd/` | Everything of ours that needs no window: party client and tunnels, cosmetics, V Config, emotes, Optimise and Extras, looks, updates, the drawn figures |
| `packages/oneclient_app/src/brthrhd/` | Its pages and dialogs |
| `packages/oneclient_core/src/game/own_mods.rs` | Puts our mods into a game when it starts |
| `mods/` | The bundled mods with their sources |
| `party-server/` | The party server for Cloudflare Workers, with its tests |
| `packaging/` | Installer, portable zip, Flatpak, AppImage and the update feed |

Run the tests with `cargo test -p brthrhd -p oneclient_core -p oneclient_app --lib` and `cd party-server && npm test`.
