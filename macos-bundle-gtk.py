#!/usr/bin/env python3
"""Bundle GTK 4 and its dependencies into Nullwave.app.

macos-app.sh calls this when Nullwave was built against the isolated Intel
GTK 4 stack in /usr/local/nw-gtk.  It copies every non-system dylib into
Contents/Frameworks, rewrites load paths to @executable_path/../Frameworks,
and copies the compiled GSettings schemas, icons and fontconfig config into
Contents/Resources.  At start-up src/gui.rs points GTK, GSettings and
fontconfig at those copies, so the app does not need /usr/local/nw-gtk or
Homebrew on the target Mac.
"""

from __future__ import print_function

import os
import posixpath
import re
import shutil
import subprocess
import sys

FRAMEWORKS_REL = "@executable_path/../Frameworks/"
SYSTEM_PREFIXES = ("/usr/lib/", "/System/")


def say(message):
    print(message, flush=True)


def run(command):
    return subprocess.run(
        command, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True
    )


def is_system(path):
    return path.startswith(SYSTEM_PREFIXES)


def otool_deps(path):
    out = run(["/usr/bin/otool", "-L", path])
    if out.returncode != 0:
        raise RuntimeError("otool -L failed for %s:\n%s" % (path, out.stdout))
    deps = []
    for line in out.stdout.splitlines()[1:]:
        match = re.match(r"^\s*(.+?) \(compatibility version .*\)\s*$", line)
        if match:
            deps.append(match.group(1))
    return deps


def rewrite_deps(path, deps, new_id=None):
    command = ["/usr/bin/install_name_tool"]
    if new_id:
        command += ["-id", new_id]
    for dep in deps:
        if is_system(dep):
            continue
        new_dep = FRAMEWORKS_REL + posixpath.basename(dep)
        if new_dep != dep:
            command += ["-change", dep, new_dep]
    if len(command) == 1:
        return
    command.append(path)
    out = run(command)
    if out.returncode != 0:
        raise RuntimeError("install_name_tool failed for %s:\n%s" % (path, out.stdout))


def sign(path):
    out = run(["/usr/bin/codesign", "--force", "--sign", "-", path])
    if out.returncode != 0:
        raise RuntimeError("codesign failed for %s:\n%s" % (path, out.stdout))


def resolve_dependency(dep, image_load_path):
    if dep.startswith("@loader_path/"):
        return posixpath.normpath(
            posixpath.join(posixpath.dirname(image_load_path), dep[len("@loader_path/"):])
        )
    if dep.startswith("@executable_path/"):
        return posixpath.normpath(
            posixpath.join(posixpath.dirname(image_load_path), dep[len("@executable_path/"):])
        )
    if dep.startswith("@rpath/"):
        raise RuntimeError("unexpected @rpath dependency %s (from %s)" % (dep, image_load_path))
    return dep


def collect_libraries(main_bin):
    libraries = {}
    order = []

    def register(dep, image_load_path):
        if is_system(dep):
            return
        resolved = resolve_dependency(dep, image_load_path)
        if not os.path.isfile(resolved):
            raise RuntimeError("cannot find dependency %s (from %s)" % (dep, image_load_path))
        real = os.path.realpath(resolved)
        base = posixpath.basename(dep)
        if base in libraries:
            if libraries[base]["real"] != real:
                raise RuntimeError(
                    "two different libraries named %s: %s and %s"
                    % (base, libraries[base]["real"], real)
                )
            return
        libraries[base] = {"load_path": resolved, "real": real, "deps": []}
        order.append(base)

    main_deps = otool_deps(main_bin)
    for dep in main_deps:
        register(dep, main_bin)
    index = 0
    while index < len(order):
        base = order[index]
        info = libraries[base]
        info["deps"] = otool_deps(info["load_path"])
        for dep in info["deps"]:
            register(dep, info["load_path"])
        index += 1
    return libraries, order, main_deps


