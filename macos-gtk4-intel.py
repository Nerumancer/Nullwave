#!/usr/bin/env python3
"""Install an isolated GTK 4 stack for the Intel macOS build.

Homebrew no longer ships Intel bottles of gtk4 for macOS, and building GTK 4
from source on the CI runner is too slow.  This script downloads the pinned
Intel (Monterey) bottles from Homebrew's container registry and pours them into
/usr/local/nw-gtk.  It does not run brew and does not touch Homebrew's own
/usr/local/Cellar or /usr/local/opt.

The bottles use path placeholders (for example @@HOMEBREW_PREFIX@@) in text
files and in Mach-O load commands.  This script rewrites those placeholders,
fixes the one @loader_path dependency that assumes the Homebrew prefix, signs
the changed Mach-O files ad hoc, links the kegs into the prefix, and compiles
the GSettings schemas.
"""

from __future__ import print_function

import hashlib
import json
import os
import posixpath
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
import urllib.error
import urllib.request

PREFIX = "/usr/local/nw-gtk"
CELLAR = PREFIX + "/Cellar"
OPT = PREFIX + "/opt"

# (formula, version, bottle tag, sha256 of the bottle blob).
# All are x86_64 bottles built on macOS 12 (Monterey); their minimum macOS
# version is 12.0.  gtk4 4.14.5 with the default feature set needs these 30
# dependencies (checked against the gtk4 bottle's dependency list).
BOTTLES = [
    ("cairo", "1.18.0", "monterey", "a0368a0df2890afe6e66d1c45c55af4b2cd7eb8bdaf2b3e173fd711a2aad6fb6"),
    ("fontconfig", "2.15.0", "monterey", "470c4c7982cdffd7abf44f18a6614830112484d493e0559d406a90bea19adee9"),
    ("freetype", "2.13.2", "monterey", "3364e85d2b4be0501767cb78da69a6d0c56009228b16844eb93b8348e099c44c"),
    ("fribidi", "1.0.15", "monterey", "7b5e17ea92b11e12f2d73faf9b61b829b42e95f656a57d9c61333177188d5824"),
    ("gdk-pixbuf", "2.42.12", "monterey", "8949303fe5fe4f755cdde41339de6485b4fc0da74b9991eafb78eabe6fe38e1e"),
    ("gettext", "0.22.5", "monterey", "93211634913a6762dbf0e50dd644b9c932ec19124c4500f97228fbff80b0821c"),
    ("glib", "2.80.4", "monterey", "a282c1539c408ba9245b009f5babdd7b8a9522cfcbcf00f8697718af1fc62528"),
    ("graphene", "1.10.8", "monterey", "65b24ac035b8b5550dc314648c4cc3b3e2416692efcc44186450e1e76e27e396"),
    ("graphite2", "1.3.14", "monterey", "3469eaae77f6c9cb802730d060f26fd0bd56d390674490dc8b17c4624705df0e"),
    ("gtk4", "4.14.5", "monterey", "3a51a6b4bd19c22fe04f4c8145f826962d5687a58861dde56d70184f963c8c4e"),
    ("harfbuzz", "9.0.0", "monterey", "0ae8564fad4510b9987eb42529b8b550d1b80834648d5a23d4f3b6f164e79d15"),
    ("hicolor-icon-theme", "0.17", "monterey", "1153e436e03439c74a2eae87b6b5fbb6c8192607420dd5b01d0295a8ef29d2e5"),
    ("icu4c", "74.2", "monterey", "899c8988186ea890db0be552eea88bd94496cd4b84217febe89c9b84c9acab7a"),
    ("jpeg-turbo", "3.0.3", "monterey", "8d146c2ec1537eecac10291d6ecfaeb447e3a295faed46c7f43628aee5ec5baa"),
    ("libepoxy", "1.5.10", "monterey", "9ec0246218c3d31cfce70e1a492f7cdc03884f638d9986be28bec0b769d6648b"),
    ("libpng", "1.6.43", "monterey", "048eff2f9c2e1158a8deb1bbbda916ce52d93a2ae91dabbe4ced7609337658c0"),
    ("libtiff", "4.6.0", "monterey", "8e3e1d5d4da3485867a6e0e2b35cf79e37f1b00e3e5399cf9b36996b1cbbff0c"),
    ("libx11", "1.8.10", "monterey", "0989016905547b3899a956bbb45a95b6dc50fffab2af5afd6685486bea03281f"),
    ("libxau", "1.0.11", "monterey", "3b8790c3aaf98e0ce10fd088f66b2591e6b5fb8b6b95df8ec254f389e15f81cf"),
    ("libxcb", "1.17.0", "monterey", "32b18a3b435be0f22af8cbf093fbd6f299a7265982e7cde07c3b6e4642817604"),
    ("libxdmcp", "1.1.5", "monterey", "3d062d168fde07ebb9b7e7100ca830bdf2ea498fbb1c572f8584e314bb96054b"),
    ("libxext", "1.3.6", "monterey", "eb71965f92cd97a43eaf0e9a8a49fab31ca397be6ffcbb30f5a8edc2f8853e3c"),
    ("libxrender", "0.9.11", "monterey", "ab54f6ca9a3dc9c86a16813ebc86456a012dace089f51b2c8d16aea72cd78ec5"),
    ("lz4", "1.9.4", "monterey", "88b369cea90a0a119c24aa96a614fe7d77de58d18cb1803023dc925679eb905f"),
    ("lzo", "2.10", "monterey", "0a20a578e6a31ebbe3c5d708af38b1c3ca5ba503612ed28a197cd326505d31dd"),
    ("pango", "1.54.0", "monterey", "03e0d179c3a4c47cf210c52073a2eee075013ee5617b026abc13aafc45f8ee22"),
    ("pcre2", "10.44", "monterey", "ba8ab5793b9399926030e574ed376c003749ea775ca62c713b732b8d35fc1bfc"),
    ("pixman", "0.42.2", "monterey", "f7c0d1f71dd2dae2ab48c6d50ca713f3b7a41d74289b41bc4935909e7e533c2c"),
    ("xorgproto", "2024.1", "monterey", "3307601f0a03f6c51b640fb11064ef2c2264cc9c20de0604a255370edee3f7f4"),
    ("xz", "5.6.2", "monterey", "4eb1665050b038767bf09f561882b5c9b51233d6738b81427e262deaac2b3c1a"),
    ("zstd", "1.5.6", "monterey", "b5099f7c339af2fff89af3a844a004b35aba400787ef71e1db6e856889f56557"),
]

