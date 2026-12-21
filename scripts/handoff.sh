#!/usr/bin/env bash
# Print a plain-text handoff note for maintainers of other platforms from a commit range.
#
# Usage:
#   scripts/handoff.sh <old-commit> [<new-commit>]
set -euo pipefail

if [[ $# -lt 1 || $# -gt 2 ]]; then
    echo "Usage: $0 <old-commit> [<new-commit>]" >&2
    exit 2
fi

OLD_REV="$1"
NEW_REV="${2:-HEAD}"
REPO_ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$REPO_ROOT"

python3 - "$OLD_REV" "$NEW_REV" <<'PY'
import re
import subprocess
import sys
import tomllib


def git(*args: str, check: bool = True) -> str:
    res = subprocess.run(["git", *args], capture_output=True, text=True)
    if check and res.returncode != 0:
        sys.stderr.write(res.stderr or f"git {' '.join(args)} failed\n")
        sys.exit(res.returncode)
    return res.stdout


def git_show(rev: str, path: str) -> str | None:
    res = subprocess.run(["git", "show", f"{rev}:{path}"], capture_output=True, text=True)
    return res.stdout if res.returncode == 0 else None


def parse_schema_version(src: str | None) -> int | None:
    if not src:
        return None
    m = re.search(r"pub const SETTINGS_SCHEMA_VERSION:\s*u32\s*=\s*(\d+)\s*;", src)
    return int(m.group(1)) if m else None


def parse_described_settings(src: str) -> dict[str, str]:
    start = src.find("pub fn setting_descriptors()")
    if start < 0:
        return {}
    end = src.find("pub fn setting_descriptor(", start)
    block = src[start:end if end > 0 else len(src)]
    entries: dict[str, str] = {}
    parts = block.split("SettingDescriptor {")
    for part in parts[1:]:
        m = re.search(r'id:\s*"([^"]+)"', part)
        if not m:
            continue
        sid = m.group(1)
        # Normalize whitespace so formatting-only diffs do not show up as changes.
        norm = " ".join(part.split())
        entries[sid] = norm
    return entries


def parse_settings_rs_fields(src: str) -> dict[str, str]:
    """Fallback for commits before settings_schema.rs existed."""
    structs: dict[str, dict[str, str]] = {}
    for m in re.finditer(r"pub struct (\w+)\s*\{(.*?)\n\}", src, re.DOTALL):
        name, body = m.group(1), m.group(2)
        fields: dict[str, str] = {}
        for fm in re.finditer(r"^\s*pub\s+(\w+)\s*:\s*([^,\n]+),", body, re.MULTILINE):
            fields[fm.group(1)] = fm.group(2).strip()
        structs[name] = fields
    out: dict[str, str] = {}
    for fname, ftype in structs.get("Settings", {}).items():
        if ftype in structs and ftype != "HotkeyBinding":
            for sub_name, sub_type in structs[ftype].items():
                out[f"{fname}.{sub_name}"] = sub_type
        else:
            out[fname] = ftype
    return out


def parse_modes(src: str | None) -> set[str]:
    if not src:
        return set()
    m = re.search(r"pub enum ModeKind\s*\{(.*?)\n\}", src, re.DOTALL)
    if not m:
        return set()
    cleaned = re.sub(r"//.*", "", m.group(1))
    cleaned = re.sub(r"\{[^}]*\}", "", cleaned)
    return {
        tok.strip().lower()
        for tok in cleaned.split(",")
        if tok.strip() and tok.strip() != "Custom" and re.fullmatch(r"[A-Z][A-Za-z0-9]*", tok.strip())
    }


def parse_style_groups(src: str | None) -> dict[str, str]:
    if not src:
        return {}
    start = src.find("const BUILT_IN_RULES:")
    if start < 0:
        return {}
    end = src.find("];", start)
    block = src[start:end if end > 0 else len(src)]
    groups: dict[str, str] = {}
    for part in block.split("BuiltInRule {")[1:]:
        m = re.search(r'id:\s*"([^"]+)"', part)
        if m:
            groups[m.group(1)] = " ".join(part.split())
    return groups


def flatten_toml(data: dict, prefix: str = "") -> dict[str, object]:
    flat: dict[str, object] = {}
    for k, v in data.items():
        key = f"{prefix}.{k}" if prefix else k
        if isinstance(v, dict):
            flat.update(flatten_toml(v, key))
        else:
            flat[key] = v
    return flat


def parse_parity_md_rows(src: str | None) -> dict[str, tuple[str, str]]:
    if not src:
        return {}
    rows: dict[str, tuple[str, str]] = {}
    for line in src.splitlines():
        if not line.startswith("| ") or line.startswith("| Feature |") or line.startswith("|---"):
            continue
        cols = [c.strip() for c in line.strip("|").split("|")]
        if len(cols) >= 4:
            rows[cols[0]] = (cols[1], cols[3])
    return rows


old_rev = git("rev-parse", "--short", sys.argv[1]).strip()
new_rev = git("rev-parse", "--short", sys.argv[2]).strip()
rev_range = f"{sys.argv[1]}..{sys.argv[2]}"

print(f"Onset handoff: {old_rev}..{new_rev}")
print()

# 1. Shared crates changed and commit subjects
changed_files = [l for l in git("diff", "--name-only", rev_range).splitlines() if l.strip()]
shared_crates = sorted({f.split("/")[1] for f in changed_files if f.startswith("crates/") and len(f.split("/")) > 1})
shared_commits = [l for l in git("log", "--oneline", rev_range, "--", "crates/").splitlines() if l.strip()]

print("Shared crates changed:")
if shared_crates:
    print("  Crates: " + ", ".join(shared_crates))
    for commit in shared_commits:
        print(f"  - {commit}")
else:
    print("  none")
print()

# 2. Described settings added, removed, or changed
old_schema = git_show(sys.argv[1], "crates/inflect-core/src/settings_schema.rs")
new_schema = git_show(sys.argv[2], "crates/inflect-core/src/settings_schema.rs")
print("Settings:")
if old_schema and new_schema:
    old_d = parse_described_settings(old_schema)
    new_d = parse_described_settings(new_schema)
    added = sorted(set(new_d) - set(old_d))
    removed = sorted(set(old_d) - set(new_d))
    changed = sorted(k for k in set(old_d) & set(new_d) if old_d[k] != new_d[k])
    if not (added or removed or changed):
        print("  no described setting changes")
    else:
        for k in added:
            print(f"  + added: {k}")
        for k in removed:
            print(f"  - removed: {k}")
        for k in changed:
            print(f"  ~ changed: {k}")
else:
    if new_schema and not old_schema:
        print(f"  settings_schema.rs introduced ({len(parse_described_settings(new_schema))} described settings)")
    old_s = git_show(sys.argv[1], "crates/inflect-core/src/settings.rs")
    new_s = git_show(sys.argv[2], "crates/inflect-core/src/settings.rs")
    old_f = parse_settings_rs_fields(old_s or "")
    new_f = parse_settings_rs_fields(new_s or "")
    added = sorted(set(new_f) - set(old_f))
    removed = sorted(set(old_f) - set(new_f))
    changed = sorted(k for k in set(old_f) & set(new_f) if old_f[k] != new_f[k])
    if not (added or removed or changed):
        print("  no Settings field changes")
    else:
        for k in added:
            print(f"  + added field: {k} ({new_f[k]})")
        for k in removed:
            print(f"  - removed field: {k}")
        for k in changed:
            print(f"  ~ changed field: {k} ({old_f[k]} -> {new_f[k]})")

# 3. Settings schema version
old_ver = parse_schema_version(git_show(sys.argv[1], "crates/inflect-engine/src/settings_store.rs"))
new_ver = parse_schema_version(git_show(sys.argv[2], "crates/inflect-engine/src/settings_store.rs"))
if old_ver != new_ver:
    print(f"  schema version: {old_ver} -> {new_ver}")
else:
    print(f"  schema version: unchanged ({new_ver})")
print()

# 4. Modes and app style groups
old_modes = parse_modes(git_show(sys.argv[1], "crates/inflect-core/src/mode.rs"))
new_modes = parse_modes(git_show(sys.argv[2], "crates/inflect-core/src/mode.rs"))
old_styles = parse_style_groups(git_show(sys.argv[1], "crates/inflect-core/src/style.rs"))
new_styles = parse_style_groups(git_show(sys.argv[2], "crates/inflect-core/src/style.rs"))
print("Modes and app style groups:")
modes_added = sorted(new_modes - old_modes)
modes_removed = sorted(old_modes - new_modes)
styles_added = sorted(set(new_styles) - set(old_styles))
styles_removed = sorted(set(old_styles) - set(new_styles))
styles_changed = sorted(k for k in set(old_styles) & set(new_styles) if old_styles[k] != new_styles[k])
if not any([modes_added, modes_removed, styles_added, styles_removed, styles_changed]):
    print("  no changes")
else:
    for m in modes_added:
        print(f"  + mode added: {m}")
    for m in modes_removed:
        print(f"  - mode removed: {m}")
    for s in styles_added:
        print(f"  + style group added: {s}")
    for s in styles_removed:
        print(f"  - style group removed: {s}")
    for s in styles_changed:
        print(f"  ~ style group changed: {s}")
print()

# 5. Design tokens
old_tok_src = git_show(sys.argv[1], "design/tokens.toml")
new_tok_src = git_show(sys.argv[2], "design/tokens.toml")
print("Design tokens:")
if old_tok_src and new_tok_src:
    old_t = flatten_toml(tomllib.loads(old_tok_src))
    new_t = flatten_toml(tomllib.loads(new_tok_src))
    t_added = sorted(set(new_t) - set(old_t))
    t_removed = sorted(set(old_t) - set(new_t))
    t_changed = sorted(k for k in set(old_t) & set(new_t) if old_t[k] != new_t[k])
    if not (t_added or t_removed or t_changed):
        print("  no changes")
    else:
        for k in t_added:
            print(f"  + added: {k} = {new_t[k]}")
        for k in t_removed:
            print(f"  - removed: {k}")
        for k in t_changed:
            print(f"  ~ changed: {k} ({old_t[k]} -> {new_t[k]})")
elif new_tok_src and not old_tok_src:
    count = len(flatten_toml(tomllib.loads(new_tok_src)))
    print(f"  design/tokens.toml introduced ({count} token values)")
else:
    if "apps/macos/Inflect/Alpine.swift" in changed_files:
        print("  design/tokens.toml not present; apps/macos/Inflect/Alpine.swift changed")
    else:
        print("  no changes")
print()

# 6. Parity entries changed and gaps
old_par_src = git_show(sys.argv[1], "docs/parity.toml")
new_par_src = git_show(sys.argv[2], "docs/parity.toml")
print("Parity:")
if old_par_src and new_par_src:
    old_p = tomllib.loads(old_par_src)
    new_p = tomllib.loads(new_par_src)
    platforms = new_p.get("platforms", [])
    old_map = {f["id"]: f for f in old_p.get("features", [])}
    new_map = {f["id"]: f for f in new_p.get("features", [])}
    p_added = [f for f in new_p.get("features", []) if f["id"] not in old_map]
    p_removed = [f for f in old_p.get("features", []) if f["id"] not in new_map]
    p_changed = [f for f in new_p.get("features", []) if f["id"] in old_map and old_map[f["id"]] != f]
    if not (p_added or p_removed or p_changed):
        print("  no parity entry changes")
    else:
        for f in p_added:
            st = ", ".join(f"{p}={f[p]['status']}" for p in platforms if p in f)
            print(f"  + added: {f['id']} ({f['title']}) [{st}]")
        for f in p_removed:
            print(f"  - removed: {f['id']} ({f['title']})")
        for f in p_changed:
            st = ", ".join(f"{p}={f[p]['status']}" for p in platforms if p in f)
            print(f"  ~ changed: {f['id']} ({f['title']}) [{st}]")
        gap_entries = []
        for f in p_added + p_changed:
            statuses = {p: f[p]["status"] for p in platforms if p in f}
            if "done" in statuses.values():
                behind = [f"{p}={s}" for p, s in statuses.items() if s not in ("done", "shared", "not-applicable")]
                if behind:
                    gap_entries.append((f["id"], f["title"], ", ".join(behind)))
        if gap_entries:
            print("  Changed entries with a platform gap:")
            for fid, title, behind in gap_entries:
                print(f"    - {fid}: {title} ({behind})")
elif new_par_src and not old_par_src:
    new_p = tomllib.loads(new_par_src)
    platforms = new_p.get("platforms", [])
    print(f"  docs/parity.toml introduced ({len(new_p.get('features', []))} features across {', '.join(platforms)})")
    for p in platforms:
        gaps = []
        for f in new_p.get("features", []):
            statuses = {pl: f[pl]["status"] for pl in platforms if pl in f}
            if any(s == "done" for pl, s in statuses.items() if pl != p) and statuses.get(p) not in ("done", "shared", "not-applicable"):
                gaps.append(f["id"])
        if gaps:
            print(f"  {p} gaps ({len(gaps)}): {', '.join(gaps[:10])}" + (" ..." if len(gaps) > 10 else ""))
else:
    old_md = parse_parity_md_rows(git_show(sys.argv[1], "docs/PARITY.md"))
    new_md = parse_parity_md_rows(git_show(sys.argv[2], "docs/PARITY.md"))
    added_r = [k for k in new_md if k not in old_md]
    removed_r = [k for k in old_md if k not in new_md]
    changed_r = [k for k in new_md if k in old_md and old_md[k] != new_md[k]]
    if not (added_r or removed_r or changed_r):
        print("  no parity entry changes")
    else:
        for k in added_r:
            mac_s, win_s = new_md[k]
            print(f"  + added: {k}")
            print(f"      Mac:     {mac_s.split('. ')[0]}")
            print(f"      Windows: {win_s.split('. ')[0]}")
        for k in removed_r:
            print(f"  - removed: {k}")
        for k in changed_r:
            mac_s, win_s = new_md[k]
            print(f"  ~ changed: {k}")
            print(f"      Mac:     {mac_s.split('. ')[0]}")
            print(f"      Windows: {win_s.split('. ')[0]}")
        gap_rows = []
        for k in added_r + changed_r:
            mac_s, win_s = new_md[k]
            mac_done = mac_s.lower().startswith("done")
            win_done = win_s.lower().startswith(("done", "shared"))
            if mac_done and not win_done:
                gap_rows.append((k, "Windows: " + win_s.split(". ")[0]))
            elif win_done and not mac_done:
                gap_rows.append((k, "Mac: " + mac_s.split(". ")[0]))
        if gap_rows:
            print("  Changed entries with a platform gap:")
            for k, detail in gap_rows:
                print(f"    - {k} ({detail})")
PY
