import { Children, isValidElement, useRef, useState, type ReactNode } from 'react';
import Markdown from 'react-markdown';
import remarkGfm from 'remark-gfm';
import readme from '../../../README.md?raw';
import requirements from '../../../docs/requirements.md?raw';
import apiGuide from '../../../docs/api.md?raw';
import architecture from '../../../docs/architecture.md?raw';
import validation from '../../../VALIDATION.md?raw';
import sources from '../../../docs/data-sources.md?raw';
import bonus from '../../../docs/bonus.md?raw';
import cockpitUpdate from '../../../docs/cockpit-update.md?raw';
import lanBenchmark from '../../../docs/lan-benchmark.md?raw';
import { Icon } from './Icon';

const documents: Record<string, { title: string; markdown: string }> = {
  'docs/cockpit-update.md': { title: 'Cockpit & viewer test', markdown: cockpitUpdate },
  'README.md': { title: 'README', markdown: readme },
  'docs/requirements.md': { title: 'Requirements & next steps', markdown: requirements },
  'docs/api.md': { title: 'API guide', markdown: apiGuide },
  'docs/bonus.md': { title: 'Python, Minikube & recording', markdown: bonus },
  'docs/lan-benchmark.md': { title: 'LAN throughput testing', markdown: lanBenchmark },
  'docs/architecture.md': { title: 'Architecture', markdown: architecture },
  'VALIDATION.md': { title: 'Validation', markdown: validation },
  'docs/data-sources.md': { title: 'Data sources', markdown: sources },
};
const headingId = (title: string) =>
  `doc-${title
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-|-$/g, '')}`;
function plainText(children: ReactNode): string {
  return Children.toArray(children)
    .map((child) => {
      if (typeof child === 'string' || typeof child === 'number') return String(child);
      return isValidElement<{ children?: ReactNode }>(child) ? plainText(child.props.children) : '';
    })
    .join('');
}

/** Build-time imports keep the cockpit and repository documentation identical.
 * Raw HTML is disabled; local Markdown links open the corresponding bundled doc. */
export default function ReadmeView() {
  const [path, setPath] = useState('README.md');
  const article = useRef<HTMLElement>(null);
  const document = documents[path];
  const headings = [...document.markdown.matchAll(/^## (.+)$/gm)].map((match) => match[1]);
  function navigate(next: string) {
    setPath(next);
    window.scrollTo({ top: 0, behavior: 'instant' });
    article.current?.focus({ preventScroll: true });
  }
  function localDocument(href: string) {
    try {
      const base = new URL(path, 'https://sat-tel.invalid/');
      const url = new URL(href, base);
      const next = decodeURIComponent(url.pathname.slice(1));
      return url.origin === base.origin && documents[next] ? next : null;
    } catch {
      return null;
    }
  }
  return (
    <section className="documentation" aria-label="Project documentation">
      <div className="documentation-heading">
        <div>
          <div className="eyebrow">GROUND OPERATIONS / DOCUMENTATION</div>
          <span className="documentation-path">{path}</span>
        </div>
        <span className="documentation-hint">Click Sat-Tel to return to the cockpit</span>
      </div>
      <div className="documentation-layout">
        <aside className="documentation-sidebar">
          <nav aria-label="Project documents">
            <div className="panel-label">DOCUMENTS</div>
            {Object.entries(documents).map(([key, doc]) => (
              <button
                key={key}
                type="button"
                aria-current={path === key ? 'page' : undefined}
                onClick={() => navigate(key)}
              >
                <Icon name={key === 'README.md' ? 'list' : 'chevron'} />
                {doc.title}
              </button>
            ))}
          </nav>
          <nav aria-label="On this page" className="documentation-contents">
            <div className="panel-label">ON THIS PAGE</div>
            {headings.map((title) => (
              <a key={title} href={`#${headingId(title)}`}>
                {title}
              </a>
            ))}
          </nav>
        </aside>
        <article className="markdown-body" ref={article} tabIndex={-1} aria-label={document.title}>
          <Markdown
            remarkPlugins={[remarkGfm]}
            skipHtml
            components={{
              h1: ({ children }) => <h1 id={headingId(plainText(children))}>{children}</h1>,
              h2: ({ children }) => <h2 id={headingId(plainText(children))}>{children}</h2>,
              h3: ({ children }) => <h3 id={headingId(plainText(children))}>{children}</h3>,
              table: ({ children }) => (
                <div className="documentation-table">
                  <table>{children}</table>
                </div>
              ),
              a: ({ href, children }) => {
                if (!href) return <span>{children}</span>;
                if (href.startsWith('#')) return <a href={`#doc-${href.slice(1)}`}>{children}</a>;
                const next = localDocument(href);
                return next ? (
                  <button
                    className="documentation-link"
                    type="button"
                    onClick={() => navigate(next)}
                  >
                    {children}
                  </button>
                ) : (
                  <a href={href} target="_blank" rel="noreferrer">
                    {children}
                  </a>
                );
              },
            }}
          >
            {document.markdown}
          </Markdown>
        </article>
      </div>
    </section>
  );
}