MACHO_MAGICS = (b"\xcf\xfa\xed\xfe", b"\xce\xfa\xed\xfe")

PLACEHOLDERS = [
    (b"@@HOMEBREW_PREFIX@@", PREFIX.encode("utf-8")),
    (b"@@HOMEBREW_CELLAR@@", CELLAR.encode("utf-8")),
    (b"@@HOMEBREW_LIBRARY@@", (PREFIX + "/Library").encode("utf-8")),
    (b"@@HOMEBREW_REPOSITORY@@", PREFIX.encode("utf-8")),
]


def say(message):
    print(message, flush=True)


def run(command, **kwargs):
    return subprocess.run(
        command,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
        **kwargs
    )


def fetch(url, token=None):
    headers = {"User-Agent": "nullwave-ci"}
    if token:
        headers["Authorization"] = "Bearer " + token
    request = urllib.request.Request(url, headers=headers)
    return urllib.request.urlopen(request, timeout=120)


def download_bottle(name, sha, tmp):
    repo = "homebrew/core/" + name.replace("@", "/")
    token_url = "https://ghcr.io/token?service=ghcr.io&scope=repository:%s:pull" % repo
    with fetch(token_url) as response:
        token = json.load(response)["token"]
    url = "https://ghcr.io/v2/%s/blobs/sha256:%s" % (repo, sha)
    dest = os.path.join(tmp, name + ".tar.gz")
    last_error = None
    for attempt in range(3):
        try:
            digest = hashlib.sha256()
            with fetch(url, token) as response, open(dest, "wb") as out:
                while True:
                    chunk = response.read(1 << 16)
                    if not chunk:
                        break
                    digest.update(chunk)
                    out.write(chunk)
            if digest.hexdigest() != sha:
                raise RuntimeError(
                    "sha256 mismatch for %s: got %s, want %s"
                    % (name, digest.hexdigest(), sha)
                )
            return dest
        except (urllib.error.URLError, OSError, RuntimeError) as error:
            last_error = error
            if attempt < 2:
                say("  retry %s (%s)" % (name, error))
    raise RuntimeError("cannot download bottle %s: %s" % (name, last_error))


