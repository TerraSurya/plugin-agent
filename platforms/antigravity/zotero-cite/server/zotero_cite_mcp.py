#!/usr/bin/env python3
"""Zotero & CSL Citation MCP Server for Google Antigravity (`zotero-cite_core`).

Provides:
- Interactive MCP App UI (`ui://zotero-cite/app.html`) in Side Pane (`aux_pane`), Sidebar (`global`), and inline chat
- 3-Tier Zotero Backend (`localhost:23119` Desktop, `api.zotero.org` Web API v3, Local CSL Vault)
- IEEE / APA 7th / RIS (.ris for Mendeley) / BibTeX (.bib) / CSL-JSON import & export
- `.docx` Live Citation Field Auditor & Injector (Zotero CSL, Mendeley CSL, & Native Word `CITATION`/`BIBLIOGRAPHY` OOXML dialects)
"""

from __future__ import annotations

import json
import sys
from pathlib import Path
from typing import Any

SERVER_DIR = Path(__file__).resolve().parent
if str(SERVER_DIR) not in sys.path:
    sys.path.insert(0, str(SERVER_DIR))

from fastmcp import FastMCP
from fastmcp.tools import ToolResult
from mcp.types import TextContent

from backends import HybridZoteroBackend
from csl_formatter import (
    export_to_bibtex,
    export_to_ris,
    format_apa7_entry,
    format_ieee_entry,
    make_citekey,
    normalize_to_csl_item,
)
from docx_csl_injector import audit_docx_citations, inject_docx_csl_fields

APP_URI = "ui://zotero-cite/app.html"
UI_HTML_PATH = SERVER_DIR / "ui" / "app.html"

PANE_META = {
    "ui": {"resourceUri": APP_URI},
    "com.google.antigravity/ui": {
        "entrypoints": [
            {"type": "aux_pane", "title": "Zotero Citations"},
            {"type": "global", "title": "Zotero Citations"},
        ]
    },
}

APP_ONLY_META = {"ui": {"visibility": ["app"]}}

mcp = FastMCP("zotero-cite")
backend = HybridZoteroBackend()


def _build_ui_payload(query: str = "", collection: str = "", limit: int = 100) -> dict[str, Any]:
    items_raw = backend.list_items(query=query, collection=collection, limit=limit)
    ui_items: list[dict[str, Any]] = []
    for idx, it in enumerate(items_raw, 1):
        num = it.get("_number") or idx
        authors = it.get("author") or []
        a_names = [a.get("literal") or f"{a.get('given', '')} {a.get('family', '')}".strip() for a in authors]
        if len(a_names) > 3:
            authors_txt = f"{a_names[0]} et al."
        else:
            authors_txt = ", ".join(x for x in a_names if x) or "Unknown"
        dp = (it.get("issued") or {}).get("date-parts") or []
        year = str(dp[0][0]) if dp and dp[0] else ""
        _, apa_bib = format_apa7_entry(it)
        ui_items.append(
            {
                "id": it.get("id", f"ITEM-{idx}"),
                "number": it.get("_number"),
                "citekey": it.get("citekey") or make_citekey(it, idx),
                "title": it.get("title", "Untitled"),
                "authorsText": authors_txt,
                "venue": it.get("container-title") or it.get("journalAbbreviation") or "",
                "year": year,
                "doi": it.get("DOI", ""),
                "collection": it.get("_collection", "Default"),
                "ieeeBib": format_ieee_entry(it, num).replace("*", ""),
                "apaBib": apa_bib.replace("*", ""),
                "bibtex": export_to_bibtex([it]).strip(),
                "ris": export_to_ris([it]).strip(),
            }
        )
    return {
        "status": backend.status(),
        "collections": backend.list_collections(),
        "items": ui_items,
    }


@mcp.resource(
    APP_URI,
    name="Zotero & CSL Citation Library UI",
    mime_type="text/html;profile=mcp-app",
    meta={"ui": {"prefersBorder": False}},
)
def zotero_library_app_html() -> str:
    return UI_HTML_PATH.read_text(encoding="utf-8")


@mcp.tool(
    name="open_library",
    title="Zotero Citations",
    description="Open the interactive Zotero & CSL Citation Library viewer in the side pane or inline chat.",
    meta=PANE_META,
)
def open_library(query: str = "", collection: str = "", limit: int = 100) -> ToolResult:
    payload = _build_ui_payload(query=query, collection=collection, limit=limit)
    summary = (
        f"Opened Zotero & CSL Citation Library ({len(payload['items'])} items shown, "
        f"active tier: {payload['status']['activeTier']})."
    )
    return ToolResult(
        content=[TextContent(type="text", text=summary)],
        structured_content=payload,
    )


