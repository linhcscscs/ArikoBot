#!/usr/bin/env python3
"""Sync Ariko Bot UI v2 theme tokens from design-system/ariko-bot/tokens.json to ui-native/src/theme.rs.

Usage:
  python tools/sync_tokens_rust.py          # write generated block into ui-native/src/theme.rs
  python tools/sync_tokens_rust.py --check  # exit 0 if in sync, exit 1 if drifted
"""
from __future__ import annotations

import argparse
import difflib
import json
import re
import sys
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parent.parent
DEFAULT_TOKENS = ROOT / "design-system" / "ariko-bot" / "tokens.json"
DEFAULT_THEME_RS = ROOT / "ui-native" / "src" / "theme.rs"

BEGIN_MARKER = "// BEGIN GENERATED TOKENS (tools/sync_tokens_rust.py)"
END_MARKER = "// END GENERATED TOKENS"

THEME_ORDER = ("light", "dark", "simple", "cyber", "cinema", "contrast")
MASCOT_THEMES = {"light", "dark"}

COLOR_KEYS = (
    "bg",
    "panel",
    "panel2",
    "line",
    "text",
    "mute",
    "accent",
    "accent2",
    "on-accent",
    "err",
    "on-err",
    "rail",
    "rail-text",
    "rail-on",
    "rail-mark",
    "colbg",
    "sel",
    "cue",
)
DIM_KEYS = ("r", "rc")

_REF_RE = re.compile(r"^\{([a-zA-Z0-9_.-]+)\}$")
_HEX_RE = re.compile(r"^#([0-9a-fA-F]{6})$")
_PX_RE = re.compile(r"^([0-9]+(?:\.[0-9]+)?)px$")


def _resolve_ref(raw: dict[str, Any], value: Any, seen: set[str] | None = None) -> Any:
    if not isinstance(value, str):
        return value
    m = _REF_RE.match(value.strip())
    if not m:
        return value
    ref = m.group(1)
    seen = seen or set()
    if ref in seen:
        raise ValueError(f"Circular token reference: {ref}")
    seen.add(ref)
    node: Any = raw
    for part in ref.split("."):
        if not isinstance(node, dict) or part not in node:
            raise KeyError(f"Unresolved token reference: {{{ref}}}")
        node = node[part]
    if isinstance(node, dict) and "$value" in node:
        return _resolve_ref(raw, node["$value"], seen)
    return _resolve_ref(raw, node, seen)


def _parse_hex(val: Any, ctx: str) -> str:
    if not isinstance(val, str):
        raise ValueError(f"Expected hex string for {ctx}, got {val!r}")
    m = _HEX_RE.match(val.strip())
    if not m:
        raise ValueError(f"Invalid #rrggbb hex for {ctx}: {val!r}")
    return f"0x{m.group(1).lower()}"


def _parse_px(val: Any, ctx: str) -> float:
    if not isinstance(val, str):
        raise ValueError(f"Expected px dimension for {ctx}, got {val!r}")
    m = _PX_RE.match(val.strip())
    if not m:
        raise ValueError(f"Invalid px dimension for {ctx}: {val!r}")
    return float(m.group(1))


def load_tokens(path: Path = DEFAULT_TOKENS) -> dict[str, dict[str, Any]]:
    """Load design-system/ariko-bot/tokens.json and resolve all 6 semantic themes."""
    raw = json.loads(path.read_text(encoding="utf-8"))
    semantic = raw.get("semantic")
    if not isinstance(semantic, dict):
        raise ValueError("tokens.json missing 'semantic' object")

    themes: dict[str, dict[str, Any]] = {}
    for name in THEME_ORDER:
        block = semantic.get(name)
        if not isinstance(block, dict):
            raise KeyError(f"tokens.json missing semantic.{name}")
        scheme = _resolve_ref(raw, block["color-scheme"]["$value"])
        entry: dict[str, Any] = {
            "dark": scheme == "dark",
            "mascot": name in MASCOT_THEMES,
        }
        for key in COLOR_KEYS:
            if key not in block:
                raise KeyError(f"tokens.json missing semantic.{name}.{key}")
            resolved = _resolve_ref(raw, block[key]["$value"])
            entry[key] = _parse_hex(resolved, f"semantic.{name}.{key}")
        for key in DIM_KEYS:
            if key not in block:
                raise KeyError(f"tokens.json missing semantic.{name}.{key}")
            resolved = _resolve_ref(raw, block[key]["$value"])
            entry[key] = _parse_px(resolved, f"semantic.{name}.{key}")
        themes[name] = entry
    return themes