def extract_bottle(tarball, name, version):
    dest = os.path.join(CELLAR, name, version)
    if os.path.isdir(dest):
        shutil.rmtree(dest)
    os.makedirs(CELLAR, exist_ok=True)
    with tarfile.open(tarball, "r:gz") as tar:
        for member in tar.getmembers():
            target = os.path.normpath(os.path.join(CELLAR, member.name))
            if target != CELLAR and not target.startswith(CELLAR + os.sep):
                raise RuntimeError("unsafe path in %s: %s" % (tarball, member.name))
        try:
            tar.extractall(CELLAR, filter="tar")
        except TypeError:
            tar.extractall(CELLAR)
    if not os.path.isdir(dest):
        raise RuntimeError("bottle %s did not contain %s/%s" % (name, name, version))


def convert_path(value):
    """Return the path with Homebrew placeholders or /usr/local mapped to PREFIX."""
    if not value.startswith("@@HOMEBREW") and not value.startswith("/usr/local/"):
        return None
    result = value
    result = result.replace("@@HOMEBREW_PREFIX@@", PREFIX)
    result = result.replace("@@HOMEBREW_CELLAR@@", CELLAR)
    result = result.replace("@@HOMEBREW_LIBRARY@@", PREFIX + "/Library")
    result = result.replace("@@HOMEBREW_REPOSITORY@@", PREFIX)
    if result.startswith("/usr/local/") and not result.startswith(PREFIX + "/"):
        result = PREFIX + result[len("/usr/local"):]
    return result if result != value else None


def patch_macho(path):
    """Rewrite Mach-O load paths that point into the old Homebrew prefix."""
    out = run(["/usr/bin/otool", "-D", path])
    dylib_id = None
    if out.returncode == 0:
        lines = [line.strip() for line in out.stdout.splitlines()[1:] if line.strip()]
        if lines:
            dylib_id = lines[0]

    out = run(["/usr/bin/otool", "-L", path])
    deps = []
    if out.returncode == 0:
        for line in out.stdout.splitlines()[1:]:
            line = line.strip()
            match = re.match(r"^(.*) \(compatibility version .*\)$", line)
            if match:
                deps.append(match.group(1))

    out = run(["/usr/bin/otool", "-l", path])
    rpaths = []
    lines = out.stdout.splitlines()
    for index, line in enumerate(lines):
        if "cmd LC_RPATH" in line:
            for next_line in lines[index + 1:index + 4]:
                match = re.match(r"^\s*path (.+) \(offset \d+\)\s*$", next_line)
                if match:
                    rpaths.append(match.group(1))
                    break

    new_id = convert_path(dylib_id) if dylib_id else None
    effective_id = new_id or dylib_id
    changes = []
    for dep in deps:
        new_dep = convert_path(dep)
        if new_dep is None and dep.startswith("@loader_path/") and effective_id:
            base = posixpath.dirname(effective_id)
            resolved = posixpath.normpath(
                posixpath.join(base, dep[len("@loader_path/"):])
            )
            if posixpath.dirname(resolved) != base and resolved.startswith("/usr/local/"):
                if not resolved.startswith(PREFIX + "/"):
                    resolved = PREFIX + resolved[len("/usr/local"):]
                new_dep = resolved
        if new_dep and new_dep != dep:
            changes.append((dep, new_dep))

    rpath_changes = []
    for rpath in rpaths:
        new_rpath = convert_path(rpath)
        if new_rpath and new_rpath != rpath:
            rpath_changes.append((rpath, new_rpath))

    if not new_id and not changes and not rpath_changes:
        return False

    command = ["/usr/bin/install_name_tool"]
    if new_id:
        command += ["-id", new_id]
    for old, new in changes:
        command += ["-change", old, new]
    for old, new in rpath_changes:
        command += ["-rpath", old, new]
    command.append(path)
    # Bottle files are often read-only (mode 444); tools need owner write.
    mode = os.stat(path).st_mode
    os.chmod(path, mode | 0o200)
    try:
        out = run(command)
        if out.returncode != 0:
            raise RuntimeError("install_name_tool failed for %s:\n%s" % (path, out.stdout))
        out = run(["/usr/bin/codesign", "--force", "--sign", "-", path])
        if out.returncode != 0:
            raise RuntimeError("codesign failed for %s:\n%s" % (path, out.stdout))
    finally:
        os.chmod(path, mode)
    return True


