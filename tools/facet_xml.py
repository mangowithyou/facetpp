#!/usr/bin/env python3
"""facet-xml — Zero-Dependency XML Inspector, Validator, Query, Diff, Formatter & Safe Patcher.
Works on RDR2 system.xml, Android manifests/layouts, Unity XML/.csproj, LML install.xml, SVG, etc.
"""
import argparse
import json
import os
import shutil
import sys
import tempfile
import xml.etree.ElementTree as ET


def _strip_ns(tag: str) -> str:
    return tag.split("}", 1)[1] if "}" in tag else tag


MAX_XML_BYTES = 32 * 1024 * 1024


def _load_xml(path: str) -> tuple[ET.ElementTree, str]:
    if os.path.getsize(path) > MAX_XML_BYTES:
        raise ValueError(f"XML file exceeds {MAX_XML_BYTES // (1024 * 1024)} MiB safety limit: {path}")
    with open(path, "rb") as f:
        raw = f.read()
    enc = "utf-8"
    if raw.startswith((b"\xff\xfe", b"\xfe\xff")) or (b"\x00" in raw[:120] and len(raw) > 8):
        enc = "utf-16"
    elif raw.startswith(b"\xef\xbb\xbf"):
        enc = "utf-8-sig"
    txt = raw.decode(enc, errors="replace")
    if "<!ENTITY" in txt.upper():
        raise ValueError("Rejected XML containing <!ENTITY declaration (entity-expansion protection)")
    root = ET.fromstring(txt)
    return ET.ElementTree(root), enc


def _save_xml(tree: ET.ElementTree, dest: str, enc: str) -> None:
    dest_abs = os.path.abspath(dest)
    if os.path.isdir(dest_abs):
        raise ValueError(f"output path is a directory: {dest_abs}")
    parent = os.path.dirname(dest_abs) or "."
    os.makedirs(parent, exist_ok=True)
    fd, tmp = tempfile.mkstemp(dir=parent, prefix=".facet_xml_")
    try:
        with os.fdopen(fd, "wb") as f:
            tree.write(f, encoding=enc, xml_declaration=True)
        os.replace(tmp, dest_abs)
    except Exception:
        try:
            os.unlink(tmp)
        except OSError:
            pass
        raise


def _flatten(elem: ET.Element, prefix: str = "", out: dict | None = None) -> dict:
    if out is None:
        out = {}
    path = f"{prefix}/{_strip_ns(elem.tag)}"
    if elem.attrib:
        for k, v in sorted(elem.attrib.items()):
            out[f"{path}[@{_strip_ns(k)}]"] = v
    txt = (elem.text or "").strip()
    if txt:
        out[path] = txt
    counts: dict[str, int] = {}
    for ch in elem:
        t = _strip_ns(ch.tag)
        counts[t] = counts.get(t, 0) + 1
    seen: dict[str, int] = {}
    for ch in elem:
        t = _strip_ns(ch.tag)
        idx = seen.get(t, 0)
        seen[t] = idx + 1
        sub = f"{path}" if counts[t] == 1 else f"{path}[{idx}]"
        _flatten(ch, sub, out)
    return out


def cmd_validate(path: str) -> dict:
    try:
        tree, enc = _load_xml(path)
        root = tree.getroot()
        tags = {}
        depth = 0
        def walk(e, d):
            nonlocal depth
            depth = max(depth, d)
            t = _strip_ns(e.tag)
            tags[t] = tags.get(t, 0) + 1
            for c in e:
                walk(c, d + 1)
        walk(root, 1)
        return {"ok": True, "file": path, "encoding": enc, "root": _strip_ns(root.tag), "elements": sum(tags.values()), "max_depth": depth, "unique_tags": len(tags)}
    except (OSError, ValueError, ET.ParseError) as e:
        return {"ok": False, "file": path, "err": str(e)}


def cmd_query(path: str, expr: str) -> dict:
    tree, enc = _load_xml(path)
    root = tree.getroot()
    try:
        hits = root.findall(expr)
    except (SyntaxError, KeyError, TypeError, ValueError):
        hits = []
    if not hits:
        # Fallback: match bare tag name anywhere
        hits = [e for e in root.iter() if _strip_ns(e.tag) == expr]
    rows = [{"tag": _strip_ns(h.tag), "attrib": dict(h.attrib), "text": (h.text or "").strip()} for h in hits[:200]]
    return {"ok": True, "file": path, "encoding": enc, "expr": expr, "count": len(hits), "matches": rows}


