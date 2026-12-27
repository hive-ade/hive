import { afterEach, expect, mock, test } from "bun:test";
import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { useState } from "react";
import { Picker, PickerGroup, PickerRow } from "./Picker";

afterEach(cleanup);

const onPick = mock((_: number) => {});
const onClose = mock(() => {});

function Fruit({ note, start = 0 }: { note?: string; start?: number }) {
  const [index, setIndex] = useState(start);
  const [query, setQuery] = useState("");
  const rows = ["apple", "pear", "plum"].filter((r) => r.includes(query));
  return (
    <Picker
      label="Pick a fruit"
      placeholder="Type a fruit…"
      query={query}
      onQuery={setQuery}
      index={index}
      count={rows.length}
      onMove={setIndex}
      onHover={setIndex}
      onPick={onPick}
      onClose={onClose}
      action="eat"
      note={note}
    >
      <PickerGroup name="Ripe">
        {rows.map((r, i) => (
          <PickerRow key={r} i={i}>
            {r}
          </PickerRow>
        ))}
      </PickerGroup>
    </Picker>
  );
}

const field = () => screen.getByRole("combobox", { name: "Type a fruit…" });
/** The row a screen reader hears while the focus stays in the field. */
const heard = () =>
  document.getElementById(field().getAttribute("aria-activedescendant") ?? "")?.textContent;
const selected = () =>
  screen.getAllByRole("option", { selected: true }).map((row) => row.textContent);

test("the field names the row picked, as the arrows and the pointer move it (36.1)", () => {
  render(<Fruit />);
  const list = screen.getByRole("listbox", { name: "Pick a fruit" });
  expect(field().getAttribute("aria-controls")).toBe(list.id);
  expect(within(list).getByRole("group", { name: "Ripe" })).toBeTruthy();
  expect([heard(), selected()]).toEqual(["apple", ["apple"]]);
  fireEvent.keyDown(field(), { key: "ArrowDown" });
  expect([heard(), selected()]).toEqual(["pear", ["pear"]]);
  fireEvent.keyDown(field(), { key: "ArrowUp" });
  expect([heard(), selected()]).toEqual(["apple", ["apple"]]);
  fireEvent.mouseMove(screen.getByRole("option", { name: "plum" }));
  expect([heard(), selected()]).toEqual(["plum", ["plum"]]);
  fireEvent.keyDown(field(), { key: "Enter" });
  expect(onPick).toHaveBeenLastCalledWith(2);
  // Pressing a row leaves the focus in the field, where the keys are read.
  expect(fireEvent.mouseDown(screen.getByRole("option", { name: "apple" }))).toBe(false);
  fireEvent.click(screen.getByRole("option", { name: "apple" }));
  expect(onPick).toHaveBeenLastCalledWith(0);
});

test("a list with no row picked yet names none (-1)", () => {
  render(<Fruit start={-1} />);
  expect(field().hasAttribute("aria-activedescendant")).toBe(false);
  fireEvent.keyDown(field(), { key: "ArrowDown" });
  expect(heard()).toBe("apple");
});

test("with no rows the field names none, and the note is announced", () => {
  render(<Fruit note="No fruit" />);
  fireEvent.change(field(), { target: { value: "zzz" } });
  expect(field().hasAttribute("aria-activedescendant")).toBe(false);
  expect(screen.getByRole("status").textContent).toBe("No fruit");
  // The page behind is a click away.
  fireEvent.click(screen.getByRole("dialog"));
  expect(onClose).toHaveBeenCalledTimes(1);
});
