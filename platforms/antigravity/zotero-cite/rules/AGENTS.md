# Zotero & CSL Citations Rules

- Never fabricate or guess bibliographic metadata (DOIs, volume/issue numbers, page ranges, or author lists). Always resolve identifiers through Zotero (`zotero-cite_zotero` or `zotero-cite_core` tools) or verified CrossRef/OpenAlex/arXiv lookups first.
- When injecting live Zotero (`ADDIN ZOTERO_ITEM CSL_CITATION`) or Mendeley (`ADDIN CSL_CITATION`) fields into a Word (`.docx`) manuscript, use an unused output path on a filesystem that supports hard links.
- After running `inject_docx_csl`, always verify field integrity with `audit_docx` (confirming `zoteroCslCitations` or `mendeleyCslCitations` > 0, zero missing references, and sequential order for IEEE manuscripts).
- Never print or echo `ZOTERO_API_KEY` into terminal output or chat responses. Rely on `auth.json` (Plugins Manager) or silent `[ -n "${ZOTERO_API_KEY:-}" ] || grep -sq "^ZOTERO_API_KEY=" ~/.env` checks.
