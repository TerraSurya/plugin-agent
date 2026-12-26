"""CSL-JSON, IEEE, APA 7th, BibTeX (.bib), and RIS (.ris) formatting & parsing utilities."""

from __future__ import annotations

import hashlib
import re
from typing import Any


def _clean_str(val: Any) -> str:
    if val is None:
        return ""
    return str(val).strip()


def parse_author_name(raw_name: str) -> dict[str, str]:
    """Convert 'M. M. Kumbure', 'Terra Surya Negari', or 'Kumbure, M. M.' into CSL author dict."""
    name = _clean_str(raw_name)
    if not name:
        return {"literal": "Unknown"}
    if "," in name:
        parts = [p.strip() for p in name.split(",", 1)]
        return {"family": parts[0], "given": parts[1] if len(parts) > 1 else ""}
    tokens = name.split()
    if len(tokens) == 1:
        return {"literal": tokens[0]}
    return {"family": tokens[-1], "given": " ".join(tokens[:-1])}


def normalize_to_csl_item(entry: dict[str, Any], index: int = 1) -> dict[str, Any]:
    """Normalize arbitrary reference dictionary (OpenAlex, Zotero API, or CSL-JSON) into strict CSL-JSON."""
    if "itemData" in entry and isinstance(entry["itemData"], dict):
        entry = entry["itemData"]

    raw_id = entry.get("id") or entry.get("key") or entry.get("citekey") or f"ITEM-{index}"
    doi = _clean_str(entry.get("DOI") or entry.get("doi"))
    doi = re.sub(r"^https?://(dx\.)?doi\.org/", "", doi, flags=re.IGNORECASE)

    title = _clean_str(entry.get("title") or entry.get("publicationTitle"))
    if not title and entry.get("ieee_reference"):
        m_title = re.search(r'["“](.+?)[,"”]', _clean_str(entry.get("ieee_reference")))
        if m_title:
            title = m_title.group(1).rstrip(",").strip()
    if not title:
        title = "Untitled"
    container = _clean_str(
        entry.get("container-title")
        or entry.get("container_title")
        or entry.get("venue")
        or entry.get("publicationTitle")
        or entry.get("journal")
    )
    abbrev = _clean_str(
        entry.get("journalAbbreviation")
        or entry.get("container-title-short")
        or container
    )

    # Authors
    authors_csl: list[dict[str, Any]] = []
    raw_authors = entry.get("author") or entry.get("authors") or entry.get("creators") or []
    if isinstance(raw_authors, list):
        for a in raw_authors:
            if isinstance(a, str):
                authors_csl.append(parse_author_name(a))
            elif isinstance(a, dict):
                if "family" in a or "literal" in a:
                    authors_csl.append(
                        {k: v for k, v in a.items() if k in ("family", "given", "literal", " dropping-particle", "non-dropping-particle", "suffix")}
                    )
                elif "lastName" in a or "name" in a:
                    if a.get("name") and not a.get("lastName"):
                        authors_csl.append({"literal": _clean_str(a["name"])})
                    else:
                        authors_csl.append(
                            {
                                "family": _clean_str(a.get("lastName")),
                                "given": _clean_str(a.get("firstName")),
                            }
                        )

    # Year / Issued
    year_val: int | None = None
    if isinstance(entry.get("issued"), dict):
        dp = entry["issued"].get("date-parts")
        if isinstance(dp, list) and dp and isinstance(dp[0], list) and dp[0]:
            try:
                year_val = int(str(dp[0][0])[:4])
            except ValueError:
                year_val = None
    if year_val is None:
        raw_y = _clean_str(entry.get("year") or entry.get("date"))
        m = re.search(r"\b(19|20)\d{2}\b", raw_y)
        if m:
            year_val = int(m.group(0))

    volume = _clean_str(entry.get("volume"))
    if "issue" in entry:
        issue = _clean_str(entry.get("issue"))
    elif isinstance(entry.get("number"), str):
        issue = _clean_str(entry.get("number"))
    else:
        issue = ""
    page = _clean_str(entry.get("page") or entry.get("pages") or entry.get("article_number"))
    url = _clean_str(entry.get("URL") or entry.get("url"))
    arxiv_id = _clean_str(entry.get("arxiv_id") or entry.get("arxivId"))
    if not url and arxiv_id:
        url = f"https://arxiv.org/abs/{arxiv_id}"

    item_type = _clean_str(entry.get("type") or entry.get("itemType") or "article-journal")
    zot_map = {
        "journalArticle": "article-journal",
        "conferencePaper": "paper-conference",
        "preprint": "article",
        "report": "report",
        "book": "book",
        "thesis": "thesis",
        "webpage": "webpage",
    }
    item_type = zot_map.get(item_type, item_type)

    csl: dict[str, Any] = {
        "id": str(raw_id),
        "type": item_type,
        "title": title,
    }
    if authors_csl:
        csl["author"] = authors_csl
    if container:
        csl["container-title"] = container
    if abbrev:
        csl["journalAbbreviation"] = abbrev
    if year_val:
        csl["issued"] = {"date-parts": [[year_val]]}
    if volume:
        csl["volume"] = volume
    if issue:
        csl["issue"] = issue
    if page:
        csl["page"] = page
    if doi:
        csl["DOI"] = doi
    if url:
        csl["URL"] = url

    # Preserve extra helpful metadata cleanly in a side dict if caller wants citekey/number
    if isinstance(entry.get("number"), int) and not isinstance(entry.get("number"), bool):
        csl["_number"] = entry["number"]
    elif isinstance(entry.get("_number"), int) and not isinstance(entry.get("_number"), bool):
        csl["_number"] = entry["_number"]
    if entry.get("ieee_reference"):
        csl["_ieee_reference"] = _clean_str(entry["ieee_reference"])
    if entry.get("collection"):
        csl["_collection"] = _clean_str(entry["collection"])
    if entry.get("tags"):
        csl["_tags"] = list(entry["tags"]) if isinstance(entry["tags"], list) else [str(entry["tags"])]

    return csl


