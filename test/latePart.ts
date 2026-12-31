import { spyOn } from "bun:test";
import { act } from "@testing-library/react";
import { type Part, part } from "../src/parts";

/**
 * Has `real` not loaded, until `mock.restore()`: each load of it waits for `come`, which gives its
 * code, or `fail`.
 */
export function holdPart<T>(real: Part<T>) {
  const code = real.now() as T;
  let come = (_: T) => {};
  let fail = () => {};
  const held = part(
    real.name,
    () =>
      new Promise<T>((yes, no) => {
        come = yes;
        fail = () => no(new Error("chunk failed"));
      }),
  );
  spyOn(real, "now").mockImplementation(held.now);
  spyOn(real, "load").mockImplementation(held.load);
  spyOn(real, "state").mockImplementation(held.state);
  spyOn(real, "subscribe").mockImplementation(held.subscribe);
  const said = spyOn(console, "error").mockImplementation(() => {});
  return {
    come: () => act(async () => come(code)),
    fail: () => act(async () => fail()),
    /** What the failed loads wrote to the console. */
    said,
  };
}
