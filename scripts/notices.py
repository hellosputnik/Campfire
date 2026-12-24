"""Collect the notices for the locked dependency tree, including platform variants."""
import json
from pathlib import Path
import subprocess

root = Path(__file__).resolve().parents[1]
packages = json.loads(subprocess.check_output(
    ["cargo", "metadata", "--locked", "--format-version=1"], cwd=root
))["packages"]
notices = {}


def include(name, path):
    text = path.read_text(encoding="utf-8").strip()
    notices.setdefault("\n".join(line.rstrip() for line in text.splitlines()), []).append(name)


for dep in sorted(packages, key=lambda item: item["name"]):
    if not dep["source"]:
        continue
    name = dep["name"]
    label = f"{name} {dep['version']} ({dep['license']})"
    folder = Path(dep["manifest_path"]).parent
    if dep["source"].startswith("git+https://github.com/anomalyco/rune?"):
        repo = folder.parents[1]
        include(label, repo / "LICENSE")
        if name == "rune":
            include("Rune upstream notices", repo / "THIRD_PARTY_NOTICES.md")
        if name == "rune-svg":
            include("rune-svg BSD components", folder / "LICENSE-BSD-3-CLAUSE")
        if name == "rune-text-fonts":
            for font in ["Inter", "IBMPlexMono"]:
                include(font, folder / "assets" / f"{font}-LICENSE.txt")
        continue
    if name == "ring":
        for file in ["LICENSE", "LICENSE-BoringSSL", "LICENSE-other-bits",
                     "src/polyfill/once_cell/LICENSE-MIT", "src/polyfill/once_cell/LICENSE-APACHE"]:
            include(f"{label} — {file}", folder / file)
        continue
    if name == "unicode-ident":
        include("Unicode data", folder / "LICENSE-UNICODE")
    if name not in {"unicode-ident", "untrusted"} and "MIT" not in dep["license"].split(" OR "):
        raise ValueError(f"Review license for {label}")
    candidates = ["LICENSE-MIT", "LICENSE-MIT.md", "license-mit", "LICENSE", "LICENSE.txt"]
    file = next((folder / f for f in candidates if (folder / f).is_file()), None)
    if file is None:
        raise FileNotFoundError(label)
    include(label, file)

with (root / "THIRD_PARTY_NOTICES.txt").open("w", encoding="utf-8", newline="\n") as out:
    print("Campfire — Third-Party Notices", file=out)
    print("Includes build tools and dependencies for other platforms. Identical texts are grouped.", file=out)
    print("For dependencies offering a choice of licenses, the selected text appears below.", file=out)
    for text, labels in notices.items():
        print("\n" + "=" * 78, *labels, "", text, sep="\n", file=out)
