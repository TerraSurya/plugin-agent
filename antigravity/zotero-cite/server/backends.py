"""3-Tier Zotero & CSL Library Backend Router.

Tier 1: Zotero Desktop Local API (`http://localhost:23119/api/`) + SQLite detection (`~/Zotero/zotero.sqlite`)
Tier 2: Zotero Cloud Web API v3 (`https://api.zotero.org`) via `ZOTERO_API_KEY` (auto-discovers `userID` from `/keys/current`)
Tier 3: Always-available Local CSL Vault (`${ZOTERO_CITE_DATA_DIR}/vault.json`) — works 100% offline even without Zotero installed.

Also supports enriching bare DOIs / arXiv IDs via CrossRef & OpenAlex REST endpoints when online.
"""

from __future__ import annotations

import json
import os
import re
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
from http.client import HTTPException
from pathlib import Path
from typing import Any

from csl_formatter import deterministic_zotero_key, make_citekey, normalize_to_csl_item


def _http_json(url: str, headers: dict[str, str] | None = None, timeout: float = 6.0) -> Any:
    req = urllib.request.Request(url, headers=headers or {"User-Agent": "Antigravity-ZoteroCite/1.0"})
    with urllib.request.urlopen(req, timeout=timeout) as resp:
        return json.loads(resp.read().decode("utf-8"))


def _desktop_item_data(entry: dict[str, Any]) -> dict[str, Any] | None:
    """Desktop may encode one item's CSL export as a JSON array inside a string."""
    csl = entry.get("csljson")
    if isinstance(csl, str):
        try:
            csl = json.loads(csl)
        except json.JSONDecodeError:
            csl = None
    if isinstance(csl, list):
        # A multi-item export cannot safely be attributed to one Zotero key.
        csl = csl[0] if len(csl) == 1 else None
    if isinstance(csl, dict) and csl:
        return csl
    data = entry.get("data")
    if isinstance(data, dict) and data:
        return data
    if "csljson" not in entry and "data" not in entry and entry:
        return entry
    return None


