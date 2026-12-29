"""Generate the Windows dependency supplement to assets/NOTICES.txt, offline."""

import argparse
from collections import defaultdict
import json
from pathlib import Path
import re
import subprocess


ROOT = Path(__file__).resolve().parents[1]
TARGET = "x86_64-pc-windows-msvc"
RUNE = "1ad24d4c227bbc47f61a350c17f2f00e29f4e2ba"

# These crates omit their upstream license files from crates.io. Match the
# actual published commit, not just the name, before using the missing texts.
UPSTREAM = {
    "accesskit": "f3026222559c7f5f46d8f25cb7404de68eb149f0",
    "accesskit_windows": "f3026222559c7f5f46d8f25cb7404de68eb149f0",
    "clipboard-win": "ed27008ae5d1f10cfbb266de039f0fb35fd05a56",
    "profiling": "8271551172eb6fa4cba47369aedd93790c623df9",
    "taffy": "0064bd54cbe38bf1d8bcd6ec6ab0704d45fb048a",
}

# AccessKit/accesskit at the revision above, LICENSE.chromium. This BSD
# notice differs from the one covering Rune's Windows cursor artwork.
ACCESSKIT_CHROMIUM = """Copyright 2015 The Chromium Authors. All rights reserved.

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are
met:

   * Redistributions of source code must retain the above copyright
notice, this list of conditions and the following disclaimer.
   * Redistributions in binary form must reproduce the above
copyright notice, this list of conditions and the following disclaimer
in the documentation and/or other materials provided with the
distribution.
   * Neither the name of Google Inc. nor the names of its
contributors may be used to endorse or promote products derived from
this software without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS
"AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT
LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR
A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT
OWNER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT
LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE,
DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY
THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT
(INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE."""


def read(path):
    return path.read_text(encoding="utf-8-sig").strip()


def dependencies(manifest):
    def cargo(command, *args):
        return subprocess.check_output(
            ["cargo", command, "--offline", "--locked", "--quiet",
             "--manifest-path", manifest, *args], encoding="utf-8"
        )

    # Metadata provides paths, but can include features unified across other
    # platforms. Use the actual normal/build tree for membership and features.
    metadata = json.loads(cargo("metadata", "--format-version", "1", "--filter-platform", TARGET))
    tree = cargo("tree", "--target", TARGET, "--edges", "normal,build",
                 "--prefix", "none", "--format", "{p}|{f}")
    features = defaultdict(set)
    for line in tree.splitlines():
        package, flags = line.removesuffix(" (*)").split("|")
        name, version, *_ = package.split()
        features[name, version.removeprefix("v")].update(flags.split(","))

    packages = []
    for pkg in metadata["packages"]:
        key = pkg["name"], pkg["version"]
        if key not in features:
            continue
        flags = features.pop(key)
        if pkg["id"] != metadata["resolve"]["root"]:
            packages.append((pkg, flags))
    if features:
        raise ValueError(f"Missing metadata for {sorted(features)}")
    return sorted(packages, key=lambda item: item[0]["id"])


def selected_licenses(name, license_id, folder):
    """Select the reviewed license files. Stop on unreviewed combinations."""
    if name == "dpi" and license_id == "Apache-2.0 AND MIT":
        return ["LICENSE", "LICENSE-LIBM-MIT"]
    if name == "unicode-ident" and license_id == "(MIT OR Apache-2.0) AND Unicode-3.0":
        return ["LICENSE-MIT", "LICENSE-UNICODE"]
    if "MIT" in re.split(" OR |/", license_id):
        for f in folder.iterdir():
            if re.fullmatch(r"license[.-]mit(\.txt|\.md)?", f.name, re.I):
                return [f.name]
        if license_id != "MIT":
            raise ValueError(f"Missing MIT text for {name}")
    if license_id == "BSD-3-Clause OR Apache-2.0":
        return ["LICENSE.md"]
    if license_id == "CC0-1.0 OR Apache-2.0 OR Apache-2.0 WITH LLVM-exception":
        return ["LICENSE_A2"]
    if license_id == "CC0-1.0 OR MIT-0 OR Apache-2.0":
        return ["LICENSE-APACHE"]
    if license_id in {"MIT", "Apache-2.0", "Apache-2.0 WITH LLVM-exception",
                      "BSD-2-Clause", "BSD-3-Clause", "Unicode-3.0", "ISC", "Zlib", "BSL-1.0"}:
        for file in ("LICENSE", "LICENSE.md", "LICENSE.txt"):
            if (folder / file).is_file():
                return [file]
    raise ValueError(f"Review license for {name}: {license_id}")


def embedded_notice(file):
    text = read(file)
    if not text.startswith("/*") or "*/" not in text:
        raise ValueError(f"Missing license comment in {file}")
    return text[2:text.index("*/")].strip()