@mcp.tool(
    name="zotero_app_fetch_library",
    description="Internal app-only data loader for Zotero Citations MCP App UI.",
    meta=APP_ONLY_META,
)
def zotero_app_fetch_library(query: str = "", collection: str = "") -> ToolResult:
    payload = _build_ui_payload(query=query, collection=collection, limit=200)
    return ToolResult(
        content=[TextContent(type="text", text="ok")],
        structured_content=payload,
    )


@mcp.tool(
    name="status",
    description="Check connection status across Zotero Desktop (localhost:23119), Zotero Cloud Web API v3, uv zotero-mcp, and the Local CSL Vault.",
)
def status() -> dict[str, Any]:
    return backend.status()


def _extract_and_sort_reference_entries(loaded: Any) -> list[dict[str, Any]]:
    """Extract reference dicts from loaded JSON (array or wrapper dict) and sort by explicit `number` (1..N) when present."""
    entries: list[dict[str, Any]] = []
    from_entries_key = False
    if isinstance(loaded, list):
        entries = [x for x in loaded if isinstance(x, dict)]
    elif isinstance(loaded, dict):
        for key in ("entries", "references", "items", "citations"):
            if isinstance(loaded.get(key), list):
                entries = [x for x in loaded[key] if isinstance(x, dict)]
                from_entries_key = key == "entries"
                break
        else:
            entries = [loaded]

    def _sort_key(pair: tuple[int, dict[str, Any]]) -> tuple[int, int, int]:
        idx, item = pair
        raw_n = item.get("number") if item.get("number") is not None else item.get("_number")
        if isinstance(raw_n, int) and not isinstance(raw_n, bool):
            return (0, raw_n, idx)
        if from_entries_key and isinstance(raw_n, str) and raw_n.strip().isdigit():
            return (0, int(raw_n.strip()), idx)
        return (1, idx, idx)

    if any(
        (isinstance(it.get("number"), int) and not isinstance(it.get("number"), bool))
        or (isinstance(it.get("_number"), int) and not isinstance(it.get("_number"), bool))
        or (from_entries_key and isinstance(it.get("number"), str) and it["number"].strip().isdigit())
        for it in entries
    ):
        entries = [it for _, it in sorted(enumerate(entries), key=_sort_key)]
    return entries


@mcp.tool(
    name="import_references",
    description="Import a JSON file or JSON array of reference metadata (OpenAlex, CSL-JSON, citation_map.json, or manuscript citation metadata) into a named Zotero/CSL collection, preserving sequential `number` (1..N) ordering.",
)
def import_references(
    source_json_path: str = "",
    items_json: str = "",
    collection: str = "Default",
    tags: list[str] | None = None,
    push_to_zotero_cloud: bool = False,
) -> dict[str, Any]:
    raw_list: list[dict[str, Any]] = []
    if source_json_path.strip():
        p = Path(source_json_path).expanduser().resolve()
        loaded = json.loads(p.read_text(encoding="utf-8"))
        raw_list.extend(_extract_and_sort_reference_entries(loaded))
    if items_json.strip():
        parsed = json.loads(items_json)
        raw_list.extend(_extract_and_sort_reference_entries(parsed))

    if not raw_list:
        raise ValueError("Provide either source_json_path or items_json containing at least 1 reference.")

    return backend.upsert_items(
        raw_list,
        collection=collection,
        tags=tags,
        push_to_web=push_to_zotero_cloud,
    )


@mcp.tool(
    name="add_by_identifier",
    description="Fetch verified metadata for one or more DOIs or arXiv IDs (from CrossRef/arXiv) and save them to the Zotero/CSL library.",
)
def add_by_identifier(
    identifiers: list[str],
    collection: str = "Default",
    tags: list[str] | None = None,
    push_to_zotero_cloud: bool = False,
) -> dict[str, Any]:
    resolved: list[dict[str, Any]] = []
    errors: list[dict[str, str]] = []
    for ident in identifiers:
        if not ident.strip():
            continue
        try:
            resolved.append(backend.resolve_doi_metadata(ident))
        except Exception as exc:
            errors.append({"identifier": ident, "error": str(exc)})

    res = (
        backend.upsert_items(resolved, collection=collection, tags=tags, push_to_web=push_to_zotero_cloud)
        if resolved
        else {"added": 0, "updated": 0}
    )
    res["resolvedCount"] = len(resolved)
    res["errors"] = errors
    return res


