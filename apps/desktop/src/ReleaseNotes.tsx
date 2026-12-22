import type { ReactNode } from "react";

// Release notes use headings, lists, bold, code and links. Links show their text only.
const inline = (s: string): ReactNode[] => s.replace(/\[([^\]]+)\]\([^)]*\)/g, "$1").split(/(\*\*[^*]+\*\*)/)
  .map((part, i) => part.startsWith("**") ? <strong key={i}>{part.slice(2, -2)}</strong> : part.replace(/`/g, ""));

export function ReleaseNotes({ text }: { text: string }) {
  // The version is already shown above, so its heading is left out.
  const lines = text.split("\n").filter(l => l.trim() && !/^##? /.test(l));
  if (!lines.length) return null;
  return <div className="fd-release-notes">{lines.map((line, i) => {
    const heading = line.match(/^#{3,} (.*)/);
    const item = line.match(/^\s*[-*] (.*)/);
    return heading ? <h4 key={i}>{heading[1]}</h4>
      : <p key={i} className={item ? "item" : ""}>{inline(item ? item[1] : line)}</p>;
  })}</div>;
}
