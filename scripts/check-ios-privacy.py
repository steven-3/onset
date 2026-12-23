#!/usr/bin/env python3
"""Compare the privacy manifests of a built iPhone app with what its programs link.

App Store Connect refuses an upload that uses one of Apple's "required reason" APIs without naming
its category in PrivacyInfo.xcprivacy. The app and each extension answer for themselves.

Usage: python3 scripts/check-ios-privacy.py path/to/Onset.app
"""

from __future__ import annotations

import pathlib
import plistlib
import subprocess
import sys

# https://developer.apple.com/documentation/bundleresources/app-privacy-configuration/nsprivacyaccessedapitypes/nsprivacyaccessedapitype
# C functions and constants are linked by name. Objective-C methods show up as selectors.
SYMBOLS = {
    "FileTimestamp": {
        "_stat", "_lstat", "_fstat", "_fstatat",
        "_getattrlist", "_fgetattrlist", "_getattrlistat", "_getattrlistbulk",
        "_NSFileCreationDate", "_NSFileModificationDate",
        "_NSURLCreationDateKey", "_NSURLContentModificationDateKey",
    },
    "SystemBootTime": {"_mach_absolute_time"},
    "DiskSpace": {
        "_statfs", "_fstatfs", "_statvfs", "_fstatvfs",
        "_NSFileSystemFreeSize", "_NSFileSystemSize",
        "_NSURLVolumeAvailableCapacityKey", "_NSURLVolumeTotalCapacityKey",
        "_NSURLVolumeAvailableCapacityForImportantUsageKey",
        "_NSURLVolumeAvailableCapacityForOpportunisticUsageKey",
    },
    "UserDefaults": {"_OBJC_CLASS_$_NSUserDefaults"},
}
SELECTORS = {
    "FileTimestamp": {"fileModificationDate"},
    "SystemBootTime": {"systemUptime"},
    "ActiveKeyboards": {"activeInputModes"},
}
PREFIX = "NSPrivacyAccessedAPICategory"


def output(*command: str) -> str:
    return subprocess.run(command, check=True, capture_output=True, text=True).stdout


def programs(bundle: pathlib.Path) -> list[pathlib.Path]:
    """The bundle's own executable, and the library beside it that a debug build moves the code to."""
    name = plistlib.loads((bundle / "Info.plist").read_bytes())["CFBundleExecutable"]
    return [path for path in (bundle / name, bundle / f"{name}.debug.dylib") if path.is_file()]


def used(bundle: pathlib.Path) -> dict[str, set[str]]:
    names: set[str] = set()
    selectors: set[str] = set()
    for program in programs(bundle):
        names.update(output("xcrun", "nm", "-u", str(program)).split())
        section = output("xcrun", "otool", "-X", "-v", "-s", "__TEXT", "__objc_methname", str(program))
        selectors.update(line.split()[-1] for line in section.splitlines() if line.strip())
    found: dict[str, set[str]] = {}
    for table, seen in ((SYMBOLS, names), (SELECTORS, selectors)):
        for category, wanted in table.items():
            if hits := wanted & seen:
                found.setdefault(category, set()).update(hits)
    return found


def declared(bundle: pathlib.Path) -> set[str]:
    manifest = bundle / "PrivacyInfo.xcprivacy"
    if not manifest.is_file():
        return set()
    entries = plistlib.loads(manifest.read_bytes()).get("NSPrivacyAccessedAPITypes", [])
    return {
        entry["NSPrivacyAccessedAPIType"].removeprefix(PREFIX)
        for entry in entries
        if entry["NSPrivacyAccessedAPITypeReasons"]
    }


def main() -> int:
    app = pathlib.Path(sys.argv[1])
    failed = False
    for bundle in [app, *sorted((app / "PlugIns").glob("*.appex"))]:
        uses, says = used(bundle), declared(bundle)
        for category in sorted(uses.keys() - says):
            failed = True
            sys.stderr.write(
                f"privacy: {bundle.name} uses {', '.join(sorted(uses[category]))} and its "
                f"PrivacyInfo.xcprivacy does not name {PREFIX}{category}\n"
            )
        print(f"privacy: {bundle.name} uses {', '.join(sorted(uses)) or 'nothing'}, names {', '.join(sorted(says)) or 'nothing'}")
    return 1 if failed else 0


if __name__ == "__main__":
    raise SystemExit(main())