def make_citekey(csl: dict[str, Any], fallback_idx: int = 1) -> str:
    """Build deterministic Better-BibTeX-like citation key: authorYearFirstword."""
    authors = csl.get("author") or []
    fam = "anon"
    if authors:
        first = authors[0]
        fam = first.get("family") or first.get("literal") or "anon"
    fam_clean = re.sub(r"[^a-z0-9]", "", fam.lower()) or f"ref{fallback_idx}"

    year = ""
    dp = (csl.get("issued") or {}).get("date-parts") or []
    if dp and dp[0]:
        year = str(dp[0][0])

    stop = {"a", "an", "the", "on", "in", "of", "for", "and", "with", "to", "using", "from", "by"}
    words = re.findall(r"[a-zA-Z0-9]+", (csl.get("title") or "").lower())
    word = next((w for w in words if w not in stop and len(w) > 2), words[0] if words else "paper")
    return f"{fam_clean}{year}{word}"


def _initials(given: str) -> str:
    parts = [p for p in re.split(r"[\s.\-]+", given.strip()) if p]
    return " ".join(f"{p[0].upper()}." for p in parts)


def format_ieee_entry(csl: dict[str, Any], number: int) -> str:
    """Format a CSL-JSON item into standard IEEE reference text."""
    if csl.get("_ieee_reference"):
        raw = re.sub(r"^\[\d+\]\s*", "", csl["_ieee_reference"]).strip()
        return f"[{number}] {raw}"

    authors = csl.get("author") or []
    a_strs: list[str] = []
    for a in authors:
        if a.get("literal"):
            a_strs.append(a["literal"])
        else:
            ini = _initials(a.get("given", ""))
            fam = a.get("family", "")
            a_strs.append(f"{ini} {fam}".strip())

    if len(a_strs) > 6:
        author_part = f"{a_strs[0]} et al."
    elif len(a_strs) > 1:
        author_part = ", ".join(a_strs[:-1]) + f", and {a_strs[-1]}"
    elif a_strs:
        author_part = a_strs[0]
    else:
        author_part = "Anonymous"

    title = csl.get("title", "Untitled").rstrip(".")
    container = csl.get("journalAbbreviation") or csl.get("container-title") or ""
    vol = csl.get("volume", "")
    iss = csl.get("issue", "")
    page = csl.get("page", "")
    dp = (csl.get("issued") or {}).get("date-parts") or []
    year = str(dp[0][0]) if dp and dp[0] else "n.d."
    doi = csl.get("DOI", "")
    url = csl.get("URL", "")

    pieces = [f"[{number}] {author_part}, \"{title},\""]
    if container:
        pieces.append(f"*{container}*,")
    if vol:
        pieces.append(f"vol. {vol},")
    if iss:
        pieces.append(f"no. {iss},")
    if page:
        if re.match(r"^\d+[\-–]\d+$", page):
            pieces.append(f"pp. {page},")
        else:
            pieces.append(f"Art. no. {page},")
    pieces.append(f"{year}" + ("," if (doi or url) else "."))
    if doi:
        pieces.append(f"doi: {doi}.")
    elif url:
        pieces.append(f"[Online]. Available: {url}")
    return " ".join(pieces)