def generate(packages):
    paths = {p["name"]: Path(p["manifest_path"]).parent for p, _ in packages}
    rune = paths["rune"].parents[1]
    rune_license = read(rune / "LICENSE")
    mit = rune_license[rune_license.index("Permission is hereby granted"):]
    notices = {}

    def add(label, text):
        # Only merge texts that are identical except for whitespace. Retain
        # every package's own copyright lines when sharing a standard MIT grant.
        before, marker, after = text.partition("Permission is hereby granted")
        if marker and (marker + after).split() == mit.split():
            label += "\n" + before.strip()
            text = mit
        if not text:
            raise ValueError(f"Empty notice: {label}")
        _, labels = notices.setdefault(" ".join(text.split()), (text, set()))
        labels.add(label.rstrip())

    for pkg, features in packages:
        name = pkg["name"]
        folder = Path(pkg["manifest_path"]).parent
        label = f"{name} {pkg['version']}"
        if name == "rune":
            if not pkg["source"].endswith("#" + RUNE):
                raise ValueError("Review Rune assets before changing the pinned revision")
            third_party = read(rune / "THIRD_PARTY_NOTICES.md")
            add("Rune cursor artwork", third_party[third_party.index("## 3. Chromium"):])
        if name == "rune-text" and "embedded-fonts" in features:
            add("Inter Regular, Medium, SemiBold", read(paths["rune"] / "assets/Inter-LICENSE.txt"))
        if name == "rune-kit" and "math" in features:
            raise ValueError("Review bundled KaTeX fonts and RaTeX WASM before enabling math")
        if name == "image" and "jpeg" in features:
            add(label + " JPEG\nThis software is based in part on the work of the Independent JPEG Group.",
                embedded_notice(folder / "src/codecs/jpeg/transform.rs"))
        if name == "color_quant":
            add(label + " NeuQuant", embedded_notice(folder / "src/lib.rs"))
        if name == "tracing-core":
            add(label + " spin", read(folder / "src/spin/LICENSE"))
        for f in sorted(folder.iterdir()):
            if re.fullmatch(r"(copyright|notices?|authors)(\..+)?", f.name, re.I) and f.is_file():
                add(label + " " + f.name, read(f))

        if folder.parent == rune / "crates" and pkg["license"] == "MIT":
            add(label, rune_license)
        elif name in UPSTREAM:
            if json.loads(read(folder / ".cargo_vcs_info.json"))["git"]["sha1"] != UPSTREAM[name]:
                raise ValueError(f"Review missing upstream license for {label}")
            if name == "clipboard-win":
                # Same Boost 1.0 text as its error-code dependency.
                add(label, read(paths["error-code"] / "LICENSE"))
            elif name == "profiling":
                add(label, "Copyright (c) 2020 Philip Degarmo and other contributors\n\n" + mit)
            elif name == "taffy":
                add(label, "Copyright (c) 2018 Visly Inc.\nCopyright (c) 2026 Taffy Authors\n\n" + mit)
            else:
                add(label, mit)
                if name == "accesskit":
                    add(label + " Chromium accessibility abstraction", ACCESSKIT_CHROMIUM)
        else:
            for file in selected_licenses(name, pkg["license"], folder):
                add(label, read(folder / file))

        # Some crates place the author attribution solely in source headers.
        copyrights = set()
        for src in (folder / "src").rglob("*.rs"):
            for line in re.findall(r"^// (Copyright .+)$", read(src), re.M):
                copyrights.add(line.removesuffix(" See the COPYRIGHT"))
        if copyrights:
            add(label + " source credits", "\n".join(sorted(copyrights)))

    sections = [f"Windows dependency notices ({TARGET}, normal and build dependencies)\n"
                f"https://github.com/anomalyco/rune/tree/{RUNE}"]
    for text, labels in notices.values():
        sections.append("\n".join(sorted(labels)) + "\n\n" + text)
    return "\n\n---\n\n".join(sections) + "\n"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--manifest-path", type=Path, default=ROOT / "Cargo.toml")
    parser.add_argument("--output", type=Path, default=ROOT / "assets/RUNE-NOTICES.txt")
    parser.add_argument("--check", action="store_true", help="Fail on stale or missing notices")
    args = parser.parse_args()
    packages = dependencies(args.manifest_path)
    text = generate(packages)
    if args.check:
        if not args.output.is_file() or args.output.read_text(encoding="utf-8") != text:
            raise SystemExit("Outdated notices. Run python scripts/rune-notices.py")
    else:
        args.output.write_bytes(text.encode("utf-8"))
    print(f"{len(packages)} dependencies, {len(text.encode('utf-8'))} bytes")


if __name__ == "__main__":
    main()
