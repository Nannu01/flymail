/** The rich-text editor, its toolbar and the `/` menu; also used by signatures and templates. */
import type { Editor } from "@tiptap/core";
import { EditorContent, useEditor, useEditorState } from "@tiptap/react";
import {
  AlignCenter,
  AlignLeft,
  AlignRight,
  Bold,
  Code,
  Heading,
  Image as ImageIcon,
  Italic,
  Link as LinkIcon,
  List,
  ListOrdered,
  Minus,
  Palette,
  Quote,
  RemoveFormatting,
  Strikethrough,
  Table,
  Underline,
  type LucideIcon,
} from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";

import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { Input } from "@/components/ui/input";
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover";
import { Separator } from "@/components/ui/separator";
import { cn } from "@/lib/utils";

import { extensions } from "./extensions";
import { insertImages } from "./images";

export type SlashItem = {
  label: string;
  hint?: string;
  icon: LucideIcon;
  run: (editor: Editor) => void;
};

const BLOCKS: SlashItem[] = [
  {
    label: "Tabella",
    icon: Table,
    run: (e) => e.chain().focus().insertTable({ rows: 3, cols: 3, withHeaderRow: true }).run(),
  },
  { label: "Separatore", icon: Minus, run: (e) => e.chain().focus().setHorizontalRule().run() },
  {
    label: "Titolo",
    icon: Heading,
    run: (e) => e.chain().focus().toggleHeading({ level: 2 }).run(),
  },
  { label: "Elenco puntato", icon: List, run: (e) => e.chain().focus().toggleBulletList().run() },
  {
    label: "Elenco numerato",
    icon: ListOrdered,
    run: (e) => e.chain().focus().toggleOrderedList().run(),
  },
  { label: "Citazione", icon: Quote, run: (e) => e.chain().focus().toggleBlockquote().run() },
];

type Slash = { query: string; from: number; to: number; x: number; y: number };

/** The `/word` right before the cursor, if any. */
function slashAt(editor: Editor): Slash | null {
  const { $from, empty, from } = editor.state.selection;
  if (!empty || !$from.parent.isTextblock || $from.parent.type.spec.code) return null;
  const before = $from.parent.textBetween(0, $from.parentOffset, undefined, "\ufffc");
  const m = /(?:^|\s)\/([\p{L}\d ]{0,24})$/u.exec(before);
  if (!m) return null;
  const start = from - m[1]!.length - 1;
  const at = editor.view.coordsAtPos(start);
  return { query: m[1]!.toLowerCase(), from: start, to: from, x: at.left, y: at.bottom };
}

