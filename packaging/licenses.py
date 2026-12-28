"""Collects the licences of all libraries in the Windows program.

Usage: python packaging/licenses.py <output file>
"""
import json
import pathlib
import subprocess
import sys

ROOT = pathlib.Path(__file__).parent.parent
TARGET = "x86_64-pc-windows-msvc"
NAMES = ("license", "licence", "copying", "notice", "unlicense", "copyright")

# The loader comes from Microsoft's WebView2 SDK; the crate that contains it has no licence file.
WEBVIEW2 = """Copyright (C) Microsoft Corporation. All rights reserved.

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are
met:

   * Redistributions of source code must retain the above copyright
notice, this list of conditions and the following disclaimer.
   * Redistributions in binary form must reproduce the above
copyright notice, this list of conditions and the following disclaimer
in the documentation and/or other materials provided with the
distribution.
   * The name of Microsoft Corporation, or the names of its contributors
may not be used to endorse or promote products derived from this
software without specific prior written permission.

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
OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
"""


def cargo(*args):
    command = ["cargo", *args, "--locked", "--manifest-path", str(ROOT / "Cargo.toml")]
    return subprocess.run(command, check=True, capture_output=True, encoding="utf-8").stdout


tree = cargo("tree", "--target", TARGET, "--edges", "normal", "--prefix", "none", "--format", "{p}")
used = {tuple(line.split()[:2]) for line in tree.splitlines() if line.strip()}
packages = json.loads(cargo("metadata", "--format-version", "1"))["packages"]

parts = ["Rustify contains the following libraries.\n", "=" * 80, "Microsoft WebView2 loader\n", WEBVIEW2]
missing = []
for package in sorted(packages, key=lambda p: (p["name"], p["version"])):
    if package["name"] == "rustify" or (package["name"], "v" + package["version"]) not in used:
        continue
    folder = pathlib.Path(package["manifest_path"]).parent
    texts = [f for f in sorted(folder.iterdir()) if f.is_file() and f.name.lower().startswith(NAMES)]
    if not texts:
        missing.append(package["name"])
    source = package["repository"] or "https://crates.io/crates/" + package["name"]
    parts.append("=" * 80)
    parts.append(f"{package['name']} {package['version']} | {package['license']} | {source}\n")
    parts += [f.read_text(encoding="utf-8", errors="replace").strip() + "\n" for f in texts]
pathlib.Path(sys.argv[1]).write_text("\n".join(parts), encoding="utf-8")
print(f"{len(parts)} parts written; without a licence file of their own: {', '.join(missing) or 'none'}")
