import { afterEach, expect, test } from "bun:test";
import { cleanup, render, screen } from "@testing-library/react";
import { Meta, PanelHead } from "./panelParts";

afterEach(cleanup);

test("a group's heading names it and gives its count apart (35.2)", () => {
  render(
    <>
      <PanelHead title="Open" count={4} />
      <PanelHead title="Jobs" count={0} as="h4" className="run-jobs" />
      <PanelHead title="Running" />
    </>,
  );
  const open = screen.getByRole("heading", { level: 3, name: "Open 4" });
  expect(open.className).toBe("panel-head");
  expect(open.querySelector(".panel-count")?.textContent).toBe("4");
  const jobs = screen.getByRole("heading", { level: 4 });
  expect(jobs.className).toBe("panel-head run-jobs");
  expect(jobs.querySelector(".panel-count")?.textContent).toBe("0");
  const running = screen.getByRole("heading", { level: 3, name: "Running" });
  expect(running.querySelector(".panel-count")).toBeNull();
});

test("a meta line keeps each fact whole with its separator, and leaves out empty ones", () => {
  const { container } = render(
    <>
      <Meta items={["#12", false, null, undefined, "", "Approved", <b key="b">bob</b>]} />
      <Meta items={["one"]} className="pull-meta" />
      <Meta items={[]} />
    </>,
  );
  const [first, one, none] = [...container.children] as HTMLElement[];
  expect(first?.className).toBe("session-meta");
  expect(first?.textContent).toBe("#12 · Approved · bob");
  expect([...(first?.querySelectorAll(".meta-item") ?? [])].map((i) => i.textContent)).toEqual([
    "#12 ·",
    "Approved ·",
    "bob",
  ]);
  expect(one?.className).toBe("pull-meta");
  expect(one?.textContent).toBe("one");
  expect(none?.textContent).toBe("");
});