export function RichEditor({
  html,
  onChange,
  onReady,
  onFiles,
  slash = [],
  placeholder = "Scrivi, oppure / per inserire",
  label,
  className,
  autoFocus = false,
}: {
  /** The starting text: later changes go through the editor itself. */
  html: string;
  onChange: (html: string, editor: Editor) => void;
  onReady?: (editor: Editor | null) => void;
  /** Dropped or pasted files that are not pictures. */
  onFiles?: (files: File[]) => void;
  slash?: SlashItem[];
  placeholder?: string;
  label: string;
  className?: string;
  autoFocus?: boolean;
}) {
  const [menu, setMenu] = useState<Slash | null>(null);
  const [active, setActive] = useState(0);
  const items = useMemo(() => {
    const query = menu?.query.trim() ?? "";
    return [...slash, ...BLOCKS].filter((i) => i.label.toLowerCase().includes(query)).slice(0, 9);
  }, [menu?.query, slash]);

  // The editor keeps the handlers it was created with: they read the current values here.
  const live = useRef({ onChange, onFiles, menu, items, active });
  useEffect(() => {
    live.current = { onChange, onFiles, menu, items, active };
  });

  const editorRef = useRef<Editor | null>(null);
  const choose = (item: SlashItem) => {
    const editor = editorRef.current;
    if (!editor || !live.current.menu) return;
    editor
      .chain()
      .focus()
      .deleteRange({ from: live.current.menu.from, to: live.current.menu.to })
      .run();
    setMenu(null);
    item.run(editor);
  };
  const chooseRef = useRef(choose);
  useEffect(() => {
    chooseRef.current = choose;
  });

  const take = (list: FileList | undefined | null, handle: (e: Editor) => void = () => {}) => {
    const files = [...(list ?? [])];
    const editor = editorRef.current;
    if (files.length === 0 || !editor) return false;
    handle(editor);
    const pictures = files.filter((f) => f.type.startsWith("image/"));
    const others = files.filter((f) => !f.type.startsWith("image/"));
    void insertImages(editor, pictures);
    if (others.length > 0) live.current.onFiles?.(others);
    return true;
  };
  const takeRef = useRef(take);
  useEffect(() => {
    takeRef.current = take;
  });

  const editor = useEditor({
    extensions: extensions(placeholder),
    content: html,
    autofocus: autoFocus ? "start" : false,
    editorProps: {
      attributes: {
        "aria-label": label,
        role: "textbox",
        "aria-multiline": "true",
        class: "mail-editor outline-none",
      },
      handleKeyDown: (_view, e) => {
        const { menu: open, items: list, active: index } = live.current;
        if (!open || list.length === 0) return false;
        if (e.key === "ArrowDown") setActive((index + 1) % list.length);
        else if (e.key === "ArrowUp") setActive((index - 1 + list.length) % list.length);
        else if (e.key === "Enter" || e.key === "Tab") chooseRef.current(list[index] ?? list[0]!);
        else if (e.key === "Escape") setMenu(null);
        else return false;
        // Escape closes the menu, not the window.
        e.stopPropagation();
        return true;
      },
      handlePaste: (_view, e) => {
        // Office programs copy text together with a picture of it: the text wins.
        if (e.clipboardData?.types.includes("text/html")) return false;
        return takeRef.current(e.clipboardData?.files);
      },
      handleDrop: (view, e) => {
        const at = view.posAtCoords({ left: e.clientX, top: e.clientY })?.pos;
        return takeRef.current(e.dataTransfer?.files, (ed) => {
          e.preventDefault();
          e.stopPropagation();
          if (at !== undefined) ed.commands.setTextSelection(at);
        });
      },
    },
    onUpdate: ({ editor: ed }) => {
      live.current.onChange(ed.getHTML(), ed);
      setMenu(slashAt(ed));
      setActive(0);
    },
    onSelectionUpdate: ({ editor: ed }) => {
      if (live.current.menu) setMenu(slashAt(ed));
    },
    onBlur: () => setMenu(null),
  });

  const ready = useRef(onReady);
  useEffect(() => {
    editorRef.current = editor;
    ready.current?.(editor);
  }, [editor]);

  return (
    <>
      <EditorContent editor={editor} className={cn("mail-editor-host", className)} />
      {menu && items.length > 0 && (
        <div
          role="listbox"
          aria-label="Inserisci"
          className="fixed z-50 w-64 overflow-hidden rounded-xl border bg-popover p-1 shadow-lg"
          style={{
            left: Math.min(menu.x, window.innerWidth - 272),
            ...(menu.y + 330 > window.innerHeight
              ? { bottom: window.innerHeight - menu.y + 24 }
              : { top: menu.y + 6 }),
          }}
        >
          {items.map((item, i) => (
            <button
              key={`${item.hint ?? ""}${item.label}`}
              role="option"
              aria-selected={i === active}
              onMouseDown={(e) => {
                e.preventDefault();
                choose(item);
              }}
              onMouseEnter={() => setActive(i)}
              className={cn(
                "flex h-8 w-full items-center gap-2.5 rounded-lg px-2 text-left text-sm",
                i === active && "bg-hover",
              )}
            >
              <item.icon className="size-4 shrink-0 text-muted-foreground" strokeWidth={1.75} />
              <span className="truncate">{item.label}</span>
              {item.hint && (
                <span className="ml-auto text-xs text-muted-foreground">{item.hint}</span>
              )}
            </button>
          ))}
        </div>
      )}
    </>
  );
}

