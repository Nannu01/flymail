import { useImperativeHandle, useLayoutEffect, useRef } from "react";

/**
 * A box as tall as its text, up to its `max-height`. In CSS it would be `field-sizing: content`,
 * which the engine of macOS does not know before version 26.2.
 */
export function GrowingTextarea({ ref, ...props }: React.ComponentProps<"textarea">) {
  const box = useRef<HTMLTextAreaElement>(null);
  useImperativeHandle(ref, () => box.current!);
  useLayoutEffect(() => {
    const el = box.current!;
    const fit = () => {
      el.style.height = "auto";
      el.style.height = `${el.scrollHeight}px`;
    };
    fit();
    // A narrower window makes more lines.
    let width = el.clientWidth;
    const observer = new ResizeObserver(() => {
      if (el.clientWidth === width) return;
      width = el.clientWidth;
      fit();
    });
    observer.observe(el);
    return () => observer.disconnect();
  }, [props.value]);
  return <textarea ref={box} {...props} />;
}