def format_apa7_entry(csl: dict[str, Any]) -> tuple[str, str]:
    """Return (in_text_citation, bibliography_entry) in APA 7th style."""
    authors = csl.get("author") or []
    dp = (csl.get("issued") or {}).get("date-parts") or []
    year = str(dp[0][0]) if dp and dp[0] else "n.d."

    if not authors:
        in_text = f"(Anonymous, {year})"
        bib_auth = "Anonymous."
    else:
        fams = [a.get("family") or a.get("literal") or "Anon" for a in authors]
        if len(fams) == 1:
            in_text = f"({fams[0]}, {year})"
        elif len(fams) == 2:
            in_text = f"({fams[0]} & {fams[1]}, {year})"
        else:
            in_text = f"({fams[0]} et al., {year})"

        apa_a: list[str] = []
        for a in authors[:20]:
            if a.get("literal"):
                apa_a.append(a["literal"])
            else:
                ini = _initials(a.get("given", ""))
                fam = a.get("family", "")
                apa_a.append(f"{fam}, {ini}".strip(", "))
        if len(apa_a) > 1:
            bib_auth = ", ".join(apa_a[:-1]) + f", & {apa_a[-1]}"
        else:
            bib_auth = apa_a[0]

    title = csl.get("title", "Untitled").rstrip(".")
    container = csl.get("container-title") or csl.get("journalAbbreviation") or ""
    vol = csl.get("volume", "")
    iss = csl.get("issue", "")
    page = csl.get("page", "")
    doi = csl.get("DOI", "")
    url = csl.get("URL", "")

    bib = f"{bib_auth} ({year}). {title}."
    if container:
        bib += f" *{container}*"
        if vol:
            bib += f", *{vol}*"
            if iss:
                bib += f"({iss})"
        if page:
            bib += f", {page}"
        bib += "."
    if doi:
        bib += f" https://doi.org/{doi}"
    elif url:
        bib += f" {url}"
    return in_text, bib


