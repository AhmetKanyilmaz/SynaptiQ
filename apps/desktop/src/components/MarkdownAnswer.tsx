import { isValidElement, useMemo, useState, type ReactNode } from "react";
import ReactMarkdown, { type Components } from "react-markdown";
import rehypeSanitize from "rehype-sanitize";
import remarkGfm from "remark-gfm";
import hljs from "highlight.js/lib/core";
import javascript from "highlight.js/lib/languages/javascript";
import typescript from "highlight.js/lib/languages/typescript";
import xml from "highlight.js/lib/languages/xml";
import css from "highlight.js/lib/languages/css";
import python from "highlight.js/lib/languages/python";
import rust from "highlight.js/lib/languages/rust";
import json from "highlight.js/lib/languages/json";
import sql from "highlight.js/lib/languages/sql";
import bash from "highlight.js/lib/languages/bash";

import { remarkCitations } from "../lib/remarkCitations";

import { translate } from "../lib/i18n";

for (const [name, language] of Object.entries({ javascript, typescript, xml, css, python, rust, json, sql, bash })) {
  hljs.registerLanguage(name, language);
}

type HighlightNode = { scope?: string; children: Array<string | HighlightNode> };
function renderHighlight(node: HighlightNode): ReactNode {
  return node.children.map((child, index) => typeof child === "string" ? child :
    <span className={child.scope ? `hljs-${child.scope.replaceAll(".", " ")}` : undefined} key={index}>{renderHighlight(child)}</span>);
}

function CodeBlock({children,locale}:{children:ReactNode;locale:"en"|"tr"}){
  const [status,setStatus]=useState<"copyCode"|"copied"|"error">("copyCode");
  const language = isValidElement<{ className?: string }>(children)
    ? children.props.className?.replace(/^language-/, "") : undefined;
  return <div className="code-container">
    {language && <span className="code-language">{language}</span>}
    <button className="text-icon-button" type="button" onClick={async e=>{
      const code=e.currentTarget.nextElementSibling?.textContent;
      try {await navigator.clipboard.writeText(code??"");setStatus("copied");}
      catch {setStatus("error");}
    }}>{translate(locale,status)}</button>
    <pre className="code-block">{children}</pre>
  </div>
}

type Props = {
  locale?: "en"|"tr";
  children: string;
  onCitationClick: (sourceId: string) => void;
};

export function MarkdownAnswer({ children, onCitationClick, locale="en" }: Props) {
  const components = useMemo<Components>(
    () => ({
      a({ href, children: linkChildren, ...props }) {
        if (!href?.startsWith("#source:")) {
          return <span>{linkChildren}</span>;
        }
        return (
          <a
            {...props}
            href={href}
            className="citation-link"
            onClick={(event) => {
              event.preventDefault();
              onCitationClick(href.slice("#source:".length));
            }}
          >
            {linkChildren}
          </a>
        );
      },
      pre({ children: code }) {
        return <CodeBlock locale={locale}>{code}</CodeBlock>;
      },
      code({ className, children: code, ...props }) {
        const inline = !className;
        const language = className?.replace(/^language-/, "") ?? "";
        const highlighted = language && hljs.getLanguage(language)
          ? hljs.highlight(String(code), { language }) : undefined;
        const tree = highlighted?._emitter as unknown as { rootNode: HighlightNode } | undefined;
        return (
          <code className={inline ? "inline-code" : className} {...props}>
            {tree ? renderHighlight(tree.rootNode) : code}
          </code>
        );
      },
    }),
    [onCitationClick,locale],
  );

  return (
    <div className="markdown-body">
      <ReactMarkdown
        remarkPlugins={[remarkGfm, remarkCitations]}
        rehypePlugins={[rehypeSanitize]}
        components={components}
      >
        {children}
      </ReactMarkdown>
    </div>
  );
}