def cmd_diff(pa: str, pb: str) -> dict:
    ta, _ = _load_xml(pa)
    tb, _ = _load_xml(pb)
    fa = _flatten(ta.getroot())
    fb = _flatten(tb.getroot())
    keys = sorted(set(fa) | set(fb))
    changed = []
    added = []
    removed = []
    for k in keys:
        if k not in fa:
            added.append({"path": k, "value": fb[k]})
        elif k not in fb:
            removed.append({"path": k, "value": fa[k]})
        elif fa[k] != fb[k]:
            changed.append({"path": k, "before": fa[k], "after": fb[k]})
    return {"ok": True, "a": pa, "b": pb, "changed": changed, "added": added, "removed": removed}


def cmd_set(path: str, xpath: str, key: str, value: str, out_path: str | None, indent: bool = True, dry_run: bool = False) -> dict:
    tree, enc = _load_xml(path)
    root = tree.getroot()
    try:
        targets = root.findall(xpath)
    except (SyntaxError, KeyError, TypeError, ValueError):
        targets = []
    if not targets:
        targets = [e for e in root.iter() if _strip_ns(e.tag) == xpath]
    if not targets:
        return {"ok": False, "err": f"no elements matched '{xpath}'"}
    for t in targets:
        if key == "text":
            t.text = value
        else:
            t.attrib[key] = value
    dest = out_path or path
    backup = None
    if not dry_run:
        if os.path.abspath(dest) == os.path.abspath(path) and os.path.exists(dest):
            backup = dest + ".bak"
            if not os.path.exists(backup):
                shutil.copy2(dest, backup)
        if indent:
            ET.indent(tree, space="  ")
        _save_xml(tree, dest, enc)
    return {"ok": True, "file": dest, "encoding": enc, "backup": backup, "updated": len(targets), "key": key, "value": value, "dry_run": dry_run}


def cmd_format(path: str, out_path: str | None) -> dict:
    tree, enc = _load_xml(path)
    ET.indent(tree, space="  ")
    dest = out_path or path
    backup = None
    if os.path.abspath(dest) == os.path.abspath(path) and os.path.exists(dest):
        backup = dest + ".bak"
        if not os.path.exists(backup):
            shutil.copy2(dest, backup)
    _save_xml(tree, dest, enc)
    return {"ok": True, "file": dest, "encoding": enc, "backup": backup}


def main():
    ap = argparse.ArgumentParser(prog="facet-xml")
    sp = ap.add_subparsers(dest="cmd", required=True)
    p_v = sp.add_parser("validate"); p_v.add_argument("file")
    p_q = sp.add_parser("query"); p_q.add_argument("file"); p_q.add_argument("expr")
    p_d = sp.add_parser("diff"); p_d.add_argument("a"); p_d.add_argument("b")
    p_f = sp.add_parser("format"); p_f.add_argument("file"); p_f.add_argument("-o", "--out")
    p_s = sp.add_parser("set"); p_s.add_argument("file"); p_s.add_argument("xpath"); p_s.add_argument("key"); p_s.add_argument("value"); p_s.add_argument("-o", "--out"); p_s.add_argument("--no-indent", action="store_true"); p_s.add_argument("--dry-run", action="store_true")
    a = ap.parse_args()
    try:
        if a.cmd == "validate":
            res = cmd_validate(a.file)
        elif a.cmd == "query":
            res = cmd_query(a.file, a.expr)
        elif a.cmd == "diff":
            res = cmd_diff(a.a, a.b)
        elif a.cmd == "format":
            res = cmd_format(a.file, a.out)
        else:
            res = cmd_set(a.file, a.xpath, a.key, a.value, a.out, indent=not a.no_indent, dry_run=a.dry_run)
    except (OSError, ValueError, ET.ParseError, SyntaxError, KeyError) as e:
        res = {"ok": False, "err": str(e)}
    print(json.dumps(res, indent=2))
    if not res.get("ok"):
        sys.exit(1)


if __name__ == "__main__":
    main()