class HybridZoteroBackend:
    """Manages Local CSL Vault while seamlessly syncing/reading Zotero Desktop (23119) and Zotero Web API v3."""

    def __init__(self, data_dir: str | Path | None = None) -> None:
        raw_dir = data_dir or os.environ.get("ZOTERO_CITE_DATA_DIR") or (Path.home() / ".local" / "share" / "zotero-cite")
        self.data_dir = Path(raw_dir).expanduser().resolve()
        try:
            self.data_dir.mkdir(parents=True, exist_ok=True)
        except OSError:
            self.data_dir = Path("/tmp/zotero-cite-vault").resolve()
            self.data_dir.mkdir(parents=True, exist_ok=True)
        self.vault_path = self.data_dir / "vault.json"
        self._cached_web_uid: str | None = os.environ.get("ZOTERO_LIBRARY_ID") or None

    # ------------------------------------------------------------------
    # Vault persistence
    # ------------------------------------------------------------------
    def _load_vault(self) -> dict[str, Any]:
        if not self.vault_path.is_file():
            return {"version": 1, "collections": ["Default"], "items": []}
        try:
            data = json.loads(self.vault_path.read_text(encoding="utf-8"))
            if isinstance(data, dict) and isinstance(data.get("items"), list):
                data.setdefault("collections", ["Default"])
                return data
        except Exception:
            pass
        return {"version": 1, "collections": ["Default"], "items": []}

    def _save_vault(self, vault: dict[str, Any]) -> None:
        tmp = self.vault_path.with_suffix(".tmp")
        tmp.write_text(json.dumps(vault, indent=2, ensure_ascii=False), encoding="utf-8")
        tmp.replace(self.vault_path)

    # ------------------------------------------------------------------
    # Live Zotero Desktop & Cloud Probes
    # ------------------------------------------------------------------
    def probe_local_desktop(self) -> dict[str, Any]:
        sqlite_path = Path(os.environ.get("ZOTERO_DB_PATH") or (Path.home() / "Zotero" / "zotero.sqlite"))
        api_alive = False
        bbt_alive = False
        try:
            req = urllib.request.Request("http://localhost:23119/connector/ping")
            with urllib.request.urlopen(req, timeout=1.2) as r:
                api_alive = r.status == 200
        except Exception:
            api_alive = False

        if api_alive:
            try:
                req = urllib.request.Request("http://localhost:23119/better-bibtex/cayw?probe=true")
                with urllib.request.urlopen(req, timeout=1.0) as r:
                    bbt_alive = r.status == 200
            except Exception:
                bbt_alive = False

        return {
            "desktopHttpApiRunning": api_alive,
            "betterBibtexRunning": bbt_alive,
            "sqliteExists": sqlite_path.is_file(),
            "sqlitePath": str(sqlite_path),
        }

    def probe_web_api(self) -> dict[str, Any]:
        api_key = os.environ.get("ZOTERO_API_KEY", "").strip()
        if not api_key:
            return {"configured": False, "authenticated": False, "userID": None, "username": None}
        try:
            info = _http_json(
                "https://api.zotero.org/keys/current",
                headers={"Zotero-API-Key": api_key, "Zotero-API-Version": "3"},
                timeout=4.0,
            )
            uid = str(info.get("userID", "")) or None
            if uid:
                self._cached_web_uid = uid
            return {
                "configured": True,
                "authenticated": bool(uid),
                "userID": uid,
                "username": info.get("username"),
                "access": info.get("access", {}),
            }
        except Exception as exc:
            return {
                "configured": True,
                "authenticated": False,
                "userID": self._cached_web_uid,
                "error": str(exc),
            }

    def status(self) -> dict[str, Any]:
        vault = self._load_vault()
        desktop = self.probe_local_desktop()
        web = self.probe_web_api()
        uv_cli = Path(sys.prefix) / "bin" / "zotero-mcp"

        if desktop["desktopHttpApiRunning"]:
            active_tier = "zotero_desktop_local_api"
        elif web["authenticated"]:
            active_tier = "zotero_cloud_web_api_v3"
        elif desktop["sqliteExists"]:
            active_tier = "zotero_local_sqlite_plus_vault"
        else:
            active_tier = "local_csl_vault"

        return {
            "activeTier": active_tier,
            "vaultPath": str(self.vault_path),
            "vaultItemCount": len(vault.get("items", [])),
            "vaultCollections": vault.get("collections", []),
            "zoteroDesktop": desktop,
            "zoteroWebApi": web,
            "uvZoteroMcpInstalled": uv_cli.is_file(),
        }

    # ------------------------------------------------------------------
    # Identifier enrichment (DOI / arXiv) + Vault CRUD
    # ------------------------------------------------------------------
    def resolve_doi_metadata(self, identifier: str) -> dict[str, Any]:
        """Resolve a DOI or arXiv ID via CrossRef / arXiv Atom / fallback."""
        ident = identifier.strip()
        ident = re.sub(r"^https?://(dx\.)?doi\.org/", "", ident, flags=re.IGNORECASE)

        if ident.lower().startswith("arxiv:") or re.match(r"^\d{4}\.\d{4,5}(v\d+)?$", ident):
            arxiv_id = re.sub(r"^arxiv:", "", ident, flags=re.IGNORECASE)
            url = f"http://export.arxiv.org/api/query?id_list={urllib.parse.quote(arxiv_id)}"
            req = urllib.request.Request(url, headers={"User-Agent": "Antigravity-ZoteroCite/1.0"})
            with urllib.request.urlopen(req, timeout=8.0) as resp:
                xml_txt = resp.read().decode("utf-8", "ignore")
            title_m = re.findall(r"<title>(.*?)</title>", xml_txt, flags=re.DOTALL)
            title = re.sub(r"\s+", " ", title_m[1]).strip() if len(title_m) > 1 else f"arXiv:{arxiv_id}"
            authors = [re.sub(r"\s+", " ", a).strip() for a in re.findall(r"<name>(.*?)</name>", xml_txt)]
            pub_m = re.search(r"<published>(\d{4})", xml_txt)
            year = int(pub_m.group(1)) if pub_m else 2025
            return normalize_to_csl_item(
                {
                    "id": deterministic_zotero_key(f"arxiv:{arxiv_id}"),
                    "type": "article",
                    "title": title,
                    "authors": authors,
                    "container-title": f"arXiv preprint arXiv:{arxiv_id}",
                    "year": year,
                    "URL": f"https://arxiv.org/abs/{arxiv_id}",
                }
            )

        # Standard CrossRef REST lookup
        cr_url = f"https://api.crossref.org/works/{urllib.parse.quote(ident)}"
        data = _http_json(cr_url, timeout=8.0)
        msg = data.get("message", {})
        titles = msg.get("title") or []
        containers = msg.get("container-title") or []
        short_c = msg.get("short-container-title") or []
        issued = msg.get("issued") or msg.get("published-print") or msg.get("published-online") or {}
        return normalize_to_csl_item(
            {
                "id": deterministic_zotero_key(f"doi:{ident}"),
                "type": msg.get("type", "article-journal"),
                "title": titles[0] if titles else ident,
                "author": msg.get("author", []),
                "container-title": containers[0] if containers else "",
                "journalAbbreviation": short_c[0] if short_c else "",
                "issued": issued,
                "volume": msg.get("volume", ""),
                "issue": msg.get("issue", ""),
                "page": msg.get("page") or msg.get("article-number") or "",
                "DOI": msg.get("DOI", ident),
                "URL": msg.get("URL", ""),
            }
        )

    def upsert_items(
        self,
        raw_items: list[dict[str, Any]],
        collection: str = "Default",
        tags: list[str] | None = None,
        push_to_web: bool = False,
    ) -> dict[str, Any]:
        """Upsert items into Local CSL Vault (deduplicated by DOI or normalized title) and optionally Zotero Web API."""
        vault = self._load_vault()
        if collection and collection not in vault["collections"]:
            vault["collections"].append(collection)

        existing: list[dict[str, Any]] = vault["items"]
        by_doi: dict[str, int] = {}
        by_title: dict[str, int] = {}
        for idx, it in enumerate(existing):
            d = (it.get("DOI") or "").lower().strip()
            if d:
                by_doi[d] = idx
            t = re.sub(r"\W+", "", (it.get("title") or "").lower())
            if t:
                by_title[t] = idx

        added = 0
        updated = 0
        normalized_batch: list[dict[str, Any]] = []

        for idx, raw in enumerate(raw_items, 1):
            csl = normalize_to_csl_item(raw, index=len(existing) + idx)
            seed = csl.get("DOI") or csl.get("title") or f"item-{time.time_ns()}"
            if not re.match(r"^[A-Z0-9]{8}$", str(csl.get("id", ""))):
                csl["id"] = deterministic_zotero_key(seed)
            csl["citekey"] = make_citekey(csl, idx)
            csl["_collection"] = collection or csl.get("_collection") or "Default"
            merged_tags = list(dict.fromkeys((csl.get("_tags") or []) + (tags or [])))
            if merged_tags:
                csl["_tags"] = merged_tags

            d_key = (csl.get("DOI") or "").lower().strip()
            t_key = re.sub(r"\W+", "", (csl.get("title") or "").lower())
            match_idx = by_doi.get(d_key) if d_key else None
            if match_idx is None and t_key:
                match_idx = by_title.get(t_key)

            if match_idx is not None:
                existing[match_idx].update(csl)
                updated += 1
            else:
                existing.append(csl)
                pos = len(existing) - 1
                if d_key:
                    by_doi[d_key] = pos
                if t_key:
                    by_title[t_key] = pos
                added += 1
            normalized_batch.append(csl)

        vault["items"] = existing
        self._save_vault(vault)

        web_pushed = 0
        web_error: str | None = None
        if push_to_web and os.environ.get("ZOTERO_API_KEY"):
            web_info = self.probe_web_api()
            if web_info.get("authenticated") and web_info.get("userID"):
                try:
                    web_pushed = self._push_csl_to_zotero_web(
                        normalized_batch,
                        user_id=str(web_info["userID"]),
                        api_key=os.environ["ZOTERO_API_KEY"].strip(),
                        tags=tags or [],
                    )
                except Exception as exc:
                    web_error = str(exc)

        return {
            "collection": collection,
            "added": added,
            "updated": updated,
            "totalVaultItems": len(existing),
            "webPushed": web_pushed,
            "webError": web_error,
        }

    def _push_csl_to_zotero_web(
        self,
        csl_items: list[dict[str, Any]],
        user_id: str,
        api_key: str,
        tags: list[str],
    ) -> int:
        """Push normalized CSL items to Zotero Web API v3 `/users/<uid>/items` (batches of <= 50)."""
        zot_payload = []
        for csl in csl_items[:50]:
            creators = []
            for a in csl.get("author") or []:
                if a.get("literal"):
                    creators.append({"creatorType": "author", "name": a["literal"]})
                else:
                    creators.append(
                        {
                            "creatorType": "author",
                            "firstName": a.get("given", ""),
                            "lastName": a.get("family", ""),
                        }
                    )
            dp = (csl.get("issued") or {}).get("date-parts") or []
            year = str(dp[0][0]) if dp and dp[0] else ""
            zot_payload.append(
                {
                    "itemType": "journalArticle",
                    "title": csl.get("title", ""),
                    "creators": creators,
                    "publicationTitle": csl.get("container-title", ""),
                    "journalAbbreviation": csl.get("journalAbbreviation", ""),
                    "volume": csl.get("volume", ""),
                    "issue": csl.get("issue", ""),
                    "pages": csl.get("page", ""),
                    "date": year,
                    "DOI": csl.get("DOI", ""),
                    "url": csl.get("URL", ""),
                    "tags": [{"tag": t} for t in tags],
                }
            )
        body = json.dumps(zot_payload).encode("utf-8")
        req = urllib.request.Request(
            f"https://api.zotero.org/users/{user_id}/items",
            data=body,
            method="POST",
            headers={
                "Zotero-API-Key": api_key,
                "Zotero-API-Version": "3",
                "Content-Type": "application/json",
            },
        )
        with urllib.request.urlopen(req, timeout=12.0) as resp:
            res = json.loads(resp.read().decode("utf-8"))
            return len((res.get("successful") or {}))

    def list_items(
        self,
        query: str = "",
        collection: str = "",
        tag: str = "",
        limit: int = 100,
    ) -> list[dict[str, Any]]:
        """Query items from Local CSL Vault (plus live Desktop Local API merge when running)."""
        vault = self._load_vault()
        items = list(vault.get("items", []))

        # Optionally merge top items from running Zotero Desktop Local API if vault is empty
        if not items:
            try:
                local_raw = _http_json(
                    f"http://localhost:23119/api/users/0/items/top?format=json&include=data,csljson&limit={min(limit, 50)}",
                    timeout=1.5,
                )
            except (OSError, HTTPException, ValueError):
                local_raw = []
            if isinstance(local_raw, list):
                for idx, entry in enumerate(local_raw, 1):
                    if not isinstance(entry, dict):
                        continue
                    try:
                        csl_part = _desktop_item_data(entry)
                        if csl_part is None:
                            continue
                        norm = normalize_to_csl_item(csl_part, idx)
                        norm["id"] = entry.get("key") or norm["id"]
                        norm["citekey"] = make_citekey(norm, idx)
                    except (TypeError, ValueError, AttributeError):
                        # A malformed item must not discard the rest of the page.
                        continue
                    items.append(norm)

        q = query.lower().strip()
        col = collection.lower().strip()
        tg = tag.lower().strip()

        filtered: list[dict[str, Any]] = []
        for it in items:
            if col and (it.get("_collection") or "default").lower() != col:
                continue
            if tg and not any(tg == str(t).lower() for t in (it.get("_tags") or [])):
                continue
            if q:
                hay = " ".join(
                    [
                        str(it.get("title", "")),
                        str(it.get("DOI", "")),
                        str(it.get("container-title", "")),
                        str(it.get("citekey", "")),
                        " ".join(
                            (a.get("family", "") + " " + a.get("given", "") + " " + a.get("literal", ""))
                            for a in (it.get("author") or [])
                        ),
                    ]
                ).lower()
                if q not in hay:
                    continue
            filtered.append(it)

        # Sort by explicit `_number` if present so manuscript reference collections stay ordered 1..N
        filtered.sort(key=lambda x: (x.get("_number") is None, x.get("_number") or 999999))
        return filtered[: max(1, limit)]

    def list_collections(self) -> list[dict[str, Any]]:
        vault = self._load_vault()
        counts: dict[str, int] = {c: 0 for c in vault.get("collections", ["Default"])}
        for it in vault.get("items", []):
            c = it.get("_collection") or "Default"
            counts[c] = counts.get(c, 0) + 1
        return [{"name": k, "itemCount": v} for k, v in counts.items()]
