import { DOCS, type Doc } from "./docsContent";
import { COPY, type Lang } from "./i18n";

const REPO = "https://github.com/PineappleEater/FastDesk";

/** Lays out the privacy policy like the user guide. The wording lives in i18n.ts. */
export function privacyDoc(lang: Lang): Doc {
  const p = COPY[lang].privacy;
  return {
    title: p.title,
    lead: p.lead,
    contents: p.tocLabel,
    copy: DOCS[lang].copy,
    copied: DOCS[lang].copied,
    sections: [
      {
        id: "overview",
        title: p.overview.heading,
        lead: p.overview.lead,
        blocks: [
          { kind: "terms", items: p.summaryCards.map((c) => ({ term: c.title, text: c.desc })) },
          { kind: "list", items: p.overview.bullets },
          { kind: "heading", text: p.appStoreCallout.title },
          { kind: "text", text: p.appStoreCallout.body },
        ],
      },
      {
        id: "encryption",
        title: p.encryption.heading,
        lead: p.encryption.lead,
        blocks: [
          { kind: "terms", items: p.encryption.cards.map((c) => ({ term: c.title, text: c.desc })) },
          { kind: "heading", text: p.encryption.relayCallout.title },
          { kind: "text", text: p.encryption.relayCallout.body },
        ],
      },
      {
        id: "permissions",
        title: p.permissions.heading,
        lead: p.permissions.lead,
        blocks: [{ kind: "table", head: p.permissions.headers, rows: p.permissions.rows.map((r) => [r.permission, r.purpose, r.boundary]) }],
      },
      { id: "transfer", title: p.transfer.heading, lead: p.transfer.lead, blocks: [{ kind: "list", items: p.transfer.bullets }] },
      { id: "retention", title: p.retention.heading, lead: p.retention.lead, blocks: [{ kind: "list", items: p.retention.bullets }] },
      {
        id: "contact",
        title: p.contact.heading,
        lead: p.contact.lead,
        blocks: [
          { kind: "terms", items: [{ term: p.contact.repoLabel, text: p.contact.repoDesc }, { term: p.contact.issuesLabel, text: p.contact.issuesDesc }] },
          { kind: "links", items: [{ label: p.footerCard.repoLink, href: REPO }, { label: p.footerCard.issuesLink, href: `${REPO}/issues` }] },
          { kind: "text", text: p.versionNote },
        ],
      },
    ],
  };
}
