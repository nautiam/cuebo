import { useEffect, useState } from "react";

const WHOLE = /^-?\d+$/;

/**
 * A whole number, saved when the field is left or on Enter; outside `min` to `max` it is held at
 * the nearest end, and a text that is not a number goes back to the saved value.
 */
export function IntField(props: {
  label: string;
  value: number;
  min: number;
  max: number;
  disabled: boolean;
  onSave(value: number): void;
}) {
  const { label, value, min, max, disabled, onSave } = props;
  const [text, setText] = useState(String(value));
  useEffect(() => setText(String(value)), [value]);
  const commit = () => {
    const trimmed = text.trim();
    if (!WHOLE.test(trimmed)) {
      setText(String(value));
      return;
    }
    const next = Math.min(max, Math.max(min, Number(trimmed)));
    setText(String(next));
    if (next !== value) onSave(next);
  };

  return (
    <label className="field settings-narrow">
      {label}
      <input
        type="text"
        inputMode="numeric"
        className="tabular"
        value={text}
        disabled={disabled}
        onChange={(event) => setText(event.target.value)}
        onBlur={commit}
        onKeyDown={(event) => {
          if (event.key !== "Enter") return;
          // Enter keeps the field's own meaning: it does not press the dialog's button.
          event.preventDefault();
          commit();
        }}
      />
    </label>
  );
}