@mcp.tool(
    name="export_bibliography",
    description="Export references from a collection (or all items) to .ris (Mendeley & Zotero 1-click import), .bib (BibTeX), .csl.json, IEEE, or APA 7th format, optionally saving to disk.",
)
def export_bibliography(
    format: str = "ris",
    collection: str = "",
    output_path: str = "",
    query: str = "",
) -> dict[str, Any]:
    fmt = format.lower().strip()
    items = backend.list_items(query=query, collection=collection, limit=500)
    if not items:
        raise ValueError("No items found in the requested collection/query to export.")

    if fmt == "ris":
        text = export_to_ris(items)
    elif fmt in ("bib", "bibtex"):
        text = export_to_bibtex(items)
    elif fmt in ("csl", "csl-json", "json"):
        clean = [{k: v for k, v in normalize_to_csl_item(it, i).items() if not k.startswith("_")} for i, it in enumerate(items, 1)]
        text = json.dumps(clean, indent=2, ensure_ascii=False) + "\n"
    elif fmt == "ieee":
        text = "\n".join(format_ieee_entry(it, it.get("_number") or i) for i, it in enumerate(items, 1)) + "\n"
    elif fmt in ("apa", "apa7", "apa-7"):
        rows = [format_apa7_entry(it)[1] for it in items]
        text = "\n".join(sorted(rows)) + "\n"
    else:
        raise ValueError("Unsupported format. Choose one of: ris, bibtex, csl-json, ieee, apa7")

    saved_to: str | None = None
    if output_path.strip():
        out = Path(output_path).expanduser().resolve()
        out.parent.mkdir(parents=True, exist_ok=True)
        out.write_text(text, encoding="utf-8")
        saved_to = str(out)

    return {
        "format": fmt,
        "itemCount": len(items),
        "savedTo": saved_to,
        "preview": text[:1500],
    }


@mcp.tool(
    name="audit_docx",
    description="Inspect a Word (.docx) manuscript's internal OOXML to verify whether citations are static plain text, live Zotero CSL fields, live Mendeley CSL fields, or Word built-in citations, and check IEEE sequential integrity.",
)
def audit_docx(docx_path: str) -> dict[str, Any]:
    return audit_docx_citations(docx_path)


@mcp.tool(
    name="inject_docx_csl",
    description=(
        "Convert plain-text IEEE bracket citations ([1], [2, 3], [4]–[6]) and the References section in a Word (.docx) "
        "manuscript into live dynamic Word fields (`dialect`: \"zotero\" | \"mendeley\" | \"word\"). "
        "Use dialect=\"word\" for native Word & WordCraft `CITATION` / `BIBLIOGRAPHY` fields + `customXml/item1.xml` (`b:Sources`), "
        "dialect=\"zotero\" for `ADDIN ZOTERO_ITEM CSL_CITATION`, or dialect=\"mendeley\" for legacy `ADDIN CSL_CITATION`. "
        "The output path must be unused and on a filesystem that supports hard links."
    ),
)
def inject_docx_csl(
    input_docx: str,
    output_docx: str,
    dialect: str = "zotero",
    collection: str = "",
    references_json_path: str = "",
    style_uri: str = "http://www.zotero.org/styles/ieee",
) -> dict[str, Any]:
    """Inject live citation and bibliography fields into a .docx file (`dialect`: `"zotero" | "mendeley" | "word"`)."""
    refs: list[dict[str, Any]] = []
    if references_json_path.strip():
        p = Path(references_json_path).expanduser().resolve()
        loaded = json.loads(p.read_text(encoding="utf-8"))
        refs = _extract_and_sort_reference_entries(loaded)
    if not refs:
        refs = backend.list_items(collection=collection, limit=500)

    web_status = backend.probe_web_api()
    uid = str(web_status.get("userID") or "0")

    return inject_docx_csl_fields(
        input_docx=input_docx,
        output_docx=output_docx,
        references=refs,
        dialect=dialect,
        style_uri=style_uri,
        user_id=uid,
    )


if __name__ == "__main__":
    mcp.run()
