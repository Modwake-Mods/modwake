import ReactMarkdown from "react-markdown";
import rehypeRaw from "rehype-raw";
import rehypeSanitize, { defaultSchema } from "rehype-sanitize";
import remarkGfm from "remark-gfm";

import { ipc } from "@/lib/ipc";

// Catalog pages mix Markdown and HTML. Raw HTML is parsed, then sanitized:
// no scripts, styles or event handlers survive.
const schema = {
  ...defaultSchema,
  attributes: {
    ...defaultSchema.attributes,
    img: [...(defaultSchema.attributes?.img ?? []), "width", "height", "align"],
    p: [...(defaultSchema.attributes?.p ?? []), "align"],
    div: [...(defaultSchema.attributes?.div ?? []), "align"],
  },
};

/** Renders Markdown from online catalogs. Links open in the browser. */
export function Markdown({ children }: { children: string }) {
  return (
    <div className="mw-markdown text-sm leading-relaxed text-fg/85">
      <ReactMarkdown
        remarkPlugins={[remarkGfm]}
        rehypePlugins={[rehypeRaw, [rehypeSanitize, schema]]}
        components={{
          a: ({ href, children: label }) => (
            <a
              href={href}
              onClick={(event) => {
                event.preventDefault();
                if (href && /^https?:\/\//i.test(href)) void ipc.openUrl(href);
              }}
              className="text-accent-soft hover:underline"
            >
              {label}
            </a>
          ),
          img: ({ src, alt, width, height }) =>
            typeof src === "string" && src.startsWith("https://") ? (
              <img
                src={src}
                alt={alt ?? ""}
                width={width}
                height={height}
                loading="lazy"
                className="inline-block max-w-full rounded-ui"
              />
            ) : null,
        }}
      >
        {children}
      </ReactMarkdown>
    </div>
  );
}
