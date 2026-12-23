import { useEffect, useState } from "react";
import type { Block, Doc } from "../docsContent";
import { CopyButton } from "./CopyButton";

function View({ block, doc }: { block: Block; doc: Doc }) {
  switch (block.kind) {
    case "text":
      return <p>{block.text}</p>;
    case "heading":
      return <h3>{block.text}</h3>;
    case "steps":
      return <ol>{block.items.map((i) => <li key={i}>{i}</li>)}</ol>;
    case "list":
      return <ul>{block.items.map((i) => <li key={i}>{i}</li>)}</ul>;
    case "terms":
      return (
        <dl>
          {block.items.map((i) => (
            <div key={i.term}><dt>{i.term}</dt><dd>{i.text}</dd></div>
          ))}
        </dl>
      );
    case "table":
      return (
        <div className="doc-table">
          <table>
            <thead><tr>{block.head.map((h) => <th key={h} scope="col">{h}</th>)}</tr></thead>
            <tbody>
              {block.rows.map((r) => (
                <tr key={r[0]}>
                  {r.map((cell, i) => (i ? <td key={i} data-label={block.head[i]}>{cell}</td> : <th key={i} scope="row">{cell}</th>))}
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      );
    case "code":
      return (
        <div className="command">
          <span>{block.title}</span>
          <code>{block.code}</code>
          <CopyButton text={block.code} label={doc.copy} done={doc.copied} />
        </div>
      );
    case "links":
      return (
        <p className="doc-links">
          {block.items.map((l) => (
            <a key={l.href} className="link" href={l.href} target="_blank" rel="noreferrer">{l.label}</a>
          ))}
        </p>
      );
    case "faq":
      return (
        <div className="doc-faq">
          {block.items.map((i) => (
            <details key={i.q}>
              <summary>{i.q}</summary>
              <p>{i.a}</p>
            </details>
          ))}
        </div>
      );
  }
}

/** The user guide and the privacy policy. */
export function DocPage({ doc }: { doc: Doc }) {
  const [active, setActive] = useState(doc.sections[0].id);

  useEffect(() => {
    const seen = new IntersectionObserver(
      (entries) => entries.forEach((e) => e.isIntersecting && setActive(e.target.id)),
      { rootMargin: "-20% 0px -70% 0px" },
    );
    doc.sections.forEach((s) => {
      const el = document.getElementById(s.id);
      if (el) seen.observe(el);
    });
    return () => seen.disconnect();
  }, [doc]);

  return (
    <div className="doc wrap">
      <header>
        <h1>{doc.title}</h1>
        <p>{doc.lead}</p>
      </header>
      <nav aria-label={doc.contents}>
        <ul>
          {doc.sections.map((s) => (
            <li key={s.id}><a href={`#${s.id}`} aria-current={active === s.id ? "true" : undefined}>{s.title}</a></li>
          ))}
        </ul>
      </nav>
      <article>
        {doc.sections.map((s) => (
          <section key={s.id} id={s.id}>
            <h2>{s.title}</h2>
            {s.lead ? <p className="lead">{s.lead}</p> : null}
            {s.blocks.map((b, i) => <View key={i} block={b} doc={doc} />)}
          </section>
        ))}
      </article>
    </div>
  );
}
