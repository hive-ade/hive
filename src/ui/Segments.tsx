/**
 * A fixed choice of up to four, every option on show (36.1), named by the element
 * `aria-labelledby`: buttons, the one chosen pressed. A longer list, or one that changes, is a
 * `Select`.
 */
export function Segments<V extends string>(props: {
  value: V;
  options: { value: V; label: string }[];
  onChange: (value: V) => void;
  "aria-labelledby": string;
}) {
  return (
    <fieldset className="segmented" aria-labelledby={props["aria-labelledby"]}>
      {props.options.map(({ value, label }) => (
        <button
          type="button"
          key={value}
          aria-pressed={value === props.value}
          onClick={() => value !== props.value && props.onChange(value)}
        >
          {label}
        </button>
      ))}
    </fieldset>
  );
}
