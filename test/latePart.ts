import { spyOn } from "bun:test";
import { act } from "@testing-library/react";
import { type Part, part } from "../src/parts";

/**
 * Has `real` not loaded, until `mock.restore()`: each load of it waits for `come`, which gives its
 * code, or `fail`.
 */
export function holdPart<T>(real: Part<T>) {
  const code = real.now() as T;
  let load = Promise.withResolvers<T>();
  const held = part(real.name, () => {
    load = Promise.withResolvers<T>();
    return load.promise;
  });
  spyOn(real, "now").mockImplementation(held.now);
  spyOn(real, "load").mockImplementation(held.load);
  spyOn(real, "state").mockImplementation(held.state);
  spyOn(real, "subscribe").mockImplementation(held.subscribe);
  spyOn(console, "error").mockImplementation(() => {});
  return {
    come: () => act(async () => load.resolve(code)),
    fail: () => act(async () => load.reject(new Error("chunk failed"))),
  };
}
