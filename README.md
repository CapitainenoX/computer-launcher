# Computer Launcher

Launcher Minecraft pour **Computer Game** (`play.bigambition.dev`) et **Computer SMP** (`smp.bigambition.dev`).
Tauri 2 + Rust : démarre en moins d'une seconde, ~6 Mo, peu de mémoire (WebView2 déjà dans Windows).

## Lancer

Double-clic sur `start.bat`. La première fois il construit le launcher (Rust et Node.js requis), ensuite il démarre direct.
`start.bat rebuild` reconstruit après une modification.

## Ce qu'il fait

- **Connexion** : premium (compte Microsoft, dans le navigateur, puis renouvelée en silence) ou pseudo (hors ligne).
  Les jetons sont chiffrés avec Windows (DPAPI), lisibles seulement par ta session.
- **Computer SMP** n'apparaît que pour un compte premium présent dans la liste blanche (voir plus bas).
- **3 profils** construits depuis ton instance `Computer SMP` :
  - PC gamer : tout ton setup (12 mods, 7 packs, shader MakeUp UltraFast).
  - PC moyen : mêmes mods et packs sauf Actually 3D Stuff, shaders coupés, distance 10.
  - PC faible : Sodium, Sodium Extra, Fabric API, AppleSkin, 2 packs légers (GUI colorée, enchantements), réglages allégés.
  Chaque profil a son dossier : `%USERPROFILE%\.computerlauncher\instances\<profil>`.
- **Rejoindre** (connexion directe au serveur) ou **Menu du jeu** (serveurs déjà ajoutés dans la liste).
- **Logo du titre** remplacé par un resource pack (« Computer Game » ou « Computer SMP » selon le serveur choisi), fait à partir de vos logos.
- **Mises à jour** : mods (manifeste `modpack/modpack.json`, relu à chaque lancement) et launcher (Tauri updater, signé).

Mods et packs sont téléchargés depuis **Modrinth** (liens officiels + SHA-1). Aucun fichier tiers n'est dans ce dossier.

## Fichiers

| Emplacement | Contenu |
| --- | --- |
| `src/` | Interface (HTML/CSS/JS, sans framework) |
| `src-tauri/src/` | `auth.rs` connexion · `game.rs` installation et lancement · `ping.rs` état des serveurs et liste blanche · `store.rs` réglages et jetons · `nbt.rs` servers.dat |
| `modpack/modpack.json` | Profils, liens Modrinth, réglages (généré) |
| `tools/modpack.py` | Régénère le manifeste depuis ton instance : `python tools/modpack.py "<dossier de ton instance>" 2` (le dernier nombre = version, à augmenter) |
| `tools/assets.py` | Icônes, logos et packs de titre depuis `Computer Game/assets` et `Computeur SMP/assets` |
| `packs/` | Packs du logo de titre (générés) |
| `server/whitelist-ping/` | Plugin Velocity pour la liste blanche + `install.sh` |
| `release.bat` | Installateur signé + `latest.json` pour une release GitHub |

## Liste blanche de Computer SMP

Il n'existe pas d'API publique pour lire une liste blanche. Le launcher envoie un ping de liste des serveurs
avec l'adresse `wl-<uuid>.check` ; le plugin `server/whitelist-ping` répond `wl:1` ou `wl:0` (tout autre ping reste normal).
Tant que le plugin n'est pas installé sur le proxy de Computer SMP, l'entrée SMP reste cachée.

Installation : double-cliquer `server/whitelist-ping/installer.bat` et taper le mot de passe sudo du serveur.
Il envoie le plugin par `Computeur SMP/scripts/administrer_pelican.py`, synchronise la liste blanche et redémarre le proxy
seulement si personne n'est connecté (sinon il le dit : relancer plus tard).

## Connexion premium

Par défaut, rien à configurer : comme les launchers open source (ex. la bibliothèque MinecraftAuth), le launcher ouvre la page
officielle `login.live.com` dans sa propre fenêtre, avec l'identifiant public du launcher Minecraft officiel (`00000000402b5328`).
Le mot de passe est tapé chez Microsoft, jamais dans le launcher. Limite : Microsoft ou Mojang peuvent bloquer cette méthode un jour.

Option : son propre identifiant d'application (alors le navigateur est utilisé) :
1. portal.azure.com → App registrations → New : comptes Microsoft personnels, plateforme « Mobile et bureau », redirection `http://localhost`.
2. Demander à Mojang l'accès à l'API Minecraft pour cet identifiant (revue manuelle, formulaire cité : `aka.ms/mce-reviewappid`, lien non vérifié le 21/12/2026). Sans cet accord, Minecraft répond 403 et le launcher l'affiche.
3. Mettre l'identifiant dans `%USERPROFILE%\.computerlauncher\launcher.json` : `{ "msClientId": "..." }`
   ou à la construction : variable `CL_MS_CLIENT_ID`.

## Mises à jour

- Mods : changer l'instance, relancer `tools/modpack.py` avec une version plus grande, publier `modpack/modpack.json`
  (URL lue : `raw.githubusercontent.com/CapitainenoX/computer-launcher/main/modpack/modpack.json`).
- Launcher : augmenter `version` dans `src-tauri/tauri.conf.json`, `release.bat`, créer une release GitHub `vX.Y.Z` avec les fichiers de `release/`.
- La clé privée de signature est dans `%USERPROFILE%\.tauri\computer-launcher.key` : ne jamais la partager ni la mettre dans le dépôt.
