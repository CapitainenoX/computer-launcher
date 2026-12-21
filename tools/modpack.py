"""Builds modpack/modpack.json from the owner's own instance (the reference play setup).

Every mod, resource pack and shader is looked up on Modrinth by its SHA-1, so the manifest only holds
official download links: no third-party file is ever copied into this project.
Run: python tools/modpack.py "C:/Users/<you>/.minecraftx/instances/Computer SMP" [version]
"""
import hashlib
import json
import sys
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
UA = "computer-launcher/modpack-tool"

# Which file goes in which profile. Anything not listed goes in "gamer" only.
ALL = ["gamer", "moyen", "faible"]
GOOD = ["gamer", "moyen"]
PROFILES_OF = {
    "fabric-api": ALL, "sodium-fabric": ALL, "sodium-extra": ALL, "appleskin": ALL,
    "iris-fabric": GOOD, "entity_model_features": GOOD, "entity_texture_features": GOOD,
    "skinlayers3d": GOOD, "punchy-3": GOOD, "punchy-moves": GOOD, "libjf": GOOD, "respackopts": GOOD,
    "Fluid & Foolish": GOOD, "Enchantment-Glows": ALL, "Actually 3D Stuff": ["gamer"],
    "FreshAnimations": GOOD, "FA-All_Extensions": GOOD, "FA+Player": GOOD,
    "Recolourful Containers": ALL, "MakeUp-UltraFast": ["gamer"],
}
# Options that each profile forces on top of the owner's options.txt.
OPTIONS = {
    "gamer": {},
    "moyen": {"renderDistance": "10", "simulationDistance": "8", "weatherRadius": "8"},
    "faible": {"renderDistance": "6", "simulationDistance": "5", "particles": "1", "biomeBlendRadius": "0",
               "entityShadows": "false", "renderClouds": "\"false\"", "mipmapLevels": "2", "cutoutLeaves": "false",
               "entityDistanceScaling": "0.75", "weatherRadius": "5", "menuBackgroundBlurriness": "0",
               "improvedTransparency": "false", "vignette": "false"},
}
PROFILES = {
    "gamer": {"label": "PC gamer", "tagline": "Ton setup complet : shaders, animations, 3D.", "memory": 6144},
    "moyen": {"label": "PC moyen", "tagline": "Animations et packs, sans shaders.", "memory": 4096},
    "faible": {"label": "PC faible", "tagline": "Fluide partout, interface soignée.", "memory": 2560},
}
SKIP_OPTIONS = ("lastServer", "resourcePacks", "incompatibleResourcePacks", "soundDevice", "version")
SKIP_CONFIGS = {"sodium-fingerprint.json", "etf_warnings.json", "punchy_moves/tutorial_seen_v1"}
IRIS_MODS = {"iris-fabric"}


def sha1(p):
    return hashlib.sha1(p.read_bytes()).hexdigest()


def profiles_for(name):
    for k, v in PROFILES_OF.items():
        if name.startswith(k):
            return v
    return ["gamer"]


def main():
    inst = Path(sys.argv[1])
    version = int(sys.argv[2]) if len(sys.argv) > 2 else 1
    files = []
    for kind, folder in [("mod", "mods"), ("resourcepack", "resourcepacks"), ("shader", "shaderpacks")]:
        for f in sorted((inst / folder).glob("*")):
            if f.suffix in (".jar", ".zip"):
                files.append((kind, f))
    hashes = {sha1(f): (kind, f) for kind, f in files}
    req = urllib.request.Request("https://api.modrinth.com/v2/version_files", method="POST",
                                 data=json.dumps({"hashes": list(hashes), "algorithm": "sha1"}).encode(),
                                 headers={"Content-Type": "application/json", "User-Agent": UA})
    found = json.load(urllib.request.urlopen(req))
    out = []
    for h, (kind, f) in hashes.items():
        v = found.get(h)
        if not v:
            sys.exit(f"Not on Modrinth, cannot be linked: {f.name}")
        fe = next(x for x in v["files"] if x["hashes"]["sha1"] == h)
        out.append({"kind": kind, "file": f.name, "project": v["project_id"], "url": fe["url"],
                    "sha1": h, "size": fe["size"], "profiles": profiles_for(f.name)})
    out.sort(key=lambda x: (x["kind"], x["file"].lower()))

    opts = {}
    packs_order = []
    for line in (inst / "options.txt").read_text(encoding="utf-8").splitlines():
        k, _, val = line.partition(":")
        if k == "resourcePacks":
            packs_order = json.loads(val)
        elif k and k not in SKIP_OPTIONS:
            opts[k] = val

    configs = []
    cdir = inst / "config"
    for f in sorted(cdir.rglob("*")):
        rel = f.relative_to(cdir).as_posix()
        if f.is_file() and rel not in SKIP_CONFIGS and f.stat().st_size < 64_000:
            entry = {"path": "config/" + rel, "content": f.read_text(encoding="utf-8")}
            if rel == "iris.properties":
                continue
            configs.append(entry)

    profiles = {}
    for pid, meta in PROFILES.items():
        mine = [x for x in out if pid in x["profiles"]]
        names = {x["file"] for x in mine}
        order = [p for p in packs_order if p == "vanilla" or not p.startswith("file/") or p[5:] in names]
        if not any(x["file"].startswith("punchy-3") for x in mine):
            order = [p for p in order if not p.startswith("punchy:")]
        shader = next((x["file"] for x in mine if x["kind"] == "shader"), None)
        cfg = list(configs)
        if any(x["file"].startswith(tuple(IRIS_MODS)) for x in mine):
            cfg.append({"path": "config/iris.properties", "force": True, "content":
                        "allowUnknownShaders=false\ncolorSpace=SRGB\ndisableUpdateMessage=true\nenableDebugOptions=false\n"
                        f"enableShaders={'true' if shader else 'false'}\nmaxShadowRenderDistance=32\n"
                        + (f"shaderPack={shader}\n" if shader else "")})
        profiles[pid] = {**meta, "resourcePacks": order, "options": {**opts, **OPTIONS[pid]}, "configs": cfg,
                         "files": [x["file"] for x in mine]}

    manifest = {"format": 1, "version": version, "minecraft": "26.3", "fabric": "0.20.1",
                "files": [{k: v for k, v in x.items() if k != "profiles"} for x in out], "profiles": profiles}
    (ROOT / "modpack").mkdir(exist_ok=True)
    (ROOT / "modpack" / "modpack.json").write_text(json.dumps(manifest, ensure_ascii=False, indent=1), encoding="utf-8")
    for pid, p in profiles.items():
        print(pid, len(p["files"]), "files,", len(p["resourcePacks"]), "packs")


if __name__ == "__main__":
    main()
