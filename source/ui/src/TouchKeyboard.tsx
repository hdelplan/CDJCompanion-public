import { useEffect, useState } from "react";
import "./touchDisplay.css";

export function TouchKeyboard({ enabled }: { enabled: boolean }) {
  const [input, setInput] = useState<HTMLInputElement | null>(null);
  const [upper, setUpper] = useState(false);
  const [top, setTop] = useState(false);
  useEffect(() => {
    if (!enabled) return;
    const focus = (event: FocusEvent) => {
      const target = event.target;
      if (
        target instanceof HTMLInputElement &&
        target.closest(".library-screen") &&
        ["text", "search", "number"].includes(target.type) &&
        !target.readOnly &&
        !target.disabled
      ) {
        setInput(target);
        setTop(target.getBoundingClientRect().top > innerHeight / 2);
      } else if (
        !(target instanceof Element && target.closest(".touch-keyboard"))
      )
        setInput(null);
    };
    document.addEventListener("focusin", focus);
    return () => document.removeEventListener("focusin", focus);
  }, [enabled]);
  if (!enabled || !input) return null;
  const edit = (key: string) => {
    const start = input.selectionStart ?? input.value.length;
    const end = input.selectionEnd ?? start;
    const from =
      key === "Backspace" && start === end ? Math.max(0, start - 1) : start;
    const insert = key === "Backspace" ? "" : key;
    const value = input.value.slice(0, from) + insert + input.value.slice(end);
    Object.getOwnPropertyDescriptor(
      HTMLInputElement.prototype,
      "value",
    )?.set?.call(input, value);
    input.dispatchEvent(new Event("input", { bubbles: true }));
    input.focus();
    if (input.type !== "number")
      input.setSelectionRange(from + insert.length, from + insert.length);
  };
  return (
    <div
      className={`touch-keyboard${top ? " touch-keyboard-top" : ""}`}
      role="group"
      aria-label="On-screen keyboard"
      onPointerDown={(event) => event.preventDefault()}
    >
      {["1234567890", "qwertyuiop", "asdfghjkl", "zxcvbnm"].map((row) => (
        <div className="touch-keyboard-row" key={row}>
          {row.split("").map((letter) => (
            <button
              type="button"
              key={letter}
              onClick={() => edit(upper ? letter.toUpperCase() : letter)}
            >
              {upper ? letter.toUpperCase() : letter}
            </button>
          ))}
        </div>
      ))}
      <div className="touch-keyboard-row">
        <button type="button" onClick={() => setUpper(!upper)}>
          Shift
        </button>
        {["-", ".", ",", "'"].map((key) => (
          <button type="button" key={key} onClick={() => edit(key)}>
            {key}
          </button>
        ))}
        <button
          type="button"
          className="touch-keyboard-space"
          onClick={() => edit(" ")}
        >
          Space
        </button>
        <button type="button" onClick={() => edit("Backspace")}>
          ⌫
        </button>
        <button
          type="button"
          onClick={() => {
            input.blur();
            setInput(null);
          }}
        >
          Done
        </button>
      </div>
    </div>
  );
}