def _fmt_f32(v: float) -> str:
    return f"{v:.1f}" if v.is_integer() else f"{v:g}"


def render_theme_consts(tokens: dict[str, dict[str, Any]]) -> str:
    """Render Rust `const LIGHT..CONTRAST: Look` definitions matching ui-native/src/theme.rs."""
    lines = [BEGIN_MARKER]
    for name in THEME_ORDER:
        t = tokens[name]
        const_name = name.upper()
        dark = "true" if t["dark"] else "false"
        mascot = "true" if t["mascot"] else "false"
        lines.append(
            f"const {const_name}: Look = Look {{\n"
            f"    dark: {dark}, bg: {t['bg']}, panel: {t['panel']}, panel2: {t['panel2']}, line: {t['line']},\n"
            f"    text: {t['text']}, mute: {t['mute']}, accent: {t['accent']}, accent2: {t['accent2']}, on_accent: {t['on-accent']},\n"
            f"    err: {t['err']}, on_err: {t['on-err']},\n"
            f"    frame: Frame {{ rail: {t['rail']}, rail_text: {t['rail-text']}, rail_on: {t['rail-on']}, rail_mark: {t['rail-mark']}, colbg: {t['colbg']}, sel: {t['sel']}, cue: {t['cue']}, r: {_fmt_f32(t['r'])}, rc: {_fmt_f32(t['rc'])}, mascot: {mascot} }},\n"
            f"}};"
        )
    lines.append(END_MARKER)
    return "\n".join(lines)


def _replace_generated_block(src: str, generated: str) -> str:
    start = src.find(BEGIN_MARKER)
    end = src.find(END_MARKER)
    if start == -1 or end == -1 or end < start:
        raise ValueError(f"Markers {BEGIN_MARKER!r} .. {END_MARKER!r} not found in target file")
    end_after = end + len(END_MARKER)
    return src[:start] + generated + src[end_after:]


def main(check_only: bool | None = None, argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Sync UI v2 tokens.json to ui-native/src/theme.rs")
    parser.add_argument("--check", action="store_true", help="Exit non-zero if theme.rs is out of sync")
    parser.add_argument("--tokens", type=Path, default=DEFAULT_TOKENS, help="Path to tokens.json")
    parser.add_argument("--target", type=Path, default=DEFAULT_THEME_RS, help="Path to ui-native/src/theme.rs")
    args = parser.parse_args(argv)

    is_check = args.check if check_only is None else check_only
    tokens = load_tokens(args.tokens)
    generated = render_theme_consts(tokens)

    current = args.target.read_text(encoding="utf-8")
    newline = "\r\n" if "\r\n" in current else "\n"
    normalized_current = current.replace("\r\n", "\n")
    updated_normalized = _replace_generated_block(normalized_current, generated)

    if is_check:
        if normalized_current != updated_normalized:
            diff = difflib.unified_diff(
                normalized_current.splitlines(keepends=True),
                updated_normalized.splitlines(keepends=True),
                fromfile=str(args.target),
                tofile=f"{args.target} (expected from {args.tokens.name})",
            )
            sys.stderr.writelines(diff)
            sys.stderr.write("\nERROR: ui-native/src/theme.rs is out of sync with tokens.json. Run: python tools/sync_tokens_rust.py\n")
            return 1
        print(f"OK sync_tokens_rust ({len(tokens)} themes in sync)")
        return 0

    args.target.write_text(updated_normalized.replace("\n", newline), encoding="utf-8")
    print(f"Synced {len(tokens)} themes to {args.target}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
