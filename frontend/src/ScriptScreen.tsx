import { useEffect, useMemo, useRef, useState, type FormEvent, type KeyboardEvent } from "react";
import { listen } from "@tauri-apps/api/event";
import { api, type ResultItem, type ScriptArgument, type ScriptOutput } from "./api";
import { Choice } from "./controls";
import Icon from "./Icon";
import { ResultIcon } from "./items";

/** Tells the output of one run from that of the next. */
let runs = 0;

/** The colours of terminals, readable on light and dark alike. */
const COLOURS = ["#8a8a8a", "#e5534b", "#3fa55a", "#b98a1b", "#4a8cf0", "#b069d6", "#2aa3a3", ""];

type Part = { text: string; colour: string; bold: boolean };

/** Splits what was meant for a terminal into parts of one colour. */
export function readColours(text: string): Part[] {
  const parts: Part[] = [];
  let colour = "";
  let bold = false;
  // Everything but colours, such as moving around the screen, is left out.
  const codes = /\x1b(?:\[([0-9;:?]*)[ -/]*([@-~])|\][^\x07\x1b]*(?:\x07|\x1b\\)|[@-Z\\^_])/g;
  let at = 0;
  const add = (end: number) => {
    if (end > at) parts.push({ text: text.slice(at, end), colour, bold });
  };
  for (const code of text.matchAll(codes)) {
    add(code.index);
    at = code.index + code[0].length;
    if (code[2] !== "m") continue;
    const numbers = (code[1] || "0").split(/[;:]/).map(Number);
    for (let place = 0; place < numbers.length; place++) {
      const number = numbers[place];
      if (number === 0) [colour, bold] = ["", false];
      else if (number === 1) bold = true;
      else if (number === 22) bold = false;
      else if (number >= 30 && number <= 37) colour = COLOURS[number - 30];
      else if (number >= 90 && number <= 97) colour = COLOURS[number - 90];
      else if (number === 39) colour = "";
      else if (number === 38 || number === 48) {
        // One of 256 colours, or any colour by its red, green and blue.
        const exact = numbers[place + 1] === 2;
        if (number === 38) {
          const [red, green, blue] = numbers.slice(place + 2, place + 5);
          colour = exact ? `rgb(${red || 0} ${green || 0} ${blue || 0})` : COLOURS[numbers[place + 2] % 8] ?? "";
        }
        place += exact ? 4 : 2;
      }
    }
  }
  add(text.length);
  return parts;
}

/** A line that was written over, such as a progress bar, shows as it was last. */
const overwritten = (text: string) => text.replace(/\r+\n/g, "\n").replace(/[^\n]*\r(?=[^\n])/g, "");

function Output({ text }: { text: string }) {
  const parts = useMemo(() => readColours(overwritten(text)), [text]);
  return parts.map((part, index) => (
    <span key={index} style={{ color: part.colour || undefined, fontWeight: part.bold ? 600 : undefined }}>
      {part.text}
    </span>
  ));
}

/** What a script needs before it can run. */
function Form(props: {
  fields: ScriptArgument[];
  confirm: boolean;
  onMessage: (message: string) => void;
  onRun: (values: string[]) => void;
}) {
  const { fields } = props;
  const [values, setValues] = useState(() =>
    fields.map((field) => (field.type === "dropdown" && !field.optional ? field.data[0].value : "")),
  );
  const [asking, setAsking] = useState(false);
  const formRef = useRef<HTMLFormElement>(null);
  const first = () => formRef.current?.querySelector<HTMLElement>("input, .choice button");
  useEffect(() => {
    first()?.focus();
    const focus = () => {
      if (!formRef.current?.contains(document.activeElement)) first()?.focus();
    };
    window.addEventListener("focus", focus);
    return () => window.removeEventListener("focus", focus);
  }, []);

  const change = (index: number, value: string) => {
    setValues(values.map((before, at) => (at === index ? value : before)));
    setAsking(false);
    props.onMessage("");
  };
  function submit(event: FormEvent) {
    event.preventDefault();
    const missing = fields.findIndex((field, index) => !field.optional && !values[index]);
    if (missing >= 0) {
      props.onMessage(`Fill in “${fields[missing].placeholder || "the text"}” first`);
      formRef.current?.querySelector<HTMLElement>(`[data-field="${missing}"]`)?.focus();
    } else if (props.confirm && !asking) {
      setAsking(true);
      props.onMessage("Press Enter again to run it");
    } else {
      props.onRun(values);
    }
  }

  return (
    <form className="script-form" id="script-form" onSubmit={submit} ref={formRef}>
      {fields.map((field, index) => {
        const label = field.placeholder || "Text";
        return field.type === "dropdown" ? (
          <div key={index}>
            <span>{label}</span>
            <Choice
              label={label}
              onChange={(value) => change(index, field.optional && value === values[index] ? "" : value)}
              options={field.data.map(({ title, value }) => [value, title])}
              value={values[index]}
            />
          </div>
        ) : (
          <label key={index}>
            <span>
              {label}
              {field.optional && <small> can stay empty</small>}
            </span>
            <input
              autoComplete="off"
              data-field={index}
              onChange={(event) => change(index, event.target.value)}
              spellCheck={false}
              type={field.type === "password" ? "password" : "text"}
              value={values[index]}
            />
          </label>
        );
      })}
    </form>
  );
}

