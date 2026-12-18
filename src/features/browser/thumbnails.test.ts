import { describe, expect, it } from "vitest";
import { imageMime, taskQueue } from "./thumbnails";

describe("imageMime", () => {
  it("knows images by their extension, in any case", () => {
    expect(imageMime("Photo.JPG")).toBe("image/jpeg");
    expect(imageMime("logo.svg")).toBe("image/svg+xml");
    expect(imageMime("scan.HEIC")).toBe("image/heic");
  });

  it("leaves out other files and hidden files named like images", () => {
    expect(imageMime("notes.txt")).toBeNull();
    expect(imageMime(".png")).toBeNull();
    expect(imageMime("README")).toBeNull();
  });
});

/** A task that runs until `finish` is called. */
function gate() {
  let finish = () => {};
  const done = new Promise<void>((resolve) => {
    finish = resolve;
  });
  return { done, finish: () => finish() };
}

const tick = () => new Promise((resolve) => setTimeout(resolve, 0));

describe("taskQueue", () => {
  it("runs at most `limit` tasks at a time, in order", async () => {
    const queue = taskQueue(2);
    const started: number[] = [];
    const gates = [gate(), gate(), gate(), gate()];
    gates.forEach((g, i) =>
      queue.add(() => {
        started.push(i);
        return g.done;
      }),
    );
    expect(started).toEqual([0, 1]);
    expect(queue.pending).toBe(2);
    gates[1]?.finish();
    await tick();
    expect(started).toEqual([0, 1, 2]);
    gates[0]?.finish();
    await tick();
    expect(started).toEqual([0, 1, 2, 3]);
    expect(queue.pending).toBe(0);
  });

  it("drops a task withdrawn before its turn", async () => {
    const queue = taskQueue(1);
    const started: string[] = [];
    const first = gate();
    queue.add(() => {
      started.push("first");
      return first.done;
    });
    const withdraw = queue.add(async () => {
      started.push("scrolled away");
    });
    queue.add(async () => {
      started.push("visible");
    });
    withdraw();
    first.finish();
    await tick();
    await tick();
    expect(started).toEqual(["first", "visible"]);
  });
});