/** Readable on white and on dark backgrounds: the recipient's theme is unknown. */
const COLORS = [
  ["Rosso", "#d1373f"],
  ["Arancione", "#c2620c"],
  ["Verde", "#2f8f4e"],
  ["Azzurro", "#1f7fbf"],
  ["Blu", "#3b62d9"],
  ["Viola", "#8a4fd0"],
  ["Rosa", "#c23c86"],
  ["Grigio", "#7a7f87"],
] as const;

/** `children` come before the tools. */
export function EditorToolbar({
  editor,
  children,
}: {
  editor: Editor | null;
  children?: React.ReactNode;
}) {
  return editor ? <Tools editor={editor}>{children}</Tools> : <div className="h-9" />;
}

function Tool({
  label,
  icon: Icon,
  onClick,
  active = false,
}: {
  label: string;
  icon: LucideIcon;
  onClick: () => void;
  active?: boolean;
}) {
  return (
    <Button
      variant="ghost"
      size="icon-xs"
      aria-label={label}
      aria-pressed={active}
      title={label}
      // The text keeps its selection.
      onMouseDown={(e) => e.preventDefault()}
      onClick={onClick}
      className={cn("size-7 text-muted-foreground", active && "bg-selection text-foreground")}
    >
      <Icon className="size-4" strokeWidth={1.75} />
    </Button>
  );
}

function Tools({ editor, children }: { editor: Editor; children?: React.ReactNode }) {
  const file = useRef<HTMLInputElement>(null);
  const s = useEditorState({
    editor,
    selector: ({ editor: e }) => ({
      bold: e.isActive("bold"),
      italic: e.isActive("italic"),
      underline: e.isActive("underline"),
      strike: e.isActive("strike"),
      bullet: e.isActive("bulletList"),
      ordered: e.isActive("orderedList"),
      quote: e.isActive("blockquote"),
      link: e.isActive("link"),
      code: e.isActive("code") || e.isActive("codeBlock"),
      heading: [1, 2, 3].find((level) => e.isActive("heading", { level })) ?? 0,
      center: e.isActive({ textAlign: "center" }),
      right: e.isActive({ textAlign: "right" }),
    }),
  });
  const chain = () => editor.chain().focus();
  const button = (label: string, icon: LucideIcon, run: () => void, on = false) => (
    <Tool label={label} icon={icon} onClick={run} active={on} />
  );
  const divider = <Separator orientation="vertical" className="mx-1 !h-4" />;

  return (
    <div
      role="toolbar"
      aria-label="Formattazione"
      className="strip flex flex-wrap items-center gap-0.5"
    >
      {children}
      {children && divider}
      {button("Grassetto", Bold, () => chain().toggleBold().run(), s.bold)}
      {button("Corsivo", Italic, () => chain().toggleItalic().run(), s.italic)}
      {button("Sottolineato", Underline, () => chain().toggleUnderline().run(), s.underline)}
      {button("Barrato", Strikethrough, () => chain().toggleStrike().run(), s.strike)}
      <DropdownMenu>
        <DropdownMenuTrigger asChild>
          <Button
            variant="ghost"
            size="icon-xs"
            aria-label="Titolo"
            title="Titolo"
            className={cn("size-7 text-muted-foreground", s.heading > 0 && "bg-selection")}
          >
            <Heading className="size-4" strokeWidth={1.75} />
          </Button>
        </DropdownMenuTrigger>
        <DropdownMenuContent align="start">
          <DropdownMenuItem onSelect={() => chain().setParagraph().run()}>
            Testo normale
          </DropdownMenuItem>
          {([1, 2, 3] as const).map((level) => (
            <DropdownMenuItem
              key={level}
              onSelect={() => chain().setHeading({ level }).run()}
              className={
                ["text-lg font-semibold", "text-base font-semibold", "font-semibold"][level - 1]
              }
            >
              Titolo {level}
            </DropdownMenuItem>
          ))}
        </DropdownMenuContent>
      </DropdownMenu>
      <DropdownMenu>
        <DropdownMenuTrigger asChild>
          <Button
            variant="ghost"
            size="icon-xs"
            aria-label="Colore del testo"
            title="Colore del testo"
            className="size-7 text-muted-foreground"
          >
            <Palette className="size-4" strokeWidth={1.75} />
          </Button>
        </DropdownMenuTrigger>
        <DropdownMenuContent align="start" className="min-w-40">
          <DropdownMenuItem onSelect={() => chain().unsetColor().run()}>
            Automatico
          </DropdownMenuItem>
          {COLORS.map(([name, color]) => (
            <DropdownMenuItem key={color} onSelect={() => chain().setColor(color).run()}>
              <span className="size-3.5 rounded-full" style={{ background: color }} /> {name}
            </DropdownMenuItem>
          ))}
        </DropdownMenuContent>
      </DropdownMenu>
      {divider}
      {button("Elenco puntato", List, () => chain().toggleBulletList().run(), s.bullet)}
      {button("Elenco numerato", ListOrdered, () => chain().toggleOrderedList().run(), s.ordered)}
      {button("Citazione", Quote, () => chain().toggleBlockquote().run(), s.quote)}
      {button("Codice", Code, () => chain().toggleCode().run(), s.code)}
      {divider}
      {button(
        "Allinea a sinistra",
        AlignLeft,
        () => chain().unsetTextAlign().run(),
        !s.center && !s.right,
      )}
      {button("Centra", AlignCenter, () => chain().setTextAlign("center").run(), s.center)}
      {button("Allinea a destra", AlignRight, () => chain().setTextAlign("right").run(), s.right)}
      {divider}
      <LinkButton editor={editor} active={s.link} />
      <Tool label="Immagine nel testo" icon={ImageIcon} onClick={() => file.current?.click()} />
      <input
        ref={file}
        type="file"
        accept="image/*"
        multiple
        hidden
        onChange={(e) => {
          void insertImages(editor, [...(e.target.files ?? [])]);
          e.target.value = "";
        }}
      />
      {button("Rimuovi formattazione", RemoveFormatting, () =>
        chain().unsetAllMarks().clearNodes().run(),
      )}
    </div>
  );
}