def relocate_tree():
    macho_count = 0
    text_count = 0
    for dirpath, dirnames, filenames in os.walk(PREFIX):
        for filename in filenames:
            path = os.path.join(dirpath, filename)
            if os.path.islink(path) or not os.path.isfile(path):
                continue
            with open(path, "rb") as handle:
                head = handle.read(4)
            if head in MACHO_MAGICS:
                if patch_macho(path):
                    macho_count += 1
                continue
            with open(path, "rb") as handle:
                data = handle.read()
            if b"@@HOMEBREW_" not in data:
                continue
            # Placeholders only appear in text files in the selected bottles.
            # Skip binary files just in case; changing their length is unsafe.
            if b"\x00" in data[:8192]:
                continue
            updated = data
            for old, new in PLACEHOLDERS:
                updated = updated.replace(old, new)
            if updated != data:
                mode = os.stat(path).st_mode
                os.chmod(path, mode | 0o200)
                with open(path, "wb") as handle:
                    handle.write(updated)
                os.chmod(path, mode)
                text_count += 1
    say("Relocated %d Mach-O files and %d text files." % (macho_count, text_count))


def link_kegs():
    tops = ("bin", "sbin", "etc", "include", "lib", "share", "var")
    linked = 0
    for name, version, _tag, _sha in BOTTLES:
        keg = os.path.join(CELLAR, name, version)
        roots = [os.path.join(keg, top) for top in tops]
        # Homebrew stores some etc/var files (for example fontconfig's
        # fonts.conf) under .bottle/ and pours them into the prefix.
        roots += [os.path.join(keg, ".bottle", top) for top in tops]
        for source_root in roots:
            if not os.path.isdir(source_root):
                continue
            top = os.path.basename(source_root)
            for dirpath, dirnames, filenames in os.walk(source_root):
                rel = os.path.relpath(dirpath, source_root)
                dest_dir = os.path.join(PREFIX, top) if rel == "." else os.path.join(PREFIX, top, rel)
                os.makedirs(dest_dir, exist_ok=True)
                entries = list(filenames)
                entries += [d for d in dirnames if os.path.islink(os.path.join(dirpath, d))]
                for entry in entries:
                    source = os.path.join(dirpath, entry)
                    dest = os.path.join(dest_dir, entry)
                    if os.path.lexists(dest):
                        continue
                    os.symlink(os.path.relpath(source, dest_dir), dest)
                    linked += 1
    say("Linked %d files into %s." % (linked, PREFIX))


def compile_schemas():
    schemas = os.path.join(PREFIX, "share", "glib-2.0", "schemas")
    compiler = os.path.join(OPT, "glib", "bin", "glib-compile-schemas")
    out = run([compiler, schemas])
    if out.returncode != 0:
        raise RuntimeError("glib-compile-schemas failed:\n%s" % out.stdout)
    say("Compiled GSettings schemas in %s." % schemas)


def main():
    if sys.platform != "darwin":
        say("macos-gtk4-intel.py must run on macOS")
        return 1
    for tool in ("/usr/bin/otool", "/usr/bin/install_name_tool", "/usr/bin/codesign"):
        if not os.path.exists(tool):
            say("missing macOS tool: %s" % tool)
            return 1

    if not os.path.isdir(PREFIX):
        say("missing %s; create it first (the shell wrapper does this with sudo)" % PREFIX)
        return 1
    if not os.access(PREFIX, os.W_OK):
        say("%s is not writable" % PREFIX)
        return 1
    # The wrapper creates PREFIX and owns it, so empty it without removing the
    # directory itself (its parent /usr/local may not be writable).
    for entry in os.listdir(PREFIX):
        path = os.path.join(PREFIX, entry)
        if os.path.isdir(path) and not os.path.islink(path):
            shutil.rmtree(path)
        else:
            os.unlink(path)
    os.makedirs(CELLAR, exist_ok=True)
    os.makedirs(OPT, exist_ok=True)

    tmp = tempfile.mkdtemp(prefix="nw-gtk-bottles.")
    try:
        for name, version, _tag, sha in BOTTLES:
            say("Downloading %s %s..." % (name, version))
            tarball = download_bottle(name, sha, tmp)
            extract_bottle(tarball, name, version)
            os.unlink(tarball)
        for name, version, _tag, _sha in BOTTLES:
            link = os.path.join(OPT, name)
            os.symlink("../Cellar/%s/%s" % (name, version), link)
    finally:
        shutil.rmtree(tmp, ignore_errors=True)

    relocate_tree()
    link_kegs()
    compile_schemas()
    say("GTK 4 stack is ready in %s." % PREFIX)
    return 0


if __name__ == "__main__":
    sys.exit(main())