def export_to_bibtex(items: list[dict[str, Any]]) -> str:
    """Export normalized CSL-JSON items to clean BibTeX (.bib) compatible with Zotero, Mendeley, and Overleaf."""
    blocks: list[str] = []
    seen_keys: set[str] = set()
    for idx, raw in enumerate(items, 1):
        csl = normalize_to_csl_item(raw, idx)
        key = make_citekey(csl, idx)
        if key in seen_keys:
            key = f"{key}_{idx}"
        seen_keys.add(key)

        btype = "article"
        if csl.get("type") in ("paper-conference", "conferencePaper"):
            btype = "inproceedings"
        elif csl.get("type") == "book":
            btype = "book"
        elif csl.get("type") == "report":
            btype = "techreport"

        authors = csl.get("author") or []
        auth_bib = " and ".join(
            a["literal"] if a.get("literal") else f"{a.get('family', '')}, {a.get('given', '')}".strip(", ")
            for a in authors
        )
        dp = (csl.get("issued") or {}).get("date-parts") or []
        year = str(dp[0][0]) if dp and dp[0] else ""

        lines = [f"@{btype}{{{key},"]
        lines.append(f"  title = {{{csl.get('title', '')}}},")
        if auth_bib:
            lines.append(f"  author = {{{auth_bib}}},")
        if csl.get("container-title"):
            field_name = "booktitle" if btype == "inproceedings" else "journal"
            lines.append(f"  {field_name} = {{{csl['container-title']}}},")
        if year:
            lines.append(f"  year = {{{year}}},")
        if csl.get("volume"):
            lines.append(f"  volume = {{{csl['volume']}}},")
        if csl.get("issue"):
            lines.append(f"  number = {{{csl['issue']}}},")
        if csl.get("page"):
            lines.append(f"  pages = {{{csl['page']}}},")
        if csl.get("DOI"):
            lines.append(f"  doi = {{{csl['DOI']}}},")
        if csl.get("URL"):
            lines.append(f"  url = {{{csl['URL']}}},")
        lines.append("}")
        blocks.append("\n".join(lines))
    return "\n\n".join(blocks) + "\n"


def export_to_ris(items: list[dict[str, Any]]) -> str:
    """Export normalized CSL-JSON items to standard RIS (.ris) for 1-click Mendeley & Zotero import."""
    records: list[str] = []
    for idx, raw in enumerate(items, 1):
        csl = normalize_to_csl_item(raw, idx)
        rtype = "JOUR"
        if csl.get("type") in ("paper-conference", "conferencePaper"):
            rtype = "CONF"
        elif csl.get("type") == "book":
            rtype = "BOOK"
        elif csl.get("type") == "report":
            rtype = "RPRT"

        lines = [f"TY  - {rtype}"]
        lines.append(f"TI  - {csl.get('title', '')}")
        for a in csl.get("author") or []:
            if a.get("literal"):
                lines.append(f"AU  - {a['literal']}")
            else:
                lines.append(f"AU  - {a.get('family', '')}, {a.get('given', '')}".rstrip(", "))
        if csl.get("container-title"):
            lines.append(f"T2  - {csl['container-title']}")
            lines.append(f"JO  - {csl['container-title']}")
        if csl.get("journalAbbreviation"):
            lines.append(f"JA  - {csl['journalAbbreviation']}")
        dp = (csl.get("issued") or {}).get("date-parts") or []
        if dp and dp[0]:
            lines.append(f"PY  - {dp[0][0]}")
        if csl.get("volume"):
            lines.append(f"VL  - {csl['volume']}")
        if csl.get("issue"):
            lines.append(f"IS  - {csl['issue']}")
        if csl.get("page"):
            page = str(csl["page"])
            if "-" in page or "–" in page:
                sp, ep = re.split(r"[\-–]", page, maxsplit=1)
                lines.append(f"SP  - {sp.strip()}")
                lines.append(f"EP  - {ep.strip()}")
            else:
                lines.append(f"SP  - {page}")
        if csl.get("DOI"):
            lines.append(f"DO  - {csl['DOI']}")
        if csl.get("URL"):
            lines.append(f"UR  - {csl['URL']}")
        for tag in csl.get("_tags") or []:
            lines.append(f"KW  - {tag}")
        lines.append("ER  - ")
        records.append("\r\n".join(lines))
    return "\r\n\r\n".join(records) + "\r\n"


def deterministic_uuid(seed: str) -> str:
    """Deterministic UUIDv4-shaped string so repeated runs keep stable Mendeley/Zotero item URIs."""
    h = hashlib.sha256(seed.encode("utf-8")).hexdigest()
    return f"{h[0:8]}-{h[8:12]}-4{h[13:16]}-a{h[17:20]}-{h[20:32]}"


def deterministic_zotero_key(seed: str) -> str:
    """Deterministic 8-char uppercase Zotero item key (A-Z2-9)."""
    alphabet = "ABCDEFGHJKLMNPQRSTUVWXYZ23456789"
    digest = hashlib.sha256(seed.encode("utf-8")).digest()
    return "".join(alphabet[b % len(alphabet)] for b in digest[:8])