function LinkButton({ editor, active }: { editor: Editor; active: boolean }) {
  const [open, setOpen] = useState(false);
  const [url, setUrl] = useState("");
  const apply = () => {
    const text = url.trim();
    setOpen(false);
    const chain = editor.chain().focus().extendMarkRange("link");
    if (!text) {
      chain.unsetLink().run();
      return;
    }
    const href = /^(https?:|mailto:|tel:)/i.test(text)
      ? text
      : text.includes("@") && !text.includes("/")
        ? `mailto:${text}`
        : `https://${text}`;
    if (editor.state.selection.empty && !active) {
      chain.insertContent({ type: "text", text, marks: [{ type: "link", attrs: { href } }] }).run();
    } else {
      chain.setLink({ href }).run();
    }
  };
  return (
    <Popover
      open={open}
      onOpenChange={(o) => {
        if (o) setUrl((editor.getAttributes("link").href as string | undefined) ?? "");
        setOpen(o);
      }}
    >
      <PopoverTrigger asChild>
        <Button
          variant="ghost"
          size="icon-xs"
          aria-label="Link"
          title="Link"
          className={cn("size-7 text-muted-foreground", active && "bg-selection text-foreground")}
        >
          <LinkIcon className="size-4" strokeWidth={1.75} />
        </Button>
      </PopoverTrigger>
      <PopoverContent align="start" className="w-80 p-2">
        <form
          className="flex gap-2"
          onSubmit={(e) => {
            e.preventDefault();
            apply();
          }}
        >
          <Input
            autoFocus
            value={url}
            onChange={(e) => setUrl(e.target.value)}
            placeholder="https://…"
            aria-label="Indirizzo del link"
            className="h-8"
          />
          <Button size="sm" type="submit">
            {url.trim() || !active ? "Applica" : "Togli"}
          </Button>
        </form>
      </PopoverContent>
    </Popover>
  );
}
