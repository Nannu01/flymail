/** What the editor can write (docs/UI_SPEC.md §8.2). Styles are inline because they travel
 * with the message: mail clients ignore everything else. */
import { Extension, mergeAttributes, Node } from "@tiptap/core";
import Image from "@tiptap/extension-image";
import Placeholder from "@tiptap/extension-placeholder";
import { TableKit } from "@tiptap/extension-table";
import TextAlign from "@tiptap/extension-text-align";
import { Color, TextStyle } from "@tiptap/extension-text-style";
import { Plugin } from "@tiptap/pm/state";
import { Decoration, DecorationSet } from "@tiptap/pm/view";
import StarterKit from "@tiptap/starter-kit";

/** The account's signature: one block, so it can be replaced when "Da" changes. */
export const Signature = Node.create({
  name: "signature",
  group: "block",
  content: "block+",
  defining: true,
  addAttributes() {
    return {
      id: {
        default: null,
        parseHTML: (el) => el.getAttribute("data-signature"),
        renderHTML: (a) => ({ "data-signature": String(a.id ?? "") }),
      },
    };
  },
  parseHTML: () => [{ tag: "div[data-signature]" }],
  renderHTML: ({ HTMLAttributes }) => ["div", mergeAttributes(HTMLAttributes), 0],
});

/** Highlights `{{variables}}` still to be filled. */
const Unresolved = Extension.create({
  name: "unresolvedVariables",
  addProseMirrorPlugins: () => [
    new Plugin({
      props: {
        decorations(state) {
          const found: Decoration[] = [];
          state.doc.descendants((node, pos) => {
            if (!node.isText) return;
            for (const m of node.text!.matchAll(/\{\{\s*[\p{L}_]+\s*\}\}/gu)) {
              const from = pos + m.index;
              found.push(
                Decoration.inline(from, from + m[0].length, { class: "unresolved-variable" }),
              );
            }
          });
          return DecorationSet.create(state.doc, found);
        },
      },
    }),
  ],
});

const CELL = "border:1px solid #c8c8c8;padding:6px 10px;vertical-align:top";

export function extensions(placeholder: string) {
  return [
    StarterKit.configure({
      heading: { levels: [1, 2, 3] },
      // Clients put wide margins around paragraphs: here a line is a line.
      paragraph: { HTMLAttributes: { style: "margin:0" } },
      blockquote: {
        HTMLAttributes: {
          style: "margin:0 0 0 0.8ex;border-left:2px solid #c8c8c8;padding-left:1ex",
        },
      },
      link: { openOnClick: false, autolink: true, defaultProtocol: "https" },
      codeBlock: {
        HTMLAttributes: {
          style: "background:#f3f4f6;color:#1f2328;padding:10px 12px;border-radius:6px",
        },
      },
    }),
    TextStyle,
    Color,
    TextAlign.configure({ types: ["heading", "paragraph"] }),
    Image.configure({
      allowBase64: true,
      inline: true,
      HTMLAttributes: { style: "max-width:100%" },
    }),
    TableKit.configure({
      table: { HTMLAttributes: { style: "border-collapse:collapse" } },
      tableCell: { HTMLAttributes: { style: CELL } },
      tableHeader: { HTMLAttributes: { style: `${CELL};font-weight:600;text-align:left` } },
    }),
    Placeholder.configure({ placeholder }),
    Signature,
    Unresolved,
  ];
}