def copy_resources(app, prefix):
    resources = os.path.join(app, "Contents", "Resources")
    os.makedirs(resources, exist_ok=True)

    schemas_src = os.path.join(prefix, "share", "glib-2.0", "schemas")
    compiled = os.path.join(schemas_src, "gschemas.compiled")
    if not os.path.isfile(compiled):
        raise RuntimeError("missing compiled GSettings schemas: %s" % compiled)
    schemas_dst = os.path.join(resources, "share", "glib-2.0", "schemas")
    if os.path.isdir(schemas_dst):
        shutil.rmtree(schemas_dst)
    shutil.copytree(schemas_src, schemas_dst, ignore=shutil.ignore_patterns("gschema.dtd"))

    icons_src = os.path.join(prefix, "share", "icons", "hicolor")
    icons_dst = os.path.join(resources, "share", "icons", "hicolor")
    if os.path.isdir(icons_src):
        if os.path.isdir(icons_dst):
            shutil.rmtree(icons_dst)
        shutil.copytree(icons_src, icons_dst)

    fonts_src = os.path.join(prefix, "etc", "fonts")
    fonts_dst = os.path.join(resources, "etc", "fonts")
    if os.path.isdir(fonts_src):
        if os.path.isdir(fonts_dst):
            shutil.rmtree(fonts_dst)
        shutil.copytree(fonts_src, fonts_dst)
        fonts_conf = os.path.join(fonts_dst, "fonts.conf")
        if os.path.isfile(fonts_conf):
            with open(fonts_conf, "r", encoding="utf-8", errors="replace") as handle:
                text = handle.read()
            # The pour-time cache directory does not exist inside the app.
            # Keep fontconfig's XDG and ~/.fontconfig cache entries instead.
            text = re.sub(
                r"[ \t]*<cachedir>[^<]*/var/cache/fontconfig</cachedir>\n?", "", text
            )
            with open(fonts_conf, "w", encoding="utf-8") as handle:
                handle.write(text)


def main():
    if sys.platform != "darwin":
        say("macos-bundle-gtk.py must run on macOS")
        return 1
    if len(sys.argv) != 2:
        say("usage: macos-bundle-gtk.py dist/Nullwave.app")
        return 1
    for tool in ("/usr/bin/otool", "/usr/bin/install_name_tool", "/usr/bin/codesign", "/usr/bin/plutil"):
        if not os.path.exists(tool):
            say("missing macOS tool: %s" % tool)
            return 1

    app = os.path.abspath(sys.argv[1])
    prefix = os.environ.get("NW_GTK_PREFIX") or "/usr/local/nw-gtk"
    main_bin = os.path.join(app, "Contents", "MacOS", "Nullwave")
    if not os.path.isfile(main_bin):
        say("missing main executable: %s" % main_bin)
        return 1

    libraries, order, main_deps = collect_libraries(main_bin)
    say("Bundling %d GTK 4 libraries..." % len(libraries))

    frameworks = os.path.join(app, "Contents", "Frameworks")
    if os.path.isdir(frameworks):
        shutil.rmtree(frameworks)
    os.makedirs(frameworks)

    for base in order:
        info = libraries[base]
        dest = os.path.join(frameworks, base)
        shutil.copyfile(info["real"], dest)
        mode = os.stat(info["real"]).st_mode & 0o777
        os.chmod(dest, mode | 0o644 | 0o200)
        rewrite_deps(dest, info["deps"], FRAMEWORKS_REL + base)
        sign(dest)

    rewrite_deps(main_bin, main_deps)
    sign(main_bin)

    # Make sure no bundled image still points into the build prefix.
    for check_path in [main_bin] + [os.path.join(frameworks, base) for base in order]:
        for dep in otool_deps(check_path):
            if is_system(dep):
                continue
            if not dep.startswith(FRAMEWORKS_REL):
                raise RuntimeError("%s still depends on %s" % (check_path, dep))

    copy_resources(app, prefix)

    # The bundled GTK 4 bottles need macOS 12 (Monterey) or newer; make
    # Info.plist say so before macos-app.sh signs the bundle.
    info_plist = os.path.join(app, "Contents", "Info.plist")
    plutil = run([
        "/usr/bin/plutil", "-replace", "LSMinimumSystemVersion", "-string", "12.0", info_plist
    ])
    if plutil.returncode != 0:
        raise RuntimeError("plutil failed for %s:\n%s" % (info_plist, plutil.stdout))

    # All load commands now point at Contents/Frameworks, so starting the
    # bundled binary proves dyld can load the bundled GTK 4 without the build
    # prefix.  Use --version: --check returns 1 on a headless runner because
    # there is no desktop display.
    check = run([main_bin, "--version"])
    if check.returncode != 0 or "nullwave" not in check.stdout:
        raise RuntimeError("bundled app failed --version:\n%s" % check.stdout)

    say("Bundled GTK 4 into %s (bundled app --version passed)." % app)
    return 0


if __name__ == "__main__":
    sys.exit(main())
