import { afterEach, expect, mock, test } from "bun:test";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { Segments } from "./Segments";

afterEach(cleanup);

test("every option shows, the one chosen pressed; choosing it again asks nothing", () => {
  const onChange = mock((_: string) => {});
  render(
    <>
      <span id="size">Size</span>
      <Segments
        aria-labelledby="size"
        value="m"
        options={[
          { value: "s", label: "Small" },
          { value: "m", label: "Medium" },
        ]}
        onChange={onChange}
      />
    </>,
  );
  expect(screen.getByRole("group", { name: "Size" }).textContent).toBe("SmallMedium");
  expect(screen.getByRole("button", { pressed: true }).textContent).toBe("Medium");
  fireEvent.click(screen.getByRole("button", { name: "Medium" }));
  expect(onChange).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "Small" }));
  expect(onChange.mock.calls).toEqual([["s"]]);
});