/** Asks what a script needs, or shows what it prints. */
export default function ScriptScreen(props: {
  item: ResultItem;
  /** Back to the search. */
  onClose: () => void;
  /** Hides Ntem. */
  onLeave: () => Promise<void>;
  /** Runs a script that does not show its output here. */
  onRun: (values: string[]) => void;
}) {
  const script = "Script" in props.item.kind ? props.item.kind.Script : null;
  const [values, setValues] = useState<string[] | null>(script?.arguments.length ? null : []);
  /** Goes up to run it again. */
  const [turn, setTurn] = useState(0);
  const [output, setOutput] = useState<ScriptOutput | null>(null);
  const [message, setMessage] = useState("");
  const [stopped, setStopped] = useState(false);
  const textRef = useRef<HTMLPreElement>(null);
  const running = values !== null && (output?.running ?? true);
  const latest = useRef(running);
  latest.current = running;

  useEffect(() => {
    if (!values || !script) return;
    const run = ++runs;
    let ended = false;
    setOutput(null);
    setMessage("");
    setStopped(false);
    textRef.current?.focus();
    const stop = listen<ScriptOutput>("ntem://script", ({ payload }) => {
      if (payload.run !== run || ended) return;
      const text = textRef.current;
      const follows = text && text.scrollTop > 0 && text.scrollTop + text.clientHeight > text.scrollHeight - 30;
      const fills = text && payload.running && text.scrollHeight <= text.clientHeight;
      setOutput(payload);
      if (follows || fills) {
        window.requestAnimationFrame(() => text.scrollTo(0, text.scrollHeight));
      }
    });
    void stop.then(() => {
      if (ended) return;
      api.showScript(script.id, values, run).catch((reason: unknown) => {
        if (!ended) setOutput({ run, text: String(reason), running: false, failed: true });
      });
    });
    return () => {
      ended = true;
      void stop.then((unlisten) => unlisten());
      // Nobody can see it any more. This does nothing to one that is done.
      void api.stopScript(run);
    };
  }, [values, turn]);

  useEffect(() => {
    const focus = () => textRef.current?.focus();
    window.addEventListener("focus", focus);
    // Shown again to look for something else: an old answer is in the way.
    const stop = listen("ntem://focus-search", () => {
      if (!latest.current && textRef.current) props.onClose();
    });
    return () => {
      window.removeEventListener("focus", focus);
      void stop.then((unlisten) => unlisten());
    };
  }, []);

  if (!script) return null;
  const plain = () => readColours(overwritten(output?.text ?? "")).map(({ text }) => text).join("").trim();
  const copy = () =>
    void api.copy(plain()).then(props.onLeave, (reason: unknown) => setMessage(String(reason)));
  const stop = () => {
    setStopped(true);
    void api.stopScript(runs);
  };

  function onKeyDown(event: KeyboardEvent) {
    if (event.nativeEvent.isComposing) return;
    if (event.key === "Escape") {
      event.preventDefault();
      if (running) stop();
      else props.onClose();
    } else if (values && event.target === textRef.current) {
      if (event.key === "Enter" && !event.repeat && !running && plain()) {
        event.preventDefault();
        copy();
      } else if (event.key === "Backspace" && !running) {
        event.preventDefault();
        props.onClose();
      }
    }
    if (values && event.ctrlKey && event.key.toLowerCase() === "r") {
      event.preventDefault();
      if (!running && !event.repeat) setTurn(turn + 1);
    }
  }

  const failed = !running && !stopped && output?.failed;
  const status =
    message || (running ? "Running…" : stopped ? "Stopped" : failed ? "It stopped with an error" : "");
  return (
    <div className="script-screen" onKeyDown={onKeyDown}>
      <header className="search">
        <button aria-label="Back" className="search-back" onClick={props.onClose} type="button">
          <Icon name="back" />
        </button>
        <ResultIcon fallback="terminal" item={props.item} />
        <h1 className="one-line">{props.item.title}</h1>
      </header>
      {values ? (
        <pre className="script-output" ref={textRef} tabIndex={-1}>
          {output?.text ? <Output text={output.text} /> : !running && <span className="quiet">It printed nothing.</span>}
        </pre>
      ) : (
        <Form
          confirm={script.confirm}
          fields={script.arguments}
          onMessage={setMessage}
          onRun={(filled) => (script.mode === "fullOutput" ? setValues(filled) : props.onRun(filled))}
        />
      )}
      <footer className="bar">
        <span className={failed ? "bar-message error" : "bar-message"} role="status">
          {status}
        </span>
        {!values ? (
          <button className="hint" form="script-form" type="submit">
            Run <kbd>Enter</kbd>
          </button>
        ) : running ? (
          <button className="hint" onClick={stop} type="button">
            Stop <kbd>Esc</kbd>
          </button>
        ) : (
          <>
            <button className="hint" onClick={() => setTurn(turn + 1)} type="button">
              Run again <kbd>Ctrl R</kbd>
            </button>
            {output?.text && (
              <button className="hint" onClick={copy} type="button">
                Copy <kbd>Enter</kbd>
              </button>
            )}
          </>
        )}
      </footer>
    </div>
  );
}
